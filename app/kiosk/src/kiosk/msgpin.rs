//! F5 follow-up — the ONE-SHOT PIN pad behind a `401 locked` message action
//! (`app/ui/js/messages-options.js:38-113`).
//!
//! 1.5.26's sequence, kept step for step:
//! * `runMessageAction` POSTs the action; a normal error propagates (`:99-102`), but
//!   `messageIsLockedError(e)` — `(e.status===401 && msg.includes("locked")) || msg==="locked" ||
//!   msg.includes("locked")` (`:38-41`) — hands over to `messageOneShotUnlock` (`:50-96`);
//! * the pad asks for 4-8 digits (`if(val.length<4) … "Enter 4–8 digits."`, `:76`), and `submit`
//!   POSTs `{"pin":<digits>,"path":<the action's own path>}` to `/api/lock/message-action`
//!   (`:79`); the answer's `token` is used for exactly ONE retry of the same action
//!   (`:104-107`) — Dashboard Control itself stays locked;
//! * a wrong code clears the digits and says `Wrong passcode. Try again.` (`:82-85`); a
//!   `too many|lockout|429` answer arms the countdown with the server's own seconds (default 60),
//!   `Too many wrong passcode attempts. Try again in N second(s).`, and the pad's keypad is
//!   disabled until it ends (`:65-73`).
//!
//! The keypad the user actually types into is the F10 [`crate::kiosk::pinpad::PinPad`]; this module
//! is the transport half: the status gate, the one-shot token and the retry. It needs the STATUS
//! CODE with the body (`data::http::post_json` folds a non-200 into a string), so it uses
//! `data::http_auth::send`, which returns both and carries the client's timeouts.
use serde_json::Value;

/// `messageIsLockedError` (`messages-options.js:38-41`).
pub fn is_locked(status: u16, msg: &str) -> bool {
    let m = msg.to_lowercase();
    (status == 401 && m.contains("locked")) || m == "locked" || m.contains("locked")
}

/// `messagePost`'s status-preserving shape (`:20-37`): `(status, json)`, or an error string for a
/// transport failure (`:28-31`, `err.status=0`).
///
/// FX39: the request goes through `http_auth::send`, not a private socket. The hand-rolled copy here
/// ended in `read_to_end` with NO read timeout, so a server that accepted and never answered froze
/// the frame thread for ever; the shared client carries the read budget, the total deadline and the
/// response cap, and still hands back the STATUS (`err.status` is what `messageIsLockedError` reads).
pub fn post(port: u16, path: &str, body: &Value, token: Option<&str>) -> Result<(u16, Value), String> {
    use crate::data::http_auth::{self, Method};
    let bytes = serde_json::to_vec(body).map_err(|e| e.to_string())?;
    let mut headers: Vec<(&str, &str)> = Vec::new();
    if let Some(t) = token.filter(|t| !t.is_empty()) {
        headers.push(("X-Dashboard-Token", t));
    }
    let resp = http_auth::send(port, Method::Post, path, Some(&bytes), &headers, 1 << 20).map_err(|e| e.to_string())?;
    let json = serde_json::from_slice(&resp.body).unwrap_or(Value::Null);
    Ok((resp.status, json))
}

/// One message action's outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ran {
    /// The action landed.
    Done,
    /// The action landed after a one-shot PIN unlock.
    DoneWithPin,
    /// A `locked` answer and no PIN was offered (the pad was cancelled) — `cancelled`.
    Cancelled,
    /// Not a `locked` answer: the caller paints the truthful error line.
    Failed(String),
}

/// `/api/lock/message-action` (`messages-options.js:79`).
pub const UNLOCK_PATH: &str = "/api/lock/message-action";
// The one-shot body's `path` is the action's own route.

/// `messageOneShotUnlock`'s POST (`:79`), returning the one-shot token.
pub fn unlock(port: u16, action_path: &str, pin: &str) -> Result<String, String> {
    let body = serde_json::json!({"pin": pin, "path": action_path});
    let (status, json) = post(port, UNLOCK_PATH, &body, None)?;
    if !(200..300).contains(&status) {
        return Err(json.get("error").and_then(Value::as_str).unwrap_or("locked").to_string());
    }
    Ok(json.get("token").and_then(Value::as_str).unwrap_or("").to_string())
}

