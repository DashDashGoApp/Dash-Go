//! `js_string` — the JS `String(value)` projection (Number.prototype.toString domain) shared by
//! the layout ports. Integral-valued doubles print without a fraction, non-integral ones use the
//! shortest round-tripping decimal, ±Infinity/NaN keep their word form, and -0 prints as "0".
use serde_json::Value;

pub fn js_number_string(x: f64) -> String {
    if x.is_nan() {
        return "NaN".to_string();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".to_string() } else { "-Infinity".to_string() };
    }
    if x == 0.0 {
        return "0".to_string(); // -0 too (x < 0 is false for -0)
    }
    if x.abs() >= 1e21 {
        // JS ToString switches to exponent form; Rust Display never does — build it here.
        let s = format!("{x:e}");
        let (m, e) = s.split_once('e').expect("LowerExp has an exponent");
        let e: i32 = e.parse().expect("integer exponent");
        return format!("{m}e{}{e}", if e < 0 { "-" } else { "+" });
    }
    format!("{x}") // shortest round-trip decimal; integral-valued x prints as "N"
}

/// `String(value)` over the JSON value domain (numbers via `js_number_string`, arrays join with
/// "," with nulls rendered empty, objects are "[object Object]").
pub fn js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.as_f64().map(js_number_string).unwrap_or_else(|| n.to_string()),
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(|e| if e.is_null() { String::new() } else { js_string(e) }).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".to_string(),
    }
}
