//! F20 — the radar overlay's DATA half: 1.5.26's two loopback reads
//! (`app/ui/js/radar-overlay.js:179` `/api/radar/status`, `:116` `radarProxyURL`
//! `/api/radar/tile?provider=…&z=…&x=…&y=…&t=…`) and the tile decode that turns an answer into a
//! paintable pixmap.
//!
//! 1.5.26's sequence, kept step for step where the kiosk has an egress-free equivalent:
//! * `radarStatus()` — `GET /api/radar/status`; a non-200 or unparsable body throws
//!   `"Radar status unavailable"` and the overlay takes its error path;
//! * `radarFallbackProvider(status)` — the configured provider stacks back to RainViewer when its
//!   key is missing (`radar-overlay.js:180`);
//! * `radarTileURL(provider, frame, slot)` — every kind is `radarProxyURL`, the exact query
//!   string built here. The browser-direct kinds 1.5.26 used (`rainviewer` tiles, `nws` WMS, OSM
//!   base tiles) are NOT dialable from the kiosk (D27: no internet egress), so the control server
//!   proxies them: keyed providers/key-required URLs on `/api/radar/tile` as before, RainViewer and
//!   NOAA WMS through the same route keyless (internal/weather/radar_proxy.go
//!   `handleKeylessRadarTile`), and the OSM base map on `/api/map/tile`.
//!
//! All dialling goes through [`crate::data::http::get`], the kiosk's one loopback client (literal
//! `127.0.0.1:<port>`, no resolver, hard byte cap), so this module never sees a host name.
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::Arc;

use serde_json::Value;
use tiny_skia::Pixmap;

use crate::data::http;

/// The control server's loopback port for this run (`frame.rs` sets it once at boot).
static PORT: AtomicU16 = AtomicU16::new(0);

/// Record the run's control-server port. Idempotent; `0` means "no server" (tests, offline runs).
pub fn use_port(port: Option<u16>) {
    PORT.store(port.unwrap_or(0), Ordering::Relaxed);
}

/// The run's loopback port (`None` when no server was recorded).
pub fn port() -> Option<u16> {
    match PORT.load(Ordering::Relaxed) {
        0 => None,
        p => Some(p),
    }
}

/// One 256 px radar tile's byte cap (a 4 MB upstream answer is the server's own cap).
pub const MAX_TILE: usize = 8 << 20;
/// The status answer is small in every shipped shape.
const MAX_STATUS: usize = 256 << 10;

/// One provider row of `/api/radar/status` (`radar_config.go:radarStatus`).
#[derive(Clone, Debug, PartialEq)]
pub struct Provider {
    pub id: String,
    pub label: String,
    pub tier: String,
    pub kind: String,
    pub key_required: bool,
    pub has_key: bool,
    pub active: bool,
    pub animated: bool,
    pub frame_mode: String,
}

/// One radar frame: 1.5.26's `{host, path, time}` RainViewer item; `time == 0` is the
/// single-frame `"latest"` sentinel every non-animated source uses (`radar-overlay.js:191`).
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub time: i64,
    pub host: String,
    pub path: String,
}

impl Frame {
    /// The single LATEST frame (`[{time:0,host:"",path:""}]`, `radar-overlay.js:191`).
    pub fn latest() -> Frame {
        Frame { time: 0, host: String::new(), path: String::new() }
    }

    /// The `t` query value: `String((frame && frame.time) || "now")` (`radar-overlay.js:116`).
    pub fn t(&self) -> String {
        if self.time != 0 {
            self.time.to_string()
        } else {
            "now".to_string()
        }
    }
}

/// The `/api/radar/status` answer, field for field what `radarOverlay` reads.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub provider: String,
    pub selection: String,
    pub automatic: bool,
    pub fallback_provider: String,
    pub lat: f64,
    pub lon: f64,
    pub profile: String,
    pub providers: Vec<Provider>,
    /// The server-owned frame index (`internal/weather/radar_frames.go` `radarFramesPayload`):
    /// 1.5.26 fetched RainViewer's index browser-direct, the dashboard now fetches and caches it
    /// and emits it here, so the kiosk never needs egress. An absent/empty array still yields one
    /// LATEST frame.
    pub frames: Vec<Frame>,
}

