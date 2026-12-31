// C5a calendar-core replay gate: replays fixtures/layout/cal_core.json (America/Chicago) and
// fixtures/layout/cal_tz.json (6 zones: Chicago, Nuuk, Sydney [southern-hemisphere DST],
// Sao Paulo [historical midnight DST], Chatham [:45 off-grid midnights], UTC) recorded from the
// REAL bundle JS via tools/recorder/cal_cases.mjs — spanRange, buildSpanLayout lanes/demotion,
// calendarCellDisplayRows, applyDayEventListFit (measured heights = seam inputs), signatures,
// iso weeks, and the full renderCalendar decision tree (rows/bars/cells serialized by the
// recorder's fake-DOM walker). Inputs are wall-clock tokens resolved per zone through the TZif
// reader (V8 gap/overlap semantics), identical to the C3b day-timeline-tz contract.
use dashgo_kiosk::layout::calendar::{
    apply_day_event_list_fit, build_calendar_plan, build_span_layout, cell_display_rows, sig, span_range, FitInput, PlanConfig,
};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{Value, json};
use std::collections::HashMap;

// The recorder's synthetic calendar table (cal_cases.mjs CALS) — neutral public fixtures only.
const CALS: [(&str, &str, &str, &str); 5] = [
    ("Cal A", "#7fd6a8", "", ""),
    ("Cal B", "#d18a8a", "holiday", ""),
    ("Cal C", "#9a8fb0", "birthday", ""),
    ("Cal D", "#8ab4d4", "", "chore-wheel"),
    ("Cal E", "#c9b458", "", "maintenance"),
];

fn load(path: &str) -> Vec<(Value, Value)> {
    let p = format!("{}/fixtures/layout/{}", env!("CARGO_MANIFEST_DIR"), path);
    let v: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    assert!(v["generatedBy"].as_str().unwrap().starts_with("app/kiosk/tools/recorder/"), "not recorder-generated: {}", p);
    let inputs = v["inputs"].as_array().unwrap();
    let output = v["output"].as_array().unwrap();
    assert_eq!(inputs.len(), output.len(), "inputs/output length: {}", p);
    inputs.iter().zip(output).map(|(i, o)| (i.clone(), o.clone())).collect()
}

/// Wall-clock token -> epoch ms through the zone (V8 `new Date(y,mo-1,d,h,mi)`; `-x` = later
/// instant of a fall-back overlap), same contract as tests/layout_day_timeline_tz.rs.
/// FX60: an `.appcalgroup` chip carries `own` (1.5.26's `dataset.appOwner`, `calendar-grid-rows.js:108`)
/// so a tap can route on the owner; the Node goldens record painter fields only. Strip exactly that
/// key on exactly those chips (and require it to be a non-empty string) before the deep-equal.
fn strip_group_owner(v: &mut Value) {
    match v {
        Value::Object(m) => {
            if m.get("cls").and_then(|c| c.as_str()).is_some_and(|c| c.split(' ').any(|t| t == "appcalgroup")) {
                let own = m.remove("own").expect("an .appcalgroup chip carries its owner");
                assert!(own.as_str().is_some_and(|s| !s.is_empty()), "group owner is a non-empty string: {own}");
            }
            m.values_mut().for_each(strip_group_owner);
        }
        Value::Array(a) => a.iter_mut().for_each(strip_group_owner),
        _ => {}
    }
}

fn wall(zone: &Zone, tok: &str) -> i64 {
    let p: Vec<&str> = tok.strip_prefix('W').expect("wall token").split('-').collect();
    let num = |i: usize| p.get(i).map(|s| s.parse::<i64>().unwrap()).unwrap_or(0);
    zone.utc_from_local_pick(num(0), num(1), num(2), num(3), num(4), 0, p.last() == Some(&"x"))
}

