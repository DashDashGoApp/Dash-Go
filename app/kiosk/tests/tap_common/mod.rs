// Shared fixture plumbing for the two D3 tap gates (tests/input_tap.rs replays the
// gesture corpus, tests/input_tap_gates.rs pins the constants, boundaries and
// non-vacuity). Both include this module, so the canonical record format and the JSON
// coercion live in exactly one place.
#![allow(dead_code)]
use dashgo_kiosk::input::tap::{CancelReason, Gesture};
use serde_json::Value;

pub fn fixture() -> Value {
    let p = format!("{}/fixtures/input/tap.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_slice(&std::fs::read(&p).expect("run tools/recorder/record_tap.mjs")).expect("tap.json")
}
/// JS `Number(x)`: absent/`null` is undefined (-> the option default), garbage is NaN.
pub fn jnum(v: Option<&Value>) -> Option<f64> {
    match v {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) => Some(n.as_f64().unwrap_or(f64::NAN)),
        Some(Value::String(s)) => Some(s.parse::<f64>().unwrap_or(f64::NAN)), // Number("x") -> NaN
        _ => None,
    }
}
pub fn opt_f(r: &Value, k: &str) -> String { jnum(r.get(k)).map(num).unwrap_or_else(|| "-".into()) }
pub fn num(v: f64) -> String { format!("{v}") }
pub fn rec(c: &str, count: &str, x: &str, y: &str, src: &str, t: &str) -> String { format!("{c}|{count}|{x}|{y}|{src}|{t}") }

/// The golden callback log — what the real bindTap fired, canonically ordered.
pub fn canon_golden(log: &Value) -> Vec<String> {
    log.as_array().unwrap().iter().map(|r| {
        let c = r["c"].as_str().unwrap();
        // `taps` carries no count, and its coordinates only exist on the pointer path (a
        // touchend event has no clientX), so a fire projects to its timestamp alone; the
        // x/y/source are already pinned by the `any` record of the same register().
        let (x, y, src) = if c == "taps" { (String::from("-"), String::from("-"), "-") }
            else { (opt_f(r, "x"), opt_f(r, "y"), r.get("source").and_then(|v| v.as_str()).unwrap_or("-")) };
        rec(c, &opt_f(r, "count"), &x, &y, src, &opt_f(r, "t"))
    }).collect()
}
/// The Rust gesture stream projected onto the same observables. PressStart/PressEnd/
/// Cancelled have no JS callback, so the rule model checks them instead.
pub fn canon_rust(g: &[Gesture]) -> Vec<String> {
    g.iter().filter_map(|e| match e {
        Gesture::Tap { count, x, y, source, t_ms } => Some(rec("any", &num(*count as f64), &num(*x), &num(*y), source.as_str(), &num(*t_ms as f64))),
        Gesture::Fired { t_ms, .. } => Some(rec("taps", "-", "-", "-", "-", &num(*t_ms as f64))),
        Gesture::Prevented { t_ms } => Some(rec("pd", "-", "-", "-", "-", &num(*t_ms as f64))),
        Gesture::GhostClick { x, y, t_ms, .. } => Some(rec("ghost", "-", &num(*x), &num(*y), "-", &num(*t_ms as f64))),
        _ => None,
    }).collect()
}
pub const REASONS: [(&str, CancelReason); 10] = [
    ("notPrimary", CancelReason::NotPrimary), ("disabled", CancelReason::Disabled),
    ("ignored", CancelReason::Ignored), ("ignoreDown", CancelReason::IgnoreDown),
    ("hold", CancelReason::Hold), ("move", CancelReason::Move), ("scroll", CancelReason::Scroll),
    ("noTouch", CancelReason::NoTouch), ("pointerCancel", CancelReason::PointerCancel), ("reset", CancelReason::Reset),
];
pub fn reason(r: CancelReason) -> &'static str {
    REASONS.iter().find(|(_, v)| *v == r).map(|(k, _)| *k).unwrap()
}
