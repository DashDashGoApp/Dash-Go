//! `day_timeline` — T3(C3) day-popup timeline port: `dtDaySegment` (event-popup.js:158-165),
//! `dtAssignLanes` clustering + lane packing (event-popup.js:166-193), `dtBuildDayModel`
//! (day-popup.js:10-33: all-day partition, window-driven hourPx 68/76/86, laneGap 8/10,
//! readable-lane stacks with the 61 px step, gridHeightPx), `dtBuildTimelineCard` geometry
//! (day-popup.js:34-50: top/height px + %-top, mode tiny/compact/normal, stacked cards),
//! `dtLaneLayout` calc-strings (event-popup.js:195-204), `dtMaxReadableLanes`
//! (event-popup.js:206-215), `dtFormatHour` (event-popup.js:120-125), the `dtBuildListView`
//! comparator sort (event-popup.js:308-319), and the initial scroll anchor arithmetic of
//! `dtScrollInitialView` (day-popup.js:111-129) over the seam table (T3a §3 #28: body
//! clientHeight + grid/card offsetTop come in as inputs). Replay gate:
//! `fixtures/layout/day_timeline.json`, recorded under TZ=America/Chicago — DST behavior is
//! proven against the platform tz database by the DST fixture cases; multi-zone replay lives in
//! `fixtures/layout/day_timeline_tz.json` + `tests/layout_day_timeline_tz.rs` (chunk C3b).
use crate::time::tz::Zone;
use serde_json::{Number as JsonNumber, Value, json};

/// `String(x)` (JS Number::ToString) for the timeline domain: finite doubles in (1e-6, 1e21),
/// where Rust's shortest-round-trip Display is digit-for-digit equal to JS's. ±0 → "0".
pub fn js_tostring(x: f64) -> String {
    if x == 0.0 { "0".to_string() } else { x.to_string() }
}

fn f64_out(x: f64) -> Value {
    JsonNumber::from_f64(x).map(Value::Number).unwrap_or(Value::Null)
}

/// `dtClamp(Math.max(min, Math.min(max, n)))` (event-popup.js:118).
pub fn clamp(n: i64, min: i64, max: i64) -> i64 {
    n.max(min).min(max)
}

/// `dtFormatHour(h)` (event-popup.js:120-125) for both CONFIG.clock24 modes.
pub fn format_hour(h: i64, clock24: bool) -> String {
    if clock24 {
        if h == 24 { "24:00".to_string() } else { format!("{h:02}:00") }
    } else if h == 0 || h == 24 {
        "12 AM".to_string()
    } else if h == 12 {
        "Noon".to_string()
    } else {
        format!("{}{}", if h > 12 { h - 12 } else { h }, if h > 11 { " PM" } else { " AM" })
    }
}

/// `dtMaxReadableLanes()` (event-popup.js:206-215) — a function of window.innerWidth only.
pub fn max_readable_lanes(inner_w: f64) -> i64 {
    let mobile = inner_w < 900.0;
    let pop_w = (inner_w * if mobile { 0.94 } else { 0.92 }).min(980.0);
    let (body_pad, events_inset, gap, min_w, cap): (f64, f64, f64, f64, i64) =
        if mobile { (24.0, 74.0, 8.0, 138.0, 3) } else { (36.0, 86.0, 10.0, 168.0, 4) };
    let available = (pop_w - body_pad - events_inset).max(1.0);
    1.max(cap.min(((available + gap) / (min_w + gap)).floor() as i64))
}

/// `dtDaySegment(day, ev)` (event-popup.js:158-165) → (startMin, endMin, realStart, realEnd).
/// `end_ms: None` models `ev.end` missing (undefined): the +30 min fallback.
pub fn day_segment(zone: &Zone, day_ms: i64, start_ms: i64, end_ms: Option<i64>) -> (i64, i64, i64, i64) {
    let ds = zone.start_of_day_ms(day_ms);
    let de = zone.add_days_ms(ds, 1);
    let st = if start_ms > ds { start_ms } else { ds };
    let mut en = end_ms.unwrap_or(start_ms + 30 * 60_000);
    if en > de { en = de; }
    if en <= st { en = st + 30 * 60_000; }
    let end_min = if en == de { 1440 } else { zone.minutes_of_day(en) };
    (zone.minutes_of_day(st), end_min, st, en)
}

/// A laid-out (lane-assigned) timeline segment — the fields `dtAssignLanes` writes onto segments
/// plus the stack index `dtBuildDayModel` assigns to over-capacity cluster members.
#[derive(Debug, Clone)]
pub struct LaidSeg {
    pub i: usize,
    pub start_min: i64,
    pub end_min: i64,
    pub lane: usize,
    pub lane_count: usize,
    pub cluster_id: usize,
    pub cluster_index: usize,
    pub cluster_size: usize,
    pub cluster_start: i64,
    pub cluster_end: i64,
    pub stack_idx: Option<usize>,
}

