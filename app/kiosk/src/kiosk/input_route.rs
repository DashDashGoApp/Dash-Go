//! FX8a — the frame loop's INPUT SEAM: WHO owns a press, and what a release may still do.
//!
//! 1.5.26 is RELEASE-based everywhere a surface is involved. `tap.js` binds no control on
//! `pointerdown` (`:117-124` only records `downAt/downX/downY` and the scroll origin); the tap
//! commits in `onPointerUp`/`onTouchEnd` (`:251` call sites, handlers at `:125-172`) and only when
//! `validRelease` (`:110`: inside `holdMax` and within `moveTol`, default 24 px, floor 4, `:54`)
//! holds AND `scrolledSinceDown()` (`:95`, >2 px) is false. The day popup's cards open from a
//! delegated `click` (`day-popup.js:167-172`) on a `#popbody{touch-action:pan-y}`
//! (`day-timeline-popup.css:9-15`), which WebKit cancels as soon as the touch scrolled; the scrim
//! closes on `click` (`popup-overlays.js:191`) and `#popclose` is a `bindTap` (`:190`).
//!
//! The kiosk's loop used to run its whole press seam ON THE PRESS: `surfaces::tap_app` fired the
//! day-popup card trigger, the dock acted, and then nothing could start a drag — so a chalkboard
//! stroke never opened and a timeline drag "clicked an item". [`Seam::press`] therefore only ARMS
//! while a surface is open; [`Seam::motion`] resolves the release through the same
//! [`surfaces::tap_app`] seam, so every existing seam test keeps its meaning.
//!
//! What still acts on the PRESS is exactly what 1.5.26 does on `touchstart`/`mousedown`:
//! * the chalkboard's board (`chalkboard.js:56-57` `touchstart`/`mousedown` → `down()`) — an app
//!   whose `pointer_down` accepts the point gets it BEFORE any tap;
//! * the interactive map's stage (a live map's drag begins under the finger) — [`map_route::press_stage`].
//!
//! Nothing behind an OPEN surface sees pointer input at all: 1.5.26's `#scrim` covers the page, so
//! the dashboard's action table and scroll regions are unreachable while one is up.
//!
//! FX8e adds two things to this seam:
//! * a press inside a SCROLL PORT (`#popbody`, the open app's `#<app>-body`, the console's
//!   `#ctrlmain .ctrlpage`) also arms a PAN — `kiosk::dragscroll`, the one finger-drag
//!   implementation the popup and the app bodies share — and every move is applied to it BEFORE the
//!   release resolves here, so the release sees `press_scrolled` and never fires a tap;
//! * every event that reaches the seam while a surface is open re-arms its shared idle close
//!   (`OverlaySlot::note_input`, 1.5.26's `noteOverlayInput`), so a long drag-scroll cannot let the
//!   surface close under the finger.
use crate::data::DashboardData;
use crate::input::xevents::InputEvent;
use crate::kiosk::app_route::{self, Session};
use crate::kiosk::overlay::{self, OverlaySlot};
use crate::kiosk::surfaces;
use crate::render::{Replay, Scene};
use crate::time::tz::Zone;
use crate::visual::styles::StyleTable;

use super::dock;
use super::dragscroll;
use super::fgeom::{is_end, point};
use super::frame_events;
use super::map_route;

/// What the seam did with one event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Took {
    /// Not the seam's (no surface wanted it): the dashboard path continues.
    Nothing,
    /// Consumed — the loop skips every other handler for this event.
    Consumed,
    /// Consumed, and the surface asked for a FULL rebuild (an expanded dock re-lays the grid).
    Redraw,
}

impl Took {
    /// The loop's `continue`: was it consumed at all?
    pub fn took(self) -> bool {
        self != Took::Nothing
    }

    /// Does the frame have to take the full-repaint path?
    pub fn redraw(self) -> bool {
        self == Took::Redraw
    }
}

/// The loop's per-event seam, borrowed for the length of one event: the surface slot, the live app
/// session, the dashboard data (the dock's own row), the painted scene the hit tests read, and the
/// replay the rebuilt surfaces paint through.
pub struct Seam<'a> {
    pub ov: &'a mut OverlaySlot,
    pub app: &'a mut Option<Session>,
    pub d: &'a mut DashboardData,
    pub scene: &'a Scene,
    pub zone: &'a Zone,
    pub table: Option<&'a StyleTable>,
    pub vp: (f64, f64),
    pub rp: &'a mut Replay,
    pub port: Option<u16>,
}

