//! F21 — the interactive map's RUN state: `MAP_STATE` (the ported state machine), the search
//! buffer, the zoom presets' transitions, the on-screen keyboard's layer/shift state and the
//! bounded decoded-tile pool. Split out of `kiosk::map_route` (which owns the surface's life:
//! paint, presses, the pan tracker, the idle close) so both files stay under the 400-line guard.
//!
//! Nothing here paints or dispatches: every method is a state transition with the 1.5.26
//! `file:line` beside it, so a test can drive a `Run` without a surface.
//!
//! FX109: nothing here READS either. A missing tile or a committed query is SUBMITTED to
//! `kiosk::map_lane` and its answer is [`Run::apply`]d in the frame step; a refused tile is not
//! asked for again for [`RETRY_MS`]. The keyboard is DOCKED (hidden) when the surface opens on a
//! query, and comes up when the search field is pressed.
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use serde_json::json;
use tiny_skia::Pixmap;

use crate::input::drag::Tracker;
use crate::layout::map_state::{self, MapState};
use crate::layout::osk_rows;
use crate::scene_build::map::MapHit;

use super::map_lane::{self as lane, Done, Job, Key};

/// `MAPFULL_IDLE_MS` (`map-interactive.js:3`) — five minutes without dashboard input.
pub const IDLE_MS: i64 = 5 * 60 * 1000;
/// Decoded tiles kept resident: 54 x 256 KiB = 13.5 MiB. The docked-keyboard stage at 1920x1080
/// (1920 x 1007) shows up to 9 x 5 = 45 tiles; the bound is that plus one entering column, so a
/// visible tile is never evicted (the pool is LRU and every draw touches what it shows).
pub const POOL_LIMIT: usize = 54;
/// `mapResolveQuery`'s floor (`:139`): `if(!query || query.length<3) return`.
pub const MIN_QUERY: usize = 3;
/// OSM's own maximum zoom; 1.5.26's `MAP_MAX_ZOOM` is 20, one level past the tile pyramid, so the
/// RENDER clamps to 19 while the ported state machine keeps its 20 (recorded quirk).
pub const TILE_MAX_ZOOM: i64 = 19;
/// A tile the server refused (429 cap, upstream miss) is not asked for again before this.
pub const RETRY_MS: i64 = 5_000;
/// The action row's keys (`buildMapKeyboard`, plus FX109's `Hide`, which docks the keyboard).
pub const ACTION_HIDE: usize = 6;

pub struct Run {
    pub vp: (f64, f64),
    /// `MAP_STATE` — the tested state machine (`layout::map_state`).
    pub state: MapState,
    /// `#mapsearch.value` — what the field shows and the keys edit.
    pub buffer: String,
    /// Finger travel since the last frame reload (screen px).
    pub pan: (f64, f64),
    /// The pan at the start of the gesture in flight (the tracker reports absolute points).
    pub pan_origin: (f64, f64),
    pub last_input_ms: i64,
    /// The latest loop instant this run saw (the retry clock).
    pub clock: i64,
    /// The slot generation this run painted into: a mismatch means another surface replaced it.
    pub generation: u64,
    pub stage: [f64; 4],
    pub hits: Vec<(MapHit, [f64; 4])>,
    pub tracker: Tracker,
    /// `_mapOskLayer` / `_mapOskShift` / `_mapOskCapsLock` (`map-keyboard-controls.js:4-7`).
    pub layer: bool,
    pub shift: bool,
    pub caps: bool,
    pub last_shift_tap: i64,
    /// FX109: is `#mapkeyboard` up? Docked on an open WITH a query; the field raises it.
    pub kb: bool,
    /// FX109: the picture changed and the frame step owes one draw (a pan batch, a landed tile).
    pub dirty: bool,
    /// FX109: the geocode in flight (its `MAP_STATE.seq`), if any.
    pub geo: Option<f64>,
    pub(super) tiles: HashMap<Key, Arc<Pixmap>>,
    order: VecDeque<Key>,
    pending: HashSet<Key>,
    failed: HashMap<Key, i64>,
    /// Tile request lines issued, in order (the tests' request witness).
    pub requests: Vec<String>,
}

