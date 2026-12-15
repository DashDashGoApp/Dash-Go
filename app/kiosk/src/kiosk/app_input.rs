//! F17 — the POINTER-DRAG seam for the open app: press → move… → release, delivered to the app
//! between the events that already meant something (taps, wheels, keys).
//!
//! The generic half is [`crate::input::drag::Tracker`] (one drag at a time, with the event's own
//! timestamps). This module is the app side: it hands each step to the session and returns the
//! screen rects the app wants repainted, so the frame loop can damage only the new ink.
//!
//! Chalkboard is the first consumer (1.5.26 `mousedown`/`mousemove`/`mouseup` +
//! `touchstart`/`touchmove`/`touchend`, `chalkboard.js:56,57,84-90`): a press inside `.cb-board`
//! opens a stroke, each move past `MIN_SEG` (2.5 px pointer / 0.7 px touch) appends a point and
//! damages the new segment's bbox, and the release simplifies, commits and saves
//! (`chalkboard.js:125-127`). Any later app joins by answering [`Session::pointer_down`].
//!
//! Every coordinate is translated exactly as 1.5.26's `pt()` does (`chalkboard.js:65`): board-local
//! (`clientX - rect.left`) and clamped into `[0, w] × [0, h]` — the stroke model and the save
//! payload are board-local, matching the captured `viewBox 0 0 W H` polylines.
use crate::input::drag::Drag;
use crate::input::xevents::InputEvent;
use crate::kiosk::app_route::Session;
use crate::kiosk::overlay::OverlaySlot;
use crate::render::Replay;

/// One input event through the app's drag seam. `Some(damage)` = the app consumed the event;
/// `damage` is the screen-space damage it wants repainted (empty = nothing moved).
pub fn pointer(ev: &InputEvent, ov: &mut OverlaySlot, app: &mut Option<Session>, rp: &mut Replay) -> Option<Vec<[f64; 4]>> {
    if !matches!(ev, InputEvent::PointerDown { .. } | InputEvent::PointerMove { .. } | InputEvent::PointerUp { .. }
        | InputEvent::TouchBegin { .. } | InputEvent::TouchUpdate { .. } | InputEvent::TouchEnd { .. }) {
        return None;
    }
    let s = app.as_mut()?;
    // The tracker owns the press in flight; an app that does not answer `pointer_down` leaves it
    // inert, so the event falls through to the dashboard exactly as before.
    let step = s.drag.feed(ev)?;
    // FX38: the chalkboard runs on the WALL clock — its strokes persist `createdAt`/`expiresAt`
    // that 1.5.26's `fadePass` reads back; the event's monotonic pump stamp is not an epoch.
    let is_chalk = s.chalk.is_some();
    let wall = move |t: u64| if is_chalk { crate::kiosk::chalk_save::epoch_ms() } else { t as i64 };
    match step {
        Drag::Down { p, t, touch } => {
            let t = wall(t);
            if !pointer_down(s, p, touch, t, rp) { return None }
            ov.open(s.overlay());
            Some(Vec::new())
        }
        Drag::Move { p, t } => {
            let t = wall(t);
            let dmg = pointer_move(s, p, t, rp)?;
            // FX15 (2): a drag step changes the surface's ITEMS, not its identity. `open` would bump
            // the generation and cost the move a WHOLE-FRAME damage; the app reports the pixels it
            // changed (the new segment's bbox) and the frame step flushes the build.
            ov.swap_content(s.overlay());
            Some(vec![dmg])
        }
        Drag::Up { p, t } => {
            let t = wall(t);
            if !pointer_up(s, p, t, rp) { return None }
            // FX38: an in-place swap, like a move. The loop's display-list diff damages exactly the
            // items that changed — the stroke's own segment items and the foot's status run; the
            // board svg is untouched until the pen rests (`Chalk::fold_due`). Re-opening the surface
            // used to cost a whole-panel repaint (~175 ms on the device) on every lift.
            ov.swap_content(s.overlay());
            Some(Vec::new())
        }
    }
}

/// FX15 (2): the frame step's drag FLUSH — the one surface build a burst of moves is worth. True =
/// the surface's items changed in place, so the frame must recompose (its damage is the segment
/// bboxes the moves already reported).
///
/// FX25: the same hook flushes the BODY DRAG (`kiosk::dragscroll`), whose moves only moved
/// `scrollTop` (a Control page, a household app's `#<app>-body`): one build per frame, swapped in
/// place, however many move events the wait batch carried.
pub fn drag_flush(s: &mut Session, ov: &mut OverlaySlot, rp: &mut Replay) -> bool {
    if s.chalk.is_none() { idle(rp) }
    let chalk = s.flush_drag(ov, rp);
    chalk | crate::kiosk::dragscroll::flush(ov, s, rp)
}

/// Press: the app that owns the point starts a gesture. `false` = not ours (the press keeps its
/// ordinary tap meaning).
pub fn pointer_down(s: &mut Session, p: [f64; 2], touch: bool, t: i64, rp: &mut Replay) -> bool {
    if s.chalk.is_some() { return s.chalk_down(p[0], p[1], touch, t, rp) }
    false
}

/// Motion: only a step the app actually appended earns damage.
pub fn pointer_move(s: &mut Session, p: [f64; 2], t: i64, rp: &mut Replay) -> Option<[f64; 4]> {
    if s.chalk.is_some() { return s.chalk_move(p[0], p[1], t, rp) }
    None
}

/// Release: commit + persist. `false` = nothing was in flight.
pub fn pointer_up(s: &mut Session, _p: [f64; 2], _t: i64, rp: &mut Replay) -> bool {
    if s.chalk.is_some() { return s.chalk_up(rp) }
    false
}

/// FX38: the chalkboard's board svg (~7 MB raster on 1920x1080) lives in the svg cache only while
/// the board is open; every other frame puts the default budget back (evicting it). Cheap: a flag.
static SVG_RAISED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Size the svg cache for the open board (one board layer plus the default working set).
pub fn raise_svg_budget(rp: &mut Replay, board_bytes: usize) {
    let want = crate::render::CacheBudgets::default().svg_bytes + board_bytes;
    rp.set_svg_budget(want);
    SVG_RAISED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// No chalkboard on screen: restore the default svg budget once.
pub fn idle(rp: &mut Replay) {
    if SVG_RAISED.swap(false, std::sync::atomic::Ordering::Relaxed) {
        rp.set_svg_budget(crate::render::CacheBudgets::default().svg_bytes);
    }
}
