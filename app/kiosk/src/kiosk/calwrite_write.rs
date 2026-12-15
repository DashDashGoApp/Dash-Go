//! F18b — the calendar-writeback WRITES that need the Control session: the `requirePin` gate on
//! every public mutation, the recurrence SKIP, and the token-gated DELETE driven by a PIN.
//!
//! ## What 1.5.26 does (`calendar-writeback.js:36-43`)
//! `calendarWritebackRequest` sends `Content-Type: application/json`, `Accept: application/json`
//! and `X-Dashboard-Token: CTRL_TOKEN` — **but only when the page holds a token**:
//! `if(typeof CTRL_TOKEN!=="undefined"&&CTRL_TOKEN)headers["X-Dashboard-Token"]=CTRL_TOKEN;`.
//! There is NO PIN prompt on the calendar path: the event popup paints the `Delete event` button
//! only when `cap.canDelete` (`calendar.deleteAllowed===true`, `:139`) and otherwise paints the
//! hint `Set and unlock a Dashboard Control PIN to allow deleting one-time events.` (`:141`,
//! `calwrite::PIN_HINT`). The token itself is the one Dashboard Control's own unlock minted.
//!
//! ## Server side (Go, tag v1.5.26)
//! * `http_routes_public_post.go:54` — create / update / occurrence-update / series-update /
//!   **skip-occurrence** are handled on the PUBLIC route `if a.calendarWritebackRequirePIN() {
//!   return false }`: when the registry requires a PIN they fall through to the AUTHED route, so
//!   the same request must carry `X-Dashboard-Token` (`http_routes_post_calendar.go:44`).
//! * `/api/calendar/event/delete` is not in the public list at all — it is ALWAYS token-gated on
//!   the authed route, which is why the button only exists when `deleteAllowed`.
//!
//! So a write's token is a property of the SESSION, not of the request: the callers here take the
//! token (or a PIN that mints one on the spot, exactly what the F10 Control pad's unlock does).
use serde_json::{json, Value};

use crate::data::auth::AuthClient;
use crate::time::tz::Zone;

use super::calwrite::{self as cw, Form, Status, FAILED, SKIP_OCCURRENCE};
use super::calwrite_form::send;

/// The token a write should carry: `calendarWritebackRequest`'s rule — whatever the session holds.
pub fn write_token(status: Option<&Status>, auth: Option<&AuthClient>) -> String {
    let held = auth.map(|a| a.token().to_string()).unwrap_or_default();
    // `requirePin` does not CHANGE what is sent (the header is always the session's token when one
    // exists); it only decides whether the public route accepts the write at all. Recorded here so
    // the gate is visible at the call site instead of implied.
    let _ = status;
    held
}

/// Unlock with a PIN and keep the minted token (`POST /api/lock/unlock {pin}`,
/// `data::auth::AuthClient::unlock`), for the press paths that must act on the server's behalf.
pub fn unlock(port: u16, pin: &str) -> Result<AuthClient, String> {
    let mut client = AuthClient::new(port);
    client.unlock(pin).map_err(|e| match e {
        crate::data::auth::AuthError::Http { message, .. } => message,
        crate::data::auth::AuthError::Transport(m) => m,
        // The pad's own wording is the caller's (`kiosk::pinpad`); a refusal is reported as the
        // server's status so the press can keep the form up with a message.
        other => format!("{other:?}"),
    })?;
    Ok(client)
}

/// `calendarWritebackConfirm`'s skip: `{calUrl, uid, occurrenceMs}` →
/// `/api/calendar/event/skip-occurrence` (`calendar-writeback.js:155-157`, key order kept).
pub fn skip(port: u16, uid: &str, source: &str, occurrence_ms: i64, token: &str) -> Result<Value, String> {
    let body = format!(
        "{{\"calUrl\":{},\"uid\":{},\"occurrenceMs\":{}}}",
        serde_json::to_string(source).unwrap_or_default(),
        serde_json::to_string(uid).unwrap_or_default(),
        occurrence_ms
    );
    let out = send(port, SKIP_OCCURRENCE, &body, token)?;
    cw::invalidate();
    Ok(out)
}

/// The confirm panel's two buttons, by action: `Skip this date` posts the skip, `Delete
/// permanently` the token-gated DELETE (`:152-162`). `pin` is `Some` only when the kiosk already
/// collected one (the F10 pad); with `None` the session's own token is used, and a locked answer
/// surfaces as the server's message — the 1.5.26 behaviour, which never prompts here.
pub fn confirm_action(port: u16, action: Action, uid: &str, source: &str, occurrence_ms: i64, pin: Option<&str>) -> Result<Value, String> {
    let client = match pin {
        Some(p) => Some(unlock(port, p)?),
        None => None,
    };
    let token = write_token(None, client.as_ref());
    match action {
        Action::Skip => skip(port, uid, source, occurrence_ms, &token),
        Action::Delete => cw::delete(port, uid, source, &token),
    }
}

/// `calendarWritebackConfirm`'s action argument (`:145`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Delete,
    Skip,
}

impl Action {
    /// `const skipping = action === "skip"` (`:146`).
    pub fn of(raw: &str) -> Action {
        if raw == "skip" { Action::Skip } else { Action::Delete }
    }
    /// The panel's own copy: title and body (`:146-148`).
    pub fn copy(self, title: &str, cal_name: &str, when_label: &str) -> (String, String) {
        match self {
            Action::Skip => ("Skip this occurrence?".to_string(), format!("Skip {when_label} only. Future occurrences remain unchanged.")),
            Action::Delete => ("Delete this event?".to_string(), format!("Delete \u{201c}{title}\u{201d} from {cal_name}?")),
        }
    }
    pub fn path(self) -> &'static str {
        match self {
            Action::Skip => SKIP_OCCURRENCE,
            Action::Delete => cw::DELETE,
        }
    }
    pub fn button(self) -> &'static str {
        match self {
            Action::Skip => "Skip this date",
            Action::Delete => "Delete permanently",
        }
    }
}

/// The open form's save, carrying the session token (the `requirePin` case reaches the authed
/// route with it). `pin` = a PIN the caller just collected, else the session's own token.
pub fn save(port: u16, f: &Form, z: &Zone, pin: Option<&str>) -> Result<Value, String> {
    let client = match pin {
        Some(p) => Some(unlock(port, p)?),
        None => None,
    };
    let token = write_token(None, client.as_ref());
    cw::save(port, f, z, &token)
}

/// The `error` string of a failed write, or [`FAILED`] (re-exported so a caller that only has the
/// status code can paint 1.5.26's note).
pub fn failure(status: u16, body: &Value) -> String {
    if (200..300).contains(&status) {
        return String::new();
    }
    body.get("error").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(FAILED).to_string()
}

/// The status object a `requirePin` answer carries, for the tests' witnesses.
pub fn requires_pin(status: &Status) -> bool {
    status.require_pin
}

/// `calendarWritebackConfirm`'s payload for a skip, as a JSON value (the same bytes [`skip`] sends).
pub fn skip_payload(uid: &str, source: &str, occurrence_ms: i64) -> Value {
    json!({ "calUrl": source, "uid": uid, "occurrenceMs": occurrence_ms })
}
