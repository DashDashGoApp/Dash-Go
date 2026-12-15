//! F21 — the interactive map's LIVE half: open → geocode → OSM grid → pan/zoom → search → idle
//! close, with the tile pool bounded and the only per-gesture damage being the map viewport.
//!
//! 1.5.26 (D17 owner decision) opened `#mapfull` from the event popup's `.locbtn`
//! (`event-popup.js:39-42` `openInteractiveMap(ev.location)`), geocoded it through
//! `/api/event-map?q=` (`map-interactive.js:141`), and after
//! `MAPFULL_IDLE_MS = 5*60000` without input closed it (`:3`, `:45-49`). Every decision below is
//! the ported state machine in `layout::map_state` — this module only supplies the pixels, the
//! HTTP and the input:
//! * the search field is a BUFFER (`#mapsearch.value`, `mapKeyType` :159-166); only Search /
//!   Enter commits it (`runInteractiveMapSearch`, `:157-160`);
//! * `mapResolveQuery` bails under 3 characters (`:139`) and on any failed read keeps the current
//!   centre silently (`:155`);
//! * a fresh query resets zoom to 15 and the centre to the unresolved 0,0 form
//!   (`setInteractiveMapQuery`, `:144-152`) — the SAME 0,0 the Google embed painted, so an
//!   unresolvable place shows the world's origin rather than a stale centre;
//! * every zoom change / recentre reloads the frame in 1.5.26 (`mapUpdateFrame`), which is why the
//!   native pan resets on them: the embed had no carried pan either.
//!
//! RAM: the decoded-tile pool holds at most [`POOL_LIMIT`] tiles, LRU. A decoded OSM tile is
//! 256×256×4 B = 256 KiB, so the pool's hard bound is 54 × 256 KiB = **13.5 MiB** (plus the two
//! pixmaps on screen) — the docked-keyboard stage's 45-tile worst case plus one entering column.
//!
//! FX109 (device report: "very slow, most buttons don't work"):
//! * every press on the surface used to reach [`pointer`] FIRST (`input_route` step 1 feeds the
//!   open app's drag seam), which fed it to the PAN tracker — so the release of a press on Close,
//!   a preset, ± or a key was swallowed as the end of a pan and no button ever fired. Only
//!   [`press_stage`] opens a pan now; [`pointer`] ignores presses;
//! * reads run on `kiosk::map_lane` (no HTTP or PNG decode on the loop), a pan batch is ONE draw
//!   per frame ([`step`]), and a refused tile waits `RETRY_MS` instead of being re-read per draw;
//! * the keyboard is docked when the surface opens on a query; the search field raises it.
use std::collections::HashSet;
use std::sync::Mutex;

use crate::data::map as data;
use crate::input::drag::Drag;
use crate::input::xevents::InputEvent;
use crate::layout::map_state::MAP_ZOOM_PRESETS;
use crate::layout::map_tiles;
use crate::render::Replay;
use crate::scene_build::map::{self as paint, MapHit, MapPaint};

use super::map_lane::{self as lane, Job};
use super::overlay::{Overlay, OverlayKind, OverlaySlot};

pub use super::map_run::{Run, IDLE_MS, MIN_QUERY, POOL_LIMIT, RETRY_MS, TILE_MAX_ZOOM};

/// The one open map. `evmap_tap`'s `ARMED` is the precedent: a process-global the tap seam reads,
/// so the slot keeps holding only the painted surface and no other module grows a field for it.
fn store() -> std::sync::MutexGuard<'static, Option<Run>> {
    static RUN: Mutex<Option<Run>> = Mutex::new(None);
    RUN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Paint `run` into `slot` and remember the slot generation it belongs to. Never reads: a tile
