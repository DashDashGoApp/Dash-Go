//! F22m — the UPDATE PROGRESS document (`GET /api/update/progress`), the projection
//! `ctrlUpdateProgressState` (`control-updates.js:95-109`) applies to a bare job payload. Split
//! out of `system_api` for the size guard.
use serde_json::Value;

use super::auth::{AuthClient, AuthError};
use super::system_api::Progress;

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

impl Progress {
    /// `ctrlUpdateProgressState` (`control-updates.js:95-109`) over a bare progress document — the
    /// `/api/update/progress` answer: `state` falls back to `job.state` then `updateLogState`;
    /// `active` is the payload's own boolean, else `updateJobIsActive(state)`; `terminal` is the
    /// payload's flag or any non-empty state that is not active.
    pub fn from_value(v: &Value) -> Progress {
        let job = v.get("job").unwrap_or(&Value::Null);
        let pick = |k: &str, log: &str| {
            let own = s(v, k);
            if !own.is_empty() {
                return own;
            }
            let j = s(job, k);
            if !j.is_empty() {
                return j;
            }
            s(v, log)
        };
        let state = pick("state", "updateLogState");
        let active = v.get("active").and_then(Value::as_bool).unwrap_or_else(|| update_job_active(&state));
        Progress {
            terminal: v.get("terminal").and_then(Value::as_bool).unwrap_or(false) || (!state.is_empty() && !active),
            label: pick("label", "updateLogLabel"),
            detail: pick("detail", "updateLogDetail"),
            source: pick("source", "updateLogSource"),
            backup: s(v, "backup"),
            active,
            state,
        }
    }
}

/// `updateJobIsActive(state)` (`control-updates.js:15`): the eight running states.
fn update_job_active(state: &str) -> bool {
    matches!(
        state,
        "preflight" | "queued" | "starting" | "running" | "validating-payload" | "committing"
            | "checking-runtime" | "recycling-browser" | "post-verify-pending" | "rollback-requested"
    )
}

/// `GET /api/update/progress` (`runCtrlUpdatePoll`, `control-updates.js:180`).
pub fn load_progress(auth: &mut AuthClient) -> Result<Progress, AuthError> {
    auth.get_json_auth("/api/update/progress").map(|v| Progress::from_value(&v))
}
