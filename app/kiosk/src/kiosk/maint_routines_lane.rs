//! FX51 — the MAINTENANCE and ROUTINES write lanes: `mutate(path,payload,message)` and the day
//! read leave the frame thread here.
//!
//! 1.5.26 (`maintenance.js:43-48`, `routines.js:26`):
//! `if(state.busy)return; state.busy=true; setStatus("Saving…"); try{ accept(await request(…));
//! state.form=null; state.confirm=null; setStatus(message); render(); }
//! catch(error){ setStatus(error.message||"Could not save …"); render(); }`
//! — the pending paint is `Saving…` with the form still up, and a rejection paints the server's own
//! line and leaves every typed field alone (`accept` only runs on a 2xx).
//!
//! One surface key per app: `state.busy` refuses a second write while one is out, exactly as the
//! JS guard does (a refusal is not a queue).
use serde_json::Value;

use crate::data::{maint_api, routines_api};
use crate::kiosk::apps::maint::MaintApp;
use crate::kiosk::apps::routines::RoutinesApp;
use crate::kiosk::req_lane;

/// `setStatus("Saving…")` (`maintenance.js:44`, `routines.js:26`).
pub const SAVING: &str = "Saving\u{2026}";
/// The two catches' fallbacks (`maintenance.js:46`, `routines.js:26`).
pub const MAINT_FAILED: &str = "Could not save maintenance task.";
pub const ROUTINES_FAILED: &str = "Could not save Routines.";

/// One answer off the maintenance lane.
pub enum MaintReply {
    Write(Result<Value, String>),
}

/// One answer off the routines lane.
pub enum RoutReply {
    /// A day change's `GET /api/routines/day` (`routines.js:24`).
    Day(String, Result<Value, String>),
    /// `mutate`'s POST (`:26`).
    Write(Result<Value, String>),
}

/// How many answers each lane has adopted (the loop gates' witnesses).
static MAINT_ADOPTED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static ROUT_ADOPTED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Maintenance answers adopted, process-wide.
pub fn maint_adopted() -> u32 { MAINT_ADOPTED.load(std::sync::atomic::Ordering::Relaxed) }

/// Routines answers adopted, process-wide.
pub fn routines_adopted() -> u32 { ROUT_ADOPTED.load(std::sync::atomic::Ordering::Relaxed) }

impl MaintApp {
    fn lane_key(port: u16) -> req_lane::Key { req_lane::key("maintenance", port) }

    /// `mutate(path,payload,message)`: `Saving…` now, the POST on the lane.
    pub fn begin_write(&mut self, port: u16, path: &str, body: &Value) -> bool {
        if self.busy {
            return false; // `if(state.busy)return`
        }
        let (p, b) = (path.to_string(), body.clone());
        if !self.lane.submit(Self::lane_key(port), move || MaintReply::Write(maint_api::post_reason(port, &p, &b))) {
            return false;
        }
        self.busy = true;
        self.status = SAVING.to_string();
        true
    }

    /// The frame thread's adoption. `true` = the picture moved.
    pub fn poll_lane(&mut self) -> bool {
        let mut moved = false;
        loop {
            let Some(l) = self.lane.poll() else { break };
            moved = true;
            MAINT_ADOPTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.busy = false;
            match l.reply {
                MaintReply::Write(Ok(v)) => {
                    self.accept(Some(v));
                }
                MaintReply::Write(Err(e)) => self.status = line(&e, MAINT_FAILED),
            }
        }
        moved
    }

    /// TEST / one-shot door (the loop never waits).
    pub fn wait_lane(&mut self, ms: u64) -> bool {
        let Some(l) = self.lane.wait_for(ms) else { return false };
        self.busy = false;
        match l.reply {
            MaintReply::Write(Ok(v)) => {
                self.accept(Some(v));
            }
            MaintReply::Write(Err(e)) => self.status = line(&e, MAINT_FAILED),
        }
        true
    }
}

impl RoutinesApp {
    fn lane_key(port: u16) -> req_lane::Key { req_lane::key("routines", port) }

    /// Is a write out (`state.busy`)?
    pub fn busy(&self) -> bool { self.lane.inflight() > 0 }

    /// `mutate(path,payload,message)`: `Saving…` now, the POST on the lane.
    pub fn begin_write(&mut self, port: u16, path: &str, body: &Value) -> bool {
        if self.busy() {
            return false;
        }
        let (p, b) = (path.to_string(), body.clone());
        if !self.lane.submit(Self::lane_key(port), move || RoutReply::Write(routines_api::post_reason(port, &p, &b))) {
            return false;
        }
        self.status = SAVING.to_string();
        true
    }

    /// A day change's read (`load()`'s second await, `routines.js:24`).
    pub fn begin_day(&mut self, port: u16, date: &str) -> bool {
        let d = date.to_string();
        self.lane.submit(Self::lane_key(port), move || RoutReply::Day(d.clone(), routines_api::load_day_reason(port, &d)))
    }

    /// The frame thread's adoption. `true` = the picture moved.
    pub fn poll_lane(&mut self) -> bool {
        let mut moved = false;
        loop {
            let Some(l) = self.lane.poll() else { break };
            moved = true;
            ROUT_ADOPTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.adopt(l.reply);
        }
        moved
    }

    /// TEST / one-shot door (the loop never waits).
    pub fn wait_lane(&mut self, ms: u64) -> bool {
        let Some(l) = self.lane.wait_for(ms) else { return false };
        self.adopt(l.reply);
        true
    }

    fn adopt(&mut self, reply: RoutReply) {
        match reply {
            RoutReply::Day(_, Ok(v)) => {
                self.accept_day(Some(v));
            }
            RoutReply::Day(_, Err(e)) => self.status = line(&e, ROUTINES_FAILED),
            RoutReply::Write(Ok(v)) => {
                self.accept(Some(v));
            }
            RoutReply::Write(Err(e)) => self.status = line(&e, ROUTINES_FAILED),
        }
    }
}

/// The server's line, else the catch's fallback (`error.message||"…"`).
fn line(e: &str, fallback: &str) -> String {
    if e.is_empty() { fallback.to_string() } else { e.to_string() }
}