/// the pool lacks is submitted to the lane and its slot stays background until it lands.
fn draw(run: &mut Run, slot: &mut OverlaySlot, rp: &mut Replay) {
    run.dirty = false;
    let g = paint::geom_kb(run.vp, run.kb);
    run.stage = g.stage;
    let (lat, lon) = run.centre();
    let z = run.zoom();
    run.pan = map_tiles::clamp_pan(lat, lon, z, g.stage, run.pan);
    let notice = run.notice();
    let mut tiles = Vec::new();
    let mut stand_ins = Vec::new();
    let mut origin = (0.0, 0.0);
    if notice.is_none() {
        let (mut slots, o) = map_tiles::view(lat, lon, z, g.stage, run.pan);
        origin = o;
        run.keep_only(&slots.iter().map(|s| (s.z, s.x, s.y)).collect::<HashSet<_>>());
        // Centre-out, so the first tiles to land are the ones the eye is on.
        let (cx, cy) = (g.stage[0] + g.stage[2] / 2.0, g.stage[1] + g.stage[3] / 2.0);
        let d = |s: &map_tiles::Slot| (s.rect[0] + 128.0 - cx).powi(2) + (s.rect[1] + 128.0 - cy).powi(2);
        slots.sort_by(|a, b| d(a).total_cmp(&d(b)));
        let port = data::port();
        for s in slots {
            match run.tile(port, s.z, s.x, s.y) {
                Some(px) => tiles.push((s, px)),
                None => {
                    let r = [s.rect[0].round(), s.rect[1].round(), s.rect[2], s.rect[3]];
                    stand_ins.extend(run.stand_in(s.z, s.x, s.y, r).into_iter().map(|(img_r, px)| (img_r, r, px)));
                }
            }
        }
    }
    let marker = (notice.is_none() && run.resolved()).then(|| map_tiles::screen_of(lat, lon, z, origin, g.stage, 18.0));
    let rows = if run.kb { run.rows() } else { Vec::new() };
    let title = if run.state.query.is_empty() { "Map" } else { "OpenStreetMap" };
    let query = run.buffer.clone();
    let p = MapPaint { vp: run.vp, title, query: &query, zoom: z, tiles, marker, rows, has_base: run.has_base(), shifted: run.shift || run.caps, keyboard: run.kb, notice: notice.as_deref(), stand_ins };
    let built = paint::build(&p, rp);
    run.hits = built.hits;
    run.stage = built.stage;
    let panel = [0.0, 0.0, run.vp.0, run.vp.1];
    // The map carries its own idle close (`MAPFULL_IDLE_MS`, `map-interactive.js:3`), which
    // `noteOverlayInput` routes to FIRST (`popup-overlays.js:38-39`): never the shared 3-minute one.
    slot.open(Overlay::new(OverlayKind::App, built.items, panel).with_dismiss(Some(built.close)).without_idle_close());
    run.generation = slot.stamp().1;
}

/// `openInteractiveMap(q)` (`:101-115`): gate, reset the keyboard state, geocode, arm the idle
/// timer. False = the surface is off (`showInteractiveMaps`) or the viewport is unusable.
/// FX109: the surface paints at once ("Finding …") and the geocode lands through the lane.
pub fn open_at(slot: &mut OverlaySlot, vp: (f64, f64), query: &str, now_ms: i64, rp: &mut Replay) -> bool {
    if !data::enabled() || vp.0 < 2.0 || vp.1 < 2.0 {
        return false;
    }
    lane::reset();
    let mut run = Run::new(vp, query, now_ms);
    let q = query.trim();
    if q.chars().count() >= MIN_QUERY && data::port().is_some() {
        run.geo = Some(run.state.seq);
        lane::submit(Job::Geo { seq: run.state.seq, q: q.to_string() });
    }
    draw(&mut run, slot, rp);
    *store() = Some(run);
    true
}

/// `openInteractiveMap` with the default 0-port wrapper (tests wire the port themselves).
pub fn open(slot: &mut OverlaySlot, vp: (f64, f64), query: &str, rp: &mut Replay) -> bool {
    open_at(slot, vp, query, 0, rp)
}

/// A press inside the open map. False = not the map's (no run, or the surface was replaced).
pub fn tap(slot: &mut OverlaySlot, x: f64, y: f64, now_ms: i64, rp: &mut Replay) -> bool {
    let mut guard = store();
    let Some(run) = guard.as_mut() else { return false };
    if !slot.is_open() || slot.stamp().1 != run.generation {
        *guard = None;
        return false;
    }
    // Reverse paint order: the tools/keyboard sit ABOVE the iframe (`#maptools{z-index:3}`), so the
    // LATER box wins a press that both it and the full-stage hit cover.
    let hit = run.hits.iter().rev().find(|(_, r)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]).map(|(h, r)| (*h, *r));
    run.clock = run.clock.max(now_ms);
    let Some((hit, rect)) = hit else {
        // A press in the panel but on nothing this surface owns: consumed, as `#mapfull` is.
        run.last_input_ms = now_ms;
        return true;
    };
    match hit {
        MapHit::Close => {
            run.tracker.cancel();
            slot.close();
            *guard = None;
            lane::reset();
            return true;
        }
        MapHit::Field => run.show_keyboard(now_ms),
        MapHit::Search => run.search(now_ms),
        MapHit::Stage => {
            // Open the PAN with the generic tracker: the press is the Down step.
            run.tracker.cancel();
            run.tracker.feed(&InputEvent::PointerDown { button: 1, x, y, t_ms: now_ms as u64 });
            run.pan_origin = run.pan;
            run.last_input_ms = now_ms;
            return true; // a press alone changes no pixel: the moves draw (one per frame)
        }
        MapHit::Preset(i) => {
            if let Some((_, z, _)) = MAP_ZOOM_PRESETS.get(i) {
                run.set_zoom(*z, now_ms);
            }
        }
        MapHit::ZoomIn => run.zoom_by(1.0, now_ms),
        MapHit::ZoomOut => run.zoom_by(-1.0, now_ms),
        MapHit::Center => run.recenter(now_ms),
        MapHit::Key(ri, ki) => run.key(ri, ki, now_ms),
    }
    let _ = rect;
    draw(run, slot, rp);
    true
}

