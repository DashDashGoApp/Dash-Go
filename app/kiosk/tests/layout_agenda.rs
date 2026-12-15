// C6b gates for the AGENDA list content port (calendar-agenda.js).
//
// (a) REPLAY (must be 100%): every case of fixtures/layout/agenda.json — visible-day counts
//     (weeksBelow coercion incl. the `||8` falsy-0 quirk), comparator/order scenarios (rank x
//     allDay x start x title x stable-key ties), and full renderAgenda trees (pinned Date, DST
//     weeks spring+fall, month/year edges, both clock24 states) — re-decided by layout::calendar::
//     agenda and deep-equal'd against the recorded JSON. No tolerance.
//
// (b) COLLATION GATE (must be 100%): collate::js_compare sign == the WebKit column of
//     fixtures/layout/agenda_collate.json — 34k+ title/stable-key pairs evaluated by
//     String.localeCompare inside dg-webkit:2.52.6 (the dev device's engine, libicu76 76.1, resolved
//     collator locale en-US). The same node binary that recorded agenda.json (ICU 78.3) agrees
//     with WebKit on every pair — recorded in the fixture; if an engine bump breaks that, the
//     fixture's node column is what changes, never the Rust gate's oracle column.
use dashgo_kiosk::layout::calendar::agenda::{self, AgendaEvent};
use dashgo_kiosk::layout::calendar::collate;
use dashgo_kiosk::time::tz::Zone;
use serde_json::Value;

fn load(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(format!("{}/fixtures/layout/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap()
}

/// Wall token "W y-m-d-h-mi[-x]" -> ms (recorder contract, same as tests/layout_cal.rs).
fn wall(z: &Zone, tok: &str) -> i64 {
    let p: Vec<&str> = tok.strip_prefix('W').expect("wall token").split('-').collect();
    let num = |i: usize| p.get(i).map(|s| s.parse::<i64>().unwrap()).unwrap_or(0);
    z.utc_from_local_pick(num(0), num(1), num(2), num(3), num(4), 0, p.len() > 5 && p[5] == "x")
}

/// JS truthiness for a recorded JSON value (allDay shapes).
fn truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|x| x != 0.0 && !x.is_nan()).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Null | Value::Array(_) | Value::Object(_) => matches!(v, Value::Array(_) | Value::Object(_)),
    }
}

