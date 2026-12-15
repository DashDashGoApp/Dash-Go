//! FX85c — the Lite radar's TILE CACHE and REQUEST BUDGET.
//!
//! # The measured problem
//! One native Lite build asks for `slots x frames` radar tiles: 12 x 13 = 156 on the device
//! (`lite_tile_plan` at 640 px, zoom 6, `radarHistoryMode=extended`) plus 12 OSM base tiles. The
//! control server allows `radarProxyRequestLimit = 90` requests per provider per rolling minute
//! (`internal/weather/radar_tile.go:15,44-66`; base tiles are their own `osm` budget,
//! `map_tile.go:23`) and answers `429 radar request limit reached` (`:130`) beyond it. So ONE
//! build spends the whole budget and frames 7..12 of that build are 429 — and a reopen inside the
//! minute is 429 for every tile.
//!
//! 1.5.26 shipped the same 13 frames but its tiles went through WebKit's HTTP cache: a rebuild, a
//! reopen or a zoom-back re-used the bytes it already had and never reached the server. This
//! module is that cache, plus the pacing that makes the FIRST build finish inside the budget.
//!
//! # What the server counts (verified, not assumed)
//! * A tile answered from the server's OWN cache still costs a slot: `handleKeylessRadarTile`
//!   takes the budget (`radar_tile_keyless.go:22`) BEFORE `serveTile`'s cache lookup (`:27`), and
//!   `handleMapTile` does the same (`map_tile.go:23`). A server-side hit is therefore NOT free, so
//!   the kiosk cache is what actually keeps a reopen off the budget.
//! * The keyed providers (`tomorrow`/`weatherbit`/`xweather`) have no server cache at all
//!   (`radar_tile.go:handleKeyedRadarTile` fetches every time) but the same 90/min gate.
//! * Tiles carry `Cache-Control: private, max-age=<secs>` — `radar_tile.go:212` (90 s, keyed) and
//!   `tile_cache.go:writeTile` (the keyless TTL, 90 s by default). `429` carries NO `Retry-After`.
//!
//! The clock the window and the TTL are measured with is [`super::radar_clock`].
//!
//! # The cache
//! Keyed by `(control-server port, full tile path)`: the path already carries provider, z, x, y
//! and the frame's `t`, so the key is exactly what identifies one raster. Values are the COMPRESSED
//! PNG bytes (a decode per use is milliseconds; keeping decoded 256 px pixmaps would cost 256 KiB
//! apiece). Bounded twice — [`CACHE_MAX_BYTES`] of bytes and [`CACHE_MAX_ENTRIES`] rows — LRU by
//! last use, so a Pi Zero 2 W never holds more than 4 MiB here whatever the timeline does.
//!
//! # The budget
//! [`REQUEST_LIMIT`] requests per provider per [`WINDOW_MS`], counted at the moment a request is
//! ISSUED (the server counts the same way, `radar_tile.go:60-65`). A request that would exceed the
//! window is not sent at all: [`fetch`] answers [`Fetched::Throttled`] with the instant the window
//! frees, and the builder sleeps to it (see `kiosk::radar_lite_build`). A `429` from the server —
//! which can only mean somebody else spent the budget — closes the class for a backoff step
//! (5/10/20/40 s, capped at one window), so a refusal never becomes a retry storm.
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use tiny_skia::Pixmap;

use super::http;
use super::radar::MAX_TILE;

/// The clock lives next door (it is the test seam for both the cache and the budget).
pub use super::radar_clock::{clock, use_clock, Clock};

