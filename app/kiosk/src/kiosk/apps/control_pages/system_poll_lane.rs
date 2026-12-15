//! FX40 — the UPDATE PROGRESS poll's request lane: `GET /api/update/progress`
//! (`runCtrlUpdatePoll`, `control-updates.js:174-194`) off the frame step.
//!
//! The poll used to be a synchronous authenticated GET inside `system_poll::tick`, i.e. inside
//! `frame_step::step`: while an update runs — exactly when the Go server is restarting the update
//! service and answers slowly or not at all — every 1.5 s the console (and the whole frame loop)
//! waited for it. This lane takes the transport away and leaves `system_poll`'s state machine
//! untouched:
//!
//! * [`submit`] builds a throw-away [`AuthClient`] on the worker from the console's port + token
//!   (the real client is not `Send` and must not be borrowed across a request) and reads the
//!   progress document;
//! * the frame thread's `system_poll::tick` adopts the answer with `poll` (one `try_recv`/frame);
//! * ONE lane per control-server port, so a second console (or a second test stub in the same
//!   process) has its own worker, its own queue and its own in-flight slot. Staleness is the
//!   console's own `Poll::epoch` (`CTRL_UPDATE_POLL_EPOCH`, `:14-17`), checked where the answer is
//!   applied — the lane just carries it.
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock};

use crate::data::auth::{AuthClient, AuthError};
use crate::data::system_api::Progress;
use crate::data::system_progress::load_progress;
use crate::kiosk::req_lane::{self, Lane};

use super::super::control::Control;

type Reply = Result<Progress, AuthError>;

/// One lane per control-server port. The map holds `&'static Mutex` (leaked, one small entry per
/// port this process ever polls — one on the device) so the caller can hold the LANE's lock without
/// holding the map's.
fn lane(port: u16) -> MutexGuard<'static, Lane<Reply>> {
    static LANES: OnceLock<Mutex<HashMap<u16, &'static Mutex<Lane<Reply>>>>> = OnceLock::new();
    let mut map = LANES.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|e| e.into_inner());
    let cell = *map.entry(port).or_insert_with(|| Box::leak(Box::new(Mutex::new(Lane::new("update-poll")))));
    drop(map);
    cell.lock().unwrap_or_else(|e| e.into_inner())
}

/// Start ONE read for `port`. `false` = one is already out (or the worker is gone): the answer in
/// flight is the one the state machine is waiting for.
pub fn submit(port: u16, token: &str) -> bool {
    let tok = token.to_string();
    lane(port).submit(req_lane::key("update-poll", port), move || {
        // A private client on the worker: the console keeps the real one (and its token) untouched.
        // A `locked` answer must still reach the frame thread, which is what `c.relock()` is for.
        let mut auth = AuthClient::new(port);
        if !tok.is_empty() {
            auth.set_token(&tok);
        }
        load_progress(&mut auth)
    })
}

/// The frame step's pickup for `port`: the next answer, if one has landed.
pub fn poll(port: u16) -> Option<Reply> { lane(port).poll().map(|l| l.reply) }

/// Is a read out for `port`?
pub fn busy(port: u16) -> bool { lane(port).inflight() > 0 }

/// The loop's wake deadline while a poll is scheduled: `due_ms - now` in milliseconds.
pub fn wake(c: Option<&Control>, now: u64) -> Option<u64> {
    let due = c.and_then(|c| c.system.as_ref()).and_then(|s| s.poll.due_ms)?;
    Some((due - now as i64).max(0) as u64)
}

/// TEST / one-shot door: block (bounded) until no read is in flight for `port`, so a simulated
/// window in a test sees the answers the live loop would. Never called from the frame thread.
pub fn settle(port: u16, ms: u64) {
    for _ in 0..ms {
        if !busy(port) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}