impl Run {
    pub(super) fn new(vp: (f64, f64), query: &str, now_ms: i64) -> Run {
        let mut state = MapState::fresh();
        state.set_query(&json!(query));
        Run {
            vp,
            state,
            buffer: query.trim().to_string(),
            pan: (0.0, 0.0),
            pan_origin: (0.0, 0.0),
            last_input_ms: now_ms,
            clock: now_ms,
            generation: 0,
            stage: [0.0; 4],
            hits: Vec::new(),
            tracker: Tracker::new(),
            layer: false, // `_mapOskLayer="letters"`
            shift: true,  // `_mapOskShift=true` on every open (`:108`)
            caps: false,
            last_shift_tap: 0,
            kb: query.trim().is_empty(),
            dirty: false,
            geo: None,
            tiles: HashMap::new(),
            order: VecDeque::new(),
            pending: HashSet::new(),
            failed: HashMap::new(),
            requests: Vec::new(),
        }
    }

    /// The map's centre. `mapCoord(null)` is true (the ported quirk), so an unresolved query
    /// centres the world origin — the same 0,0 1.5.26's embed asked Google for.
    pub fn centre(&self) -> (f64, f64) {
        (map_state::js_num(&self.state.lat), map_state::js_num(&self.state.lon))
    }

    /// The RENDER zoom (`MAP_STATE.zoom`, clamped to the OSM pyramid's own top).
    pub fn zoom(&self) -> i64 {
        let z = map_state::js_num(&self.state.zoom);
        if !z.is_finite() {
            return 15;
        }
        (z.round() as i64).clamp(0, TILE_MAX_ZOOM)
    }

    /// `updateMapTools`' `hasBase` (`map-keyboard-controls.js:87`). QUIRK, ported: `mapCoord(null)`
    /// is true, so this is true from the first open (Center always enabled).
    pub fn has_base(&self) -> bool {
        map_state::map_coord(&self.state.base_lat) && map_state::map_coord(&self.state.base_lon)
    }

    /// Do the base coords carry a real number? The marker's gate, and (FX109) the tile gate: an
    /// unresolved place paints a notice instead of fetching the world origin's ocean.
    pub fn resolved(&self) -> bool {
        self.state.base_lat.as_f64().is_some() && self.state.base_lon.as_f64().is_some()
    }

    /// FX109: the stage's notice while there is no place to show (`None` = draw the tiles).
    pub fn notice(&self) -> Option<String> {
        if self.resolved() {
            return None;
        }
        let q = self.state.query.trim();
        Some(if q.is_empty() {
            "Type a place, then Search.".to_string()
        } else if self.geo.is_some() {
            format!("Finding \u{201c}{q}\u{201d}\u{2026}")
        } else if q.chars().count() < MIN_QUERY {
            "Type at least 3 characters, then Search.".to_string()
        } else {
            format!("Couldn\u{2019}t find \u{201c}{q}\u{201d}. Try another search.")
        })
    }

    pub(super) fn rows(&self) -> Vec<Vec<String>> {
        let src: &[&[&str]] = if self.layer { &osk_rows::SYMBOL_ROWS } else { &osk_rows::LETTER_ROWS };
        let shifted = self.shift || self.caps;
        let mut rows: Vec<Vec<String>> = src
            .iter()
            .map(|r| {
                r.iter()
                    .map(|ch| if !self.layer && shifted && ch.len() == 1 && ch.as_bytes()[0].is_ascii_lowercase() { ch.to_uppercase() } else { ch.to_string() })
                    .collect()
            })
            .collect();
        let shift = if self.caps { "CAPS" } else { "SHIFT" };
        let layer = if self.layer { "ABC" } else { "?123" };
        rows.push([layer, shift, "space", "clear", "\u{232b}", "Search", "Hide"].iter().map(|s| s.to_string()).collect());
        rows
    }