/// `radarProxyRequestLimit` (`internal/weather/radar_tile.go:15`): per provider, per rolling window.
pub const REQUEST_LIMIT: usize = 90;
/// The window the server rolls (`radar_tile.go:58`: `now.Sub(ts) < time.Minute`).
pub const WINDOW_MS: i64 = 60_000;
/// Byte budget for cached tile bodies. 4 MiB is ~800 real radar tiles (2-6 KiB of PNG each) and
/// ~250 base tiles, i.e. several full timelines, inside a 512 MB device's kiosk RSS (~70 MB).
pub const CACHE_MAX_BYTES: usize = 4 << 20;
/// Row cap: bounds the LRU bookkeeping, not the bytes (the byte cap is the real one).
pub const CACHE_MAX_ENTRIES: usize = 768;
/// What a tile without a `Cache-Control` is good for: the server's own keyless default
/// (`radar_proxy.go:51 radarKeylessTileTTL`).
pub const DEFAULT_TTL_MS: i64 = 90_000;
/// No cached tile is honoured past this. A frame older than ten minutes is out of every timeline
/// this kiosk builds, and a lying `max-age` must not pin bytes for a week (`tileCacheMaxTTL`).
pub const MAX_TTL_MS: i64 = 600_000;
/// One refusal backoff step; doubles per consecutive refusal up to [`WINDOW_MS`].
const BACKOFF_STEP_MS: i64 = 5_000;
/// The server's budget-exhausted answer (`radar_tile.go:130`).
const TOO_MANY: u16 = 429;

// ---- the cache ------------------------------------------------------------------------------
struct Entry {
    body: Vec<u8>,
    expires_ms: i64,
}

type Key = (u16, String);

struct Cache {
    map: HashMap<Key, Entry>,
    order: VecDeque<Key>,
    bytes: usize,
    peak: usize,
}

impl Cache {
    fn new() -> Cache {
        Cache { map: HashMap::new(), order: VecDeque::new(), bytes: 0, peak: 0 }
    }

    fn drop_locked(&mut self, k: &Key) {
        if let Some(e) = self.map.remove(k) {
            self.bytes = self.bytes.saturating_sub(e.body.len());
        }
        if let Some(i) = self.order.iter().position(|x| x == k) {
            self.order.remove(i);
        }
    }

    /// Recency: the key moves to the back on every use, so eviction is least-recently-USED.
    fn touch(&mut self, k: &Key) {
        if let Some(i) = self.order.iter().position(|x| x == k) {
            self.order.remove(i);
        }
        self.order.push_back(k.clone());
    }
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

fn with_cache<T>(f: impl FnOnce(&mut Cache) -> T) -> T {
    let mut g = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Cache::new))
}

/// One cached body, when it is still fresh (`now < expires`), refreshing its LRU position.
pub fn cached(port: u16, path: &str, now: i64) -> Option<Vec<u8>> {
    let key: Key = (port, path.to_string());
    with_cache(|c| {
        let fresh = c.map.get(&key).is_some_and(|e| now < e.expires_ms);
        if !fresh {
            c.drop_locked(&key);
            return None;
        }
        c.touch(&key);
        c.map.get(&key).map(|e| e.body.clone())
    })
}

/// Keep one tile body for `ttl_ms`. A non-positive TTL (`no-store`, an upstream error) is a miss
/// by design: nothing is remembered.
pub fn remember(port: u16, path: &str, body: &[u8], ttl_ms: i64, now: i64) {
    if ttl_ms <= 0 || body.is_empty() || body.len() > CACHE_MAX_BYTES {
        return;
    }
    let key: Key = (port, path.to_string());
    with_cache(|c| {
        c.drop_locked(&key);
        c.bytes += body.len();
        c.map.insert(key.clone(), Entry { body: body.to_vec(), expires_ms: now + ttl_ms.min(MAX_TTL_MS) });
        c.order.push_back(key);
        while c.bytes > CACHE_MAX_BYTES || c.order.len() > CACHE_MAX_ENTRIES {
            let Some(oldest) = c.order.front().cloned() else { break };
            c.drop_locked(&oldest);
        }
        // The peak is what the process actually RETAINED, i.e. after eviction.
        c.peak = c.peak.max(c.bytes);
    });
}

/// `(entries, bytes, peak bytes)` — the kiosk's tile-cache footprint, for diagnostics and the
/// device proof.
pub fn stats() -> (usize, usize, usize) {
    with_cache(|c| (c.map.len(), c.bytes, c.peak))
}

/// Drop every cached tile.
pub fn clear() {
    with_cache(|c| *c = Cache::new());
}

