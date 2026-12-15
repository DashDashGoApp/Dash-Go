//! FX24 — the event map's per-LOCATION cache (owner ruling D49-2: "lower RAM is less important
//! here if we can see the map faster").
//!
//! Every open of an event popup asks two questions the process has already answered for an earlier
//! open of the same place: the geocode answer (`/api/event-map`, measured 2.3 ms warm on the dev device)
//! and the composited tile (`/api/event-map-img`, 95 KB in 15.5 ms warm, then a PNG-tile composite).
//! Holding both for the locations the panel actually shows turns a repeat open into work the press
//! frame itself does: `Ready(img)` at t=0 — no worker, no skeleton, no lane hand-off, no poll.
//!
//! One entry per location, keyed on the trimmed query (`MapMeta::loc`, which the fetch stamps):
//! * `meta` — reused by [`evmap::fetch`] so a re-open never repeats the geocode (and a style or
//!   zoom the user has not looked at yet still skips it);
//! * `tiles` — the decoded states already produced for it, keyed by their own style+zoom. A style
//!   switch the user made is worth keeping too (`TILES_PER` bounds the tail).
//!
//! RAM is the only lever spent here, and it is bounded twice: `CACHE_MAX` locations and a byte
//! ceiling over the decoded pixmaps (one 520x220 RGBA pixmap is 458 KB). Eviction is LRU over
//! locations. An evicted entry rebuilds byte-identically from the wire — the pixels are a pure
//! function of the answer, which is what the byte-identity test pins.
use std::sync::{Arc, Mutex, OnceLock};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::scene_build::{MapMeta, MapReady, MapState};

/// Locations kept resident.
const CACHE_MAX: usize = 16;
/// Ceiling over every cached pixmap's bytes (`8 MiB` ≈ 17 states; the location bound bites first).
const CACHE_BYTES: usize = 8 << 20;
/// Decoded style/zoom states kept per location.
const TILES_PER: usize = 4;

struct Hit {
    loc: String,
    meta: Arc<MapMeta>,
    tiles: Vec<MapReady>,
    used: u64,
}

/// `DASHGO_KIOSK_EVMAP_CACHE=0` turns the whole cache off — the measurement A-side (the pre-FX24
/// behaviour, one fetch per open) and the field rollback, both on the SAME binary.
fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("DASHGO_KIOSK_EVMAP_CACHE").map_or(true, |v| v != "0"))
}

static CACHE: Mutex<Vec<Hit>> = Mutex::new(Vec::new());
static CLOCK: AtomicU64 = AtomicU64::new(0);

fn used_bytes(g: &[Hit]) -> usize {
    g.iter().flat_map(|h| h.tiles.iter()).filter_map(|t| t.img.as_ref()).map(|p| p.data().len()).sum()
}

/// The cached geocode answer for `loc` (marks the entry most recently used). `None` = never asked.
pub fn meta(loc: &str) -> Option<Arc<MapMeta>> {
    if !on() {
        return None;
    }
    let mut g = CACHE.lock().ok()?;
    let s = CLOCK.fetch_add(1, Ordering::Relaxed) + 1;
    let h = g.iter_mut().find(|h| h.loc == loc)?;
    h.used = s;
    Some(h.meta.clone())
}

/// Record `meta` (and, when given, the decoded state that came with it) for `loc`, then trim to
/// both bounds. The entry just written is never the victim.
pub fn put(loc: &str, meta: &Arc<MapMeta>, ready: Option<&MapReady>) {
    if loc.is_empty() || !on() {
        return;
    }
    let Ok(mut g) = CACHE.lock() else { return };
    let s = CLOCK.fetch_add(1, Ordering::Relaxed) + 1;
    let tile = ready.filter(|r| r.img.is_some()).cloned();
    match g.iter_mut().find(|h| h.loc == loc) {
        Some(h) => {
            h.meta = meta.clone();
            h.used = s;
            if let Some(t) = tile {
                match h.tiles.iter().position(|o| o.style == t.style && o.zoom == t.zoom) {
                    Some(i) => h.tiles[i] = t,
                    None => h.tiles.push(t),
                }
                if h.tiles.len() > TILES_PER {
                    h.tiles.remove(0);
                }
            }
        }
        None => g.push(Hit { loc: loc.to_string(), meta: meta.clone(), tiles: tile.into_iter().collect(), used: s }),
    }
    loop {
        if g.len() <= CACHE_MAX && used_bytes(&g) <= CACHE_BYTES {
            break;
        }
        let Some(victim) = g.iter().filter(|h| h.loc != loc).min_by_key(|h| h.used).map(|h| h.loc.clone()) else { break };
        g.retain(|h| h.loc != victim);
    }
}

/// The map a press can paint with NO worker task: `Some(Ready(img))` when this location was already
/// decoded for the opening `style` and the payload's own zoom, `None` otherwise.
pub fn cached(location: &str, style: &str) -> Option<MapState> {
    if !on() {
        return None;
    }
    let loc = location.trim();
    let mut g = CACHE.lock().ok()?;
    let s = CLOCK.fetch_add(1, Ordering::Relaxed) + 1;
    let h = g.iter_mut().find(|h| h.loc == loc)?;
    h.used = s;
    let want = MapReady::loading_cfg(h.meta.clone(), style);
    let hit = h.tiles.iter().find(|t| t.style == want.style && t.zoom == want.zoom)?;
    Some(MapState::Ready(hit.clone()))
}

/// Resident bytes (tests assert the bound; the device profile reports it as the RAM cost).
pub fn bytes() -> usize {
    CACHE.lock().map(|g| used_bytes(&g)).unwrap_or(0)
}

/// Locations resident (tests assert the bound).
pub fn len() -> usize {
    CACHE.lock().map(|g| g.len()).unwrap_or(0)
}

/// Empty the cache (tests that pin "cold" behaviour; the live kiosk never clears it).
pub fn clear() {
    if let Ok(mut g) = CACHE.lock() {
        g.clear();
    }
}