    /// The pool's copy of a tile, else submit ONE read for it (never twice while it is pending,
    /// never again within [`RETRY_MS`] of a refusal). Never blocks.
    pub(super) fn tile(&mut self, port: Option<u16>, z: i64, x: i64, y: i64) -> Option<Arc<Pixmap>> {
        let key = (z, x, y);
        if let Some(p) = self.tiles.get(&key) {
            if let Some(i) = self.order.iter().position(|k| *k == key) {
                self.order.remove(i);
            }
            self.order.push_back(key); // LRU: what a draw shows is the newest
            return Some(p.clone());
        }
        port?;
        if self.pending.contains(&key) || self.failed.get(&key).is_some_and(|t| self.clock < *t) {
            return None;
        }
        self.failed.remove(&key);
        self.pending.insert(key);
        self.requests.push(crate::data::map::tile_path(z, x, y));
        if self.requests.len() > 400 {
            self.requests.drain(0..100);
        }
        lane::submit(Job::Tile(key));
        None
    }

    /// A new view: drop the queued reads it no longer shows (a zoom never waits behind the grid
    /// it left).
    pub(super) fn keep_only(&mut self, view: &HashSet<Key>) {
        for k in lane::retain(|k| view.contains(k)) {
            self.pending.remove(&k);
        }
        // FX109b: a refusal the view left is forgotten — kept, its past-due retry made every frame
        // a draw (and the loop's wake immediate) for the rest of the surface's life.
        self.failed.retain(|k, _| view.contains(k));
    }

