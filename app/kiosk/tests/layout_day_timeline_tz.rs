// C3b multi-timezone replay gate: the SAME day-popup surface as layout_day_timeline.rs, replayed
// over fixtures/layout/day_timeline_tz.json — 13 zones recorded one node child per TZ. Inputs are
// WALL-CLOCK tokens ("W y-m-d-hh-mm", suffix "-x" = second pass of a fall-back overlap): the Rust
// side resolves every token through the TZif reader (Zone::utc_from_local*, V8 gap/overlap
// semantics) — so this gate pins startOfDay/addDays/getHours behavior AND the wall->utc inverse
// against V8 per zone, not just the America/Chicago rules. Loads each zone's tzdata by name from
// /usr/share/zoneinfo (same files WebKitGTK/glibc read).
use dashgo_kiosk::layout::day_timeline::{build_day_model, list_order, model_json, scroll_initial, timeline_card};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{Number as JsonNumber, Value, json};
use std::collections::{BTreeMap, HashMap};

fn fixture() -> Vec<(String, String, Vec<Value>, Value)> {
    let p = format!("{}/fixtures/layout/day_timeline_tz.json", env!("CARGO_MANIFEST_DIR"));
    let v: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    assert!(v["generatedBy"].as_str().unwrap().starts_with("app/kiosk/tools/recorder/record_day_timeline_tz.mjs"), "not recorder-generated");
    let inputs = v["inputs"].as_array().unwrap();
    let output = v["output"].as_array().unwrap();
    assert_eq!(inputs.len(), output.len(), "inputs/output length");
    inputs.iter().zip(output)
        .map(|(i, o)| (i["c"].as_str().unwrap().to_string(), i["tz"].as_str().unwrap().to_string(), i["a"].as_array().unwrap().clone(), o.clone()))
        .collect()
}

/// `<k>Hex` companions are authoritative for floats (mirrors the C2/C3 gates).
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

/// Wall-clock token -> epoch ms through the device zone (V8 `new Date(y,mo-1,d,h,mi)` rules;
/// `-x` suffix selects the later instant of an overlap, matching the recorder's dup resolution).
fn wall(zone: &Zone, tok: &str) -> i64 {
    let p: Vec<&str> = tok.strip_prefix('W').expect("wall token").split('-').collect();
    let num = |i: usize| p.get(i).map(|s| s.parse::<i64>().unwrap()).unwrap_or(0);
    zone.utc_from_local_pick(num(0), num(1), num(2), num(3), num(4), 0, p.last() == Some(&"x"))
}

/// Event rows [startTok, endTok|null, allDay, title] -> typed ms rows.
fn evs_of(zone: &Zone, a: &Value) -> Vec<(i64, Option<i64>, bool, String)> {
    a.as_array().unwrap().iter().map(|e| {
        let e = e.as_array().unwrap();
        (wall(zone, e[0].as_str().unwrap()), e[1].as_str().map(|t| wall(zone, t)), e[2].as_bool().unwrap(), e[3].as_str().unwrap().to_string())
    }).collect()
}

struct Gate { fails: Vec<String>, n: usize }
static CASES_MIN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
impl Gate {
    fn new() -> Self { Gate { fails: vec![], n: 0 } }
    fn eq(&mut self, case: &str, idx: usize, inputs: &[Value], got: Value, want: &Value) {
        self.n += 1;
        CASES_MIN.fetch_max(self.n, std::sync::atomic::Ordering::Relaxed);
        if got != *want && self.fails.len() < 12 {
            self.fails.push(format!("[{case}#{idx}] in={} want={} got={}", Value::Array(inputs.to_vec()), want, got));
        }
    }
    fn done(self, name: &str) {
        assert!(self.fails.is_empty(), "{name}: {} of {} mismatches:\n{}", self.fails.len(), self.n, self.fails.join("\n"));
        println!("{name}: {}/{} cases exact", self.n, self.n);
    }
}

