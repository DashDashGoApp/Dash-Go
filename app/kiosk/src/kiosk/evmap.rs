//! F4 — the event map's DATA half: `loadEventMap`'s two loopback reads (`app/ui/js/event-maps.js:100-110`)
//! and the tile decode that turns the answer into a paintable [`MapState`].
//!
//! 1.5.26's sequence, kept step for step:
//! * `mapQueryAllowed(q)` — a location shorter than 3 characters never reaches the server (`:16`);
//! * `GET /api/event-map?q=<encoded location>` — not OK, or an object without `staticUrl` and
//!   without `lat`/`lon`, is `wrap.remove()`: NO block (`:59-60,107-110`);
//! * otherwise the toolbar paints immediately (`MapReady::loading`) and the tile is fetched from
//!   `mapImageUrl` (`:18-33`) — `GET /api/event-map-img?lat=..&lon=..&z=..&style=..`;
//! * a tile that decodes is `img.onload`; a failed request/decode is `img.onerror`
//!   (`MapReady::unavailable`, `:88`).
//!
//! All dialling goes through [`crate::data::http::get`], the kiosk's one loopback client (literal
//! `127.0.0.1:<port>`, no resolver, hard byte cap), so this module never sees a host name.
//!
//! The fetch is FX10 ASYNCHRONOUS: the press paints [`MapState::Loading`] (1.5.26's skeleton,
//! `event-popup.js:73`) and the two loopback reads run on a worker thread ([`start`]); the frame
//! step collects the answer ([`take`] via `evmap_tap::pickup`) and swaps it into the live popup
//! exactly like `img.onload`. The press never blocks the loop — the frame that carries the popup
//! shows the skeleton, and the clock keeps ticking while the tile is in flight. The synchronous
//! [`fetch`] stays as the offline/test form (and the offline answer `start` short-circuits to).
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU16, AtomicU64, Ordering};

use super::{evmap_cache, evmap_prof, evmap_wake};

use serde_json::Value;

use crate::data::http;
use crate::scene_build::{MapMeta, MapReady, MapState};

/// The control server's loopback port for this run (`frame.rs` sets it once at boot).
static PORT: AtomicU16 = AtomicU16::new(0);

/// Record the run's control-server port. Idempotent; `0` means "no server" (tests, offline runs).
pub fn use_port(port: Option<u16>) {
    PORT.store(port.unwrap_or(0), Ordering::Relaxed);
}

fn port() -> Option<u16> {
    match PORT.load(Ordering::Relaxed) {
        0 => None,
        p => Some(p),
    }
}

/// `CONFIG.mapImageStyle` resolved at boot (`settings-runtime.js:268`): `standard` or `hybrid`.
/// `None` = no settings applied yet (tests/offline), which keeps the payload's `defaultStyle` in
/// play exactly like `normalizeEventMapStyle`'s second fallback.
static STYLE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Record the dashboard's `mapImageStyle` from the raw settings JSON. Anything but
/// `standard`/`hybrid` sets `standard` — 1.5.26 never leaves `CONFIG.mapImageStyle` unset, since the
/// defaults carry `"standard"` (`config-defaults.js:100`).
pub fn use_style(settings_raw: &Value) {
    let s = match settings_raw.get("mapImageStyle").and_then(Value::as_str) {
        Some("hybrid") => "hybrid",
        Some("standard") | None => "standard",
        Some(_) => "standard",
    };
    if let Ok(mut g) = STYLE.lock() {
        *g = Some(s.to_string());
    }
}

/// The resolved config style, empty when no settings were applied (offline).
fn style_cfg() -> String {
    STYLE.lock().ok().and_then(|g| g.clone()).unwrap_or_default()
}

/// The tile's byte cap: a 26:11 PNG at any sane zoom is far under this; anything larger is refused
/// rather than read into the frame.
const MAX_TILE: usize = 8 << 20;

