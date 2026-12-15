//! FX51 — CALENDAR WRITEBACK's writes on the request lane: `calendarWritebackRequest`'s POST
//! (`calendar-writeback.js:38-46`) for the form's Save and the confirm panel's Delete/Skip.
//!
//! 1.5.26's pending paint is the panel itself: the button is `disabled` and the surface stays up
//! (`:152-162`) — nothing else changes on the glass while the request is out. A rejection re-enables
//! the button and appends `calendarWritebackShowError`'s note (`:50-53`) — the error is painted and
//! **every typed field survives**, because the form is only torn down on success. That is the one
//! piece of user data this surface can lose, so the failure arms below never clear `ctx.form`.
use serde_json::Value;

use crate::kiosk::req_lane;
use crate::kiosk::req_lane::Lane;

use super::calwrite_write::Action;

/// One answer off the calendar lane.
pub enum Done {
    /// The form's Save (`:236-240` → `calendarWritebackRequest(f.path(), body)`).
    Save(Result<Value, String>),
    /// The confirm panel's Skip/Delete (`:152-162`).
    Confirm(Result<Value, String>),
}

/// The one surface key: the two surfaces are phases of one calendar interaction, and 1.5.26
/// disables the button while a request is out, so a second submit is a bug rather than a burst.
const KEY: &str = "calendar-writeback";

fn lane() -> std::sync::MutexGuard<'static, Lane<Done>> {
    static LANE: std::sync::OnceLock<std::sync::Mutex<Lane<Done>>> = std::sync::OnceLock::new();
    LANE.get_or_init(|| std::sync::Mutex::new(Lane::new("calwrite"))).lock().unwrap_or_else(|e| e.into_inner())
}

/// Is a write out FOR THIS SURFACE? (The press seam refuses a second one — the `disabled` button.)
/// Keyed by the port the surface dials, so a request left in flight by another stub can never
/// block this one.
pub fn busy(port: u16) -> bool { lane().busy(&req_lane::key(KEY, port)) }

/// The surface went away (closed, dismissed, replaced): every answer still in flight becomes stale,
/// so a late answer can never land on the NEXT popup (`req_lane`'s generation rule).
pub fn bump() { lane().bump() }

/// The form's Save: `send(port, path, body, token)` on the lane, 2xx or the server's `error` line.
pub fn begin_save(port: u16, path: &'static str, body: String, token: String) -> bool {
    lane().submit(req_lane::key(KEY, port), move || Done::Save(super::calwrite_form::send(port, path, &body, &token)))
}

/// The confirm panel's Delete/Skip: `confirm_action` without a PIN (the token is the session's own).
pub fn begin_confirm(port: u16, action: Action, uid: String, source: String, occurrence_ms: i64, token: String) -> bool {
    lane().submit(req_lane::key(KEY, port), move || {
        Done::Confirm(match action {
            Action::Delete => super::calwrite_form::delete(port, &uid, &source, &token),
            Action::Skip => super::calwrite_write::skip(port, &uid, &source, occurrence_ms, &token),
        })
    })
}

/// Fold one answer into the OPEN writeback surface.
///
/// A success closes it (`closeScrim()` after `await calendarWritebackRefresh()`); a rejection
/// re-enables the button and paints 1.5.26's note — `calendarWritebackShowError` on the confirm
/// panel (`calendar-writeback.js:163`), `f.error` on the form — and KEEPS the form and every typed
/// value (`:50-53`, `:236-240`). That is the one piece of user data this surface can lose, so the
/// failure arms never clear `ctx.form`.
pub fn adopt(
    slot: &mut crate::kiosk::overlay::OverlaySlot,
    done: Done,
    base: &crate::render::Scene,
    table: &crate::visual::styles::StyleTable,
    rp: &mut crate::render::Replay,
) -> bool {
    let Some(mut ctx) = super::calwrite_tap::take_ctx() else { return false };
    match done {
        Done::Save(Ok(_)) | Done::Confirm(Ok(_)) => {
            super::calwrite_tap::store_ctx(None);
            slot.close();
            return true;
        }
        Done::Save(Err(m)) => {
            if let Some(f) = ctx.form.as_mut() {
                f.error = Some(m);
            }
        }
        Done::Confirm(Err(m)) => ctx.note = Some(m),
    }
    super::calwrite_tap::present(slot, ctx, base, table, rp);
    true
}

/// The frame thread's adoption: hand the answer to the surface that asked for it. `true` = the
/// picture moved.
pub fn poll(
    slot: &mut crate::kiosk::overlay::OverlaySlot,
    table: Option<&crate::visual::styles::StyleTable>,
    base: &crate::render::Scene,
    rp: &mut crate::render::Replay,
) -> bool {
    let mut moved = false;
    loop {
        // `let … else`: the guard must not outlive this statement (the adopt below re-enters the
        // surface's own state, not the lane).
        let Some(l) = lane().poll() else { break };
        moved = true;
        let Some(table) = table else { continue };
        adopt(slot, l.reply, base, table, rp);
    }
    moved
}

/// Is anything out? (`wait` returns at once when not, so a test's press helper stays instant.)
pub fn has_inflight() -> bool { lane().inflight() > 0 }

/// TEST / one-shot door: block (bounded) for the next answer and fold it. The frame loop never
/// calls this — [`poll`] is its once-per-frame `try_recv`.
pub fn wait(
    ms: u64,
    slot: &mut crate::kiosk::overlay::OverlaySlot,
    table: &crate::visual::styles::StyleTable,
    base: &crate::render::Scene,
    rp: &mut crate::render::Replay,
) -> bool {
    if !has_inflight() {
        return false; // nothing was sent: do not sit out the whole budget
    }
    let Some(l) = lane().wait_for(ms) else { return false };
    adopt(slot, l.reply, base, table, rp);
    true
}