/// `dtAssignLanes` (event-popup.js:166-193): sort by (startMin asc, endMin desc), split clusters
/// at non-overlap (`startMin >= cur.end` with cur.end the running max), pack lanes first-fit by
/// lane end, then stamp cluster bookkeeping. Input segs: (inputIndex, startMin, endMin).
pub fn assign_lanes(segs: &[(usize, i64, i64)]) -> Vec<LaidSeg> {
    let mut sorted: Vec<(usize, i64, i64)> = segs.to_vec();
    sorted.sort_by(|a, b| a.1.cmp(&b.1).then(b.2.cmp(&a.2))); // V8 stable sort, same comparator
    struct Cluster { id: usize, start: i64, end: i64, items: Vec<usize> }
    let mut clusters: Vec<Cluster> = Vec::new();
    let mut cur: Option<usize> = None; // index into clusters
    for (pos, (_, smin, _)) in sorted.iter().enumerate() {
        let needs_new = match cur {
            Some(ci) => *smin >= clusters[ci].end,
            None => true,
        };
        if needs_new {
            clusters.push(Cluster { id: clusters.len(), start: *smin, end: sorted[pos].2, items: vec![] });
            cur = Some(clusters.len() - 1);
        }
        let ci = cur.unwrap();
        clusters[ci].items.push(pos);
        clusters[ci].start = clusters[ci].start.min(*smin);
        clusters[ci].end = clusters[ci].end.max(sorted[pos].2);
    }
    let mut out: Vec<Option<LaidSeg>> = vec![None; sorted.len()];
    for cl in &clusters {
        let mut lane_ends: Vec<i64> = Vec::new();
        let mut lanes: Vec<usize> = Vec::with_capacity(cl.items.len());
        for &pos in &cl.items {
            let smin = sorted[pos].1;
            let lane = match lane_ends.iter().position(|&end| end <= smin) {
                Some(l) => l,
                None => { lane_ends.push(sorted[pos].2); lane_ends.len() - 1 }
            };
            lane_ends[lane] = sorted[pos].2;
            lanes.push(lane);
        }
        let lane_count = lane_ends.len().max(1);
        for (k, &pos) in cl.items.iter().enumerate() {
            out[pos] = Some(LaidSeg {
                i: sorted[pos].0,
                start_min: sorted[pos].1,
                end_min: sorted[pos].2,
                lane: lanes[k],
                lane_count,
                cluster_id: cl.id,
                cluster_index: k,
                cluster_size: cl.items.len(),
                cluster_start: cl.start,
                cluster_end: cl.end,
                stack_idx: None,
            });
        }
    }
    out.into_iter().map(|s| s.expect("every segment assigned")).collect()
}

/// One readable-lane overflow stack (`dtBuildDayModel`'s `stacks` Map entry, insertion order =
/// cluster first-seen order in `laid`). `items` are LaidSeg positions in stack order.
#[derive(Debug, Clone)]
pub struct Stack {
    pub id: usize,
    pub count: usize,
    pub items: Vec<usize>,
    pub extra: f64,
}

#[derive(Debug, Clone)]
pub struct Timeline {
    pub start_hour: i64,
    pub end_hour: i64,
    pub total_minutes: i64,
    pub hour_px: i64,
    pub lane_gap: i64,
    pub max_readable_lanes: i64,
    pub stacks: Vec<Stack>,
    pub extra_stack_px: f64,
    pub grid_height_px: f64,
    pub laid: Vec<LaidSeg>,
}

#[derive(Debug, Clone)]
pub struct DayModel {
    pub can_timeline: bool,
    pub all_day_idx: Vec<usize>,
    pub timed_idx: Vec<usize>,
    pub timeline: Option<Timeline>,
}

