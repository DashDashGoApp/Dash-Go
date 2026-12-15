//! F27d — the console's `every_open` KEEPALIVE (the parity-ledger's NOT-YET row F27).
//!
//! A Control session unlocked under the `every_open` window lives only as long as the page keeps
//! telling the server it is still in use: the browser re-arms the window every 30 s
//! (`app/ui/js/control-lifecycle.js:5-20`). The native console sent no such request, so the
//! server's own timing re-locked it mid-use. This module is that timer.
//!
//! The 1.5.26 contract, verbatim:
//! * `ctrlRefreshEveryOpenHeartbeat()` STOPS any running timer first (`:10` — `:6-8`), then arms
//!   only when ALL of: `CTRL_OPEN`, a non-empty `CTRL_TOKEN`, `CTRL_LOCK_STATUS` present with
//!   `enabled === true`, and `CTRL_LOCK_STATUS.timeout === "every_open"` (`:11`).
//! * `window.setInterval(beat,30000)` (`:19`) — a 30 s period.
//! * `beat` re-checks open + token + `timeout === "every_open"` on EVERY tick and returns
//!   without a request when any fails (`:13`). `enabled` is deliberately NOT re-checked there;
//!   this port follows the JS, not the looser prose.
//! * the request is `POST /api/lock/heartbeat` with the empty JSON object body `{}` (`:15`), and
//!   the answer is merged into the cached status with `unlocked:true` (`:16`).
//! * the `catch` is EMPTY (`:17`): a failed beat paints NO message and does not stop the timer.
//! * stopping happens on close (`:6-8`, called from `closeCtrl`) and before every re-arm, so two
//!   timers never coexist.
//!
//! The timer is a latch ([`Beat`]) OWNED by the console that armed it (`Control::beat`): the frame
//! loop never holds a handle, it only hands [`step`] the monotonic ms it already computes
//! (`refresh::Pickup::apply`'s `now`). Because the native loop runs at frame cadence instead of
//! from a browser timer, a beat is due when that clock reaches the deadline the latch armed —
//! 30 s after arming and 30 s after each previous beat, which is exactly `setInterval`'s cadence.
use serde_json::{json, Value};

use crate::data::control_api::LockStatus;
use crate::kiosk::apps::control::Control;

/// `window.setInterval(beat,30000)` (`control-lifecycle.js:19`).
pub const BEAT_MS: u64 = 30_000;
/// `POST /api/lock/heartbeat` (`control-lifecycle.js:15`).
pub const HEARTBEAT_PATH: &str = "/api/lock/heartbeat";
/// The unlock window this keepalive exists for (`control-location-lock.js:206`).
pub const EVERY_OPEN: &str = "every_open";

/// `CTRL_EVERY_OPEN_HEARTBEAT` as a latch: the armed deadline, plus the `unlocked` the merged
/// cached status carries (`CTRL_LOCK_STATUS.unlocked`, `control-lifecycle.js:16`).
#[derive(Clone, Debug, Default)]
pub struct Beat {
    due_ms: Option<u64>,
    unlocked: bool,
}

impl Beat {
    pub const fn new() -> Beat {
        Beat { due_ms: None, unlocked: false }
    }

    /// True while a timer is armed (`CTRL_EVERY_OPEN_HEARTBEAT` non-zero).
    pub fn armed(&self) -> bool {
        self.due_ms.is_some()
    }

    /// The armed deadline on the loop's monotonic clock: the frame loop WAKES for it
    /// (`Session::wake_step_ms_at`), so a beat is never late just because nothing else moved.
    pub fn due_ms(&self) -> Option<u64> {
        self.due_ms
    }

    /// `CTRL_LOCK_STATUS.unlocked` — true once a beat's answer has been merged (`:16`).
    pub fn unlocked(&self) -> bool {
        self.unlocked
    }

    /// `ctrlStopEveryOpenHeartbeat()` (`:6-8`): drop the timer. The merged `unlocked` flag is NOT
    /// touched — the JS only clears the interval handle.
    pub fn stop(&mut self) {
        self.due_ms = None;
    }
}

