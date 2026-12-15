//! F19 — the one-overlay-at-a-time SLOT, moved VERBATIM out of `kiosk::overlay` for the crate's
//! 400-line guard (the F19 above-layer needed room there). `overlay` re-exports
//! [`OverlaySlot`], so every caller keeps its `overlay::OverlaySlot` path. The only change from
//! the moved text is the F19 [`OverlaySlot::above`] layer: the z-220 OAuth display QR overlay
//! paints ABOVE the slot's surface, so it is one item list the composer appends last.
use std::sync::Arc;

use crate::render::Item;

use super::overlay::Overlay;

/// A press the open surface OWNS, in flight until its release. 1.5.26 fires every bound control on
/// the RELEASE (`tap.js:251` `onPointerUp`/`onTouchEnd` → `validRelease` at `:110`), so a press can
/// only arm; the release decides whether it was a tap (`moveTol` 24 px, `holdMax`, and no scroll
/// since the press — `scrolledSinceDown`, `:95`).
#[derive(Clone, Copy, Debug)]
pub struct Press {
    /// The press point (screen px) — the surface it landed in is the surface it belongs to.
    pub x: f64,
    pub y: f64,
    /// Monotonic ms of the press (`holdMax`).
    pub t: u64,
    /// The body scrolled during the gesture ⇒ the release is a scroll, never a tap.
    pub scrolled: bool,
}

/// `POPUP_IDLE_MS` (`popup-overlays.js:2`) — 1.5.26's SHARED overlay idle window. `armOverlayAutoClose`
/// arms it when a surface opens and `noteOverlayInput` re-arms it on every
/// `pointerdown`/`mousedown`/`touchstart`/`wheel`/`keydown` on the document (capture phase,
/// `:37-41`), then `closeOverlaysForIdle` (`:20-30`) closes whatever the overlay list holds. A long
/// scrolling read therefore keeps the surface up; without the re-arm it closed under the finger.
pub const POPUP_IDLE_MS: u64 = 3 * 60 * 1000;

/// The shared idle timer's state: `Fresh` = a surface that idles was just opened and the clock has
/// not been read yet (the loop's next frame arms it), `At(t)` = armed for monotonic ms `t`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Idle {
    Fresh,
    At(u64),
}

/// A finger DRAG in flight over a scroll port ([`crate::kiosk::dragscroll`]): the last y the drag
/// was stepped to, and WHOSE port it pans — the slot's own surface body (`#popbody`) or the open
/// app's body (`#lists-body`, `#ctrlmain .ctrlpage`).
#[derive(Clone, Copy, Debug)]
pub struct Drag {
    pub last_y: f64,
    pub app: bool,
}

/// The one-overlay-at-a-time slot. Opening replaces whatever it held; the loop keeps this struct
/// for the whole run and only ever asks `compose_over` to fold it in.
#[derive(Default)]
pub struct OverlaySlot {
    pub(super) cur: Option<Overlay>,
    /// Bumped on every open, close and VIEW SWITCH. The frame compares [`OverlaySlot::stamp`]
    /// before and after an input batch: any change means the presented frame must recompose
    /// (`frame.rs`), which is what makes a view-toggle tap visible.
    pub(super) generation: u64,
    /// The drag in flight, when it began inside a scroll port (screen px, see [`Drag`]).
    pub(super) drag: Option<Drag>,
    /// The press the open surface owns, until its release (see [`Press`]).
    pub(super) press: Option<Press>,
    pub radar: Option<crate::kiosk::radar_route::Run>, // F20: live radar (frame pool + timeline)
    /// F19: the item list painted over even an open surface — the OAuth display QR overlay
    /// (`#oauthdisplay`, `z-index:220` — above `#pop` 110 and `#applauncher` 120). `None` paints
    /// nothing, so a device with no armed display composes exactly the pre-F19 frame.
    pub(super) above: Option<Vec<Arc<Item>>>,
    /// The shared 3-minute idle timer (`POPUP_IDLE_MS`), `None` while closed or when the surface
    /// carries its own timer (the interactive map, the radar, the chalkboard, the Control console).
    pub(super) idle: Option<Idle>,
    /// FX25: a body-drag step moved `scrollTop` but PARKED its surface build — the frame step's
    /// flush ([`crate::kiosk::dragscroll::flush`]) runs it once per presented frame, however many
    /// move events the wait batch carried (the chalkboard's FX15 shape, `apps::chalk::drag_due`).
    pub(super) drag_due: bool,
    /// FX45: the touch id that owns the armed press/drag (`None` = a mouse press, or nothing armed).
    pub(super) touch: Option<u32>,
}

impl OverlaySlot {
    pub fn new() -> OverlaySlot {
        OverlaySlot { cur: None, generation: 0, drag: None, press: None, radar: None, above: None, idle: None, drag_due: false, touch: None }
    }