/// `dtBuildDayModel(day, evs)` (day-popup.js:10-33) with the window scalars as inputs
/// (`window.innerHeight/innerWidth`, T3a §3 #25). Event rows: (startMs, endMs|null, allDay).
pub fn build_day_model(zone: &Zone, day_ms: i64, evs: &[(i64, Option<i64>, bool)], win_w: f64, win_h: f64) -> DayModel {
    let ds = zone.start_of_day_ms(day_ms);
    let de = zone.add_days_ms(ds, 1);
    let all_day_idx: Vec<usize> = evs.iter().enumerate().filter(|(_, e)| e.2).map(|(i, _)| i).collect();
    let mut timed: Vec<(usize, i64, i64)> = Vec::new(); // (input idx, startMin, endMin)
    for (i, (s, e, ad)) in evs.iter().enumerate() {
        if *ad { continue; }
        if *s < de && e.unwrap_or(*s) >= ds {
            let (smin, emin, _, _) = day_segment(zone, day_ms, *s, *e);
            timed.push((i, smin, emin));
        }
    }
    let timed_idx: Vec<usize> = timed.iter().map(|t| t.0).collect();
    let can_timeline = !timed.is_empty() || !all_day_idx.is_empty();
    if timed.is_empty() {
        return DayModel { can_timeline, all_day_idx, timed_idx, timeline: None };
    }
    let min_min = timed.iter().map(|t| t.1).min().unwrap_or(1440);
    let max_min = timed.iter().map(|t| t.2).max().unwrap_or(0);
    let start_hour = clamp(min_min.div_euclid(60) - 1, 0, 23);
    let end_hour = clamp((max_min + 59) / 60 + 1, start_hour + 1, 24);
    let hour_px = if win_h < 650.0 { 68 } else if win_w < 900.0 { 76 } else { 86 };
    let total_minutes = (end_hour - start_hour) * 60;
    let lane_gap = if win_w < 900.0 { 8 } else { 10 };
    let max_lanes = max_readable_lanes(win_w);
    let mut laid = assign_lanes(&timed);

    // Over-capacity clusters become stacks: first-seen order in `laid`, items re-sorted by
    // (startMin, endMin) and stamped with their stack index (the 61 px step consumer).
    let mut stacks: Vec<Stack> = Vec::new();
    for (pos, seg) in laid.iter().enumerate() {
        if (seg.lane_count as i64) <= max_lanes { continue; }
        let key = seg.cluster_id; // JS `seg.clusterId||0` — cluster ids are always defined here
        let entry = match stacks.iter().position(|st| st.id == key) {
            Some(p) => p,
            None => {
                stacks.push(Stack { id: key, count: 0, items: vec![], extra: 0.0 });
                stacks.len() - 1
            }
        };
        stacks[entry].items.push(pos);
    }
    let mut extra_stack_px = 0.0f64;
    for st in stacks.iter_mut() {
        st.items.sort_by(|&a, &b| laid[a].start_min.cmp(&laid[b].start_min).then(laid[a].end_min.cmp(&laid[b].end_min)));
        let n = st.items.len();
        st.count = n;
        for (idx, &pos) in st.items.iter().enumerate() {
            laid[pos].stack_idx = Some(idx);
        }
        let first = laid[st.items[0]].clone();
        let last = laid[st.items[n - 1]].clone();
        // JS `items[0].clusterEnd||items[last].endMin` etc. — a 0 value falls through (truthiness).
        let ce = if first.cluster_end != 0 { first.cluster_end } else { last.end_min };
        let cs = if first.cluster_start != 0 { first.cluster_start } else { last.start_min };
        let span = (ce - cs).max(1);
        st.extra = (n as f64 * 54.0 + (n as i64 - 1).max(0) as f64 * 7.0) - (span as f64 / 60.0) * hour_px as f64;
        st.extra = st.extra.max(0.0);
        extra_stack_px += st.extra;
    }
    let grid_height_px = (end_hour - start_hour) as f64 * hour_px as f64 + extra_stack_px;
    DayModel {
        can_timeline, all_day_idx, timed_idx,
        timeline: Some(Timeline {
            start_hour, end_hour, total_minutes, hour_px, lane_gap,
            max_readable_lanes: max_lanes, stacks, extra_stack_px, grid_height_px, laid,
        }),
    }
}

/// `dtLaneLayout(lane, lanes, gapPx)` (event-popup.js:195-204): the calc() strings, byte-exact
/// to JS `toFixed(4)`/`toFixed(2)` (no exact-half ties arise in this domain; the replay gate
/// compares strings).
pub fn lane_layout(lane: usize, lanes: usize, gap_px: i64) -> (String, String) {
    if lanes <= 1 {
        return ("0px".to_string(), "100%".to_string());
    }
    let gap = gap_px as f64;
    let pct = 100.0 / lanes as f64;
    let left = format!("calc({:.4}% + {:.2}px)", pct * lane as f64, gap * lane as f64 / lanes as f64);
    let width = format!("calc({:.4}% - {:.2}px)", pct, gap * (lanes - 1) as f64 / lanes as f64);
    (left, width)
}

/// One `dtBuildTimelineCard` (day-popup.js:34-50) geometry decision (style strings + mode).
#[derive(Debug, Clone)]
pub struct CardOut {
    pub mode: String,
    pub stacked: bool,
    pub top: String,
    pub height: String,
    pub left: String,
    pub width: String,
}