/// Drop the tiles of frames that have rolled OUT of the timeline: a radar path carries `t=<frame
/// time>`, so any numeric `t=` not in `times` is a frame the next build cannot ask for again.
/// Base tiles carry no `t=` and stay. Called once per build start.
pub fn keep_times(times: &[i64]) {
    with_cache(|c| {
        let stale: Vec<Key> = c
            .map
            .keys()
            .filter(|(_, p)| match query_value(p, "t").and_then(|v| v.parse::<i64>().ok()) {
                Some(t) => !times.contains(&t),
                None => false,
            })
            .cloned()
            .collect();
        for k in stale {
            c.drop_locked(&k);
        }
    });
}

/// The raw value of one query parameter (`t=…`), or `None`.
fn query_value(path: &str, name: &str) -> Option<String> {
    let query = path.split_once('?')?.1;
    for part in query.split('&') {
        if let Some(v) = part.strip_prefix(&format!("{name}=")) {
            return Some(v.to_string());
        }
    }
    None
}

// ---- the budget -----------------------------------------------------------------------------
#[derive(Default)]
struct Class {
    stamps: VecDeque<i64>,
    blocked_until: i64,
    refusals: u32,
}

impl Class {
    fn prune(&mut self, now: i64, window_ms: i64) {
        while self.stamps.front().is_some_and(|&t| now - t >= window_ms) {
            self.stamps.pop_front();
        }
    }
}

/// The rolling-window gate. `limit`/`window_ms` are the SERVER's rule ([`REQUEST_LIMIT`] per
/// [`WINDOW_MS`]); [`use_window`] exists so a test whose subject is not the budget can compress
/// the window instead of spending a real minute in it.
struct Gate {
    limit: usize,
    window_ms: i64,
    by_class: HashMap<(u16, String), Class>,
}

impl Default for Gate {
    fn default() -> Gate {
        Gate { limit: REQUEST_LIMIT, window_ms: WINDOW_MS, by_class: HashMap::new() }
    }
}

static GATE: Mutex<Option<Gate>> = Mutex::new(None);

fn with_gate<T>(f: impl FnOnce(&mut Gate) -> T) -> T {
    let mut g = GATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Gate::default))
}

/// Pace to `limit` requests per `window_ms` instead of the server's [`REQUEST_LIMIT`]/[`WINDOW_MS`].
/// Production never calls this: the shipped rule is the server's own.
#[doc(hidden)]
pub fn use_window(limit: usize, window_ms: i64) {
    with_gate(|gate| {
        gate.limit = limit.max(1);
        gate.window_ms = window_ms.max(1);
    });
}

fn class_mut<'a>(gate: &'a mut Gate, port: u16, class: &str) -> &'a mut Class {
    gate.by_class.entry((port, class.to_string())).or_default()
}

/// Claim one request slot for `class`. `Err(until_ms)` = the window is full (or closed by a
/// refusal); nothing was sent, nothing was counted.
pub fn claim(port: u16, class: &str, now: i64) -> Result<(), i64> {
    with_gate(|gate| {
        let (limit, window) = (gate.limit, gate.window_ms);
        let c = class_mut(gate, port, class);
        c.prune(now, window);
        if now < c.blocked_until {
            return Err(c.blocked_until);
        }
        if c.stamps.len() >= limit {
            // The oldest request leaves the window first: that is when a slot frees.
            let until = c.stamps.front().copied().unwrap_or(now) + window;
            return Err(until.max(now + 1));
        }
        c.stamps.push_back(now);
        Ok(())
    })
}

/// A `429` was seen: the server's window is full. Wait for our own oldest request to age out (a
/// lower bound on the server's), or a doubling backoff when somebody else spent the budget.
pub fn refused(port: u16, class: &str, now: i64) -> i64 {
    with_gate(|gate| {
        let window = gate.window_ms;
        let c = class_mut(gate, port, class);
        c.prune(now, window);
        let ours = c.stamps.front().copied().unwrap_or(now) + window + 1_000;
        let step = (BACKOFF_STEP_MS << c.refusals.min(4)).min(window);
        c.refusals = c.refusals.saturating_add(1);
        c.blocked_until = ours.max(now + step);
        c.blocked_until
    })
}

