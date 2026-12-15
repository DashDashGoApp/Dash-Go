//! FX51 — the CHORE WHEEL's write lane: `saveChange`'s POST (`chore-wheel.js:208-213`) and
//! `reloadAfterChoreConflict`'s re-GET (`:24-27`) leave the frame thread here.
//!
//! 1.5.26's pending paint is `setBusy(true)` + `setStatus(label)` — the label whose call site
//! built the write ("Locking assignment…", "Chore added.", "Chore marked done.", …) — with the
//! OPTIMISTIC model already applied locally (`mutate(state.data)` runs before the await). A
//! rejection puts the pre-write model back and paints the server's message
//! (`Could not save …`), which is exactly [`ChoreWheelApp::apply_failed`]. A 409 runs the reload
//! INSIDE the same await (`:210`), so the job does both requests and the frame thread applies one
//! answer — never a second hop.
use serde_json::Value;

use crate::data::chores_mut::{self, SaveErr};
use crate::data::chores_api;
use crate::kiosk::apps::chorewheel::{ChoreWheelApp, Write};
use crate::kiosk::req_lane;

/// One answer off the wheel's lane.
pub enum Reply {
    /// `saveChange`'s POST: the normalized payload, or why it failed. `calendar` = the one write
    /// that posts to another route (`setCalendarOutput`, `:214-218`), whose answer is `{state}`
    /// rather than a whole wheel payload.
    Saved { calendar: bool, result: Result<Value, SaveErr> },
    /// A 409's `reloadAfterChoreConflict()`: the re-GET's own answer (`:24-27`).
    Conflict(Result<Value, String>),
    /// A plain reload (`Effect::Reload` / the error card's Retry).
    Reloaded(Result<Value, String>),
}

/// How many answers the wheel's lane has adopted (the loop gate's witness).
static ADOPTED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// How many answers the lane has adopted, process-wide.
pub fn adopted() -> u32 { ADOPTED.load(std::sync::atomic::Ordering::Relaxed) }

impl ChoreWheelApp {
    fn lane_key(port: u16) -> req_lane::Key { req_lane::key("chore-wheel", port) }

    /// `saveChange`'s POST on the lane, with `setStatus(label)` painted in the same frame.
    pub fn begin_write(&mut self, port: u16, wr: &Write) -> bool {
        if self.pending.is_none() {
            return false; // not a `saveChange` write (nothing to roll back to)
        }
        let (body, path, label) = (wr.body.clone(), wr.path, wr.label.clone());
        let calendar = path != chores_api::PATH;
        if !self.lane.submit(Self::lane_key(port), move || {
            let result = if path == chores_api::PATH {
                chores_mut::http_save_checked(port, &body)
            } else {
                match serde_json::to_vec(&body).map_err(|e| SaveErr::Failed(format!("encode: {e}")))
                    .and_then(|b| crate::data::http::post_json(port, path, &b, 1 << 20).map_err(|e| chores_mut::classify(&e.0)))
                {
                    Ok(raw) => serde_json::from_slice::<Value>(&raw).map_err(|e| SaveErr::Failed(format!("json: {e}"))),
                    Err(e) => Err(e),
                }
            };
            // 409: `reloadAfterChoreConflict()` runs inside the same catch (`:210`).
            match result {
                Err(SaveErr::Conflict) => Reply::Conflict(reload(port)),
                other => Reply::Saved { calendar, result: other },
            }
        }) {
            return false;
        }
        self.status = label;
        true
    }

    /// `reloadAfterChoreConflict`'s fresh GET (`:91-97`), on the lane.
    pub fn begin_reload(&mut self, port: u16) -> bool {
        self.lane.submit(Self::lane_key(port), move || Reply::Reloaded(reload(port)))
    }

    /// The frame thread's adoption. `true` = the picture moved.
    pub fn poll_lane(&mut self, now_ms: i64) -> bool {
        let mut moved = false;
        loop {
            let Some(l) = self.lane.poll() else { break };
            moved = true;
            ADOPTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            match l.reply {
                Reply::Saved { calendar: true, result: Ok(v) } => self.apply_calendar_saved(&v),
                Reply::Saved { calendar: false, result: Ok(v) } => self.apply_saved(&v, now_ms),
                Reply::Saved { result: Err(e), .. } => self.apply_failed(&e),
                Reply::Conflict(r) | Reply::Reloaded(r) => self.apply_conflict(r),
            }
        }
        moved
    }

    /// TEST / one-shot door: block (bounded) for the next answer, fold it, repaint. The frame loop
    /// never calls this — [`Self::poll_lane`] is its once-per-frame `try_recv`.
    pub fn wait_lane(&mut self, ms: u64, now_ms: i64) -> bool {
        let Some(l) = self.lane.wait_for(ms) else { return false };
        match l.reply {
            Reply::Saved { calendar: true, result: Ok(v) } => self.apply_calendar_saved(&v),
            Reply::Saved { calendar: false, result: Ok(v) } => self.apply_saved(&v, now_ms),
            Reply::Saved { result: Err(e), .. } => self.apply_failed(&e),
            Reply::Conflict(r) | Reply::Reloaded(r) => self.apply_conflict(r),
        }
        true
    }
}

/// `GET /api/chore-wheel` (`loadChoreWheel`), the failure line being the reload arm's own words
/// (`reloadError.message||"Could not reload Chore Wheel."`).
fn reload(port: u16) -> Result<Value, String> {
    chores_api::http_load(port)
}
