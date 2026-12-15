//! `radar_provider` — T3(C2) provider/tier decision port: `radarBaseProfileTier`/
//! `radarConfiguredTier`/`radarProfileTier` + `radarFrameCount` + `radarMeta`
//! (radar-sources.js:12-33), the tier-derived policy (`radarZoom`/`radarIsLite`/`radarSkipBase`/
//! `radarPrefetchConcurrency`/`radarFrameInterval`, radar-overlay.js:68-86) and the cache-key
//! signatures (`radarGridSignature` radar-overlay.js:123, `radarLiteBaseSignature`
//! radar-lite.js:50) including the exact `toFixed(5)` string formatting.
//! Replay gate: `fixtures/layout/radar_provider.json` (seams: CONFIG.profile/lat/lon +
//! RADAR_STATE literals + stage box, all recorded as inputs).
use super::radar::{js_num_string, radar_latitude, radar_longitude};
use serde_json::{Value, json};

/// `radarBaseProfileTier()` over CONFIG.profile (radar-sources.js:12-17 + config-runtime.js:7-11):
/// `String(profile||"balanced").toLowerCase()`, lite set, then the enhanced aliases, else balanced.
///
/// This is the JS NAME mapping and stays a byte-faithful port (`layout_radar::radar_provider_replay`
/// pins all 861 recorded cases). Since D52 it no longer decides how the kiosk renders: the overlay
/// takes its tier from [`render_tier`].
pub fn base_profile_tier(profile: &Value) -> &'static str {
    let s = profile_or_balanced(profile).to_lowercase();
    if crate::tier::names_lite(&s) { return "lite"; }
    if matches!(s.as_str(), "enhanced" | "maximum" | "x86" | "high") { return "enhanced"; }
    "balanced"
}

/// D52 (owner, 2026-12-01): the radar the native kiosk RENDERS is the Balanced tier on every
/// device, whatever profile name a config still carries — a saved `lite`/`zero2`/`enhanced` name
/// changes nothing (the web fallback keeps its own server-derived Lite). [`base_profile_tier`]
/// remains the JS port; this is the kiosk's one decision.
pub fn render_tier(_profile: &Value) -> &'static str {
    "balanced"
}

/// `String(value||"balanced")` — JS falsy (null, false, 0, "") collapses to "balanced".
fn profile_or_balanced(v: &Value) -> String {
    match v {
        Value::Null => "balanced".to_string(),
        Value::Bool(false) => "balanced".to_string(),
        Value::Number(n) if n.as_f64() == Some(0.0) || n.as_f64() == Some(-0.0) => "balanced".to_string(),
        Value::Number(n) => n.to_string(),
        Value::Bool(true) => "true".to_string(),
        Value::String(s) => if s.is_empty() { "balanced".to_string() } else { s.clone() },
        other => other.to_string(), // arrays/objects are never profile inputs
    }
}

/// `radarProfileTier()` over the seam: the open overlay's pinned render tier wins when truthy,
/// else the configured tier (`RADAR_STATE&&RADAR_STATE.open&&RADAR_STATE.renderTier?...`).
pub fn profile_tier(open: bool, render_tier: Option<&str>, profile: &Value) -> String {
    match render_tier {
        Some(rt) if open && !rt.is_empty() => rt.to_string(),
        _ => base_profile_tier(profile).to_string(),
    }
}

/// Tier-derived policy: `radarZoom` (7 enhanced), `radarIsLite`/`radarSkipBase`,
/// `radarPrefetchConcurrency` (lite 1 / enhanced 4 / balanced 3), `radarFrameInterval` (350/500).
pub fn policy(tier: &str) -> Value {
    let lite = tier == "lite";
    let enh = tier == "enhanced";
    json!({
        "zoom": if enh { 7 } else { 6 },
        "isLite": lite, "skipBase": lite,
        "conc": if lite { 1 } else if enh { 4 } else { 3 },
        // The base cadence stays 1.5.26's 500 ms: measured on the Pi Zero 2 W the picture's own
        // frame is 210 ms (p95 223) and the advance lands 476 ms after the last one, so 500 ms is
        // held and the loop keeps 58 % of a core idle (`ot7_radar_report.md`).
        "interval": if enh { 350 } else { 500 },
    })
}

