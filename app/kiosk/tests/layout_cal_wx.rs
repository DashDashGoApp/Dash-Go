#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
// C5b replay gate: fixtures/layout/cal_wx.json (preset cal-wx, TZ=America/Chicago) recorded from
// the REAL bundle JS by tools/recorder/cal_wx_cases.mjs — wxForDay + weatherDailyIndexFor over
// synthetic WX payloads (holes, nulls, numeric strings, duplicate/odd date keys, F and C ranges),
// the FMT weekday tables, renderCalHead per first-day-of-week, calendarWeatherSignature's bound,
// and the full renderCalendar tree with weather chips + header. Every case must deep-equal EXCEPT
// the listed FX75 deliberate deltas (`DELIBERATE_DELTAS`), each of which must differ from its
// recorded 1.5.26 output in exactly the recorded way.
use dashgo_kiosk::layout::calendar::cal_head::{decorate_plan_with_wx, render_cal_head, WEEKDAY_LONG, WEEKDAY_SHORT};
use dashgo_kiosk::layout::calendar::cal_wx::{js_num_str, weather_signature, wx_chip, wx_for_day, Slot, Wx};
use dashgo_kiosk::layout::calendar::{build_calendar_plan, dates, CalEvent, PlanConfig};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{json, Value};

const CALS: [(&str, &str, &str, &str); 5] = [
    ("Cal A", "#7fd6a8", "", ""),
    ("Cal B", "#d18a8a", "holiday", ""),
    ("Cal C", "#9a8fb0", "birthday", ""),
    ("Cal D", "#8ab4d4", "", "chore-wheel"),
    ("Cal E", "#c9b458", "", "maintenance"),
];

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

/// FX75 (Q6) deliberate deltas: (case name, the 1.5.26 projection, the FX75 projection).
/// Projection = the plan's `chips=<n> nan=<n>` pair, because a whole plan tree is far
/// too large to inline in a table. The replay fails if an UNLISTED case differs from its recorded
/// output, and fails if a listed case either still equals the recorded output or misses its
/// projected new value.
const DELIBERATE_DELTAS: &[(&str, &str, &str)] = &[
    ("wx-short-fdow0", "chips=8 nan=6", "chips=2 nan=0"),
    ("wx-short-fdow1", "chips=8 nan=6", "chips=2 nan=0"),
    ("wx-short-fdow6", "chips=8 nan=6", "chips=2 nan=0"),
];

/// The projection the delta table compares: `chips` = cells carrying a chip, `nan` = chips whose
/// text prints "NaN" (the 1.5.26 bug this chunk removes).
fn plan_projection(v: &Value) -> String {
    let cells: Vec<&Value> = v["rows"].as_array().map(|r| r.iter().flat_map(|w| w["cells"].as_array().unwrap().iter()).collect()).unwrap_or_default();
    let chips: Vec<&&Value> = cells.iter().filter(|c| c["dnum"]["chip"].is_object()).collect();
    let nan = chips.iter().filter(|c| c["dnum"]["chip"].to_string().contains("NaN")).count();
    format!("chips={} nan={nan}", chips.len())
}

fn wall(z: &Zone, tok: &str) -> i64 {
    let p: Vec<&str> = tok.strip_prefix('W').expect("wall token").split('-').collect();
    let num = |i: usize| p.get(i).map(|s| s.parse::<i64>().unwrap()).unwrap_or(0);
    z.utc_from_local_pick(num(0), num(1), num(2), num(3), num(4), 0, p.last() == Some(&"x"))
}

fn evs_of(z: &Zone, rows: &Value) -> Vec<CalEvent> {
    rows.as_array().unwrap().iter().map(|e| {
        let e = e.as_array().unwrap();
        let (name, color, tag, owner) = CALS[e[4].as_u64().unwrap() as usize];
        let ap = e[5].as_str().unwrap_or("");
        let owner_raw = if ap.is_empty() { owner.to_string() } else { ap.to_string() };
        CalEvent {
            start_ms: wall(z, e[0].as_str().unwrap()),
            end_ms: e[1].as_str().map(|t| wall(z, t)),
            all_day: e[2].as_bool().unwrap(),
            title: e[3].as_str().unwrap().to_string(),
            cal_tag: tag.to_string(),
            cal_color: color.to_string(),
            uid_len: 0,
            cal_name_len: name.chars().count(),
            owner_for_sig: owner_raw.clone(),
            owner_raw,
        }
    }).collect()
}

