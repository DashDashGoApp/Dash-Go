//! F21 — the interactive map's DATA half: 1.5.26's two loopback reads and the settings gate.
//!
//! 1.5.26's map (`app/ui/js/map-interactive.js`) fetched nothing itself: it embedded
//! `maps.google.com` and geocoded through `/api/event-map?q=` (`:141`). D17 keeps the geocode and
//! replaces the embed with the server's own OSM proxy — the same `/api/map/tile` route the radar
//! stage already uses (`internal/weather/export.go HandleMapTile`), so the kiosk still names no
//! host and the server keeps its cache and its <=2-upstream cap.
//!
//! The ENABLE gate is 1.5.26's own resolution (`config-runtime.js:88-97`): an explicit
//! `showInteractiveMaps` wins, else the profile decides — and only the high-performance profiles
//! auto-enable (`config-defaults.js:99` ships it false). That is why a lite/balanced dashboard
//! paints no `.locbtn`: the native map is opt-in, exactly as the frozen app shipped it.
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::Arc;

use serde_json::Value;
use tiny_skia::Pixmap;

use crate::data::http;
use crate::data::model::Settings;

/// `config-runtime.js:96` — the profile set the runtime auto-enables the map for.
pub const HIGH_PERF: [&str; 7] = [
    "enhanced", "maximum", "x86", "x86_64", "amd64", "debian-x86", "debian-x86-trixie",
];

/// The resolved `CONFIG.showInteractiveMaps` for this process.
static ENABLED: AtomicBool = AtomicBool::new(false);
/// The loopback control-server port (0 = not wired: every read is a miss).
static PORT: AtomicU16 = AtomicU16::new(0);

/// Resolve 1.5.26's `showInteractiveMaps`: explicit setting first, else the high-perf profile set.
pub fn resolve_enabled(s: &Settings) -> bool {
    if let Some(v) = s.raw.get("showInteractiveMaps").and_then(Value::as_bool) {
        return v;
    }
    HIGH_PERF.contains(&s.profile.trim().to_lowercase().as_str())
}

/// Record the resolved gate for the process (the `.locbtn` trigger and the route read it).
pub fn use_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// Is the interactive map enabled? (`showInteractiveMaps` resolved at boot.)
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Point the map's reads at the loopback server (frame.rs, next to the radar/event-map ports).
pub fn use_port(port: Option<u16>) {
    PORT.store(port.unwrap_or(0), Ordering::Relaxed);
}

/// The loopback port, when wired.
pub fn port() -> Option<u16> {
    match PORT.load(Ordering::Relaxed) {
        0 => None,
        p => Some(p),
    }
}

/// A geocoded place: `/api/event-map`'s `{ok, lat, lon, label}`.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub lat: f64,
    pub lon: f64,
    pub label: String,
}

/// A geocode body's cap (the server's answer is a few hundred bytes).
const MAX_GEOCODE: usize = 64 << 10;

/// `encodeURIComponent` (`map-interactive.js:141`): the unreserved set passes, every other UTF-8
/// byte becomes `%XX` uppercase. NOT `URLSearchParams` — a space is `%20`, not `+`.
pub fn uri_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The request line 1.5.26 issues: `/api/event-map?q=<encoded>` (`map-interactive.js:141`).
pub fn geocode_path(q: &str) -> String {
    format!("/api/event-map?q={}", uri_encode(q))
}

/// `mapResolveQuery`'s acceptance (`:145-155`): `res.ok && m.ok && mapCoord(lat) && mapCoord(lon)`.
/// `label` falls back to the query, as the JS does (`label: m.label || query`).
pub fn place_from_json(v: &Value, query: &str) -> Option<Place> {
    let o = v.as_object()?;
    if !o.get("ok").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    let lat = o.get("lat").and_then(Value::as_f64)?;
    let lon = o.get("lon").and_then(Value::as_f64)?;
    if !lat.is_finite() || !lon.is_finite() {
        return None;
    }
    let label = o.get("label").and_then(Value::as_str).unwrap_or("").trim().to_string();
    Some(Place { lat, lon, label: if label.is_empty() { query.to_string() } else { label } })
}