    /// Present `o`. A surface that CHANGES (a different kind, or the first one) arms the shared
    /// idle timer from scratch; re-opening the SAME surface — what an app does on every rebuild
    /// (`Session::scroll_by`, a tap, an SSE refresh) — keeps the deadline it already has, so a live
    /// app cannot re-arm its own idle close by repainting.
    pub fn open(&mut self, o: Overlay) {
        let same = self.cur.as_ref().is_some_and(|c| c.kind() == o.kind());
        if !same {
            self.idle = o.idles().then_some(Idle::Fresh);
        }
        self.cur = Some(o);
        self.generation += 1;
    }

    /// FX15 (2): re-mount the OPEN surface's items IN PLACE — the surface is the same one (same
    /// kind, same panel, same hit table), only its display list moved (a live chalk stroke). The
    /// GENERATION is deliberately untouched: [`stamp`](Self::stamp) is what the frame loop turns
    /// into a whole-frame damage, and a stroke must repaint its own segment bbox only. The caller
    /// owns that damage (and the recompose) — `chalk_route::flush_drag` + the frame step.
    pub fn swap_content(&mut self, o: Overlay) {
        if self.cur.is_none() {
            self.open(o);
            return;
        }
        self.cur = Some(o);
    }

    pub fn close(&mut self) {
        if self.cur.take().is_some() {
            self.generation += 1;
        }
        self.idle = None;
        self.radar = None; // F20: dismissing the surface frees the radar frame pool
        self.drag_due = false; // FX25: nothing left to flush for a surface that is gone
    }

    /// `noteOverlayInput` (`popup-overlays.js:37-41`): every press, drag step, wheel and key on the
    /// document re-arms the shared idle timer while a surface that idles is up. `now` is the loop's
    /// MONOTONIC clock, the same one every other native timer counts.
    pub fn note_input(&mut self, now: u64) {
        if self.idle.is_some() {
            self.idle = Some(Idle::At(now + POPUP_IDLE_MS));
        }
    }

    /// The loop's wake deadline for the shared idle timer (absolute monotonic ms): `Some(now)` while
    /// the timer is `Fresh`, so the very next frame arms it.
    pub fn idle_wake(&self, now: u64) -> Option<u64> {
        match self.idle {
            Some(Idle::Fresh) => Some(now),
            Some(Idle::At(t)) => Some(t),
            None => None,
        }
    }

    /// One per-frame step: arm a `Fresh` timer, or CLOSE the surface when the deadline passed.
    /// True = the surface was closed (`closeOverlaysForIdle`, `:20-30`).
    pub fn idle_tick(&mut self, now: u64) -> bool {
        match self.idle {
            Some(Idle::Fresh) => {
                self.idle = Some(Idle::At(now + POPUP_IDLE_MS));
                false
            }
            Some(Idle::At(t)) if now >= t => {
                self.close();
                true
            }
            _ => false,
        }
    }

    pub fn is_open(&self) -> bool {
        self.cur.is_some()
    }

    /// `(is anything open, generation)` — a value that CHANGES whenever the presented surface
    /// (or the open view within it) changes, and only then.
    pub fn stamp(&self) -> (bool, u64) {
        (self.cur.is_some(), self.generation)
    }