/// The map's STAGE press: the pan tracker arms on the PRESS (the 1.5.26 surface is a live map
/// whose drag begins under the finger, `map-interactive.js`'s iframe), so this is the one press
/// this surface still acts on before a release. False = the press is not the stage's (a toolbar
/// key, a preset, the search field or Close — all of those are release-based like every `bindTap`).
pub fn press_stage(ev: &InputEvent, slot: &mut OverlaySlot, x: f64, y: f64, now_ms: i64, rp: &mut Replay) -> bool {
    let Some(run) = store().as_ref().map(|r| (r.generation, r.hits.clone())) else { return false };
    if !slot.is_open() || slot.stamp().1 != run.0 {
        return false;
    }
    let hit = run.1.iter().rev().find(|(_, r)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]).map(|(h, _)| *h);
    if hit != Some(MapHit::Stage) {
        return false;
    }
    if !tap(slot, x, y, now_ms, rp) {
        return false;
    }
    // `tap` seeds the pan with a synthetic POINTER press; on a touch panel the moves arrive as
    // `TouchUpdate`/`TouchEnd`, which the tracker only accepts for the kind that OPENED the drag
    // (`input::drag`: a touch sequence tracks its own id). Re-seed it with the event that really
    // pressed, so the pan follows the finger.
    let mut guard = store();
    if let Some(run) = guard.as_mut() {
        run.tracker.cancel();
        run.tracker.feed(ev);
        run.pan_origin = run.pan;
    }
    true
}

/// The one MOVE/UP event while the map is open: the pan. `Some(damage)` = consumed, with the stage as
/// the only damaged rect (a pan never touches the bar, the tools or the keyboard).
///
/// FX109: a PRESS is never this seam's — `input_route` offers every press here first, and feeding
/// it to the tracker opened a phantom pan whose release swallowed every button's tap. Only
/// [`press_stage`] opens a pan. A move only moves the pan and marks the run dirty: [`step`] draws
/// once per frame however many moves the wait batch carried.
pub fn pointer(ev: &InputEvent, slot: &mut OverlaySlot, rp: &mut Replay) -> Option<Vec<[f64; 4]>> {
    if matches!(ev, InputEvent::PointerDown { .. } | InputEvent::TouchBegin { .. }) {
        return None;
    }
    let mut guard = store();
    let run = guard.as_mut()?;
    if !slot.is_open() || slot.stamp().1 != run.generation {
        *guard = None;
        return None;
    }
    let step = run.tracker.feed(ev)?;
    match step {
        Drag::Down { .. } => return None,
        Drag::Move { p, t } => {
            // The tracker reports absolute points; the pan is the travel since the press opened
            // the gesture, added to the pan the frame reload started from.
            let down = run.tracker.down_at();
            let origin = run.pan_origin;
            run.pan = (origin.0 + (p[0] - down[0]), origin.1 + (p[1] - down[1]));
            run.last_input_ms = t as i64;
            run.dirty = true;
        }
        Drag::Up { t, .. } => {
            run.pan_origin = run.pan;
            run.last_input_ms = t as i64;
        }
    }
    let _ = rp;
    Some(vec![run.stage])
}