/// `radarMeta(provider)` — `RADAR_SOURCE_META[String(provider||"").toLowerCase()]` with the
/// RainViewer fallback (radar-sources.js:3-11,32).
pub fn meta(provider: &Value) -> Value {
    let key = match provider {
        Value::Null => String::new(),
        Value::Bool(false) => String::new(),
        Value::Number(n) if n.as_f64() == Some(0.0) => String::new(),
        Value::Bool(true) => "true".to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
    .to_lowercase();
    match key.as_str() {
        "rainviewer" => src_meta("RainViewer", "free · no key · global · observed history", "rainviewer", true, "source"),
        "nws" => src_meta("NWS / NOAA", "free · no key · US-only · latest reflectivity", "nws", false, "latest"),
        "tomorrow" => src_meta("Tomorrow.io", "key required · metered map tiles", "proxy", false, "latest"),
        "weatherbit" => src_meta("Weatherbit Maps", "key required · Maps plan", "proxy", false, "latest"),
        "xweather" => src_meta("Xweather Maps", "key required · metered raster tiles", "proxy", false, "latest"),
        "custom_xyz" => src_meta("Custom XYZ / WMS", "advanced · your endpoint · browser fetched", "custom", false, "latest"),
        _ => src_meta("RainViewer", "free · no key · global · observed history", "rainviewer", true, "source"),
    }
}

fn src_meta(label: &str, tier: &str, kind: &str, animate: bool, frame_mode: &str) -> Value {
    json!({ "label": label, "tier": tier, "kind": kind, "animate": animate, "frameMode": frame_mode })
}

/// `radarFrameCount(provider)` (radar-sources.js:26-31): only `animate` sources track the live
/// timeline, and only when the queried provider is the active one with ≥1 frame.
pub fn frame_count(provider: &Value, state_provider: &str, frames_len: usize) -> usize {
    let m = meta(provider);
    if !m["animate"].as_bool().unwrap() { return 1; }
    let requested = js_lower(&match provider { Value::String(s) => s.clone(), other => provider_to_str(other) });
    let active = state_provider.to_lowercase();
    if requested == active && frames_len > 0 { frames_len } else { 1 }
}

fn provider_to_str(v: &Value) -> String {
    match v {
        Value::Null | Value::Bool(false) => String::new(),
        Value::Bool(true) => "true".to_string(),
        Value::Number(n) if n.as_f64() == Some(0.0) => String::new(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn js_lower(s: &str) -> String { s.to_lowercase() } // ASCII fixtures; Unicode lower is unused here

/// `Number.prototype.toFixed(5)` for the finite lat/lon domain (|x| < 1e21). Spec-faithful:
/// the sign is taken before rounding (so tiny negatives format as `"-0.00000"`, as recorded),
/// and the scaled product is rounded half-away on the magnitude — exact-rounding-equivalent for
/// every fixture value (grids avoid exact-½ scaled products where correct rounding and the
/// classic scale-round trick can diverge).
pub(crate) fn to_fixed_5(x: f64) -> String {
    debug_assert!(x.is_finite());
    let neg = x < 0.0; // -0.0 < 0 is false → "0.00000", matching JS
    let a = x.abs();
    let scaled = (a * 100000.0).round() as i64; // safe for |x| ≤ 181
    let s = format!("{}.{:05}", scaled / 100000, scaled % 100000);
    if neg { format!("-{s}") } else { s }
}

/// `radarGridSignature(kind,provider)` (radar-overlay.js:123) over the seam: stage box replaces
/// `radarStage()` (None → JS's `0|0`), zoom is the resolved tier zoom, provider the state value.
pub fn grid_signature(lat: &Value, lon: &Value, zoom: i64, stage: Option<(i64, i64)>, kind: &str, provider: &str, state_provider: &str) -> String {
    let p = if kind == "overlay" {
        if provider.is_empty() { state_provider.to_string() } else { provider.to_string() } // String(provider||state)
    } else {
        "base".to_string()
    };
    let (w, h) = stage.unwrap_or((0, 0));
    format!(
        "{}|{}|{}|{}|{}|{}",
        to_fixed_5(radar_latitude(lat)), to_fixed_5(radar_longitude(lon)),
        js_num_string(zoom as f64), js_num_string(w as f64), js_num_string(h as f64), p
    )
}

/// `radarLiteBaseSignature(z,px)` (radar-lite.js:50) over the CONFIG lat/lon seam.
pub fn base_signature(z: i64, px: i64, lat: &Value, lon: &Value) -> String {
    format!(
        "{}|{}|{}|{}",
        js_num_string(z as f64), js_num_string(px as f64),
        to_fixed_5(radar_latitude(lat)), to_fixed_5(radar_longitude(lon))
    )
}