/// `runMessageAction` (`:97-113`) for one already-resolved action.
///
/// `ask_pin` is the pad: it returns the typed digits, or `None` when the user cancels. It is called
/// only for a `locked` answer, and only once — the token is one-shot by construction.
pub fn run<F>(port: u16, path: &str, body: &Value, mut ask_pin: F) -> Ran
where
    F: FnMut(&str) -> Option<String>,
{
    match post(port, path, body, None) {
        Ok((status, _json)) if (200..300).contains(&status) => return Ran::Done,
        Ok((status, json)) => {
            let msg = json.get("error").and_then(Value::as_str).map(|s| s.to_string()).unwrap_or_else(|| format!("HTTP {status}"));
            if !is_locked(status, &msg) {
                return Ran::Failed(msg);
            }
        }
        Err(e) => return Ran::Failed(e),
    }
    // `messageOneShotUnlock`: 4-8 digits, the pad's own status lines.
    let Some(pin) = ask_pin("Enter the Dashboard Control PIN to allow this one message action. Dashboard Control will remain locked.") else {
        return Ran::Cancelled;
    };
    if pin.len() < 4 || pin.len() > 8 || !pin.bytes().all(|b| b.is_ascii_digit()) {
        return Ran::Failed(WANT_DIGITS.into());
    }
    let token = match unlock(port, path, &pin) {
        Ok(t) if !t.is_empty() => t,
        Ok(_) => return Ran::Failed(WRONG.into()),
        Err(e) if is_locked(0, &e) || e.contains("too many") || e.contains("lockout") || e.contains("429") => return Ran::Failed(lockout_status(lockout_seconds(&e).unwrap_or(60))),
        Err(_) => return Ran::Failed(WRONG.into()),
    };
    match post(port, path, body, Some(&token)) {
        Ok((status, _)) if (200..300).contains(&status) => Ran::DoneWithPin,
        Ok((status, json)) => Ran::Failed(json.get("error").and_then(Value::as_str).map(|s| s.to_string()).unwrap_or_else(|| format!("HTTP {status}"))),
        Err(e) => Ran::Failed(e),
    }
}

/// `"Enter 4–8 digits."` (`messages-options.js:76`).
pub const WANT_DIGITS: &str = "Enter 4–8 digits.";
/// `"Wrong passcode. Try again."` (`:85`).
pub const WRONG: &str = "Wrong passcode. Try again.";

/// `setLockout`'s line (`:70`): singular-aware.
pub fn lockout_status(seconds: i64) -> String {
    format!("Too many wrong passcode attempts. Try again in {seconds} second{}.", if seconds == 1 { "" } else { "s" })
}

/// `msg.match(/(?:try again in|in)\s+(\d+)\s*s/i)` (`:83`).
pub fn lockout_seconds(msg: &str) -> Option<i64> {
    let lower = msg.to_lowercase();
    for key in ["try again in ", "in "] {
        if let Some(i) = lower.find(key) {
            let rest = &lower[i + key.len()..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(n) = digits.parse::<i64>() {
                return Some(n);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{is_locked, lockout_seconds, lockout_status, Ran, WANT_DIGITS, WRONG};

    #[test]
    fn locked_gate_is_the_js_predicate() {
        assert!(is_locked(401, "locked"));
        assert!(is_locked(401, "Dashboard is locked"));
        assert!(is_locked(0, "locked"));
        assert!(!is_locked(500, "boom"));
        assert!(!is_locked(403, "forbidden"));
    }

    #[test]
    fn lockout_lines() {
        assert_eq!(lockout_status(60), "Too many wrong passcode attempts. Try again in 60 seconds.");
        assert_eq!(lockout_status(1), "Too many wrong passcode attempts. Try again in 1 second.");
        assert_eq!(lockout_seconds("Too many attempts, try again in 45s"), Some(45));
        assert_eq!(lockout_seconds("nope"), None);
        assert_eq!(WANT_DIGITS, "Enter 4–8 digits.");
        assert_eq!(WRONG, "Wrong passcode. Try again.");
        assert_eq!(Ran::Cancelled, Ran::Cancelled);
    }
}