/// FX109: the frame step's map work — take the lane's answers (tiles, the geocode), retry refused
/// tiles whose wait is over, and run the ONE draw a dirty run owes. `Some(damage)` = repainted.
pub fn step(slot: &mut OverlaySlot, now_ms: i64, rp: &mut Replay) -> Option<Vec<[f64; 4]>> {
    let mut guard = store();
    let run = guard.as_mut()?;
    if !slot.is_open() || slot.stamp().1 != run.generation {
        *guard = None;
        lane::reset();
        return None;
    }
    run.clock = run.clock.max(now_ms);
    let before = run.stage;
    let mut full = false;
    for d in lane::take() {
        let geo = matches!(d, lane::Done::Geo { .. });
        if run.apply(d) {
            run.dirty = true;
            full |= geo;
        }
    }
    if run.retry_at().is_some_and(|t| t <= run.clock) {
        run.dirty = true;
    }
    if !run.dirty {
        return None;
    }
    draw(run, slot, rp);
    // FX109b: no forced rect — the frame's content diff (FX22) damages exactly the items that
    // changed (one landed tile = one 256 px box), where `[before, stage]` repainted the whole stage
    // for every tile that landed.
    let _ = (before, full);
    Some(Vec::new())
}

/// One frame: the idle close (`armMapFullAutoClose`, `:45-49`). True = the picture changed (the
/// caller damages the stage, or the whole panel when the surface closed).
pub fn tick(slot: &mut OverlaySlot, now_ms: i64, rp: &mut Replay) -> bool {
    let mut guard = store();
    let Some(run) = guard.as_mut() else { return false };
    if !slot.is_open() || slot.stamp().1 != run.generation {
        *guard = None;
        return false;
    }
    if now_ms - run.last_input_ms < IDLE_MS {
        return false;
    }
    run.tracker.cancel();
    slot.close();
    *guard = None;
    lane::reset();
    let _ = rp;
    true
}

/// The next instant the loop must wake: the idle close, a refused tile's retry, and (FX109) a 50 ms
/// backstop poll while the lane has reads out — `evmap_wake` normally wakes the loop sooner.
pub fn wake_at(now: u64) -> Option<u64> {
    let guard = store();
    let run = guard.as_ref()?;
    let mut at = (run.last_input_ms + IDLE_MS).max(0) as u64;
    if let Some(r) = run.retry_at() {
        at = at.min(r.max(0) as u64);
    }
    if lane::active() {
        at = at.min(now + 50);
    }
    Some(at)
}

/// Tests and operators: wait (bounded) until the lane is idle, then run the frame step's map work.
pub fn settle(slot: &mut OverlaySlot, now_ms: i64, rp: &mut Replay) {
    for _ in 0..500 {
        let _ = step(slot, now_ms, rp);
        if !lane::active() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    let _ = step(slot, now_ms, rp);
}

/// Is the keyboard up? (`None` = the surface is closed.)
pub fn keyboard_up() -> Option<bool> {
    store().as_ref().map(|r| r.kb)
}

/// The live render zoom (`None` = the surface is closed).
pub fn live_zoom() -> Option<i64> {
    store().as_ref().map(|r| r.zoom())
}

/// The map viewport while the surface is open — the ONLY rect a pan/frame step may damage.
pub fn stage_rect() -> Option<[f64; 4]> {
    let guard = store();
    let run = guard.as_ref()?;
    Some(run.stage).filter(|s| s[2] > 0.0 && s[3] > 0.0)
}

/// The screen box the painted surface gives one hit (tests and operators read it instead of
/// re-deriving the layout) — the `evmap_tap::rect` convention.
pub fn hit_rect(h: MapHit) -> Option<[f64; 4]> {
    let guard = store();
    let run = guard.as_ref()?;
    run.hits.iter().find(|(x, _)| *x == h).map(|(_, r)| *r)
}

/// The live centre the grid is drawn from (`None` = the surface is closed).
pub fn live_centre() -> Option<(f64, f64)> {
    store().as_ref().map(|r| r.centre())
}

/// The live PAN offset (px, relative to the centre) — what a drag on the stage moves.
pub fn live_pan() -> Option<(f64, f64)> {
    store().as_ref().map(|r| r.pan)
}

/// `#mapsearch.value` (the live buffer the keys edit).
pub fn buffer_text() -> Option<String> {
    store().as_ref().map(|r| r.buffer.clone())
}

/// Set `#mapsearch.value` without typing it (an operator paste; the gate uses it to drive Search).
pub fn set_buffer_text(s: &str) {
    if let Some(run) = store().as_mut() {
        run.buffer = s.to_string();
    }
}

/// The decoded-tile pool's occupancy (tests assert the LRU bound).
pub fn pool_len() -> usize {
    store().as_ref().map(|r| r.tiles.len()).unwrap_or(0)
}

/// The tile request lines issued since the surface opened.
pub fn requests() -> Vec<String> {
    store().as_ref().map(|r| r.requests.clone()).unwrap_or_default()
}

/// Drop the run (a test or a hard reset; `closeInteractiveMap` frees the pool with the surface).
pub fn clear() {
    *store() = None;
    lane::reset();
}