pub fn timeline_card(seg: &LaidSeg, t: &Timeline) -> CardOut {
    let duration = seg.end_min - seg.start_min;
    let height_f = (duration as f64 / 60.0 * t.hour_px as f64).max(42.0);
    let mut mode = if height_f <= 48.0 || duration <= 35 { "tiny" } else if height_f < 76.0 || duration <= 55 { "compact" } else { "normal" };
    if t.stacks.iter().any(|s| s.id == seg.cluster_id) {
        // Stacked: fixed 54 px card on the 61 px step, full width, cluster-top anchored.
        let idx = seg.stack_idx.unwrap_or(0) as i64;
        let top_f = (seg.cluster_start - t.start_hour * 60) as f64 / 60.0 * t.hour_px as f64 + (idx * 61) as f64;
        mode = "compact";
        CardOut {
            mode: mode.to_string(), stacked: true,
            top: format!("{}px", js_tostring(top_f)), height: "54px".to_string(),
            left: "0px".to_string(), width: "100%".to_string(),
        }
    } else {
        let (left, width) = lane_layout(seg.lane, seg.lane_count, t.lane_gap);
        CardOut {
            mode: mode.to_string(), stacked: false,
            top: format!("{}%", js_tostring((seg.start_min - t.start_hour * 60) as f64 / t.total_minutes as f64 * 100.0)),
            height: format!("{}px", js_tostring(height_f)),
            left, width,
        }
    }
}

/// `dtScrollInitialView` (day-popup.js:111-129) over the seam table. `None` return = the JS
/// returns without writing scrollTop (recorder records the untouched sentinel). The list kind
/// takes the first card's offsetTop (None = no card element), the timeline kind the grid's.
pub fn scroll_initial(t: Option<&Timeline>, kind: &str, body_client_height: f64,
                      grid_offset_top: f64, first_card_offset_top: Option<f64>) -> Option<f64> {
    if kind == "list" {
        let offset = body_client_height * 0.10;
        let offset = if offset < 18.0 { 18.0 } else { offset };
        return first_card_offset_top.map(|ft| (ft - offset).max(0.0));
    }
    let t = t?;
    if t.laid.is_empty() { return None; }
    let first_start = t.laid.iter().map(|s| s.start_min).min().unwrap_or(1440);
    let within_grid = (first_start - t.start_hour * 60) as f64 / 60.0 * t.hour_px as f64;
    let offset = body_client_height * 0.22;
    let offset = if offset < 28.0 { 28.0 } else { offset };
    Some((grid_offset_top + within_grid - offset).max(0.0))
}

/// The `dtBuildListView` comparator (event-popup.js:310-314) as a stable order of input indices:
/// allDay maps to 0 / timed to 1 (all-day first), then start, end-or-start, title. Titles are
/// compared by bytes: the fixture contract is neutral ASCII titles ("Event " + [0-9A-Z] suffixes)
/// where V8's `localeCompare` and byte order coincide (Q6).
pub fn list_order(evs: &[(i64, Option<i64>, bool, &str)]) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..evs.len()).collect();
    idx.sort_by(|&a, &b| {
        let ka = (if evs[a].2 { 0 } else { 1 }, evs[a].0, evs[a].1.unwrap_or(evs[a].0), evs[a].3.as_bytes());
        let kb = (if evs[b].2 { 0 } else { 1 }, evs[b].0, evs[b].1.unwrap_or(evs[b].0), evs[b].3.as_bytes());
        ka.cmp(&kb)
    });
    idx
}

/// The model struct in the fixture's recorded JSON shape (hex companion fields dropped by the
/// replay gate's hex normalizer before comparison).
pub fn model_json(m: &DayModel) -> Value {
    let timeline = match &m.timeline {
        None => Value::Null,
        Some(t) => json!({
            "startHour": t.start_hour, "endHour": t.end_hour, "totalMinutes": t.total_minutes,
            "hourPx": t.hour_px, "laneGap": t.lane_gap, "maxReadableLanes": t.max_readable_lanes,
            "laid": t.laid.iter().map(|s| json!({
                "i": s.i, "startMin": s.start_min, "endMin": s.end_min, "lane": s.lane,
                "laneCount": s.lane_count, "clusterId": s.cluster_id, "clusterIndex": s.cluster_index,
                "clusterSize": s.cluster_size, "clusterStart": s.cluster_start,
                "clusterEnd": s.cluster_end,
                "stackIdx": match s.stack_idx { Some(v) => json!(v), None => Value::Null }})).collect::<Vec<_>>(),
            "stacks": t.stacks.iter().map(|s| json!({
                "id": s.id, "count": s.count,
                "items": s.items.iter().map(|p| t.laid[*p].i as i64).collect::<Vec<_>>(),
                "extra": f64_out(s.extra)})).collect::<Vec<_>>(),
            "extraStackPx": f64_out(t.extra_stack_px),
            "gridHeightPx": f64_out(t.grid_height_px),
        }),
    };
    json!({ "canTimeline": m.can_timeline, "allDayIdx": m.all_day_idx, "timedIdx": m.timed_idx,
            "timeline": timeline })
}
