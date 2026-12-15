//! F12-frame-step — the frame loop's per-frame SCROLL/IDLE plumbing, moved out of `frame.rs`
//! (that file sits at its 400-line cap; this block only edits loop locals).
//!
//! Order matters and is preserved exactly:
//! 1. step the scroll physics only (a drag moves `top` inside `handle`, a fling inside `step`);
//! 2. the idle auto-return pumps, unless the kiosk is suspended (`clearTimers()` on hidden);
//! 3. a region that first appeared at a refresh is adopted BEFORE the tops are read, so its lane
//!    exists from its very first frame;
//! 4. `scrolled` is index-wise (never a zip): a region painted \"never\" is `f64::MAX`, and a shorter
//!    `painted` must not hide that its top is moving;
//! 5. the TODAY button flips at the 8 px home tolerance and damages only its own rect.
use crate::data::idletype::IdleType;
use crate::kiosk::app_route::{self, Session};
use crate::kiosk::idle_return::IdleReturn;
use crate::kiosk::overlay::OverlaySlot;
use crate::kiosk::regions::{self, Region};
use crate::kiosk::snapback;
use crate::render::scene::Scene;
use crate::render::Replay;
use crate::visual::styles::StyleTable;

pub struct Step<'a> {
    pub now: u64,
    pub regs: &'a mut [Region],
    pub scene: &'a Scene,
    pub idle: &'a mut IdleReturn,
    pub cfg: &'a IdleType,
    /// `lifecycle::Lifecycle::suspended()` — a hidden kiosk pauses its idle timers.
    pub suspended: bool,
    pub painted: &'a [f64],
    pub vp: [i32; 2],
    /// The loop's sticky \"the grid is away from home\" flag.
    pub away: &'a mut bool,
    /// The open app (F12/F14) and its slot: the wheel's spin is sampled once per frame here.
    pub app: &'a mut Option<Session>,
    pub ov: &'a mut OverlaySlot,
    pub rp: &'a mut Replay,
    /// The loop's wall clock for the app step (`host.now_ms()` as i64).
    pub now_ms: i64,
    /// FX10: the live style table — the event-map pickup rebuilds its popup with the SAME themes
    /// the press seam uses (no table, no rebuild: the answer waits on the lane).
    pub table: Option<&'a StyleTable>,
}

pub struct StepOut {
    /// Every region's live scroll top, in region order (what the paint phase blits at).
    pub tops: Vec<f64>,
    pub scrolled: bool,
    pub recompose: bool,
    pub damage: Vec<[i32; 4]>,
}

/// The loop's WAKE deadline inputs (moved out of `frame.rs`, which sits at its line cap): every
/// subsystem that can need the loop before the next clock second, exactly as the loop computed it.
pub struct Wake {
    pub now: u64,
    pub next_clock: u64,
    /// `now + FRAME_MS` while a region's scroller is still moving.
    pub moving: Option<u64>,
    /// `now + DATA_POLL_MS` while a fetch is in flight.
    pub fetching: Option<u64>,
    pub msg_due: u64,
    pub alerts: Option<u64>,
    pub anim: Option<i64>,
    pub end: Option<u64>,
    pub suspended: bool,
    pub idle: Option<u64>,
    pub ds: Option<u64>,
    /// `Session::wake_step_ms` — the open app's own sampling cadence (the wheel's spin, F14).
    pub app: Option<u64>,
    /// F21: the open map's idle-close deadline (absolute ms, `MAPFULL_IDLE_MS`).
    pub map: Option<u64>,
    /// FX10: the event-map lane's poll wake (`MAP_POLL_MS` while a worker read is in flight).
    pub mapfetch: Option<u64>,
    /// FX8e: the shared overlay idle-close deadline (absolute ms, `POPUP_IDLE_MS`) — `Some(now)`
    /// while a freshly opened surface still has to be armed (`OverlaySlot::idle_wake`).
    pub surf: Option<u64>,
    /// R1b: the hang beacon's next write (`alive::Alive::next_wake`). The loop must WAKE for it
    /// unconditionally — an idle kiosk with the seconds hidden sleeps a minute otherwise, and the
    /// launcher's watchdog would kill a perfectly healthy screen.
    pub alive: u64,
}

