//! The server's `alerts` array -> the `active_alerts` list the alert bar paints.
//!
//! Since t6-alertsrv the control server fetches NWS `alerts/active?point=lat,lon`
//! itself, caches it, gates it on `CONFIG.weatherAlerts.enabled`, and folds a
//! `properties` SUBSET into the existing `/api/weather` document — no new
//! endpoint, and the kiosk needs no egress of its own (D27, see `data/http.rs`).
//! The shape is
//!
//! ```json
//! { "alerts": [ { "event": "...", "severity": "Severe", "areaDesc": "...",
//!                 "headline": "...", "description": "...", "instruction": "...",
//!                 "onset": "...", "ends": "...", "expires": "..." } ],
//!   "alertsStatus": { "enabled": true, "ok": true, "count": 1, "cacheHit": false,
//!                     "ttlSeconds": 300, "fetchedAt": 1795000000 },
//!   "current": {...}, "daily": {...} }
//! ```
//!
//! A property is present only when NWS supplied it (an absent `ends` stays
//! absent, never null), so the client's `ends || expires` fallback still
//! resolves. Filtering and ordering are NOT server-side: they stay in
//! [`active_alerts`], the literal port of the browser's `activeAlerts`, which
//! takes NWS-shaped features — [`alert_features`] re-wraps each served item as
//! `{"properties": item}` so that rule lives in exactly one place.
//!
//! An OLD server (pre-t6-alertsrv) sends no `alerts` key at all; that is the
//! same as an empty list, so the bar stays hidden.
use serde_json::{json, Value};

use super::alerts::{active_alerts, Alert};

/// `data.weather.raw.alerts` re-wrapped into NWS features. Absent/non-array
/// input yields an empty list.
pub fn alert_features(weather_raw: &Value) -> Vec<Value> {
    let Some(items) = weather_raw.get("alerts").and_then(Value::as_array) else {
        return Vec::new();
    };
    items.iter().map(|item| json!({ "properties": item })).collect()
}

/// The alert bar's list: `activeAlerts(alerts, now, minSeverity)` over the
/// server-document shape, i.e. the 1.5.26 rule (expired dropped, severity below
/// the minimum dropped, most-severe first then soonest-ending).
pub fn active_from_weather(weather_raw: &Value, now_ms: i64, min_severity: &str) -> Vec<Alert> {
    active_alerts(&alert_features(weather_raw), now_ms, min_severity)
}

/// `CONFIG.weatherAlerts.enabled` — `settings-alerts.js:35-40`:
/// `if(!cfg || !cfg.enabled){ ALERTS=[]; …; return; }`. `CONFIG.weatherAlerts` is the DEFAULTS spread
/// with the saved object (`settings-runtime.js:279`, defaults `{enabled:true,…}`,
/// `config-defaults.js:64`), so:
/// * no saved `weatherAlerts` / a non-object value: the defaults stand, `enabled` is TRUE;
/// * an object: JS truthiness of its `enabled` decides, and an absent key keeps the default TRUE;
/// * `enabled:false` / `0` / `""` / `null`: OFF (a saved null overwrites the default in the spread).
pub fn enabled(settings_raw: &Value) -> bool {
    match settings_raw.get("weatherAlerts") {
        Some(Value::Object(o)) => match o.get("enabled") {
            None => true,
            Some(Value::Bool(b)) => *b,
            Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
            Some(Value::String(s)) => !s.is_empty(),
            Some(Value::Null) => false,
            Some(_) => true, // an object/array is truthy in JS
        },
        _ => true, // no usable saved object: `settings-runtime.js:279` leaves the defaults in place
    }
}

/// The whole gate `loadAlerts` applies in one call: `[]` when the flag is off (`:36-41`), else the
/// filtered list. `refresh.rs` paints this and nothing else, so the toggle cannot be bypassed.
pub fn gated_active(settings_raw: &Value, weather_raw: &Value, now_ms: i64) -> Vec<Alert> {
    if !enabled(settings_raw) {
        return Vec::new();
    }
    active_from_weather(weather_raw, now_ms, &min_severity(settings_raw))
}

/// `CONFIG.weatherAlerts.minSeverity` from the raw settings JSON. Missing/null
/// keeps the shipped default (`"moderate"`, config-defaults.js:64); any other
/// non-string is stringified like the JS `String(x)`, which `sevRank` then
/// ranks 0 and the filter treats as `minor`.
pub fn min_severity(settings_raw: &Value) -> String {
    match settings_raw.get("weatherAlerts").and_then(|a| a.get("minSeverity")) {
        None | Some(Value::Null) => "moderate".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}
