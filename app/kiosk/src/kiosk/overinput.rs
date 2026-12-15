//! F3g-popscroll — the overlay's WHEEL/ESCAPE seam, split out of `kiosk::overlay` so the slot's
//! file stays under the 400-line guard. `overlay` re-exports both entry points.
//!
//! The BODY DRAG used to live here too. FX8e moved it to [`crate::kiosk::dragscroll`], the ONE
//! finger-drag implementation the popup body shares with the open app's body (`#lists-body`,
//! `#ctrlmain .ctrlpage`): a drag step must be applied through the same code whichever surface owns
//! the port, and the seam applies it BEFORE the release resolves (`input_route::Seam::motion`).
//! What stays here is the WHEEL notch (`scrollTop += ±120`, `overscroll-behavior:contain`) and
//! `Escape` (`#pop` closes on `Escape`), plus the press-time arming of the popup's own drag.

use super::overlay::OverlaySlot;
use crate::input::keys::Key;
use crate::input::scroller::WHEEL_NOTCH_PX;
use crate::input::xevents::InputEvent;
use crate::kiosk::slot::Drag;

/// Arm a body drag at a press the surface already owns (`surfaces::tap`'s inside-panel press).
/// Nothing scrolls until the pointer MOVES; a press that never moves is still the tap it was, so
/// the card trigger and the view toggles keep firing exactly when they did before.
pub fn drag_begin(slot: &mut OverlaySlot, x: f64, y: f64) {
    slot.drag = slot.cur.as_ref().is_some_and(|o| o.in_body(x, y)).then_some(Drag { last_y: y, app: false });
}

/// One input event that is NOT a press (the frame loop's per-event seam; named for the key it
/// originally carried). `Escape` closes an open overlay and is consumed; a wheel notch over
/// `#popbody` scrolls the body and is consumed (`#pop{overscroll-behavior:contain}` — nothing chains
/// to the page behind). Anything else (and any event while closed) is not this module's business.
pub fn on_key(slot: &mut OverlaySlot, ev: &InputEvent) -> bool {
    if let InputEvent::Key { key, .. } = ev {
        if key.key != Key::Escape || !slot.is_open() {
            return false;
        }
        slot.close();
        return true;
    }
    if let InputEvent::Wheel { x, y, up } = ev {
        if !slot.cur.as_ref().is_some_and(|o| o.in_body(*x, *y)) {
            return false;
        }
        let d = if *up { -WHEEL_NOTCH_PX } else { WHEEL_NOTCH_PX } as f32;
        if slot.cur.as_mut().is_some_and(|o| o.scroll_by(d)) {
            slot.generation += 1;
        }
        return true;
    }
    // The popup body's drag: the slot half of `kiosk::dragscroll` (one implementation, shared with
    // the open app's body). `input_route::Seam::motion` also runs it, before the release resolves.
    crate::kiosk::dragscroll::slot_motion(ev, slot)
}
