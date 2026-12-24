//! F22m — the System page's UPDATE PROGRESS POLL: 1.5.26 polls `/api/update/progress` while an
//! update job runs and the Update card is on screen (`control-updates.js:168-194`).
//!
//! Quoted, line by line:
//! * `CTRL_UPDATE_POLL_DELAY=1500` (`:6`) — the cadence while the job reports `active`.
//! * `CTRL_UPDATE_POLL_RETRY_DELAY=2200` (`:7`) — the cadence after an unreadable/absent answer
//!   (`ctrlUpdateShowPollError`, `:185-189`).
//! * `scheduleCtrlUpdatePoll(350)` (`:262`) — the FIRST poll is 350 ms after `POST /api/update`,
//!   so the card picks the job up while the service is still starting; the card's own build
//!   schedules 1500 (`:302`, `if(built.progress.active)scheduleCtrlUpdatePoll()`).
//! * `ctrlUpdatePollCanRun` (`:20-30`): the console is OPEN, the Update card's `details` is open,
//!   the `.ctrlpage` is the shown one, and the card's own UI node still exists.
//! * `runCtrlUpdatePoll` (`:174-194`): `GET /api/update/progress`; `active` → 1500; a TERMINAL
//!   state → `stopCtrlUpdatePoll()` + the settle refresh; no state at all → the poll error and a
//!   2200 retry.
//! * `stopCtrlUpdatePoll` (`:31-35`) also runs at the START of every `renderCtrlUpdateRestore`
//!   (`:284`), which is what a re-read of the card is.
//!
//! The CLOCK is injected: the frame loop hands `Control::tick` the MONOTONIC ms since start, never
//! `SystemTime`, so a test can simulate a whole window without sleeping.
//!
//! FX40: the GET itself runs on a [`crate::kiosk::req_lane`] worker (`system_poll_lane`), so a slow
//! or restarting update service can never freeze the frame step. `tick` is therefore two-phased:
//! the ADOPT half (`poll`) runs on every frame, and the SUBMIT half only when `Poll::due_ms` says
//! so. The cadence is unchanged (`1500` active / `2200` retry / `350` after a start), and
//! `Poll::stop` invalidates every in-flight answer through the lane's generation — 1.5.26's
//! `CTRL_UPDATE_POLL_EPOCH` in one line.
use crate::data::auth::AuthError;
use crate::data::system_api::Progress;

use super::super::control::{Control, Tab};
use super::system_poll_lane;

/// FX40: the loop's wake deadline for the poll, and the test door onto its lane (both re-exported so
/// `Session::wake_step_ms_at` / `Session::settle_poll` can reach them without naming the module).
pub(crate) use super::system_poll_lane::{busy, settle, wake};

/// `CTRL_UPDATE_POLL_DELAY` (`control-updates.js:6`).
pub const POLL_MS: i64 = 1_500;
/// `CTRL_UPDATE_POLL_RETRY_DELAY` (`:7`).
pub const RETRY_MS: i64 = 2_200;
/// `scheduleCtrlUpdatePoll(350)` after the updater was asked to start (`:262`).
pub const START_MS: i64 = 350;

/// When the next poll is due (`None` = not polling). `epoch` mirrors `CTRL_UPDATE_POLL_EPOCH`:
/// a stop invalidates every pending timer.
#[derive(Default, Clone, Debug)]
pub struct Poll {
    pub due_ms: Option<i64>,
    pub epoch: u32,
    /// FX40: the epoch the request ON THE LANE was submitted under. An answer whose epoch no longer
    /// matches is dropped, which is `if(epoch!==CTRL_UPDATE_POLL_EPOCH)return` (`:14-17`) — a card
    /// that closed or re-read while a poll was out never sees the old answer.
    pub sent: Option<u32>,
}

impl Poll {
    /// `scheduleCtrlUpdatePoll(delay)` (`:168-173`): one timer at a time (a second call is a no-op).
    pub fn schedule(&mut self, now_ms: i64, delay_ms: i64) {
        if self.due_ms.is_none() {
            self.due_ms = Some(now_ms + delay_ms.max(0));
        }
    }

    /// `stopCtrlUpdatePoll()` (`:31-35`): drop the timer and bump the epoch. FX40: the in-flight
    /// request forgets its epoch, so its answer is ignored when it lands.
    pub fn stop(&mut self) {
        self.due_ms = None;
        self.sent = None;
        self.epoch = self.epoch.wrapping_add(1);
    }

    pub fn running(&self) -> bool {
        self.due_ms.is_some()
    }

    /// True on the tick that owes a request.
    pub fn due(&self, now_ms: i64) -> bool {
        self.due_ms.is_some_and(|d| now_ms >= d)
    }
}

/// `ctrlUpdatePollCanRun` (`:20-30`) in the port's own terms: the console is open and unlocked,
/// the System tab is showing and the UPDATE card (`sec:0`) is the open one.
pub fn can_run(c: &Control) -> bool {
    !c.closed && !c.locked && c.tab == Tab::System && super::super::control_ui::slug(c) == "update"
}