/// The class answered: forget the refusal backoff.
pub fn served(port: u16, class: &str) {
    with_gate(|gate| class_mut(gate, port, class).refusals = 0);
}

/// How many slots `class` has left in the current window (diagnostics/tests).
pub fn remaining(port: u16, class: &str, now: i64) -> usize {
    with_gate(|gate| {
        let window = gate.window_ms;
        let limit = gate.limit;
        let c = class_mut(gate, port, class);
        c.prune(now, window);
        limit.saturating_sub(c.stamps.len())
    })
}

/// Forget every window (tests, and a fresh control-server port).
pub fn reset_budget() {
    with_gate(|gate| gate.by_class.clear());
}

// ---- one tile -------------------------------------------------------------------------------
/// The answer to one tile request.
pub enum Fetched {
    /// Decoded and paintable — from the cache or from a fresh 200.
    Tile(Arc<Pixmap>),
    /// Not sent (or refused): the class frees at this instant.
    Throttled(i64),
    /// The request failed, or the body was not a PNG (`img.onerror` in 1.5.26).
    Missing,
}

/// Cache first, then one budgeted GET. `class` is the server's budget key: the provider id for
/// `/api/radar/tile`, `"osm"` for `/api/map/tile` (`map_tile.go:23`).
pub fn fetch(port: u16, class: &str, path: &str) -> Fetched {
    let c = clock();
    let now = c.now_ms();
    let body = match cached(port, path, now) {
        Some(b) => b,
        None => {
            if let Err(until) = claim(port, class, now) {
                return Fetched::Throttled(until);
            }
            let resp = match http::get_full(port, path, MAX_TILE) {
                Ok(r) => r,
                Err(_) => return Fetched::Missing,
            };
            if resp.status == TOO_MANY {
                return Fetched::Throttled(refused(port, class, now));
            }
            if resp.status != 200 {
                return Fetched::Missing;
            }
            served(port, class);
            remember(port, path, &resp.body, ttl_from(&resp), now);
            resp.body
        }
    };
    match Pixmap::decode_png(&body) {
        Ok(p) => Fetched::Tile(Arc::new(p)),
        Err(_) => Fetched::Missing,
    }
}

/// Cache-first, budgeted, and NO decode: [`fetch`]'s body path for a caller that only wants the
/// bytes there (the radar's neighbour preload, `radarPrefetchFrames`). `Some(until)` = the window
/// refused it and nothing was fetched; `None` = cached or fetched.
pub fn prefetch(port: u16, class: &str, path: &str) -> Option<i64> {
    let now = clock().now_ms();
    if cached(port, path, now).is_some() {
        return None;
    }
    if let Err(until) = claim(port, class, now) {
        return Some(until);
    }
    let resp = match http::get_full(port, path, MAX_TILE) {
        Ok(r) => r,
        Err(_) => return None,
    };
    if resp.status == TOO_MANY {
        return Some(refused(port, class, now));
    }
    if resp.status != 200 {
        return None;
    }
    served(port, class);
    remember(port, path, &resp.body, ttl_from(&resp), now);
    None
}

/// The tile's own `Cache-Control` (`radar_tile.go:212`, `tile_cache.go:writeTile`), clamped into
/// `[0, MAX_TTL_MS]`. `no-store` means "do not keep it" (`tileTTLFromHeaders`'s rule).
fn ttl_from(resp: &http::Response) -> i64 {
    let raw = resp.header("cache-control").unwrap_or("").to_ascii_lowercase();
    if raw.contains("no-store") {
        return 0;
    }
    for part in raw.split(',') {
        if let Some(rest) = part.trim().strip_prefix("max-age=") {
            if let Ok(secs) = rest.trim().parse::<i64>() {
                return (secs * 1000).clamp(0, MAX_TTL_MS);
            }
        }
    }
    DEFAULT_TTL_MS
}

#[cfg(test)]
#[path = "radar_tiles_tests.rs"]
mod tests;