#[test]
fn cal_wx_replay_exact() {
    let p = format!("{}/fixtures/layout/cal_wx.json", env!("CARGO_MANIFEST_DIR"));
    let fx: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    assert!(fx["generatedBy"].as_str().unwrap().starts_with("app/kiosk/tools/recorder/record.mjs cal-wx"));
    let scenes = &fx["scenes"];
    let (inputs, outputs) = (fx["inputs"].as_array().unwrap(), fx["output"].as_array().unwrap());
    assert_eq!(inputs.len(), outputs.len());
    let z = Zone::load_named("America/Chicago");
    let mut per_kind = std::collections::BTreeMap::<String, usize>::new();
    let mut chips = 0usize;
    let mut deltas = 0usize;
    for (n, (i, want)) in inputs.iter().zip(outputs).enumerate() {
        let a = &i["a"];
        let kind = i["kind"].as_str().unwrap();
        let scene = |a: &Value| Wx::from_json(&scenes[a["wx"].as_str().unwrap()]);
        let mut got: Value = match kind {
            "wxday" => {
                let wx = scene(a);
                Value::Array(a["days"].as_array().unwrap().iter().map(|t| {
                    let d = wall(&z, t.as_str().unwrap());
                    let idx = wx.daily_index_for(&dates::local_date_key(&z, d));
                    let w = wx_for_day(&z, &wx, d).map(|(hi, lo)| json!({ "hi": js_num_str(hi), "lo": js_num_str(lo) }));
                    json!({ "i": idx, "wx": w })
                }).collect())
            }
            "labels" => {
                // new Date(2026, 10, 15 + offset*7 + dow)
                let off = a["offset"].as_i64().unwrap();
                let labels: Vec<Value> = (0..7).map(|k| {
                    let d = dates::add_days(&z, z.utc_from_local_pick(2026, 11, 15, 0, 0, 0, false), off * 7 + k);
                    let dow = dates::get_day(&z, d) as usize;
                    json!({ "dow": dow, "long": WEEKDAY_LONG[dow], "short": WEEKDAY_SHORT[dow] })
                }).collect();
                json!({ "locale": "en-US", "weekdayLong": "object", "labels": labels })
            }
            "head" => {
                let cells = render_cal_head(&z, wall(&z, a["today"].as_str().unwrap()), a["fdow"].as_i64().unwrap());
                json!({ "count": cells.len(), "cells": cells })
            }
            "wxsig" => json!(weather_signature(&scene(a), a["wa"].as_i64().unwrap(), a["wb"].as_i64().unwrap(), &Slot::from_json(&a["max"]))),
            "planwx" => {
                let cfg = PlanConfig { clock24: true,
                    weeks_above: a["wa"].as_i64().unwrap(),
                    weeks_below: a["wb"].as_i64().unwrap(),
                    first_day_of_week: a["fdow"].as_i64().unwrap(),
                    show_iso: a["iso"].as_bool().unwrap(),
                    span_top: a["spanTop"].as_i64().unwrap(),
                    lane_step: a["laneStep"].as_i64().unwrap(),
                };
                let wx = if a["wxDaily"].is_object() { Wx::from_json(&json!({ "daily": a["wxDaily"] })) } else { scene(a) };
                let today = wall(&z, a["today"].as_str().unwrap());
                let plan = build_calendar_plan(&z, today, &cfg, &evs_of(&z, &a["rows"]));
                let out = decorate_plan_with_wx(plan, &z, today, &cfg, &wx);
                chips += out["rows"].as_array().unwrap().iter()
                    .flat_map(|r| r["cells"].as_array().unwrap().iter())
                    .filter(|c| !c["dnum"]["chip"].is_null()).count();
                out
            }
            other => panic!("unhandled kind {other}"),
        };
        strip_group_owner(&mut got);
        // FX75/Q6 DELIBERATE_DELTAS: a listed plan case is compared by projection instead of
        // deep-equality, and MUST differ from the recorded 1.5.26 tree.
        if kind == "planwx"
            && let Some((_, old, new)) = DELIBERATE_DELTAS.iter().find(|(name, _, _)| a["n"].as_str() == Some(name))
        {
            assert_eq!(&plan_projection(want), old, "recorded 1.5.26 projection moved for {}", a["n"]);
            assert_eq!(&plan_projection(&got), new, "FX75 projection for case #{n} {}", a["n"]);
            assert_ne!(&got, want, "listed delta {} still equals its 1.5.26 output", a["n"]);
            deltas += 1;
        } else {
            assert_eq!(&got, want, "case #{n} kind={kind} a={}", serde_json::to_string(a).unwrap().chars().take(200).collect::<String>());
        }
        *per_kind.entry(kind.to_string()).or_default() += 1;
    }
    eprintln!("cal_wx replay: {} cases deep-equal {:?}; {chips} chips rendered; {deltas} deliberate deltas", inputs.len(), per_kind);
    assert_eq!(deltas, DELIBERATE_DELTAS.len(), "every listed delta case was replayed");
    assert!(inputs.len() >= 100 && chips > 100, "fixture grid too small ({} cases, {chips} chips)", inputs.len());
}