impl Seam<'_> {
    /// One INPUT EVENT with a point in it — the press seam AND the release that resolves it.
    ///
    /// FX40: the dashboard dock is bound on the RELEASE, exactly like every other 1.5.26 surface
    /// (`tap.js:110-172` `validRelease`: ≤24 px travel, <1200 ms hold, nothing scrolled since the
    /// press). So this seam does two jobs for a closed slot: a PRESS on the dock only ARMS (the
    /// slot's own press machine records the point), and the matching END resolves the armed action
    /// and fires it. Nothing paints on the press; the release's own rebuild paints the optimistic
    /// state, so the frame is presented before the write's answer can arrive.
    ///
    /// The dock's write lane is also drained here, BEFORE this press's optimistic flip can build on
    /// it: an answer that landed since the last frame is folded into the summary first, so a second
    /// tap can never be overwritten by the first tap's answer.
    pub fn press(&mut self, ev: &InputEvent, x: f64, y: f64, now: u64, damage: &mut Vec<[i32; 4]>) -> Took {
        let docked = !self.ov.is_open() && dock::adopt(self.d);
        let took = self.route(ev, x, y, now, damage);
        // An adopted answer IS a change to the dock row: the caller must take the full-rebuild path
        // even when this event resolved nothing of its own.
        if docked { Took::Redraw } else { took }
    }

    /// The event's own routing (unchanged for presses; FX40 adds the dock's release resolution).
    fn route(&mut self, ev: &InputEvent, x: f64, y: f64, now: u64, damage: &mut Vec<[i32; 4]>) -> Took {
        // FX40: the release of a press the DOCK armed. Resolved at the PRESS point (1.5.26 binds the
        // control on the element the finger went down on), gated by the slot's own `press_release`
        // (`MOVE_TOL_PX` 24, `HOLD_MAX_MS` 1200 — `tap.js:54,110`), and it never falls through: a
        // drag that ends off the row is a cancel, not a tap.
        if is_end(ev) && !self.ov.is_open() {
            let Some(p0) = self.ov.press() else { return Took::Nothing };
            let Some([rx, ry]) = self.ov.press_release(x, y, now) else { return Took::Consumed };
            let act = dock::hit(&self.scene.items, p0.x, p0.y, self.d.dock_ui.expanded);
            if act == dock::Act::None || !dock::visible(self.d) {
                return Took::Consumed;
            }
            let (port, vp) = (self.port, self.vp);
            if dock::release(self.d, act, rx, ry, port, vp, self.rp, self.app, self.ov, now as i64) {
                return Took::Redraw;
            }
            return Took::Consumed;
        }
        if !matches!(ev, InputEvent::PointerDown { .. } | InputEvent::TouchBegin { .. }) {
            return Took::Nothing;
        }
        if self.ov.is_open() {
            if self.ov.foreign_touch(ev) { return Took::Consumed } // FX45: one finger owns a surface gesture
            self.ov.note_input(now); // `noteOverlayInput`: this press re-arms the idle close
            // FX84: and so does the OPEN APP's own idle timer (the console's 3-minute one):
            // `popup-overlays.js:38-41` arms on ANY `pointerdown`/`touchstart` in the document,
            // including presses that land on the keyboard's background or the page's padding.
            if let Some(s) = self.app.as_mut() {
                s.note_input(s.clock(now as i64));
            }
            // 1. An app that DRAWS under the finger: `touchstart`/`mousedown` on the board opens the
            //    stroke (`chalkboard.js:56-57,84-88`), so it must see the press before any tap.
            if frame_events::app_pointer(ev, self.ov, self.app, self.rp, damage, [self.vp.0 as i32, self.vp.1 as i32]) {
                self.ov.press_clear();
                return Took::Consumed;
            }
            // 2. The live map's stage: the pan tracker arms on the press (`map_route::tap`).
            if map_route::press_stage(ev, self.ov, x, y, now as i64, self.rp) {
                self.ov.press_clear();
                return Took::Consumed;
            }
            // 3. Everything else only ARMS — the release decides (`tap.js:251`). The slot arms its
            //    own `#popbody` drag; `dragscroll` adds the OPEN APP's body port when the press
            //    lands in one, so a finger drag pans whichever scroller owns the point.
            self.ov.press_arm(x, y, now);
            dragscroll::arm(self.ov, self.app.as_ref(), x, y);
            // FX26a: a press on a console CONTROL paints it pressed NOW — `:active`/`.tapdown` ->
            // `--ctrl-accent-bg-strong` (`css/control/consistency.css:20-30`, set on `touchstart` by
            // `control-navigation.js:246`). The release still owns the tap; the damage is that box.
            if let Some(d) = super::control_press::press(self.app, x, y) {
                damage.push(d);
                if let Some(s) = self.app.as_ref() {
                    self.ov.open(s.overlay()); // the recoloured items are what the slot paints
                }
            }
            return Took::Consumed;
        }
        let (profile, theme) = (self.d.settings.profile.clone(), self.d.theme.clone());
        let clock24 = self.d.settings.clock24; // Q15: the radar stamp's hour format
        let (table, scene, zone, vp, port) = (self.table, self.scene, self.zone, self.vp, self.port);
        // FX40: the in-flow dock ARMS its press (the release above fires it) — nothing acts here.
        if dock::arm(self.d, scene, x, y) {
            self.ov.press_arm(x, y, now);
            return Took::Consumed;
        }
        if surfaces::tap_app(self.ov, x, y, zone, table, scene, vp, &profile, &theme, clock24, self.rp, self.app, port, now) {
            return Took::Consumed;
        }
        Took::Nothing
    }

    /// One event that is NOT a press while a surface is open. `true` = consumed.
    ///
    /// Order (FX8e documents why the drag comes before the release): the app's own seams
    /// (Escape/wheel), an app that draws under the finger, the BODY DRAG (`dragscroll`), the release
    /// of an armed press (which fires the tap through [`surfaces::tap_app`]), the slot's Escape /
    /// wheel, and finally "nothing behind an open surface" — 1.5.26's `#scrim` makes the page below
    /// unreachable, so a stray move/release/wheel can never scroll or tap the dashboard.
    pub fn motion(&mut self, ev: &InputEvent, now: u64, damage: &mut Vec<[i32; 4]>) -> bool {
        if !self.ov.is_open() {
            return false;
        }
        if self.ov.foreign_touch(ev) { return true } // FX45: a second finger neither pans nor taps
        self.ov.note_input(now); // every move/wheel/key re-arms the idle close (`:37-41`)
        // FX84: the same rule for the open app's own timer (`noteOverlayInput` is armed on
        // `pointerdown`/`touchstart`/`wheel`/`keydown`, not on releases — which is why the app
        // clock is the `control_route` wall clock, exactly like `tick_open`'s).
        if let Some(s) = self.app.as_mut() {
            s.note_input(s.clock(now as i64));
        }
        // FX26a: the RELEASE arms the console's 120 ms pressed-clear (`touchend`'s
        // `setTimeout(…,120)`, `control-navigation.js:245-249`) whether or not a tap fires — a drag
        // that scrolls the page instead of tapping still clears. The clear itself is a wake deadline
        // (`Session::wake_step_ms_at`), never a timer that waits for the loop to notice.
        if is_end(ev) {
            super::control_press::release(self.app, now);
        }
        if app_route::on_input(ev, self.ov, self.app, self.rp) {
            return true;
        }
        if frame_events::app_pointer(ev, self.ov, self.app, self.rp, damage, [self.vp.0 as i32, self.vp.1 as i32]) {
            return true;
        }
        // The drag step, BEFORE the release resolves: it marks the press scrolled, so the release is
        // a scroll and never a tap of the row/card under the finger.
        if dragscroll::motion(ev, self.ov, self.app, self.rp) {
            return true;
        }
        // The release of an ARMED press: 1.5.26 commits the tap here (`tap.js:125-172`), at the
        // release point, and only inside `moveTol`/`holdMax` without a scroll since the press.
        if let (Some((x, y)), true) = (point(ev), is_end(ev))
            && let Some([tx, ty]) = self.ov.press_release(x, y, now) {
                // The press never reached the app's tracker (it was armed instead): close it, so a
                // later press is not answered "a drag is already open".
                if let Some(s) = self.app.as_mut() {
                    s.drag.cancel();
                }
                let (profile, theme) = (self.d.settings.profile.clone(), self.d.theme.clone());
                let clock24 = self.d.settings.clock24; // Q15: the radar stamp's hour format
                let (table, scene, zone, vp, port) = (self.table, self.scene, self.zone, self.vp, self.port);
                // F23-3: a release inside the FIT DOCK SHEET is that sheet's own row handler first
                // (the moved section is live, not a copy — the same owner tokens, the same popup).
                if !super::sheet_route::rows(self.ov, tx, ty, scene, self.d, zone, table, self.rp) {
                    surfaces::tap_app(self.ov, tx, ty, zone, table, scene, vp, &profile, &theme, clock24, self.rp, self.app, port, now);
                }
                self.ov.press_clear(); // `tap_app`'s `drag_begin` re-armed the body drag
                return true;
            }
        if overlay::on_key(self.ov, ev) {
            return true;
        }
        true
    }
}