/// Fixture event rows [sTok, eTok|null, allDay, title, calIndex, appOwner] -> CalEvent list.
fn evs_of(zone: &Zone, a: &Value) -> Vec<dashgo_kiosk::layout::calendar::CalEvent> {
    a.as_array()
        .unwrap()
        .iter()
        .map(|e| {
            let e = e.as_array().unwrap();
            let ci = e[4].as_u64().unwrap() as usize;
            let (name, color, tag, owner) = CALS[ci];
            let ap = e[5].as_str().unwrap_or("");
            // JS String(appOwner || cal.owner || "") — empty appOwner falls through to cal.owner.
            let owner_raw = if ap.is_empty() { owner.to_string() } else { ap.to_string() };
            dashgo_kiosk::layout::calendar::CalEvent {
                start_ms: wall(zone, e[0].as_str().unwrap()),
                end_ms: e[1].as_str().map(|t| wall(zone, t)),
                all_day: e[2].as_bool().unwrap(),
                title: e[3].as_str().unwrap().to_string(),
                cal_tag: tag.to_string(),
                cal_color: color.to_string(),
                uid_len: 0,                     // recorder events carry no uid
                cal_name_len: name.chars().count(),
                owner_for_sig: owner_raw.clone(),
                owner_raw,
            }
        })
        .collect()
}

