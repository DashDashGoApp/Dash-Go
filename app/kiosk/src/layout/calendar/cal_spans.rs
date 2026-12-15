//! `cal_spans` — `calendar-span-helpers.js` ported: `spanRange` (iCalendar DTEND-exclusive
//! all-day normalization, timed end-exclusive-at-midnight, backwards clamp) and
//! `buildSpanLayout` (2-pass lane packing with the long/late-span priority, SPAN_LANE_CAP=3
//! demotion that pulls a crowded-out event back to per-cell rendering everywhere).
use crate::time::tz::Zone;

use super::cal_dates::{add_days, js_round, start_of_day, DAY_MS};

/// One calendar event for the layout core (fields the grid actually reads).
#[derive(Clone, Debug)]
pub struct CalEvent {
    pub start_ms: i64,
    pub end_ms: Option<i64>,
    pub all_day: bool,
    pub title: String,
    pub cal_tag: String,
    pub cal_color: String,
    pub uid_len: usize,
    pub cal_name_len: usize,
    pub owner_for_sig: String, // String(appOwner ?? cal.owner ?? "") — signature input
    pub owner_raw: String,     // appOwner ?? cal.owner ?? "" — grouping input (pre-lowercase)
}

impl CalEvent {
    pub fn sig_owner_len(&self) -> usize {
        self.owner_for_sig.chars().count()
    }
}

/// `spanRange(ev)` -> {d0,d1,days}. `days` counts calendar days; ms differences are divided by
/// DAY with JS Math.round so off-grid local midnights (Chatham) land correctly.
pub struct SpanRange {
    pub d0: i64,
    pub d1: i64,
    pub days: i64,
}

pub fn span_range(z: &Zone, ev: &CalEvent) -> SpanRange {
    let s_day = start_of_day(z, ev.start_ms);
    let last = if ev.all_day {
        match ev.end_ms {
            Some(e) => {
                let end_day = start_of_day(z, e);
                // DTEND exclusive: an end exactly at local midnight belongs to the previous day.
                let mut l = if e == end_day { add_days(z, end_day, -1) } else { end_day };
                if l < s_day {
                    l = s_day;
                }
                l
            }
            None => s_day,
        }
    } else {
        let e = ev.end_ms.unwrap_or(ev.start_ms);
        let mut l = start_of_day(z, e - 1); // end exclusive at exact midnight
        if l < s_day {
            l = s_day;
        }
        l
    };
    let days = js_round((last - s_day) as f64 / DAY_MS) + 1.0;
    SpanRange { d0: s_day, d1: last, days: days as i64 }
}

/// One placed span bar in a week row (`items` entry).
#[derive(Clone, Debug, PartialEq)]
pub struct SpanItem {
    pub ev: usize, // index into the event list
    pub c0: i32,   // clamped first covered day-of-week (0..=6)
    pub c1: i32,   // clamped last covered day-of-week
    pub lane: i32,
    pub cont_l: bool, // continues before this week (raw c0 < 0)
    pub cont_r: bool, // continues after this week (raw c1 > 6)
}

#[derive(Clone, Debug, PartialEq)]
pub struct WeekLanes {
    pub items: Vec<SpanItem>,
    pub lane_count: usize,
}

pub struct SpanLayout {
    pub weeks: Vec<WeekLanes>,
    /// Event indices rendered as span bars (excluded from cell lists).
    pub span_set: Vec<usize>,
}

struct Cand {
    ev: usize,
    d0: i64,
    d1: i64,
}

struct WeekCand {
    c: usize,
    d0: i64,
    d1: i64,
    c0: i32,
    c1: i32,
    cs: i32,
    ce: i32,
}

/// `buildSpanLayout(firstWeek, totalWeeks)`. `first_week_ms` is the local-midnight instant of the
/// first rendered week's start day (JS: addDays(startOfWeek(today), -weeksAbove*7)).
pub fn build_span_layout(z: &Zone, first_week_ms: i64, total_weeks: usize, events: &[CalEvent]) -> SpanLayout {
    let mut cand: Vec<Cand> = Vec::new();
    for (i, ev) in events.iter().enumerate() {
        let r = span_range(z, ev);
        if r.days >= 2 {
            cand.push(Cand { ev: i, d0: r.d0, d1: r.d1 });
        }
    }
    // cand.sort: d0 asc, then d1 desc. Array#sort is stable in modern V8; Rust's sort_by is too.
    cand.sort_by(|a, b| a.d0.cmp(&b.d0).then(b.d1.cmp(&a.d1)));

    let mut demoted: Vec<bool> = vec![false; events.len()];
    let mut weeks: Vec<WeekLanes> = Vec::new();
    for _pass in 0..2 {
        weeks = Vec::new();
        let mut new_demotion = false;
        for w in 0..total_weeks {
            let ws = add_days(z, first_week_ms, (w as i64) * 7);
            let mut items: Vec<SpanItem> = Vec::new();
            let mut lanes: Vec<Vec<(i32, i32)>> = Vec::new();
            let mut week_cands: Vec<WeekCand> = Vec::new();
            for c in &cand {
                if demoted[c.ev] {
                    continue;
                }
                let c0 = js_round((c.d0 - ws) as f64 / DAY_MS) as i32;
                let c1 = js_round((c.d1 - ws) as f64 / DAY_MS) as i32;
                if c1 < 0 || c0 > 6 {
                    continue; // doesn't touch this week
                }
                week_cands.push(WeekCand { c: c.ev, d0: c.d0, d1: c.d1, c0, c1, cs: c0.max(0), ce: c1.min(6) });
            }
            // spanWeekPriority: longer week-coverage first, later end, earlier start,
            // then d0 asc / d1 desc.
            week_cands.sort_by(|a, b| {
                let ad = a.ce - a.cs + 1;
                let bd = b.ce - b.cs + 1;
                bd.cmp(&ad)
                    .then(b.ce.cmp(&a.ce))
                    .then(a.cs.cmp(&b.cs))
                    .then(a.d0.cmp(&b.d0))
                    .then(b.d1.cmp(&a.d1))
            });
            for wc in week_cands {
                let mut lane = 0usize;
                while lane < lanes.len() && lanes[lane].iter().any(|&(a, b)| !(wc.ce < a || wc.cs > b)) {
                    lane += 1;
                }
                if lane >= 3 {
                    // SPAN_LANE_CAP: demote everywhere; rebuilt on pass 2.
                    demoted[wc.c] = true;
                    new_demotion = true;
                    continue;
                }
                if lanes.len() == lane {
                    lanes.push(Vec::new());
                }
                lanes[lane].push((wc.cs, wc.ce));
                items.push(SpanItem { ev: wc.c, c0: wc.cs, c1: wc.ce, lane: lane as i32, cont_l: wc.c0 < 0, cont_r: wc.c1 > 6 });
            }
            items.sort_by_key(|it| (it.lane, it.c0, it.c1));
            weeks.push(WeekLanes { items, lane_count: lanes.len() });
        }
        if !new_demotion {
            break;
        }
    }
    let mut span_set: Vec<usize> = cand.iter().filter(|c| !demoted[c.ev]).map(|c| c.ev).collect();
    span_set.sort_unstable();
    SpanLayout { weeks, span_set }
}
