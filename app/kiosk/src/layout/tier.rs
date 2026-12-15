//! Display-tier chooser — 1:1 port of `js/preflight-fit.js:3-12` (the parse-time definition;
//! `js/dashboard-fit.js:25-35` re-checks the same thresholds, so one core covers both copies).
//! Replay gate: `fixtures/layout/fit_tier*.json` recorded by `tools/recorder/record.mjs`.
use serde_json::Value;

/// `window.dashboardFitTierFromViewport(width,height)`: JS-coerce both args, then threshold.
/// Inputs are raw JSON values so the recorded NaN-ish grid (null/""/"abc"/bools/strings) replays
/// exactly; returns one of the five tier keys, always.
pub fn fit_tier(w: &Value, h: &Value) -> &'static str {
    let w = coerce_side(w);
    let h = coerce_side(h);
    // NaN comparisons are false in both languages, so a NaN side simply falls through.
    if w >= 2400.0 || h >= 1500.0 {
        "xl"
    } else if w >= 1280.0 && h >= 720.0 {
        "base"
    } else if w >= 1024.0 && h >= 600.0 {
        "compact"
    } else if w >= 860.0 && h >= 520.0 {
        "dense"
    } else {
        "min"
    }
}

/// `Math.max(1, Math.round(Number(x) || 0))` — with JS's exact coercion semantics.
fn coerce_side(x: &Value) -> f64 {
    let n = js_number(x);
    let n = if n == 0.0 || n.is_nan() { 0.0 } else { n }; // `|| 0` (NaN, ±0 are falsy)
    js_max_1(js_round(n))
}

/// JS `Number(value)` for the JSON input domain.
pub(crate) fn js_number(v: &Value) -> f64 {
    match v {
        Value::Null => 0.0,
        Value::Bool(b) => if *b { 1.0 } else { 0.0 },
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => js_number_str(s),
        _ => f64::NAN, // Number(array/object); never present in the recorded grid
    }
}

/// JS `Number(string)`: trim, ""→0, case-insensitive NaN/Infinity keywords, hex, else full
/// decimal parse. Rust's `parse::<f64>` accepts spellings JS rejects ("inf", "1_0") — reject them.
fn js_number_str(s: &str) -> f64 {
    let t = s.trim(); // JS trim() ≈ Unicode whitespace; the grid uses ASCII-only strings
    if t.is_empty() {
        return 0.0;
    }
    let lower = t.to_lowercase();
    if lower == "nan" {
        return f64::NAN;
    }
    if lower == "infinity" || lower == "+infinity" {
        return f64::INFINITY;
    }
    if lower == "-infinity" {
        return f64::NEG_INFINITY;
    }
    if ["inf", "+inf", "-inf"].contains(&lower.as_str()) {
        return f64::NAN; // JS: Number("inf") is NaN, unlike Rust's parse
    }
    if lower.starts_with("0x") || lower.starts_with("+0x") || lower.starts_with("-0x") {
        let (sign, digits) = match lower.as_bytes()[0] {
            b'-' => (-1i64, &lower[2..]),
            b'+' => (1i64, &lower[2..]),
            _ => (1i64, &lower[2..]),
        };
        return match i64::from_str_radix(digits, 16) {
            Ok(v) => (sign * v) as f64,
            Err(_) => f64::NAN,
        };
    }
    match t.parse::<f64>() {
        Ok(v) => v,
        Err(_) => f64::NAN,
    }
}

/// JS `Math.round`: +∞-ward at .5 (Rust's `round` is 0-ward at .5 for negatives).
pub(crate) fn js_round(x: f64) -> f64 {
    if x.is_nan() || x.is_infinite() {
        return x;
    }
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

/// JS `Math.max(1, x)` — NaN propagates (unlike f64::max).
fn js_max_1(x: f64) -> f64 {
    if x.is_nan() { f64::NAN } else if x < 1.0 { 1.0 } else { x }
}
