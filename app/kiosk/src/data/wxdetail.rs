//! `weatherDetailMode` — the one weather-detail preference the Control card saves, resolved
//! exactly as 1.5.26 does on every settings apply (`settings-runtime.js:258-263`):
//!
//! ```js
//! let detailMode=String(s.weatherDetailMode||SETTINGS.weatherDetailMode||"").toLowerCase();
//! if(detailMode!=="standard"&&detailMode!=="expanded") detailMode=(s.showUV===false&&s.showAQI===false)?"standard":"expanded";
//! SETTINGS.weatherDetailMode=detailMode;CONFIG.weatherDetailMode=detailMode;
//! CONFIG.showUV=detailMode==="expanded";CONFIG.showAQI=detailMode==="expanded";
//! ```
//!
//! The two legacy booleans (`showUV`/`showAQI`, `config-defaults.js:96-97`) are DERIVED from the
//! mode — they are not independent switches any more. `weather-now.js:51-52` gates the two
//! `#wxnow` pills on `CONFIG.showUV`/`CONFIG.showAQI`, so `standard` must remove both pills and
//! `expanded` (the shipped default, `config-defaults.js:95`) must keep them.
//!
//! The legacy migration is strict: only a literal `false` in the saved JSON counts (`===false`),
//! and a mode that is neither name (or missing/empty) falls back to that test.

use serde_json::Value;

/// The JS `String(x)` for the one field the fallback stringifies: only a JSON string is read as a
/// mode name; every other type is *some* other string, which is never `standard`/`expanded`.
fn mode_name(v: &Value) -> String {
    match v.get("weatherDetailMode") {
        Some(Value::String(s)) if !s.is_empty() => s.to_lowercase(),
        Some(x) if x.is_truthy_for_js_string() => x.to_string().to_lowercase(),
        // Missing / null / 0 / false / "" are falsy: `|| SETTINGS.weatherDetailMode` = "expanded".
        _ => "expanded".into(),
    }
}

/// Small extension so the `Some(x)` arm above reads like the JS `||`: JSON truthiness.
trait JsTruthy {
    fn is_truthy_for_js_string(&self) -> bool;
}
impl JsTruthy for Value {
    fn is_truthy_for_js_string(&self) -> bool {
        match self {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
            Value::String(s) => !s.is_empty(),
            _ => true,
        }
    }
}

/// `(SETTINGS.weatherDetailMode, CONFIG.showUV, CONFIG.showAQI)` — the resolved triple.
pub fn resolve_wx_detail(v: &Value) -> (String, bool, bool) {
    let mut mode = mode_name(v);
    if mode != "standard" && mode != "expanded" {
        // `s.showUV===false && s.showAQI===false` — a missing or non-boolean flag is NOT false.
        let off = |k: &str| matches!(v.get(k), Some(Value::Bool(false)));
        mode = if off("showUV") && off("showAQI") { "standard".into() } else { "expanded".into() };
    }
    let shown = mode == "expanded";
    (mode, shown, shown)
}