/// GET the geocode on the loopback port. `Err` = the read or the answer failed, which 1.5.26
/// swallows ("Keep text-search embed if local geocode fails", `:155`): the run keeps its previous
/// centre and paints no message.
pub fn geocode(port: u16, q: &str) -> Result<Place, String> {
    let body = http::get(port, &geocode_path(q), MAX_GEOCODE).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_slice(&body).map_err(|_| "geocode".to_string())?;
    place_from_json(&v, q).ok_or_else(|| "geocode".to_string())
}

/// `/api/map/tile?z=&x=&y=` — the request line the tests read back (`data::radar::base_tile_path`,
/// the route the radar stage already gives the same 3×3 window).
pub fn tile_path(z: i64, x: i64, y: i64) -> String {
    crate::data::radar::base_tile_path(z, x, y)
}

/// One OSM tile through the loopback proxy. `None` covers an unwired port, an upstream miss and a
/// decode failure alike: the stage simply leaves the slot's background showing, as the embed did
/// before its first tile landed.
pub fn fetch_tile(port: u16, z: i64, x: i64, y: i64) -> Option<Arc<Pixmap>> {
    if !(0..=19).contains(&z) {
        return None;
    }
    let n = 1i64 << z;
    if !(0..n).contains(&x) || !(0..n).contains(&y) {
        return None;
    }
    crate::data::radar::fetch_tile(port, &tile_path(z, x, y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_geocode_line_is_encode_uri_component() {
        assert_eq!(geocode_path("Union Station"), "/api/event-map?q=Union%20Station");
        assert_eq!(geocode_path("a&b=c"), "/api/event-map?q=a%26b%3Dc");
        assert_eq!(geocode_path("Rue de l'Église"), "/api/event-map?q=Rue%20de%20l'%C3%89glise");
    }

    #[test]
    fn the_resolve_guard_matches_map_resolve_query() {
        let q = "x";
        assert!(place_from_json(&json!({"ok": true, "lat": 1.5, "lon": -2.5, "label": "L"}), q).is_some());
        assert!(place_from_json(&json!({"ok": false, "lat": 1.5, "lon": -2.5}), q).is_none());
        assert!(place_from_json(&json!({"ok": true, "lat": null, "lon": 2.5}), q).is_none());
        assert!(place_from_json(&json!({"ok": true, "lat": "1.5", "lon": 2.5}), q).is_none());
        let p = place_from_json(&json!({"ok": true, "lat": 1.5, "lon": 2.5, "label": " "}), q).unwrap();
        assert_eq!(p.label, q, "`m.label || query`");
    }

    #[test]
    fn the_tile_line_is_the_radar_stages_proxy_route() {
        assert_eq!(tile_path(15, 8192, 12288), "/api/map/tile?z=15&x=8192&y=12288");
        assert_eq!(tile_path(15, 16384, 0), "/api/map/tile?z=15&x=16384&y=0");
    }

    #[test]
    fn the_enable_gate_is_1_5_26s_profile_rule() {
        let mut s = Settings::default();
        s.profile = "lite".into();
        assert!(!resolve_enabled(&s));
        s.profile = "balanced".into();
        assert!(!resolve_enabled(&s), "config-defaults.js:99 ships it false");
        s.profile = "Enhanced".into();
        assert!(resolve_enabled(&s), "the profile string is lower-cased first");
        s.raw = json!({"showInteractiveMaps": false});
        assert!(!resolve_enabled(&s), "an explicit setting wins over the profile");
        s.raw = json!({"showInteractiveMaps": true});
        s.profile = "lite".into();
        assert!(resolve_enabled(&s), "an explicit true also wins");
    }
}