    /// F19: set (or clear) the layer painted above the slot's surface. Bumps the generation when
    /// the list CHANGED, so the frame loop recomposes on a raise/dismiss and only then.
    pub fn set_above(&mut self, items: Option<Vec<Arc<Item>>>) {
        let same = match (&self.above, &items) {
            (Some(a), Some(b)) => a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.hash == y.hash),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.above = items;
            self.generation += 1;
        }
    }

    /// F19: the layer painted over the slot's surface (empty when nothing is above).
    pub fn above(&self) -> &[Arc<Item>] {
        self.above.as_deref().unwrap_or(&[])
    }

    pub fn active(&self) -> Option<&Overlay> {
        self.cur.as_ref()
    }

    /// F23-3: the node the open surface MOVED out of the dashboard, read off its own display list
    /// — the fit dock sheet paints the moved source under `sheet::source_key(kind)`, so the items say
    /// which node is no longer in the sidebar (no second copy of the dock state to desync).
    pub fn moved(&self) -> Option<crate::scene_build::fitdocksheet::Moved> {
        use crate::scene_build::fitdocksheet::{Kind, source_key};
        let o = self.cur.as_ref()?;
        [Kind::Forecast, Kind::Weather, Kind::Agenda].into_iter()
            .find(|k| o.items().iter().any(|it| it.owner.as_deref().is_some_and(|w| w.starts_with(&source_key(*k)))))
            .map(Kind::moved)
    }

    /// `scrollTop += d` on the open surface's body (a wheel notch, or a test/operator seek).
    /// True when the picture moved; the stamp changes so the loop recomposes.
    pub fn scroll_by(&mut self, d: f32) -> bool {
        if self.cur.as_mut().is_some_and(|o| o.scroll_by(d)) {
            self.generation += 1;
            self.press_scrolled();
            return true;
        }
        false
    }

    /// ARM the press the open surface owns (`tap.js:117-124` `onPointerDown`): record the point and
    /// the body-drag origin. Nothing acts here — 1.5.26 fires on the release.
    pub fn press_arm(&mut self, x: f64, y: f64, t: u64) {
        let in_body = self.cur.as_ref().is_some_and(|o| o.in_body(x, y));
        self.press = Some(Press { x, y, t, scrolled: false });
        self.drag = in_body.then_some(Drag { last_y: y, app: false });
    }

    /// Arm the drag on the OPEN APP's body port instead of the slot's own (`kiosk::dragscroll`,
    /// which owns the geometry test). Only a press the app body holds gets here.
    pub fn drag_arm_app(&mut self, y: f64) {
        self.drag = Some(Drag { last_y: y, app: true });
    }

    /// Is a drag in flight?
    pub fn drag_armed(&self) -> bool {
        self.drag.is_some()
    }

    /// Is the drag in flight panning the OPEN APP's body rather than the slot's own surface?
    pub fn drag_is_app(&self) -> bool {
        self.drag.is_some_and(|d| d.app)
    }

    /// One drag step to `y`: the scroll delta the panned port must apply (finger travel
    /// inverted — dragging UP scrolls the content DOWN, as WebKit's `pan-y` does) and whose port it
    /// is. `None` = no drag in flight (the event is not this seam's).
    pub fn drag_step(&mut self, y: f64) -> Option<(f32, bool)> {
        let d = self.drag.as_mut()?;
        let dy = (d.last_y - y) as f32;
        d.last_y = y;
        Some((dy, d.app))
    }

    /// The body moved under the finger: `scrolledSinceDown()` (`tap.js:95`) — a release after this
    /// is a scroll, never a tap.
    pub fn press_scrolled(&mut self) {
        if let Some(p) = self.press.as_mut() {
            p.scrolled = true;
        }
    }

    /// FX25: a drag step applied its delta to the body's `scrollTop` and PARKED the surface build.
    /// The frame step flushes it once ([`crate::kiosk::dragscroll::flush`]), so a wait batch of N
    /// moves costs ONE console rebuild instead of N — which is what the owner felt as lag while
    /// dragging a Control page.
    pub fn drag_park(&mut self) {
        self.drag_due = true;
    }

    /// Take the parked flag: `true` = a drag moved the body since the last flush.
    pub fn drag_take(&mut self) -> bool {
        std::mem::take(&mut self.drag_due)
    }

    /// The release resolves the armed press: `Some(release point)` ⇒ it was a TAP (travel within
    /// `moveTol`, inside `holdMax`, nothing scrolled) and the caller fires it; `None` ⇒ it was not.
    /// Either way the gesture ends here.
    pub fn press_release(&mut self, x: f64, y: f64, t: u64) -> Option<[f64; 2]> {
        let p = self.press.take()?;
        self.drag = None;
        self.touch = None;
        let travel = ((x - p.x).powi(2) + (y - p.y).powi(2)).sqrt();
        let held = t.saturating_sub(p.t) as f64;
        let tap = !p.scrolled && travel <= crate::input::tap::MOVE_TOL_PX && held <= crate::input::tap::HOLD_MAX_MS;
        tap.then_some([x, y])
    }

    /// Drop the gesture without firing anything (a surface change, a consumed press).
    pub fn press_clear(&mut self) {
        self.press = None;
        self.drag = None;
        self.touch = None;
    }

    /// FX45: is `ev` a touch from a DIFFERENT finger than the one that owns the armed press/drag?
    /// 1.5.26's `tap.js` tracks one pointer: a second finger landing, moving or lifting while a press
    /// is armed must neither pan the body nor fire the first finger's tap at its own release point
    /// (`input/drag.rs::Tracker` already applies the same rule to app drags). A first `TouchBegin`
    /// claims ownership for the press it is about to arm.
    pub fn foreign_touch(&mut self, ev: &crate::input::xevents::InputEvent) -> bool {
        use crate::input::xevents::InputEvent as E;
        let armed = self.press.is_some() || self.drag.is_some();
        match *ev {
            E::TouchBegin { id, t_ms, .. } => {
                if armed && self.touch.is_some_and(|t| t != id) {
                    // A lost TouchEnd must not lock the surface: an owner silent for 2 s gives way.
                    let stale = self.press.is_some_and(|p| t_ms > p.t + 2_000);
                    if !stale { return true }
                    self.press = None;
                    self.drag = None;
                }
                self.touch = Some(id);
                false
            }
            E::TouchUpdate { id, .. } | E::TouchEnd { id, .. } => armed && self.touch.is_some_and(|t| t != id),
            _ => false,
        }
    }

    /// The press in flight, if any (the frame loop's seepage gate reads nothing else).
    pub fn press(&self) -> Option<Press> {
        self.press
    }
}