fn replay(inputs: Vec<(Value, Value)>, label: &str) -> usize {
    let mut zones: HashMap<String, Zone> = HashMap::new();
    let mut n = 0usize;
    for (i, want) in inputs {
        let tz = i["tz"].as_str().unwrap_or("America/Chicago").to_string();
        let zone = zones.entry(tz.clone()).or_insert_with(|| Zone::load_named(&tz));
        let a = &i["a"];
        let kind = i["kind"].as_str().unwrap();
        let mut got: Value = match kind {
            "rng" => {
                let evs = evs_of(zone, a);
                Value::Array(evs.iter().map(|ev| { let r = span_range(zone, ev); json!([r.d0, r.d1, r.days]) }).collect())
            }
            "lanes" => {
                let evs = evs_of(zone, &a["rows"]);
                let fw = wall(zone, a["fw"].as_str().unwrap());
                let lay = build_span_layout(zone, fw, a["weeks"].as_u64().unwrap() as usize, &evs);
                json!({
                    "weeks": lay.weeks.iter().map(|w| json!({
                        "items": w.items.iter().map(|it| json!({"i": it.ev, "c0": it.c0, "c1": it.c1, "lane": it.lane, "contL": it.cont_l, "contR": it.cont_r})).collect::<Vec<_>>(),
                        "laneCount": w.lane_count,
                    })).collect::<Vec<_>>(),
                    "spanSet": lay.span_set,
                })
            }
            "rows" => {
                let evs = evs_of(zone, a);
                let idx: Vec<usize> = (0..evs.len()).collect();
                let rows = cell_display_rows(&evs, &idx, &|e| evs[e].cal_color.clone());
                Value::Array(rows.iter().map(|r| match r {
                    dashgo_kiosk::layout::calendar::RowRef::Event(ei) => json!(format!("e:{ei}")),
                    dashgo_kiosk::layout::calendar::RowRef::Group { owner, count, .. } => json!(format!("g:{owner}:{count}")),
                }).collect())
            }
            "fit" => {
                let out = apply_day_event_list_fit(
                    &FitInput { one_line: vec![],
                        total: a["total"].as_u64().unwrap() as usize,
                        cap: a["cap"].as_u64().unwrap() as usize,
                        gap: a["gap"].as_f64(),
                        skip: false,
                        available: a["available"].as_f64().unwrap(),
                        heights: a["heights"].as_array().unwrap().iter().map(|h| h.as_f64().unwrap()).collect(),
                        more_h: a["moreH"].as_f64().unwrap(),
                        more_text0: String::new(), // recorder "fit" harness more row starts with empty textContent
                    },
                    true, // the recorder's harness always creates the more row
                );
                json!({ "vis": out.vis, "moreText": out.more_text, "moreHidden": out.more_hidden })
            }
            "sig" => {
                let evs = evs_of(zone, a);
                let parts: Vec<sig::SigEvent> = evs
                    .iter()
                    .map(|e| sig::SigEvent {
                        start_ms: e.start_ms,
                        end_ms: e.end_ms,
                        title_len: e.title.chars().count(),
                        uid_len: e.uid_len,
                        cal_name_len: e.cal_name_len,
                        owner_len: e.owner_for_sig.chars().count(),
                        all_day: e.all_day,
                    })
                    .collect();
                json!(sig::calendar_event_signature(&parts))
            }
            "iso" => Value::Array(
                a.as_array()
                    .unwrap()
                    .iter()
                    .map(|t| {
                        let (year, week) = sig::iso_week_info(zone, wall(zone, t.as_str().unwrap()));
                        json!({ "year": year, "week": week })
                    })
                    .collect(),
            ),
            "wxsig" => {
                if a.is_null() {
                    json!(sig::calendar_weather_signature(&[], &[], &[], 16))
                } else {
                    let times: Vec<String> = a["times"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
                    let hi: Vec<f64> = a["hi"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
                    let lo: Vec<f64> = a["lo"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
                    json!(sig::calendar_weather_signature(&times, &hi, &lo, 16))
                }
            }
            "plan" => {
                let evs = evs_of(zone, &a["rows"]);
                let cfg = PlanConfig { clock24: true,
                    weeks_above: a["wa"].as_i64().unwrap(),
                    weeks_below: a["wb"].as_i64().unwrap(),
                    first_day_of_week: a["fdow"].as_i64().unwrap(),
                    show_iso: a["iso"].as_bool().unwrap(),
                    span_top: a["spanTop"].as_i64().unwrap(),
                    lane_step: a["laneStep"].as_i64().unwrap(),
                };
                build_calendar_plan(zone, wall(zone, a["today"].as_str().unwrap()), &cfg, &evs)
            }
            other => panic!("unhandled kind {other}"),
        };
        strip_group_owner(&mut got);
        assert_eq!(got, want, "case #{n} kind={kind} tz={tz} a={}", serde_json::to_string(&a).unwrap().chars().take(220).collect::<String>());
        n += 1;
    }
    eprintln!("cal replay {label}: {n} cases deep-equal");
    n
}

#[test]
fn cal_core_replay_chicago() {
    let n = replay(load("cal_core.json"), "cal_core.json");
    assert!(n >= 30, "expected the full core grid, got {n}");
}

#[test]
fn cal_tz_replay_six_zones() {
    let n = replay(load("cal_tz.json"), "cal_tz.json");
    assert!(n >= 200, "expected 6 zones of the full grid, got {n}");
}

/// Cross-zone determinism: the same wall-clock case grid must produce byte-identical
/// layout trees in every zone for every zone-independent kind (lane assignment is pure
/// calendar-day math; stripe parity/isochronous ms mixers are per-zone by design and are
/// covered per-zone by the replay above).
#[test]
fn cal_tz_cross_zone_equality() {
    let cases = load("cal_tz.json");
    let mut by_key: HashMap<String, HashMap<String, String>> = HashMap::new();
    for (i, o) in cases {
        let kind = i["kind"].as_str().unwrap();
        // rng/sig are epoch-ms-valued. `plan` legitimately differs too: the stripe parity and
        // iso badge mix epoch ms (Math.round(+weekStart/(7*DAY)) % 2), which flips in zones
        // whose local midnight sits far off the UTC day grid (Chatham/Nuuk) — the JS does the
        // same, and the per-zone replay above pins that equality against the real bundle.
        if matches!(kind, "rng" | "sig" | "plan") {
            continue;
        }
        let key = format!("{kind}:{}", serde_json::to_string(&i["a"]).unwrap());
        by_key.entry(key).or_default().insert(i["tz"].as_str().unwrap().to_string(), serde_json::to_string(&o).unwrap());
    }
    let mut diverged = 0;
    let mut groups = 0;
    for (key, per_tz) in &by_key {
        groups += 1;
        if per_tz.values().collect::<std::collections::HashSet<_>>().len() > 1 {
            eprintln!("DIVERGED {key}");
            diverged += 1;
        }
    }
    assert!(groups >= 20, "cross-zone grid too small: {groups}");
    assert_eq!(diverged, 0, "wall-clock layout must not depend on UTC offset placement");
}