/// One poll step — TWO PHASES on the FX40 request lane. `true` = the update model changed (the
/// caller must repaint).
///
/// The ADOPT half runs on every frame: an answer the lane has is applied with the exact JS rules
/// below. The SUBMIT half runs only when `Poll::due_ms` says a poll is owed: it hands the GET to the
/// lane and returns — the frame never waits for the update service.
pub(crate) fn tick(c: &mut Control, now_ms: i64) -> bool {
    // ADOPT: the answer that landed since the last frame.
    let mut changed = false;
    if let Some(reply) = system_poll_lane::poll(c.port()) {
        changed = adopt(c, now_ms, reply);
    }
    if !c.system.as_ref().is_some_and(|s| s.poll.due(now_ms)) {
        return changed;
    }
    if !can_run(c) {
        if let Some(st) = c.system.as_mut() {
            st.poll.stop();
        }
        return changed;
    }
    // SUBMIT: one poll on the lane, with the console's own port + token.
    let port = c.port();
    let token = c.token().unwrap_or_default();
    let epoch = c.system.as_ref().map(|s| s.poll.epoch).unwrap_or(0);
    if let Some(st) = c.system.as_mut() {
        st.poll.due_ms = None;
    }
    if !system_poll_lane::submit(port, &token) {
        // One is already out. Its answer is the fresher one; `poll.stop` makes it stale if the card
        // moves on before it lands.
        return changed;
    }
    if let Some(st) = c.system.as_mut() {
        st.poll.sent = Some(epoch);
    }
    changed
}

/// Apply ONE answer with 1.5.26's reschedule rules: an ACTIVE answer re-arms [`POLL_MS`]; a TERMINAL
/// one stops; an answer with no state is the poll error and re-arms [`RETRY_MS`]; a transport error
/// is the same retry. A gate that closed in the meantime stops the loop outright, and an answer from
/// a superseded epoch is dropped.
fn adopt(c: &mut Control, now_ms: i64, reply: Result<Progress, AuthError>) -> bool {
    let Some(st) = c.system.as_mut() else { return false };
    // `if(epoch!==CTRL_UPDATE_POLL_EPOCH)return` (`:14-17`): the card closed or was re-read while
    // this read was out, so its answer belongs to a poll nobody is waiting for any more.
    if st.poll.sent.take() != Some(st.poll.epoch) {
        return false;
    }
    if !can_run(c) {
        if let Some(st) = c.system.as_mut() {
            st.poll.stop();
        }
        return false;
    }
    match reply {
        Ok(p) if !p.state.is_empty() => {
            let (terminal, active) = (p.terminal, p.active);
            if let Some(m) = c.system.as_mut().and_then(|s| s.update.as_mut()) {
                m.progress = p;
            }
            if c.system.is_none() {
                return true;
            }
            let Some(st) = c.system.as_mut() else { return true };
            if active {
                st.poll.schedule(now_ms, POLL_MS);
            } else if terminal {
                st.poll.stop();
            } else {
                st.poll.schedule(now_ms, RETRY_MS);
            }
            true
        }
        Ok(_) => {
            // `ctrlUpdateShowPollError`: "Waiting for update service; retrying shortly."
            c.msg = "Waiting for update service; retrying shortly.".into();
            if let Some(st) = c.system.as_mut() {
                st.poll.schedule(now_ms, RETRY_MS);
            }
            true
        }
        Err(AuthError::Locked) => {
            c.relock();
            if let Some(st) = c.system.as_mut() {
                st.poll.stop();
            }
            true
        }
        Err(e) => {
            c.msg = format!("Waiting for update service; retrying shortly. {}", e.message());
            if let Some(st) = c.system.as_mut() {
                st.poll.schedule(now_ms, RETRY_MS);
            }
            true
        }
    }
}

/// `renderCtrlUpdateRestore`'s tail (`:284` + `:302`): a card RE-READ stops the old timer and
/// re-arms only when the fresh status says the job is running.
pub(crate) fn after_read(c: &mut Control, now_ms: i64) {
    let active = c.system.as_ref().and_then(|s| s.update.as_ref()).is_some_and(|m| m.progress.active);
    if let Some(st) = c.system.as_mut() {
        st.poll.stop();
    }
    if active
        && let Some(st) = c.system.as_mut() {
            st.poll.schedule(now_ms, POLL_MS);
        }
}

/// `scheduleCtrlUpdatePoll(350)` after `POST /api/update` (`:262`).
pub(crate) fn after_start(c: &mut Control, now_ms: i64) {
    if let Some(st) = c.system.as_mut() {
        // `scheduleCtrlUpdatePoll` refuses while a timer exists; the JS reaches this state with no
        // timer (the POST's own applyProgress path), so the port pins the deadline it wants.
        st.poll.due_ms = Some(now_ms + START_MS);
    }
}