/// `encodeURIComponent(q)` for the map query (`event-maps.js:105`).
pub fn encode(q: &str) -> String {
    let mut out = String::new();
    for b in q.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `mapQueryAllowed` (`event-maps.js:16`): `!!(q && String(q).trim().length >= 3)`.
pub fn query_allowed(q: &str) -> bool {
    q.trim().chars().count() >= 3
}

/// A `{z: url}` object (`m.staticUrls`, `event-maps.js:23-27`); junk entries are dropped, and a
/// missing/!object value is the empty map.
fn url_map(v: Option<&Value>) -> BTreeMap<String, String> {
    v.and_then(Value::as_object)
        .map(|o| o.iter().filter_map(|(k, u)| u.as_str().map(|s| (k.clone(), s.to_string()))).collect())
        .unwrap_or_default()
}

/// `m.styleStaticUrls` (`event-maps.js:20-22`), `style -> {z: url}`.
fn style_urls(v: Option<&Value>) -> BTreeMap<String, BTreeMap<String, String>> {
    v.and_then(Value::as_object)
        .map(|o| o.iter().map(|(k, by)| (k.clone(), url_map(Some(by)))).collect())
        .unwrap_or_default()
}

/// The `/api/event-map` answer, field for field what `draw` reads (`event-maps.js:59-85`).
pub fn meta_from_json(v: &Value) -> Option<MapMeta> {
    if v.get("ok").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let m = MapMeta {
        loc: String::new(),
        label: v.get("label").and_then(Value::as_str).unwrap_or("").to_string(),
        lat: v.get("lat").and_then(Value::as_f64),
        lon: v.get("lon").and_then(Value::as_f64),
        default_zoom: v.get("defaultZoom").and_then(Value::as_u64).map(|z| z as u32),
        default_style: v.get("defaultStyle").and_then(Value::as_str).unwrap_or("").to_string(),
        static_url: v.get("staticUrl").and_then(Value::as_str).unwrap_or("").to_string(),
        style_static_urls: style_urls(v.get("styleStaticUrls")),
        static_urls: url_map(v.get("staticUrls")),
    };
    // `if(!m||!m.ok||!(m.staticUrl||(m.lat!=null&&m.lon!=null))){wrap.remove();return;}`
    if m.static_url.is_empty() && (m.lat.is_none() || m.lon.is_none()) {
        return None;
    }
    Some(m)
}

/// The whole map task for one event location: metadata, then the tile. `Off` when there is nothing
/// to paint (no server, a short location, a not-ok answer — `event-maps.js:59-60,105-110`).
///
/// FX24: both halves consult [`evmap_cache::meta`]/[`evmap_cache::put`] — a location this process already
/// geocoded skips `/api/event-map`, and a decoded tile answers a later open with no read at all.
pub fn fetch(location: &str) -> MapState {
    let Some(port) = port() else { return MapState::Off };
    if !query_allowed(location) {
        return MapState::Off;
    }
    let loc = location.trim().to_string();
    let meta = match evmap_cache::meta(&loc) {
        Some(m) => {
            evmap_prof::mark(evmap_prof::Mark::Meta);
            m
        }
        None => {
            let path = format!("/api/event-map?q={}", encode(&loc));
            evmap_prof::mark(evmap_prof::Mark::Req);
            let Ok(body) = http::get(port, &path, 1 << 20) else { return MapState::Off };
            let Ok(v) = serde_json::from_slice::<Value>(&body) else { return MapState::Off };
            let Some(mut meta) = meta_from_json(&v) else { return MapState::Off };
            meta.loc = loc.clone();
            evmap_prof::mark(evmap_prof::Mark::Json);
            let meta = Arc::new(meta);
            evmap_cache::put(&loc, &meta, None);
            meta
        }
    };
    // `event-maps.js:69`: `CONFIG.mapImageStyle || m.defaultStyle || "standard"`.
    let ready = MapReady::loading_cfg(meta, &style_cfg());
    let url = ready.image_url();
    if url.is_empty() {
        return MapState::Off;
    }
    evmap_prof::mark(evmap_prof::Mark::ImgReq);
    let body = match http::get(port, &url, MAX_TILE) {
        Ok(b) => b,
        Err(_) => return MapState::Ready(ready.unavailable()),
    };
    evmap_prof::mark(evmap_prof::Mark::Bytes);
    let state = match crate::data::svgmap_paint::decode(&body) {
        Ok(px) => MapState::Ready(ready.with_img(Arc::new(px))),
        Err(_) => MapState::Ready(ready.unavailable()),
    };
    evmap_prof::mark(evmap_prof::Mark::Dec);
    if let MapState::Ready(r) = &state {
        evmap_cache::put(&loc, &r.meta, Some(r));
    }
    state
}

/// FX24: the PRESS's one entry point. An empty location paints nothing (`0` = no task); a cached
/// map is painted by the press frame itself (`0` too — there is nothing to collect); otherwise the
/// worker task starts and the press paints the skeleton, exactly as FX10 shipped.
pub fn open_start(location: &str) -> (u64, MapState) {
    if location.trim().is_empty() {
        return (0, MapState::Off);
    }
    if let Some(state) = evmap_cache::cached(location, &style_cfg()) {
        evmap_prof::begin(0, location);
        evmap_prof::mark(evmap_prof::Mark::Cache);
        return (0, state);
    }
    let seq = start(location);
    (seq, MapState::Loading)
}

/// `loadMap` after a `.mapstyle`/`.mapzoom` press (`event-maps.js:81-87`): the SAME metadata, a
/// fresh tile URL for the new zoom/style. The metadata read is NOT repeated — 1.5.26 re-assigns
/// `img.src` only (`:85`), so the one request is `GET /api/event-map-img?lat=..&lon=..&z=..&style=..`
/// (or the pre-signed `staticUrl`, which carries no zoom/style).
pub fn reload(ready: &MapReady) -> MapState {
    let url = ready.image_url();
    if url.is_empty() {
        return MapState::Ready(ready.clone().unavailable());
    }
    let Some(port) = port() else { return MapState::Ready(ready.clone().unavailable()) };
    match http::get(port, &url, MAX_TILE).ok().and_then(|b| crate::data::svgmap_paint::decode(&b).ok()) {
        Some(px) => MapState::Ready(ready.clone().with_img(Arc::new(px))),
        None => MapState::Ready(ready.clone().unavailable()),
    }
}

// ---- FX10: the async map lane ---------------------------------------------------------------
//
// One undelivered answer at a time (`LANE`), addressed by task sequence (`SEQ`). A newer `start`
// supersedes its predecessor twice over: it CLEARS the lane (an answer that landed first is
// dropped unread, `img.src` re-assignment semantics) and it raises `SEQ`, so the worker's
// delivery is suppressed (`deliver` compares) and `take` refuses anything not addressed to the
// popup that is waiting for it. The worker always decrements `INFLIGHT` last, so `wake_at` can
// never report done while a read still owns a socket.

/// How often the frame loop re-checks the lane while a read is in flight (the `DATA_POLL_MS`
/// posture: a wake deadline, never an eventfd).
const MAP_POLL_MS: u64 = 100;

struct Delivery {
    seq: u64,
    state: MapState,
}

/// The next task sequence to hand out.
static SEQ: AtomicU64 = AtomicU64::new(0);
/// The sequence of the newest task — a worker compares against it before every delivery.
static CUR: AtomicU64 = AtomicU64::new(0);
/// Workers still reading (`wake_at` polls while nonzero).
static INFLIGHT: AtomicU64 = AtomicU64::new(0);
/// The newest undelivered answer. A worker's second delivery (tile after skeleton) REPLACES the
/// first: a popup that never got a frame between them jumps straight to the tile, like a meta+
/// tile that finished inside one frame.
static LANE: Mutex<Option<Delivery>> = Mutex::new(None);

fn deliver(seq: u64, state: MapState) {
    if CUR.load(Ordering::Relaxed) != seq {
        return; // a newer task superseded this one: its answer is never presented
    }
    if let Ok(mut g) = LANE.lock() {
        *g = Some(Delivery { seq, state });
    }
}

/// The sequence of the newest task started (`evmap_tap::arm` stamps it into the live popup;
/// 0 = no task has ever started, which `take` never matches).
pub fn lane_seq() -> u64 {
    CUR.load(Ordering::Relaxed)
}

/// Start the event popup's map task — metadata, then the tile — on a worker, and return its
/// sequence. The caller paints [`MapState::Loading`] NOW and lands the answer through
/// `evmap_tap::pickup` on the frame step. A location too short for the server (`mapQueryAllowed`)
/// or no control port answers `Off` immediately, still as a lane delivery so one pickup path owns
/// every outcome.
pub fn start(location: &str) -> u64 {
    let seq = SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    CUR.store(seq, Ordering::Relaxed);
    evmap_prof::begin(seq, location);
    if let Ok(mut g) = LANE.lock() {
        *g = None;
    }
    let _port = match port() {
        Some(p) => p,
        None => {
            deliver(seq, MapState::Off);
            return seq;
        }
    };
    if !query_allowed(location) {
        deliver(seq, MapState::Off);
        return seq;
    }
    let loc = location.trim().to_string();
    INFLIGHT.fetch_add(1, Ordering::Relaxed);
    let spawned = std::thread::Builder::new().name("evmap-read".into()).spawn(move || {
        deliver(seq, fetch(&loc));
        evmap_prof::mark(evmap_prof::Mark::Deliver);
        INFLIGHT.fetch_sub(1, Ordering::Relaxed);
        // FX24: the loop may be asleep on the nearest deadline; this is the wake that puts the
        // answer on the glass in the same iteration the worker finished (the 100 ms lane poll
        // stays as the backstop for hosts that do not watch the fd).
        evmap_wake::notify();
    });
    if spawned.is_err() {
        INFLIGHT.fetch_sub(1, Ordering::Relaxed);
        deliver(seq, MapState::Off);
    }
    seq
}

/// The `.mapstyle`/`.mapzoom` press's task (`event-maps.js:85` re-assigns `img.src` ONLY): ONE
/// tile read for the new pair, on a worker, answering the same lane. Same sequence rules as
/// [`start`]; the caller paints `MapReady::loading` (the JS's `Loading … map…`) on the press.
pub fn start_reload(ready: &MapReady) -> u64 {
    let seq = SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    CUR.store(seq, Ordering::Relaxed);
    if let Ok(mut g) = LANE.lock() {
        *g = None;
    }
    let url = ready.image_url();
    let port = match port() {
        Some(p) if !url.is_empty() => p,
        _ => {
            deliver(seq, MapState::Ready(ready.clone().unavailable()));
            return seq;
        }
    };
    let ready = ready.clone();
    let fallback = MapState::Ready(ready.clone().unavailable());
    INFLIGHT.fetch_add(1, Ordering::Relaxed);
    let spawned = std::thread::Builder::new().name("evmap-read".into()).spawn(move || {
        evmap_prof::mark(evmap_prof::Mark::ImgReq);
        let body = http::get(port, &url, MAX_TILE);
        if body.is_ok() {
            evmap_prof::mark(evmap_prof::Mark::Bytes);
        }
        let state = match body.ok().and_then(|b| crate::data::svgmap_paint::decode(&b).ok()) {
            Some(px) => MapState::Ready(ready.with_img(Arc::new(px))),
            None => MapState::Ready(ready.unavailable()),
        };
        if let MapState::Ready(r) = &state {
            evmap_prof::mark(evmap_prof::Mark::Dec);
            // FX24: a style/zoom the user actually looked at is worth keeping — a re-open of this
            // event for it then paints in the press frame (bounded, `TILES_PER` per location).
            evmap_cache::put(r.meta.loc.trim(), &r.meta, Some(r));
        }
        deliver(seq, state);
        evmap_prof::mark(evmap_prof::Mark::Deliver);
        INFLIGHT.fetch_sub(1, Ordering::Relaxed);
        evmap_wake::notify();
    });
    if spawned.is_err() {
        INFLIGHT.fetch_sub(1, Ordering::Relaxed);
        deliver(seq, fallback);
    }
    seq
}

/// Consume the undelivered answer addressed to `seq` (`Some`). Anything addressed to an OLDER
/// task is discarded rather than kept: it belongs to a surface that is already gone.
pub fn take(seq: u64) -> Option<MapState> {
    let mut g = LANE.lock().ok()?;
    match g.as_ref() {
        Some(d) if d.seq == seq => {
            evmap_prof::mark(evmap_prof::Mark::Pick);
            g.take().map(|d| d.state)
        }
        Some(d) if d.seq < seq => {
            *g = None;
            None
        }
        _ => None,
    }
}

/// The popup is closed and its task is never going to be collected: drop any answer addressed to
/// it (or older) so a late delivery cannot sit on the lane and rebuild a surface that is gone.
pub fn drain(seq: u64) {
    if let Ok(mut g) = LANE.lock()
        && g.as_ref().is_some_and(|d| d.seq <= seq) {
            *g = None;
        }
}

/// The event popup is not open at all: whatever sits on the lane is stale by definition (a newer
/// `start` clears it anyway; this only releases the bytes earlier).
pub fn drain_any() {
    if let Ok(mut g) = LANE.lock() {
        *g = None;
    }
}

/// True while an answer is sitting on the lane that nobody has collected yet. FX15: the frame loop
/// computes its wake deadline at the TOP of an iteration and picks the lane up LATER in the same
/// iteration, so a delivery that lands in between (the compose/paint/present of one frame is a
/// large share of a Pi Zero iteration) leaves `INFLIGHT` at 0 with the answer parked — and the loop
/// then sleeps to whatever else it was waiting for (the next clock second, or a whole MINUTE with
/// `showSeconds` off), so the popup keeps its skeleton. The parked answer is consumed by the very
/// next frame step's `evmap_tap::pickup`, so this poll ends as soon as it is taken (and the lane is
/// emptied on the spot whenever no event popup is up at all: `pickup` drains it).
fn lane_waiting() -> bool {
    LANE.lock().map(|g| g.is_some()).unwrap_or(false)
}

/// The next instant the loop must wake to re-check the lane (a read in flight polls at
/// `MAP_POLL_MS`; so does an answer already parked on the lane — see [`lane_waiting`];
/// `None` = nothing outstanding, sleep to the normal deadline).
pub fn wake_at(now: u64) -> Option<u64> {
    (INFLIGHT.load(Ordering::Relaxed) > 0 || lane_waiting()).then(|| now + MAP_POLL_MS)
}
