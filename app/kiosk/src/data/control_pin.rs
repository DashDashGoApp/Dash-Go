//! F27 — the PIN-management writes behind the Security card's form (`control-location-lock.js`).
//!
//! The three routes, each mode's field set, `pinDigits`' input rule, `submitPinForm`'s body shape,
//! and the session token a write may hand back. The form STATE and the act dispatch are in
//! `kiosk/apps/control_pages/control_sec_acts.rs`; the paint is `scene_build/control_set_sec.rs`.
//! Split out of `data/control_api.rs` to keep that file inside the 400-line size guard.
use serde_json::Value;

use super::auth::{AuthClient, AuthError};

/// `POST /api/lock/set|change|remove` (`control-location-lock.js:159`).
pub const LOCK_SET_PATH: &str = "/api/lock/set";
pub const LOCK_CHANGE_PATH: &str = "/api/lock/change";
pub const LOCK_REMOVE_PATH: &str = "/api/lock/remove";

/// Which PIN form the Security card shows (`renderPinForm`'s `mode`, `control-location-lock.js:112`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinMode {
    Set,
    Change,
    Remove,
}

impl PinMode {
    /// The mode's own route — `mode==="remove"?"/api/lock/remove":(mode==="change"?"/api/lock/change":
    /// "/api/lock/set")` (`:159`).
    pub fn path(self) -> &'static str {
        match self {
            PinMode::Set => LOCK_SET_PATH,
            PinMode::Change => LOCK_CHANGE_PATH,
            PinMode::Remove => LOCK_REMOVE_PATH,
        }
    }

    /// The form's fields, first-to-last (`:119-122`).
    pub fn fields(self) -> &'static [&'static str] {
        match self {
            PinMode::Set => &["pin", "confirm"],
            PinMode::Remove => &["currentPin"],
            PinMode::Change => &["currentPin", "pin", "confirm"],
        }
    }
}

/// `pinDigits(v)` (`:107`): every non-digit dropped, capped at 8.
pub fn pin_digits(v: &str) -> String {
    v.chars().filter(char::is_ascii_digit).take(8).collect()
}

/// `submitPinForm`'s body (`:155-158`): ONLY the fields that are filled, plus `timeout` when the
/// status captured at form open carries one. Key order is the JS's own (`currentPin`, `pin`,
/// `timeout`) — the same order `serde_json`'s sorted map produces, so the wire bytes match.
pub fn pin_body(current: &str, pin: &str, timeout: &str) -> Value {
    let mut body = serde_json::Map::new();
    if !current.is_empty() {
        body.insert("currentPin".into(), Value::String(pin_digits(current)));
    }
    if !pin.is_empty() {
        body.insert("pin".into(), Value::String(pin_digits(pin)));
    }
    if !timeout.is_empty() {
        body.insert("timeout".into(), Value::String(timeout.to_string()));
    }
    Value::Object(body)
}

/// `api(path,"POST",body)` for the three PIN writes (`:160`).
pub fn lock_pin(auth: &mut AuthClient, mode: PinMode, body: &Value) -> Result<Value, AuthError> {
    auth.post_json_auth(mode.path(), body)
}

/// `if(r.token){ CTRL_TOKEN=r.token; … }` (`:161`) — a PIN write may hand back a fresh session.
///
pub fn adopt_token(auth: &mut AuthClient, token: &str) {
    auth.set_token(token);
}
