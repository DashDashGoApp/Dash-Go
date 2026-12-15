// T3(C3) day-popup timeline replay gate: the Rust port in `layout::day_timeline` +
// `time::tz` (TZif device-zone reader, C3b; loaded here as America/Chicago to match the
// fixture's recording TZ) must equal the outputs the real bundle JS recorded for every fixture
// input — integers/strings byte-exact; float fields (stack extras, gridHeightPx, scrollTop)
// bit-exact via the fixtures' IEEE-754 `*Hex` companions (recorded under TZ=America/Chicago,
// so the DST cases pin our Chicago tz rules against the platform tz database).
// Fixture: app/kiosk/tools/recorder/record.mjs day-timeline (generated synthetic events only).
use dashgo_kiosk::layout::day_timeline::{
    build_day_model, format_hour, js_tostring, list_order, max_readable_lanes, model_json,
    scroll_initial, timeline_card,
};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{Number as JsonNumber, Value, json};

fn fixture() -> Vec<(String, Vec<Value>, Value)> {
    let p = format!("{}/fixtures/layout/day_timeline.json", env!("CARGO_MANIFEST_DIR"));
    let v: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    assert!(v["generatedBy"].as_str().unwrap().starts_with("app/kiosk/tools/recorder/record.mjs"), "not recorder-generated");
    let inputs = v["inputs"].as_array().unwrap();
    let output = v["output"].as_array().unwrap();
    assert_eq!(inputs.len(), output.len(), "inputs/output length");
    inputs
        .iter()
        .zip(output)
        .map(|(i, o)| {
            let a = i["a"].as_array().unwrap().clone();
            (i["c"].as_str().unwrap().to_string(), a, o.clone())
        })
        .collect()
}