#[test]
fn day_timeline_tz_replay() {
    let mut g = Gate::new();
    let mut zones: HashMap<String, Zone> = HashMap::new();
    for (idx, (c, tz, a, o)) in fixture().into_iter().enumerate() {
        let zone = zones.entry(tz.clone()).or_insert_with(|| Zone::load_named(&tz));
        match c.as_str() {
            "model" | "card" | "scroll" => {
                let day = wall(zone, a[1].as_str().unwrap());
                let evs = evs_of(zone, &a[2]);
                let evrefs: Vec<(i64, Option<i64>, bool, &str)> =
                    evs.iter().map(|(s, e, ad, t)| (*s, *e, *ad, t.as_str())).collect();
                let ev3: Vec<(i64, Option<i64>, bool)> =
                    evrefs.iter().map(|(s, e, ad, _)| (*s, *e, *ad)).collect();
                let m = build_day_model(zone, day, &ev3, a[3].as_f64().unwrap(), a[4].as_f64().unwrap());
                match c.as_str() {
                    "model" => g.eq("model", idx, &a, model_json(&m), &hexify(&o)),
                    "card" => match &m.timeline {
                        None => g.eq("card", idx, &a, json!([]), &o),
                        Some(t) => {
                            let got: Vec<Value> = t.laid.iter().map(|s| {
                                let k = timeline_card(s, t);
                                json!({ "i": s.i, "mode": k.mode, "stacked": k.stacked,
                                        "top": k.top, "height": k.height, "left": k.left, "width": k.width })
                            }).collect();
                            g.eq("card", idx, &a, Value::Array(got), &o);
                        }
                    },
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
            "seg" => {
                let (smin, emin, rs, re) = dashgo_kiosk::layout::day_timeline::day_segment(
                    zone, wall(zone, a[0].as_str().unwrap()), wall(zone, a[1].as_str().unwrap()),
                    a[2].as_str().map(|t| wall(zone, t)));
                g.eq("seg", idx, &a, json!({ "startMin": smin, "endMin": emin, "realStart": rs, "realEnd": re }), &o);
            }
            "listsort" => {
                let evs = evs_of(zone, &a[2]);
                let evrefs: Vec<(i64, Option<i64>, bool, &str)> =
                    evs.iter().map(|(s, e, ad, t)| (*s, *e, *ad, t.as_str())).collect();
                let got: Vec<i64> = list_order(&evrefs).into_iter().map(|v| v as i64).collect();
                g.eq("listsort", idx, &a, json!(got), &o);
            }
            other => panic!("unexpected tz day case {other}"),
        }
    }
    g.done("day_timeline_tz");
    assert!(CASES_MIN.load(std::sync::atomic::Ordering::Relaxed) > 2000, "fewer cases replayed than recorded");
}

#[test]
fn day_timeline_tz_covers_zones() {
    let cases = fixture();
    let mut per_zone: BTreeMap<String, usize> = BTreeMap::new();
    for (_, tz, _, _) in &cases { *per_zone.entry(tz.clone()).or_default() += 1; }
    let got: Vec<&str> = per_zone.keys().map(String::as_str).collect(); // BTreeMap: sorted
    let want = ["Africa/Cairo", "America/Chicago", "America/Sao_Paulo", "America/St_Johns", "Asia/Kathmandu", "Asia/Kolkata",
        "Australia/Lord_Howe", "Australia/Sydney", "Europe/Dublin", "Europe/London", "Pacific/Apia", "Pacific/Chatham", "UTC"];
    assert_eq!(got, want, "zone set mismatch");
    for z in want { assert!(per_zone[z] >= 40, "too few cases for {z}: {}", per_zone[z]); }
    for kind in ["model", "card", "scroll", "seg", "listsort"] {
        assert!(cases.iter().any(|(k, _, _, _)| k == kind), "no {kind} cases");
    }
    // Gap/overlap coverage: every zone with transitions carries gap-* and ovlp-* sets, and the
    // dup suffix -x appears (second pass of a fall-back overlap resolved through the reader).
    let has = |sub: &str| cases.iter().any(|(_, _, a, _)| a[0].as_str().map(|s| s.starts_with(sub)).unwrap_or(false));
    assert!(has("gap-") && has("ovlp-"), "no gap/overlap set cases");
    assert!(cases.iter().any(|(_, _, a, _)| a[2].to_string().contains("-x\"")), "no dup(-x) tokens");
    // Historical (1955/1985/2011/2015) and footer (>=2038) wall dates are exercised.
    let s = serde_json::to_string(&cases.iter().map(|(_, _, a, _)| a.clone()).collect::<Vec<_>>()).unwrap();
    for d in ["W1955-6-15", "W1985-6-15", "W2011-12-31", "W2015-10-18"] { assert!(s.contains(d), "missing historical token {d}"); }
    assert!(s.contains("W2038-") && s.contains("W204"), "missing footer-era tokens");
}
