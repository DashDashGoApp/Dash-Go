//! The open app's FRAME-LOOP seams (input, SSE refresh, per-frame tick) and the shell read-back
//! helpers, moved verbatim out of `app_route.rs` for line headroom. `app_route` re-exports every
//! item, so callers keep using `app_route::on_input` etc.

use std::sync::Arc;

use crate::kiosk::app_route::Session;
use crate::render::scene::Item;
use crate::render::Replay;

/// One INPUT EVENT for an open app: `Escape` (keyboard first, then the compose prompt) and a
/// wheel notch over the body. Returns true when the app consumed it; the slot is repainted here.
pub fn on_input(ev: &crate::input::xevents::InputEvent, ov: &mut crate::kiosk::overlay::OverlaySlot, app: &mut Option<Session>, rp: &mut Replay) -> bool {
    let Some(s) = app.as_mut() else { return false };
    let done = match ev {
        crate::input::xevents::InputEvent::Key { .. } => s.escape(rp),
        crate::input::xevents::InputEvent::Wheel { x, y, up } => s.wheel(*x, *y, *up, rp),
        _ => false,
    };
    if done {
        // An Escape that CLOSED the app ends the SURFACE (`closeCtrl`, `control-lifecycle.js:70`):
        // re-opening the slot there paints a dead console that answers every press `Act::None`.
        if s.control.as_ref().is_some_and(|c| c.closed) {
            ov.close();
            *app = None;
        } else {
            ov.open(s.overlay());
        }
    }
    done
}

/// The SSE `todo`/`sync.state` burst for an open app: reload the list, repaint only when it moved
/// (`lists-actions.js:258-270`). The frame loop calls this from its dock-refetch branch.
pub fn refresh_open(ov: &mut crate::kiosk::overlay::OverlaySlot, app: &mut Option<Session>, rp: &mut Replay) -> bool {
    let Some(a) = app.as_mut() else { return false };
    if a.refresh(rp) {
        ov.open(a.overlay());
        return true;
    }
    false
}

/// The painted box of the shell's close control: the first item whose owner key ends with
/// `>button#<id>[0]`, as a screen-space `[x, y, w, h]`.
pub fn close_box(items: &[Arc<Item>], close_id: &str) -> Option<[f64; 4]> {
    let want = format!("#{close_id}[0]");
    items.iter().find_map(|it| {
        let o = it.owner.as_deref()?;
        if !o.ends_with(&want) {
            return None;
        }
        let [x0, y0, x1, y1] = it.bbox;
        let r = [x0 as f64, y0 as f64, (x1 - x0) as f64, (y1 - y0) as f64];
        (r[2] > 0.0 && r[3] > 0.0).then_some(r)
    })
}

/// `todayKey()` (`chore-wheel-core.js`): the host zone's local `YYYY-MM-DD`. The live loop owns
/// the pinned epoch; this seam reads the same wall clock through the system zone.
pub fn today_key() -> String {
    let z = crate::time::tz::Zone::load_default();
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    let l = z.local(ms);
    format!("{:04}-{:02}-{:02}", l.year, l.month, l.day)
}

/// The frame loop's per-frame app step (the spin tween): ticks the open app and repaints the slot
/// when the picture moved. Called from `frame_step::step`, so `frame.rs` gains no line.
pub fn tick_open(ov: &mut crate::kiosk::overlay::OverlaySlot, app: &mut Option<Session>, now_ms: i64, rp: &mut Replay) -> bool {
    let Some(s) = app.as_mut() else { return false };
    let t = s.clock(now_ms); // the console's own (wall) clock — see `Session::clock`
    let moved = s.tick(t, rp);
    if !moved {
        return false;
    }
    // A tick that CLOSED the app ends the SURFACE. The Control console's 3-minute idle close is
    // exactly that (`tick_control`: true = close, `POPUP_IDLE_MS`/`armOverlayAutoClose`,
    // `popup-overlays.js:33-40`): re-opening the slot there left a painted console whose every
    // press answered `Act::None` (`apps/control.rs` bails on `closed`).
    if s.control.as_ref().is_some_and(|c| c.closed) {
        ov.close();
        *app = None;
        return true;
    }
    ov.open(s.overlay());
    true
}