fn s(v: &Value, key: &str) -> String {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

/// Build the AgendaEvent list for a case's `evs`/`events` array (input order = feed order).
fn build_events(z: &Zone, evs: &[Value]) -> Vec<AgendaEvent> {
    evs.iter()
        .map(|e| {
            // JS: String(ev.appOwner || (ev.cal && ev.cal.owner) || "") — "" is falsy, falls through.
            let owner = e
                .get("appOwner")
                .and_then(|x| x.as_str())
                .filter(|x| !x.is_empty())
                .or_else(|| e.get("calOwner").and_then(|x| x.as_str()))
                .unwrap_or("")
                .to_string();
            AgendaEvent {
                uid: s(e, "uid"),
                id: s(e, "id"),
                calendar_id: s(e, "calendarId"),
                cal_id: s(e, "calId"),
                start_ms: e.get("start").and_then(|x| x.as_str()).map(|t| wall(z, t)),
                end_ms: e.get("end").and_then(|x| x.as_str()).map(|t| wall(z, t)),
                all_day: e.get("allDay").map(truthy).unwrap_or(false),
                title: s(e, "title"),
                owner_raw: owner,
            }
        })
        .collect()
}

/// FX75 (Q11) deliberate deltas: (case key, 1.5.26 days, FX75 days). Key = "days|" + the case's
/// `a` JSON. The replay fails if an UNLISTED case moves or a LISTED case keeps the old value.
const DELIBERATE_DELTAS: &[(&str, i64, i64)] = &[("days|{\"weeksBelow\":0}", 56, 7)];

fn case_key(kind: &str, a: &Value) -> String {
    format!("{kind}|{a}")
}

#[test]
fn agenda_replays_agenda_fixture_exactly() {
    let fx = load("agenda.json");
    assert_eq!(fx["engine"], "node v26.8.1");
    let z = Zone::load_named("America/Chicago");
    let inputs = fx["inputs"].as_array().unwrap();
    let output = fx["output"].as_array().unwrap();
    assert_eq!(inputs.len(), 39);
    let mut mism = vec![];
    let mut counts = [0usize; 3];
    let mut deltas = 0usize;
    for (i, (inp, want)) in inputs.iter().zip(output).enumerate() {
        let kind = inp["kind"].as_str().unwrap();
        let a = &inp["a"];
        let got = match kind {
            "days" => {
                counts[0] += 1;
                Value::from(agenda::visible_days(&a["weeksBelow"]))
            }
            "order" => {
                counts[1] += 1;
                let evs_json = a["evs"].as_array().unwrap();
                let evs = build_events(&z, evs_json);
                let out: Vec<String> = agenda::ordered_events(&evs)
                    .into_iter()
                    .map(|k| {
                        let e = &evs_json[k];
                        e.get("uid")
                            .or_else(|| e.get("id"))
                            .map(|x| x.as_str().unwrap_or("").to_string())
                            .unwrap_or_else(|| "?".to_string())
                    })
                    .collect();
                Value::from(out)
            }
            "render" => {
                counts[2] += 1;
                let evs = build_events(&z, a["events"].as_array().unwrap());
                let today = wall(&z, a["today"].as_str().unwrap());
                agenda::render_agenda(&z, a["clock24"].as_bool().unwrap(), today, &a["weeksBelow"], &evs)
            }
            other => panic!("unknown agenda kind {other}"),
        };
        let key = case_key(kind, a);
        if let Some((_, old, new)) = DELIBERATE_DELTAS.iter().find(|(k, _, _)| *k == key) {
            assert_eq!(want["out"].as_i64().unwrap(), *old, "fixture no longer holds the 1.5.26 value for {key}");
            assert_eq!(got.as_i64().unwrap(), *new, "FX75 value for {key}");
            assert_ne!(&got, &want["out"], "listed delta {key} still equals its 1.5.26 output");
            deltas += 1;
        } else if got != want["out"] {
            mism.push(format!("#{i} {kind}\n  got  {}\n  want {}", serde_json::to_string(&got).unwrap().chars().take(400).collect::<String>(), serde_json::to_string(&want["out"]).unwrap().chars().take(400).collect::<String>()));
        }
    }
    assert_eq!(counts, [9, 14, 16], "fixture kind coverage drifted");
    assert_eq!(deltas, DELIBERATE_DELTAS.len(), "every listed delta case was replayed");
    assert!(mism.is_empty(), "agenda replay mismatches:\n{}", mism.join("\n"));
}

/// FX75 (Q11): `weeksBelow: 0` is this week only; only an absent/invalid value uses the default.
#[test]
fn weeks_below_zero_is_this_week_only() {
    use serde_json::json;
    // 0 and every positive value below one week clamp to the 1-week floor.
    for v in [json!(0), json!(0.4), json!(-3), json!("0"), json!(null)] {
        let want = if v.is_null() { 56 } else { 7 };
        assert_eq!(agenda::visible_days(&v), want, "weeksBelow={v}");
    }
    // Missing key (Null) and invalid strings keep the 1.5.26 default of 8 weeks.
    for v in [Value::Null, json!(""), json!("  "), json!("abc"), json!(true), json!({}), json!([3])] {
        assert_eq!(agenda::visible_days(&v), 56, "invalid weeksBelow={v} keeps the 8-week default");
    }
    // Normal values are unchanged.
    assert_eq!(agenda::visible_days(&json!(1)), 7);
    assert_eq!(agenda::visible_days(&json!(2.5)), 21);
    assert_eq!(agenda::visible_days(&json!("2")), 14);
    assert_eq!(agenda::visible_days(&json!(8)), 56);
}

#[test]
fn collation_matches_webkit_icu76_oracle_100_percent() {
    let fx = load("agenda_collate.json");
    let pairs = fx["pairs"].as_array().unwrap();
    let wk = fx["webkitSigns"].as_array().unwrap();
    assert!(pairs.len() >= 2000, "gate needs >= 2000 pairs, fixture has {}", pairs.len());
    assert_eq!(pairs.len(), wk.len());
    // Oracle provenance: dg-webkit 2.52.6 with the CLDR collator (NOT the POSIX-defaulted one).
    assert_eq!(fx["webkit"]["locale"], "en-US");
    // The recording node (ICU 78.3) agrees with WebKit 76.1 on the whole corpus; if that ever
    // changes, this is a fixture-regeneration event, not a Rust-side change.
    let node_agree = fx["nodeSigns"].as_array().unwrap().iter().zip(wk).filter(|(n, w)| n == w).count();
    assert_eq!(node_agree, pairs.len(), "node vs webkit oracle drift — re-record the fixture");
    let mut mism = vec![];
    for (i, (p, w)) in pairs.iter().zip(wk).enumerate() {
        let (x, y) = (p[0].as_str().unwrap(), p[1].as_str().unwrap());
        let want = w.as_i64().map(|x| x as i8).or_else(|| w.as_str().and_then(|x| x.parse::<i8>().ok())).unwrap();
        let got = collate::js_compare(x, y);
        if got != want {
            mism.push(format!("#{i} {x:?} vs {y:?}: got {got} want {want}"));
        }
    }
    assert!(mism.is_empty(), "collation gate mismatches ({}):\n{}", mism.len(), mism[..mism.len().min(20)].join("\n"));
}

#[test]
fn collation_known_limit_fallbacks_are_documented_behaviour() {
    // Fallback classes (module docs): total order + class positions proven by the corpus probes.
    assert_eq!(collate::js_compare("한", "日"), -1); // Hangul class < CJK class (probed pair)
    assert_eq!(collate::js_compare("文", "日本"), -1); // probed
    assert_eq!(collate::js_compare("日", "α"), -1); // untabled Greek lands in the catch-all after CJK
    assert_eq!(collate::js_compare("", "a"), -1);
    assert_eq!(collate::js_compare("a", ""), 1);
    assert_eq!(collate::js_compare("🎉🎂", "🎂🎉"), 1); // per-emoji primaries, code-point order
    assert_eq!(collate::js_compare("ß", "ss"), 1); // DUCET expansion secondary mark
    assert_eq!(collate::js_compare("uid-9", "uid-10"), 1); // NOT numeric collation (root default)
}
