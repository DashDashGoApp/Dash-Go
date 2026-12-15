//! FX8e — ONE finger-drag scroll implementation, shared by the POPUP body and the OPEN APP's body.
//!
//! 1.5.26 leaves the pan to WebKit: every scroll root is `overflow-y:auto` +
//! `touch-action:pan-y`, so a one-finger drag moves `scrollTop` and the browser CANCELS the click
//! the gesture would otherwise deliver. The slots this chunk needs:
//! * the day/event/weather popup body (`day-timeline-popup.css:9-15` `#popbody`, handled by the
//!   slot's own `ScrollBox` — `f3g-popscroll`);
//! * the household apps' `#<app>-body` (`lists-dock.css:82,85`), whose scroll box is
//!   [`crate::kiosk::osk_host::OskHost::scroll`];
//! * the Dashboard Control console's `#ctrlmain .ctrlpage` scroller (`layout.css:62-78`), whose
//!   `scrollTop` is [`crate::kiosk::apps::control::Control::scroll`], clamped by the built page's
//!   `scrollHeight - clientHeight`.
//!
//! Before this chunk the wheel was the only way to scroll any of them (`app_route::Session::wheel`
//! → `host.scroll.scroll_by(±120)`, `overinput::on_key`'s notch): FX8a correctly stopped a >24 px
//! drag from firing a row/card tap, which left the drag doing nothing at all.
//!
//! ## The one implementation
//! [`arm`] runs at the PRESS (from [`crate::kiosk::input_route::Seam::press`], after
//! `OverlaySlot::press_arm` has already armed the popup body), [`motion`] at every move, and the
//! RELEASE is left to the seam's existing `tap.js:110` gate: [`crate::kiosk::slot::OverlaySlot::press_scrolled`]
//! marks the gesture so `press_release` resolves it as a scroll, never a tap. Finger travel is
//! inverted (a drag UP scrolls the content DOWN, exactly as `pan-y` does), both ports clamp
//! (`ScrollBox::set`, the console's `max_scroll`), and `overscroll-behavior:contain` falls out of
//! the arm test: only the port that owned the press is ever scrolled, so nothing chains to the page
//! behind.
//!
//! ## FX25 — a drag is ONE surface build per frame
//! A move used to rebuild the whole body (`Session::scroll_by`) and re-open the slot, so a wait
//! batch that carried N moves (the loop being slower than the panel's move rate) paid N console
//! builds before it presented once. [`motion`] now applies the step to the body's `scrollTop` only
//! ([`Session::scroll_apply`], incremental and in order, so clamping lands where it always did) and
//! parks the build ([`OverlaySlot::drag_park`]); the frame step's flush ([`flush`], reached through
//! `app_input::drag_flush`) runs the one rebuild and swaps the surface's items in place. This is the
//! chalkboard's FX15 shape, applied to the port instead of the board.
//!
//! ## Ordering (`input_route::Seam::motion`), and why it is that order
//! 1. `app_route::on_input` — `Escape`, then the app's WHEEL notch;
//! 2. `frame_events::app_pointer` — an app that DRAWS under the finger (the chalkboard stroke
//!    opens on `touchstart`, `chalkboard.js:56-57`);
//! 3. **this module** — the body drag, before the release resolves, or `press_release` would
//!    resolve a stale `scrollTop` and fire a card/row tap;
//! 4. the release of the armed press (`surfaces::tap_app`);
//! 5. `overlay::on_key` — `Escape` and the popup body's WHEEL notch.
use crate::input::xevents::InputEvent;
use crate::kiosk::app_route::Session;
use crate::kiosk::overlay::OverlaySlot;
use crate::render::Replay;

/// The PRESS seam: does the open app's body own a drag at `(x, y)`? The popup body is armed by
/// `OverlaySlot::press_arm` already, so that arm wins.
pub fn arm(ov: &mut OverlaySlot, app: Option<&Session>, x: f64, y: f64) {
    if ov.drag_armed() {
        return;
    }
    if app.is_some_and(|s| s.scroll_port(x, y)) {
        ov.drag_arm_app(y);
    }
}

/// The SLOT half: the popup body's own drag (`#popbody`). Also what `overlay::on_key` calls, so the
/// older direct seam (`tests/popup_scroll.rs`, `tests/popup_weather_scroll.rs`) keeps its meaning:
/// a move scrolls the body, a release while a drag is armed is consumed without scrolling (the
/// release itself is resolved by `OverlaySlot::press_release` in the loop).
pub fn slot_motion(ev: &InputEvent, ov: &mut OverlaySlot) -> bool {
    if ov.drag_is_app() {
        return false; // the app body owns this gesture (its release must reach `press_release`)
    }
    let y = match ev {
        InputEvent::PointerMove { y, .. } | InputEvent::TouchUpdate { y, .. } => *y,
        InputEvent::PointerUp { .. } | InputEvent::TouchEnd { .. } => return ov.drag_armed(),
        _ => return false,
    };
    let Some((dy, _)) = ov.drag_step(y) else { return false };
    ov.scroll_by(dy); // bumps the stamp + `press_scrolled` when the picture moved
    true
}

