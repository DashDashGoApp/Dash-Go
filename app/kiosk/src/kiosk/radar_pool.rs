//! OT7 (P5) — the radar's ONE classified tile read: cache first, one budgeted GET per miss, and a
//! refusal reported instead of hammered.
//!
//! # The measured problem (OT4)
//! The base path asked the control server for its tiles straight through `data::radar::fetch_tile`
//! — no cache, no budget: 36 tiles at open and 9 per advancing frame, i.e. ~18 requests/s at the
//! base cadence, against `radarProxyRequestLimit = 90` per provider per rolling minute
//! (`internal/weather/radar_tile.go:15,44-66,130`). The window was spent in ~5 s of Play and every
//! tile after it came back `429` -> `None`, so the animation stopped filling frames.
//!
//! Both kinds now go through [`radar_tiles::fetch`] exactly as the Lite build did (FX85c):
//! cache-first (4 MiB of compressed body, TTL from the tile's own `Cache-Control`), one budgeted GET
//! per miss, and a refusal REPORTED ([`Fetched::Throttled`]) with the instant the window frees. The
//! same URL still yields the same bytes, so the decoded pixmap — and every pixel composed from it —
//! is identical to the old path (gate: `fx85b_radar_reopen`, which paints a cold and a warm open and
//! compares the frame bytes).
//!
//! Since OT7 (P1) the tiles are read by the picture WORKER (`kiosk::radar_frames`), not by the frame
//! loop: nothing on this path runs between a present and the next tick, and no decoded tile is kept
//! once its pixels are in the picture (the old path held 27 of them, 9.2 MB).
use std::sync::Arc;

use tiny_skia::Pixmap;

use crate::data::radar_tiles::{self, Fetched};

/// The base map's budget class: `/api/map/tile` counts under its own `osm` window
/// (`internal/weather/map_tile.go:23`), never against the radar provider's 90.
pub const OSM_CLASS: &str = "osm";

/// One tile, classified. `throttled` receives the instant the budget frees (0 = nothing waiting);
/// `None` is a real miss — no server, a 404, or a body that is not a PNG (1.5.26's `img.onerror`).
pub fn fetch_one(port: u16, class: &str, path: &str, throttled: &mut i64) -> Option<Arc<Pixmap>> {
    match radar_tiles::fetch(port, class, path) {
        Fetched::Tile(px) => Some(px),
        Fetched::Throttled(until) => {
            *throttled = (*throttled).max(until);
            None
        }
        Fetched::Missing => None,
    }
}

/// Warm one tile's BYTES in the cache without decoding them: the neighbour preload
/// (`radarPrefetchFrames`, `radar-overlay.js:170-177`) only needs the bytes there for a frame that
/// is not on the glass. `throttled` receives the instant the window frees.
pub fn warm_one(port: u16, class: &str, path: &str, throttled: &mut i64) {
    if let Some(until) = radar_tiles::prefetch(port, class, path) {
        *throttled = (*throttled).max(until);
    }
}