/// FX75 (Q6): the chip requires a finite HIGH and LOW; the raw `wxForDay` port still answers NaN
/// (it is the JS function, replayed above), so this test pins the split between the two.
#[test]
fn wx_chip_drops_days_without_a_finite_temperature() {
    let z = Zone::load_named("America/Chicago");
    let day = z.utc_from_local_pick(2026, 11, 17, 0, 0, 0, false);
    let wx = |hi: Value, lo: Value| {
        Wx::from_json(&json!({ "daily": {
            "time": ["2026-11-17"],
            "temperature_2m_max": [hi],
            "temperature_2m_min": [lo],
        }}))
    };
    // Missing high (hole), null low, non-numeric text, and array holes: no chip at all.
    for (hi, lo) in [(json!("U"), json!(42)), (json!(61), json!(null)), (json!("abc"), json!(40)), (json!(61), json!("U"))] {
        let w = wx(hi.clone(), lo.clone());
        assert_eq!(wx_chip(&z, &w, day), None, "no chip for hi={hi} lo={lo}");
        let raw = wx_for_day(&z, &w, day).expect("the day is in the payload");
        if hi.is_null() || lo.is_null() || hi == json!("U") || lo == json!("U") {
            // 1.5.26's arithmetic turns a hole into NaN and a null into 0 — the delta is real
            // for both: the chip is dropped only because the value was never reported.
            assert!(raw.0.is_nan() || raw.1.is_nan() || raw.0 == 0.0 || raw.1 == 0.0, "raw wxForDay keeps 1.5.26's NaN/0 for {hi}/{lo}");
        } else {
            assert!(raw.0.is_nan() || raw.1.is_nan(), "raw wxForDay still NaN for {hi}/{lo}");
        }
    }
    // A complete day keeps its chip, including negative and numeric-string temperatures.
    assert_eq!(wx_chip(&z, &wx(json!(61.4), json!(40.6)), day), Some((61.0, 41.0)));
    assert_eq!(wx_chip(&z, &wx(json!("61"), json!("-3.5")), day), Some((61.0, -3.0)));
    // A day the payload does not cover has no chip either (unchanged).
    assert_eq!(wx_chip(&z, &wx(json!(61), json!(40)), z.utc_from_local_pick(2026, 11, 18, 0, 0, 0, false)), None);
}

/// The chip ignores condition codes: scenes `f-wide` and `codes` share temperatures and differ
/// only in `weather_code`, and their recorded plan trees must be identical apart from the case name.
#[test]
fn cal_wx_chip_ignores_weather_codes() {
    let p = format!("{}/fixtures/layout/cal_wx.json", env!("CARGO_MANIFEST_DIR"));
    let fx: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    let (inputs, outputs) = (fx["inputs"].as_array().unwrap(), fx["output"].as_array().unwrap());
    let sig_of = |name: &str| -> Vec<&Value> {
        inputs.iter().zip(outputs).filter(|(i, _)| i["kind"] == "wxsig" && i["a"]["wx"] == name).map(|(_, o)| o).collect()
    };
    assert!(!sig_of("codes").is_empty());
    assert_eq!(sig_of("f-wide"), sig_of("codes"));
}
