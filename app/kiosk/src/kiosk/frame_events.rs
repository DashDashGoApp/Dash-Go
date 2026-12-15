//! F17 — the frame loop's per-event blocks that do not belong in `frame.rs` (which sits at its
//! 400-line cap). Two of them:
//!
//! * [`app_pointer`] — the pointer-drag seam ([`crate::kiosk::app_input`]) reduced to the loop's
//!   own currency: `true` = the open app consumed the event (skip the tap/scroll machinery) plus the
//!   screen damage rects the app asked for, so a live chalk stroke repaints ONLY its new segment's
//!   bbox.
//! * [`adopt_listsync`] — T6-C7's debounced dock refetch, MOVED verbatim out of the loop (the loop's
//!   `if let Some(s) = &listsync { … }` block) so the drag hook above costs no line budget.
use crate::data::DashboardData;
use crate::input::xevents::InputEvent;
use crate::kiosk::app_route::Session;
use crate::kiosk::listsync::ListSync;
use crate::kiosk::overlay::OverlaySlot;
use crate::kiosk::regions;
use crate::render::Replay;

/// One event for the open app's drag seam. Returns `true` when the app consumed it; any damage the
/// app reported is appended to the frame's damage list.
pub fn app_pointer(ev: &InputEvent, ov: &mut OverlaySlot, app: &mut Option<Session>, rp: &mut Replay,
                   damage: &mut Vec<[i32; 4]>, vp: [i32; 2]) -> bool {
    // F21: the open map's PAN runs on the same tracker; its damage is the map viewport only.
    if let Some(rects) = crate::kiosk::map_route::pointer(ev, ov, rp) {
        // FX109: the map reports `[x, y, w, h]`; `rect_damage` takes `[x0, y0, x1, y1]` (FX26f's
        // rule) — passed through, the stage's bottom `y` px were never repainted by a pan.
        for rc in rects {
            let r = [rc[0] as f32, rc[1] as f32, (rc[0] + rc[2]) as f32, (rc[1] + rc[3]) as f32];
            if let Some(d) = regions::rect_damage(r, vp) { damage.push(d) }
        }
        return true;
    }
    let Some(rects) = crate::kiosk::app_input::pointer(ev, ov, app, rp) else { return false };
    for rc in rects {
        let r = [rc[0] as f32, rc[1] as f32, rc[2] as f32, rc[3] as f32];
        if let Some(d) = regions::rect_damage(r, vp) { damage.push(d) }
    }
    true
}

/// T6-C7 + FX44: the frame's ONE adoption hook for the dock — a debounced `/api/todo/stream`
/// refetch (the SSE thread owns the HTTP) and the dock's own WRITE lane.
///
/// FX40 wired the check-off's answer to be adopted on the next PRESS (`Seam::press` drains the
/// lane), so a lone tap on a dock row painted the optimistic flip and then kept it until the user
/// pressed something else — the row showed a status the server had already refused or confirmed
/// differently. 1.5.26's `dashboardListsDockPatchTask` awaits its own summary (`lists-dock.js:255-259`)
/// and paints it, with no further input. Adopting here, once per frame, is that behaviour: `true` =
/// the frame must take the full-repaint path. `|`, not `||`: both sources must be drained even when
/// the first one changed the frame.
pub fn adopt_frame(sync: &Option<ListSync>, data: &mut DashboardData, ov: &mut OverlaySlot,
                   app: &mut Option<Session>, rp: &mut Replay) -> bool {
    adopt_listsync(sync, data, ov, app, rp) | crate::kiosk::dock::adopt(data)
}

/// T6-C7: adopt a debounced dock refetch (never blocks; the SSE thread owns the HTTP) and repaint
/// when the summary CHANGED. `true` = the frame must take the full-repaint path.
pub fn adopt_listsync(sync: &Option<ListSync>, data: &mut DashboardData, ov: &mut OverlaySlot,
                      app: &mut Option<Session>, rp: &mut Replay) -> bool {
    let Some(s) = sync.as_ref() else { return false };
    let Some(d) = s.poll() else { return false };
    if d.raw == data.todo_dock.raw { return false }
    data.todo_dock = d;
    crate::kiosk::app_route::refresh_open(ov, app, rp); // F12: the open app's list
    true
}