/// The next instant the loop must wake. F14: an open app's spin adds a `now + step` deadline, so
/// the tween is sampled at 30 fps without `frame.rs` growing a line.
pub fn deadline(w: Wake) -> u64 {
    let mut d = w.next_clock;
    if let Some(x) = w.moving { d = d.min(x); }
    if let Some(x) = w.fetching { d = d.min(x); }
    if w.msg_due > 0 { d = d.min(w.msg_due); }
    if let Some(x) = w.alerts { d = d.min(x); }
    if let Some(x) = w.anim { d = d.min(x.max(0) as u64); }
    if let Some(x) = w.end { d = d.min(x); }
    if !w.suspended
        && let Some(x) = w.idle { d = d.min(x); }
    if let Some(x) = w.ds { d = d.min(x); }
    if let Some(step) = w.app { d = d.min(w.now + step); }
    if let Some(x) = w.map { d = d.min(x); }
    if let Some(x) = w.mapfetch { d = d.min(x); }
    if let Some(x) = w.surf { d = d.min(x); }
    // R1b: unconditional — a suspended (screen-asleep) loop still beats, or the launcher's
    // watchdog would read a sleeping display as a hang.
    d = d.min(w.alive);
    d
}

pub fn step(s: Step<'_>) -> StepOut {
    // FX15 (2): a burst of chalkboard drag moves is ONE surface build. The moves appended their
    // points and parked the build (`chalk_route::chalk_move`); it is flushed here, once per frame,
    // and the surface's items are swapped in place — the pixels repainted are the segment bboxes
    // the moves already reported, never the whole frame.
    let mut drag = false;
    if let Some(a) = s.app.as_mut() {
        drag = crate::kiosk::app_input::drag_flush(a, s.ov, s.rp);
    } else {
        crate::kiosk::app_input::idle(s.rp); // FX38: the board svg budget goes back once it closed
    }
    for g in s.regs.iter_mut() {
        if g.scroller.is_moving() {
            g.scroller.step(s.now);
        }
    }
    if !s.suspended {
        s.idle.pump(s.now, s.scene, s.regs, s.cfg);
    }
    s.idle.reconcile(s.scene, s.regs);
    let tops: Vec<f64> = s.regs.iter().map(|g| g.scroller.top()).collect();
    let scrolled = tops.iter().enumerate().any(|(i, t)| (t - s.painted.get(i).copied().unwrap_or(f64::MAX)).abs() > 0.01);
    let mut out = StepOut { tops, scrolled, recompose: drag, damage: Vec::new() };
    // F14: the open app's per-frame step (the Chore Wheel's spin tween). A repaint of the app panel
    // damages the panel rect only.
    // FX8e: the SHARED overlay idle close — 1.5.26's `closeOverlaysForIdle`
    // (`popup-overlays.js:2,20-41`), armed/re-armed by every input (`OverlaySlot::note_input`). The
    // surface's scrim covers the whole viewport, so the whole frame is the damage.
    if s.ov.idle_tick(s.now) {
        *s.app = None; // an app surface that idled out takes its live session with it
        out.recompose = true;
        out.damage.push([0, 0, s.vp[0], s.vp[1]]);
    }
    let panel = s.app.as_ref().and_then(|_| s.ov.active().map(|o| o.rect()));
    if app_route::tick_open(s.ov, s.app, s.now_ms, s.rp) {
        out.recompose = true;
        // An app that just CLOSED its surface took its panel with it (the console's idle close):
        // repaint the whole frame, because the panel's own shadow reached past its box.
        if !s.ov.is_open() {
            out.damage.push([0, 0, s.vp[0], s.vp[1]]);
        } else if let Some(p) = panel {
            // FX26f: `Overlay::rect()` is the panel's `[x, y, w, h]` (`overlay.rs:95-100`) and
            // `regions::rect_damage` takes a canvas rect `[x0, y0, x1, y1]` (`regions.rs:186`) — the
            // two must be converted, never passed through.
            out.damage.extend(regions::rect_damage([p[0] as f32, p[1] as f32, (p[0] + p[2]) as f32, (p[1] + p[3]) as f32], s.vp));
        }
    }
    // FX26a: the console's pressed-clear timer (`touchend` + 120 ms, `control-navigation.js:245-249`).
    // Its deadline is in the loop's wake (`Session::wake_step_ms_at`), so this fires on time; the
    // clear restores the RESTING paint by reverting the recoloured box in place (FX26f: no console
    // build) and damages the pressed box only. The swap keeps the surface's generation — this is the
    // same surface with different pixels, not a new one.
    if let Some(d) = crate::kiosk::control_press::tick(s.app, s.now, s.rp) {
        if let Some(sess) = s.app.as_ref() {
            s.ov.swap_content(sess.overlay()); // the resting items are what the slot paints
        }
        out.recompose = true;
        out.damage.push(d);
    }
    // F20: the radar animation advances on its own cadence; only `#radarstage` is damaged.
    if crate::kiosk::radar_route::tick(s.ov, s.now_ms, s.rp) {
        out.recompose = true;
        if let Some(r) = crate::kiosk::radar_route::stage_rect(s.ov) {
            out.damage.extend(regions::rect_damage([r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32], s.vp));
        }
    }
    // F21: the interactive map's idle close — five minutes without input (`MAPFULL_IDLE_MS`). The
    // surface was full-viewport, so its close repaints the frame (FX109: the old stage read came
    // AFTER the run was dropped and damaged nothing).
    if crate::kiosk::map_route::tick(s.ov, s.now_ms, s.rp) {
        out.recompose = true;
        out.damage.push([0, 0, s.vp[0], s.vp[1]]);
    }
    // FX109: the map lane's answers + the one draw a pan batch owes (`map_route::step`).
    if let Some(rs) = crate::kiosk::map_route::step(s.ov, s.now_ms, s.rp) {
        out.recompose = true;
        for r in rs {
            out.damage.extend(regions::rect_damage([r[0] as f32, r[1] as f32, (r[0] + r[2]) as f32, (r[1] + r[3]) as f32], s.vp));
        }
    }
    // FX10: the event-map worker's answer lands here — the popup is rebuilt in place and BOTH
    // panel footprints are repainted (the map block's height changes between states, so the old
    // panel's pixels must go as well as the new panel's arrive).
    let pop_before = s.ov.active().filter(|o| o.kind() == crate::kiosk::overlay::OverlayKind::EventPopup).map(|o| o.rect());
    if let Some(table) = s.table
        && crate::kiosk::evmap_tap::pickup(s.ov, table, s.scene, s.rp) {
            out.recompose = true;
            for r in pop_before.into_iter().chain(s.ov.active().map(|o| o.rect())) {
                out.damage.extend(regions::rect_damage([r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32], s.vp));
            }
        }
    // FX44 (F12): the message popup's write machine — its lane answer, its `Saving…` line and its
    // one-shot PIN pad. The scrim covers the viewport, so any change repaints the whole frame.
    if let Some(table) = s.table
        && crate::kiosk::msgopts::msgact::step(s.ov, table, s.scene, s.vp, s.rp) {
            out.recompose = true;
            out.damage.push([0, 0, s.vp[0], s.vp[1]]);
        }
    // FX51: the popup lanes' answers (calendar writeback's Save/Delete, the shared small popups'
    // writes) — one drain per frame, exactly like the message popup's above.
    if crate::kiosk::popup_lanes::poll(s.ov, s.table, s.scene, s.rp) {
        out.recompose = true;
        out.damage.push([0, 0, s.vp[0], s.vp[1]]);
    }
    if snapback::set_away(s.away, s.scene, s.regs) {
        out.recompose = true;
        out.damage.extend(snapback::damage(s.scene, s.regs, s.vp)); // clipped to the calendar port
    }
    // FX27: an INTEGER step of the open surface's body scroll is a TEXTURE SHIFT — the frame's own
    // port rows move by dy and only the band that move vacates is rastered. The shift must be
    // decided HERE, before the loop's base paint would overwrite the pixels it moves.
    s.rp.shift = None; // this frame's paint owns the field; a stale arm would mask the wrong rect
    // ON by default (`popscroll::shift_enabled`: only `DASHGO_FX27_OFF=1` / an explicit
    // `DASHGO_FX27_SHIFT=0|off` turns it back into today's full-port repaint). Cheap when there is no
    // step: one scroll-box check per frame, and the pinned-rect scan only runs for a surface that
    // actually has a body scroll.
    if s.ov.is_open() && s.ov.active().and_then(|o| o.scroll()).is_some() && super::popscroll::shift_enabled() {
        let pinned = super::overpaint::pinned_rects(s.scene);
        if let Some(dmg) = super::overpaint::shift_step(s.rp, s.ov, &pinned) {
            out.damage.extend(dmg);
        }
    }
    out
}