/// Parse `/api/radar/status`. `None` = the answer is not a status object (the overlay errors).
pub fn status_from_json(v: &Value) -> Option<Status> {
    let obj = v.as_object()?;
    let s = |k: &str| obj.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let providers = obj
        .get("providers")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|p| {
                    let p = p.as_object()?;
                    let g = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
                    let b = |k: &str| p.get(k).and_then(Value::as_bool).unwrap_or(false);
                    Some(Provider {
                        id: g("id"),
                        label: g("label"),
                        tier: g("tier"),
                        kind: g("kind"),
                        key_required: b("keyRequired"),
                        has_key: b("hasKey"),
                        active: b("active"),
                        animated: b("animated"),
                        frame_mode: g("frameMode"),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let frames = obj
        .get("frames")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|f| {
                    let f = f.as_object()?;
                    let time = f.get("time").and_then(Value::as_i64).unwrap_or(0);
                    let host = f.get("host").and_then(Value::as_str).unwrap_or("").to_string();
                    let path = f.get("path").and_then(Value::as_str).unwrap_or("").to_string();
                    Some(Frame { time, host, path })
                })
                .collect()
        })
        .unwrap_or_default();
    let provider = s("provider");
    Some(Status {
        provider: if provider.is_empty() { "rainviewer".to_string() } else { provider },
        selection: s("selection"),
        automatic: obj.get("automatic").and_then(Value::as_bool).unwrap_or(false),
        fallback_provider: s("fallbackProvider"),
        lat: obj.get("lat").and_then(Value::as_f64).unwrap_or(41.8781),
        lon: obj.get("lon").and_then(Value::as_f64).unwrap_or(-87.6298),
        profile: s("profile"),
        providers,
        frames,
    })
}

/// `radarFallbackProvider(status)` (`radar-overlay.js:180`): a key-required ACTIVE provider with
/// no saved key stacks back to RainViewer, else the active id stands.
pub fn fallback_provider(status: &Status) -> String {
    let active = if status.provider.is_empty() { "rainviewer" } else { status.provider.as_str() };
    match status.providers.iter().find(|p| p.id == active) {
        Some(p) if p.key_required && !p.has_key => "rainviewer".to_string(),
        _ => active.to_string(),
    }
}

/// The provider row for `id` (the metadata the bar/attribution paint).
pub fn provider<'a>(status: &'a Status, id: &str) -> Option<&'a Provider> {
    status.providers.iter().find(|p| p.id == id)
}

/// `radarProxyURL(p,f,s)` — `/api/radar/tile?provider=…&z=…&x=…&y=…&t=…`, URLSearchParams order
/// (`radar-overlay.js:116`).
pub fn tile_path(provider: &str, frame: &Frame, z: i64, x: i64, y: i64) -> String {
    format!(
        "/api/radar/tile?provider={}&z={}&x={}&y={}&t={}",
        form_encode(provider),
        z,
        x,
        y,
        form_encode(&frame.t())
    )
}

/// The OSM base tile through the loopback: the control server's `/api/map/tile` proxy
/// (`internal/weather/radar_proxy.go` `handleMapTile`), which is `radarBaseTileURL`'s
/// `https://tile.openstreetmap.org/{z}/{x}/{y}.png` (`radar-overlay.js:107`) fetched by the
/// server with the app's own descriptive User-Agent. The kiosk still never names a host.
pub fn base_tile_path(z: i64, x: i64, y: i64) -> String {
    format!("/api/map/tile?z={z}&x={x}&y={y}")
}

/// `application/x-www-form-urlencoded` escaping (`URLSearchParams.toString`): unreserved bytes
/// pass, space → `+`, everything else `%XX`.
pub fn form_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// GET `/api/radar/status` on the recorded port. `Err(message)` is the overlay's error line.
pub fn fetch_status(port: u16) -> Result<Status, String> {
    let body = http::get(port, "/api/radar/status", MAX_STATUS)
        .map_err(|e| format!("Radar status unavailable ({e})"))?;
    let v: Value = serde_json::from_slice(&body).map_err(|_| "Radar status unavailable".to_string())?;
    status_from_json(&v).ok_or_else(|| "Radar status unavailable".to_string())
}

/// Fetch + decode ONE PNG tile. `None` = the request failed or the body is not a PNG (1.5.26's
/// `img.onerror`).
pub fn fetch_tile(port: u16, path: &str) -> Option<Arc<Pixmap>> {
    let body = http::get(port, path, MAX_TILE).ok()?;
    Pixmap::decode_png(&body).ok().map(Arc::new)
}

/// Does the frame index carry a usable timeline? A status with `frames` is authoritative
/// (`radar-sources.js:radarFrameCount`); otherwise a provider with `animated:true` still paints
/// one LATEST frame.
pub fn frames_for(status: &Status, provider_id: &str) -> Vec<Frame> {
    if !status.frames.is_empty() {
        return status.frames.clone();
    }
    let _ = provider_id;
    vec![Frame::latest()]
}

/// `radarCanAnimate()` (`radar-overlay.js:84`): not lite, the provider animates, and there is more
/// than one frame.
pub fn can_animate(lite: bool, animated: bool, frames: usize) -> bool {
    !lite && animated && frames > 1
}