/// Every `<k>Hex` companion (big-endian bits) is authoritative: rebuild `<k>` from the bits and
/// drop the companion, recursively (V8's shortest-decimal vs Rust parsing can differ by 1 ULP;
/// the hex pair is compared with to_bits(), mirroring the C2 gate).
fn hexify(v: &Value) -> Value {
    match v {
        Value::Object(m) => {
            let mut out = serde_json::Map::new();
            for (k, val) in m {
                if let Some(base) = k.strip_suffix("Hex") {
                    let bits = u64::from_str_radix(val.as_str().unwrap(), 16).unwrap();
                    out.insert(base.to_string(), JsonNumber::from_f64(f64::from_bits(bits)).map(Value::Number).unwrap_or(Value::Null));
                } else {
                    out.insert(k.clone(), hexify(val));
                }
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(hexify).collect()),
        other => other.clone(),
    }
}

struct Gate { fails: Vec<String>, n: usize }
impl Gate {
    fn new() -> Self { Gate { fails: vec![], n: 0 } }
    fn eq(&mut self, case: &str, idx: usize, inputs: &[Value], got: Value, want: &Value) {
        self.n += 1;
        if got != *want && self.fails.len() < 12 {
            self.fails.push(format!("[{case}#{idx}] in={} want={} got={}", Value::Array(inputs.to_vec()), want, got));
        }
    }
    fn done(self, name: &str) {
        assert!(self.fails.is_empty(), "{name}: {} of {} mismatches:\n{}", self.fails.len(), self.n, self.fails.join("\n"));
        println!("{name}: {}/{} cases exact", self.n, self.n);
    }
}

/// Event rows [startMs, endMs|null, allDay, title] -> typed rows.
fn evs_of(a: &Value) -> Vec<(i64, Option<i64>, bool, String)> {
    a.as_array().unwrap().iter().map(|e| {
        let e = e.as_array().unwrap();
        (e[0].as_i64().unwrap(), e[1].as_i64(), e[2].as_bool().unwrap(), e[3].as_str().unwrap().to_string())
    }).collect()
}

#[test]
fn day_timeline_replay() {
    let mut g = Gate::new();
    let zone = Zone::load_named("America/Chicago"); // the fixture was recorded with TZ=America/Chicago
    for (idx, (c, a, o)) in fixture().into_iter().enumerate() {
        match c.as_str() {
            "model" | "card" | "scroll" => {
                let day = a[1].as_i64().unwrap();
                let evs = evs_of(&a[2]);
                let evrefs: Vec<(i64, Option<i64>, bool, &str)> =
                    evs.iter().map(|(s, e, ad, t)| (*s, *e, *ad, t.as_str())).collect();
                let ev3: Vec<(i64, Option<i64>, bool)> =
                    evrefs.iter().map(|(s, e, ad, _)| (*s, *e, *ad)).collect();
                let w = a[3].as_f64().unwrap();
                let h = a[4].as_f64().unwrap();
                let m = build_day_model(&zone, day, &ev3, w, h);
                match c.as_str() {
                    "model" => g.eq("model", idx, &a, model_json(&m), &hexify(&o)),
                    "card" => {
                        let want = o.as_array().unwrap();
                        match &m.timeline {
                            None => g.eq("card", idx, &a, json!([]), &o),
                            Some(t) => {
                                let got: Vec<Value> = t.laid.iter().map(|s| {
                                    let k = timeline_card(s, t);
                                    json!({ "i": s.i, "mode": k.mode, "stacked": k.stacked,
                                            "top": k.top, "height": k.height, "left": k.left, "width": k.width })
                                }).collect();
                                assert_eq!(got.len(), want.len(), "card count case #{idx}");
                                g.eq("card", idx, &a, Value::Array(got), &o);
                            }
                        }
                    }
                    _ => {
                        let kind = a[5].as_str().unwrap();
                        let body_h = a[6].as_f64().unwrap();
                        let first_card = if evrefs.is_empty() { None } else { Some(42.0) };
                        let got = match scroll_initial(m.timeline.as_ref(), kind, body_h, 324.0, first_card) {
                            Some(v) => v,
                            None => -999.0, // recorder sentinel: the JS never wrote scrollTop
                        };
                        let want_hex = o["scrollTopHex"].as_str().unwrap();
                        let bits_want = u64::from_str_radix(want_hex, 16).unwrap();
                        g.n += 1;
                        if got.to_bits() != bits_want && g.fails.len() < 12 {
                            g.fails.push(format!("[scroll#{idx}] in={} want={}/{} got={}/{:016x}", Value::Array(a.clone()), o["scrollTop"], want_hex, got, got.to_bits()));
                        }
                    }
                }
            }
            "lanes" => {
                let got = max_readable_lanes(a[0].as_f64().unwrap());
                g.eq("lanes", idx, &a, json!(got), &o);
            }
            "hour" => {
                let got = format_hour(a[0].as_i64().unwrap(), a[1].as_bool().unwrap());
                g.eq("hour", idx, &a, json!(got), &o);
            }
            "seg" => {
                let (smin, emin, rs, re) = dashgo_kiosk::layout::day_timeline::day_segment(
                    &zone, a[0].as_i64().unwrap(), a[1].as_i64().unwrap(), a[2].as_i64());
                g.eq("seg", idx, &a, json!({ "startMin": smin, "endMin": emin, "realStart": rs, "realEnd": re }), &o);
            }
            "listsort" => {
                let evs = evs_of(&a[2]);
                let evrefs: Vec<(i64, Option<i64>, bool, &str)> =
                    evs.iter().map(|(s, e, ad, t)| (*s, *e, *ad, t.as_str())).collect();
                let got: Vec<i64> = list_order(&evrefs).into_iter().map(|v| v as i64).collect();
                g.eq("listsort", idx, &a, json!(got), &o);
            }
            other => panic!("unexpected day case {other}"),
        }
    }
    g.done("day_timeline");
}

#[test]
fn day_timeline_covers_every_surface() {
    let cases = fixture();
    let n = cases.len();
    let count = |c: &str| cases.iter().filter(|(k, _, _)| k == c).count();
    for kind in ["model", "card", "scroll", "lanes", "hour", "seg", "listsort"] {
        assert!(count(kind) > 0, "no {kind} cases");
    }
    // DST fixture days must exist for every day-driven kind (America/Chicago 2026-03-08/11-01).
    for kind in ["model", "card", "scroll", "listsort"] {
        let n = cases.iter().filter(|(k, a, _)| k == kind && a[0].as_str().map(|s| s.starts_with("dst-")).unwrap_or(false)).count();
        assert!(n > 0, "no DST {kind} cases");
    }
    // DST seg coverage: the recorded fixture-day arguments (June 15, Mar 8, Nov 1) all appear.
    let days: std::collections::BTreeSet<i64> = cases.iter()
        .filter(|(k, _, _)| k == "seg")
        .filter_map(|(_, a, _)| a[0].as_i64())
        .collect();
    assert!(days.len() >= 3, "seg fixture days too thin: {days:?}");
    // The 61 px stack step must be exercised: some recorded card is stacked.
    let stacked = cases.iter().any(|(k, _, o)| k == "card" && o.as_array().map(|a| a.iter().any(|c| c["stacked"].as_bool() == Some(true))).unwrap_or(false));
    assert!(stacked, "no stacked (61 px step) cards recorded");
    // And the hourPx variants (68/76/86) all appear across recorded models.
    let mut seen = [false; 3];
    for (k, _, o) in &cases {
        if k != "model" { continue; }
        if let Some(t) = o.get("timeline").and_then(|t| t.as_object()) {
            match t["hourPx"].as_i64() { Some(68) => seen[0] = true, Some(76) => seen[1] = true, Some(86) => seen[2] = true, _ => {} }
        }
    }
    assert!(seen == [true, true, true], "hourPx 68/76/86 not all exercised: {seen:?}");
    assert_eq!(js_tostring(172.0), "172");
    assert_eq!(js_tostring(61.0 + 86.0), "147");
    assert!(n > 600);
}