/// One event that is NOT a press. `true` = consumed by the drag in flight (a move that scrolled,
/// or a move that clamped: either way the gesture belongs to the port and nothing else may act).
pub fn motion(ev: &InputEvent, ov: &mut OverlaySlot, app: &mut Option<Session>, _rp: &mut Replay) -> bool {
    // Only MOVES are the drag's: the RELEASE belongs to `OverlaySlot::press_release` (`tap.js:110`'s
    // `validRelease`/`scrolledSinceDown` gate), whichever port the drag panned.
    if !matches!(ev, InputEvent::PointerMove { .. } | InputEvent::TouchUpdate { .. }) {
        return false;
    }
    if ov.drag_is_app() {
        let (InputEvent::PointerMove { y, .. } | InputEvent::TouchUpdate { y, .. }) = ev else { return false };
        let Some((dy, _)) = ov.drag_step(*y) else { return false };
        // FX25: apply the step to the SCROLL STATE only and PARK the surface build — [`flush`]
        // runs it once for the whole wait batch (the chalkboard's FX15 shape). The steps are applied
        // INCREMENTALLY, exactly as the per-event path did, so a drag that clamps at either end
        // lands on the same offset (and therefore paints the same frame) as before.
        if app.as_mut().is_some_and(|s| s.scroll_apply(dy)) {
            ov.drag_park();
        }
        ov.press_scrolled();
        return true;
    }
    slot_motion(ev, ov)
}

/// FX25: the frame step's DRAG FLUSH — the ONE surface build a wait batch of body-drag moves is
/// worth. The moves already moved `scrollTop` in order ([`motion`]); this rebuilds the surface at
/// the final offset and swaps its items IN PLACE, so the slot's generation never moves (a drag step
/// is not a new surface) and the frame repaints only what changed. True = the loop must recompose.
pub fn flush(ov: &mut OverlaySlot, s: &mut Session, rp: &mut Replay) -> bool {
    if !ov.drag_take() {
        return false;
    }
    s.rebuild(rp);
    let o = s.overlay();
    ov.swap_content(o);
    true
}

impl Session {
    /// The body port a press at `(x, y)` may pan, when there is anything to scroll in it.
    pub fn scroll_port(&self, x: f64, y: f64) -> bool {
        if self.control.is_some() {
            let Some(cb) = self.control_build.as_ref() else { return false };
            if cb.max_scroll() <= 0.5 {
                return false;
            }
            let p = cb.page;
            if x < p[0] || x >= p[0] + p[2] || y < p[1] || y >= p[1] + p[3] {
                return false;
            }
            // `#osk{position:fixed;z-index:10020}` sits OVER the page: a press on a cap is the
            // keyboard's, and must not pan the page under it.
            return !cb.hits.iter().rev().find(|h| h.within(x, y)).is_some_and(|h| h.tag == "osk:panel" || h.tag.starts_with("osk:key:"));
        }
        // `#lists-body`/`#grocery-body` — the shell's body port. While the keyboard is up its panel
        // covers the port's lower band (`--osk-h`), and a drag there belongs to `#osk`.
        if self.host.osk_top().is_some_and(|t| y >= t) {
            return false;
        }
        self.host.scroll.max() > 0.5 && self.host.scroll.hits(x, y)
    }

    /// `scrollTop += d` on the body — the console's page or the shell's body port — clamped to
    /// `scrollHeight - clientHeight`. True when the picture moved (the session rebuilt).
    pub fn scroll_by(&mut self, d: f32, rp: &mut Replay) -> bool {
        if !self.scroll_apply(d) {
            return false;
        }
        self.rebuild(rp);
        true
    }

    /// FX25: the STATE half of [`Self::scroll_by`] — move `scrollTop` and say whether it moved, with
    /// no surface build. A drag step calls this one per event and parks ONE build for the frame
    /// (`kiosk::dragscroll::motion` → `flush`); every other caller (the wheel notch, a test seek)
    /// still takes the build through [`Self::scroll_by`].
    pub fn scroll_apply(&mut self, d: f32) -> bool {
        if self.control.is_some() {
            let max = self.control_build.as_ref().map(|b| b.max_scroll()).unwrap_or(0.0) as f32;
            let Some(c) = self.control.as_mut() else { return false };
            let next = ((c.scroll as f32) + d).clamp(0.0, max);
            if (next - c.scroll as f32).abs() < 0.01 {
                return false;
            }
            c.scroll = next as f64;
            return true;
        }
        self.host.scroll.scroll_by(d)
    }
}