/// The ARM gate (`control-lifecycle.js:11`): the console is open, a token is held, the cached lock
/// status is present with `enabled === true`, and its timeout is exactly `every_open`.
pub fn armable(c: &Control) -> bool {
    !c.closed && c.token().is_some() && c.lock.enabled && c.lock.timeout == EVERY_OPEN
}

/// The PER-BEAT re-check (`control-lifecycle.js:13`): open, token, timeout — the JS does NOT
/// repeat the `enabled` test here, so neither does this port.
pub fn beatable(c: &Control) -> bool {
    !c.closed && c.token().is_some() && c.lock.timeout == EVERY_OPEN
}

/// One frame of the timer, measured on the loop's MONOTONIC clock (`now`, ms since start — the
/// same value the seam that calls this is handed). True = the console's picture changed; nothing
/// today (a merge is silent, `:17`), kept so a future 401 relock can ask for a repaint.
pub fn step(c: &mut Control, now: u64) -> bool {
    let Some(due) = c.beat.due_ms else {
        // `ctrlRefreshEveryOpenHeartbeat` (`:9-11`): the full gate is consulted only when the
        // timer is NOT running, and `setInterval(beat,30000)` makes the FIRST beat a full period
        // away. A refused gate leaves `CTRL_EVERY_OPEN_HEARTBEAT` at 0 — nothing is armed.
        if !armable(c) {
            return false;
        }
        c.beat.due_ms = Some(now.saturating_add(BEAT_MS));
        return false;
    };
    // `beat` (`:13`): every tick re-checks open + token + `timeout`, and a failed re-check sends
    // nothing. The JS leaves the interval running; the native timer drops it, which is the same
    // stream of requests and keeps a stale timer from outliving the session.
    if !beatable(c) {
        c.beat.stop();
        return false;
    }
    if now < due {
        return false;
    }
    // Re-arm BEFORE sending: the interval's next callback is already scheduled, so a slow or
    // failed beat never stalls the cadence (and the empty `catch` never stops it, `:17`).
    let next = due.saturating_add(BEAT_MS);
    c.beat.due_ms = Some(if next > now { next } else { now.saturating_add(BEAT_MS) });
    // `api("/api/lock/heartbeat","POST",{})` — the header rides `AuthClient`'s own token (`:15`).
    //
    // FX50: the POST leaves on the console's request lane. `setInterval` never waits for it either —
    // a beat that is still out changes nothing on the frame thread, and its answer
    // (`CTRL_LOCK_STATUS={...CTRL_LOCK_STATUS,...r,unlocked:true}`, `:16`) is folded in by the adopt
    // table when it lands. A `catch(_){}` failure is the same nothing it always was.
    crate::kiosk::apps::control_pages::ctl_lane::heartbeat(c.port(), c.auth.token());
    false
}

/// FX50 — the beat's ANSWER, folded in where the frame thread can see it: the merge below plus the
/// `unlocked` latch (`:16`). The POST itself left on the console's request lane, so this is the only
/// place the answer is applied.
pub fn adopt(c: &mut Control, reply: &Value) {
    merge_lock(&mut c.lock, reply);
    c.beat.unlocked = true;
}

/// The spread `{...CTRL_LOCK_STATUS,...r,unlocked:true}` (`:16`) over the cached status: every key
/// the answer carries replaces the cached one, and the result is decoded with the very same reader
/// the first `GET /api/lock/status` used, so no field is parsed twice or invented.
pub fn merge_lock(st: &mut LockStatus, reply: &Value) {
    let mut base = to_value(st);
    if let Some(o) = reply.as_object() {
        let dst = base.as_object_mut().expect("built from an object literal");
        for (k, v) in o {
            dst.insert(k.clone(), v.clone());
        }
        dst.insert("unlocked".into(), Value::Bool(true));
    }
    *st = LockStatus::from_value(&base);
}

/// The cached status as the document [`LockStatus::from_value`] decoded it — the spread's source.
pub fn to_value(st: &LockStatus) -> Value {
    json!({
        "enabled": st.enabled,
        "available": st.available,
        "error": st.error,
        "timeout": st.timeout,
        "timeoutLabel": st.timeout_label,
        "lockoutRemaining": st.lockout_remaining,
        "options": st.options.iter()
            .map(|o| json!({"value": o.value, "label": o.label, "seconds": o.seconds}))
            .collect::<Vec<_>>(),
    })
}