    /// FX109b: a stand-in for a tile still loading, from the pool only (never a read): the
    /// nearest resident ANCESTOR (up to 3 levels, drawn scaled up and clipped to the slot), else
    /// the four CHILDREN one level down (drawn at half size). Zoom presets no longer flash black.
    pub(super) fn stand_in(&self, z: i64, x: i64, y: i64, rect: [f64; 4]) -> Vec<([f64; 4], Arc<Pixmap>)> {
        for d in 1..=3i64 {
            if z - d < 0 {
                break;
            }
            if let Some(px) = self.tiles.get(&(z - d, x >> d, y >> d)) {
                let s = (1i64 << d) as f64;
                let (ix, iy) = ((x & ((1 << d) - 1)) as f64, (y & ((1 << d) - 1)) as f64);
                return vec![([rect[0] - ix * rect[2], rect[1] - iy * rect[3], rect[2] * s, rect[3] * s], px.clone())];
            }
        }
        let mut out = Vec::new();
        for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            if let Some(px) = self.tiles.get(&(z + 1, 2 * x + i, 2 * y + j)) {
                out.push(([rect[0] + i as f64 * rect[2] / 2.0, rect[1] + j as f64 * rect[3] / 2.0, rect[2] / 2.0, rect[3] / 2.0], px.clone()));
            }
        }
        out
    }

    /// Take one lane answer. True = the picture changed (the caller draws).
    pub(super) fn apply(&mut self, d: Done) -> bool {
        match d {
            Done::Tile { key, px } => {
                if !self.pending.remove(&key) {
                    return false; // a read this run no longer waits for
                }
                let Some(px) = px else {
                    self.failed.insert(key, self.clock + RETRY_MS);
                    return false;
                };
                self.tiles.insert(key, px);
                self.order.push_back(key);
                while self.order.len() > POOL_LIMIT {
                    if let Some(old) = self.order.pop_front() {
                        self.tiles.remove(&old);
                    }
                }
                true
            }
            Done::Geo { seq, place } => {
                if self.geo != Some(seq) {
                    return false;
                }
                self.geo = None;
                if let Some(p) = place {
                    let body = json!({"ok": true, "lat": p.lat, "lon": p.lon, "label": p.label});
                    self.state.resolve(seq, &json!(true), &body);
                    self.pan = (0.0, 0.0);
                }
                true // resolved or not, the notice changes
            }
        }
    }

    /// The earliest instant a refused tile may be asked for again.
    pub fn retry_at(&self) -> Option<i64> {
        self.failed.values().copied().min()
    }

    /// Drop the pan (a frame reload): 1.5.26 re-assigned `frame.src`, so the embed started fresh.
    fn reload(&mut self) {
        self.pan = (0.0, 0.0);
    }

    /// `setInteractiveMapQuery` + `mapResolveQuery` (`:144-155`): the geocode is SUBMITTED.
    pub fn search(&mut self, now_ms: i64) {
        let q = self.buffer.trim().to_string();
        self.last_input_ms = now_ms;
        if q.is_empty() {
            return;
        }
        self.state.set_query(&json!(q));
        self.reload();
        self.kb = false; // FX109: a committed search docks the keyboard, showing the map
        self.geo = None;
        if q.chars().count() < MIN_QUERY || crate::data::map::port().is_none() {
            return;
        }
        self.geo = Some(self.state.seq);
        lane::submit(Job::Geo { seq: self.state.seq, q });
    }

    /// `mapSetZoom(level)` (`:164-166`): the preset's own level, clamped by the state machine.
    pub fn set_zoom(&mut self, level: f64, now_ms: i64) {
        self.state.set_zoom(&json!(level));
        self.reload();
        self.last_input_ms = now_ms;
    }

    /// `mapZoomBy(delta)` (`:161-164`).
    pub fn zoom_by(&mut self, delta: f64, now_ms: i64) {
        self.state.zoom_by(&json!(delta));
        self.reload(); // `mapUpdateFrame` re-assigns `frame.src`: the embed carried no pan
        self.last_input_ms = now_ms;
    }

    /// `mapRecenter()` (`:168-171`): base coords → centre, else a no-op.
    pub fn recenter(&mut self, now_ms: i64) {
        self.state.recenter();
        self.pan = (0.0, 0.0);
        self.last_input_ms = now_ms;
    }

    /// FX109: the field was pressed — raise the keyboard. A field that already holds text is
    /// being EDITED, so the one-shot SHIFT is dropped (it would capitalise mid-word).
    pub fn show_keyboard(&mut self, now_ms: i64) {
        if !self.kb {
            self.kb = true;
            if !self.buffer.is_empty() && !self.caps {
                self.shift = false;
            }
        }
        self.last_input_ms = now_ms;
    }

    /// One key of `#mapkeyboard` (`mapKeyboardType` / `mapKeyType`, `:16-24`, `:159-166`).
    pub fn key(&mut self, row: usize, idx: usize, now_ms: i64) {
        let rows = self.rows();
        let Some(labels) = rows.get(row) else { return };
        let Some(label) = labels.get(idx) else { return };
        self.last_input_ms = now_ms;
        if row + 1 == rows.len() {
            match idx {
                0 => self.layer = !self.layer,
                1 => {
                    // Double-tap SHIFT within 700 ms toggles caps lock (`:35-43`).
                    if self.shift && now_ms - self.last_shift_tap < 700 {
                        self.caps = !self.caps;
                        self.shift = self.caps;
                    } else if self.caps {
                        self.caps = false;
                        self.shift = false;
                    } else {
                        self.shift = !self.shift;
                    }
                    self.last_shift_tap = now_ms;
                }
                2 => self.buffer.push(' '),
                3 => self.buffer.clear(),
                4 => {
                    self.buffer.pop();
                }
                ACTION_HIDE => self.kb = false,
                _ => self.search(now_ms),
            }
            return;
        }
        match label.chars().next() {
            Some('\u{232b}') => {
                self.buffer.pop();
            }
            Some(ch) => self.buffer.push(ch),
            None => {}
        }
        // A one-shot SHIFT lowers itself after the first character (`:20-23`).
        if self.shift && !self.caps {
            self.shift = false;
        }
    }
}
