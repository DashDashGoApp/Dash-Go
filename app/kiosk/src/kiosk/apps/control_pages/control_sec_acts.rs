//! F27 — the Security / PIN card's WRITES: `renderPinForm`'s form state, `submitPinForm`'s three
//! validation gates and the three PIN routes, plus the card's `Lock now` handler.
//! (`control-location-lock.js:112-183`, `:224-230`; the paint half is `scene_build/control_set_sec`.)
//!
//! 1.5.26 anchors, quoted:
//! * fields — `mode==="set" ? [{k:"pin",label:"New PIN"},{k:"confirm",label:"Confirm PIN"}] :
//!   (mode==="remove" ? [{k:"currentPin",label:"Current PIN"}] : [{k:"currentPin"…},{k:"pin"…},
//!   {k:"confirm"…}])` (`:119-122`); the FIRST field is active and a `.pinfield` press re-points it
//!   (`:124`, `:133`).
//! * validation, in this order, each one drawing a notice and returning with NO request (`:148-154`):
//!   `pinDigits(vals.pin).length<4` → `New PIN must be 4–8 digits.`; `vals.pin!==vals.confirm` →
//!   `New PIN and confirmation do not match.`; `mode!=="set" && status && status.enabled &&
//!   pinDigits(vals.currentPin).length<4` → `Enter the current PIN.`
//! * body — only the filled fields (`:155-158`), `timeout` only when the status captured at OPEN
//!   carries one.
//! * response (`:161-165`) — adopt `r.token`; `mode==="remove"` CLEARS the token; merge `r` into the
//!   cached status; `ctrlMsg("PIN removed."|"PIN saved.")`; `await renderCtrlSecurity()` (a FRESH
//!   `GET /api/lock/status`, which is also what drops the form).
//! * failure (`:166`) — `drawNotice(e.message,"warn")`: the server's own message, the typed digits
//!   kept, no re-render and no status message.
//! * `Lock now` (`:224-230`) — drop the token FIRST, `POST /api/lock/revoke {}` with the token that
//!   was just dropped, re-read the lock status, `ctrlMsg("Dashboard Control locked.")`, `closeCtrl()`.
use serde_json::Value;

use crate::data::control_pin::{self as pin, PinMode};

use super::super::control::{Act, Control};
use super::control::{put, submit, After, SettingsState};
use super::ctl_lane;

/// `renderPinForm`'s live form: the mode, the three field values, the active field, the notice and
/// the `/api/lock/status` snapshot the form was opened with (its `enabled`/`timeout` decide two of
/// the gates and one body key).
#[derive(Clone, Debug)]
pub struct PinForm {
    pub mode: PinMode,
    pub current_pin: String,
    pub pin: String,
    pub confirm: String,
    /// Index into [`PinMode::fields`].
    pub active: usize,
    /// `.pinstatus` — empty paints nothing.
    pub notice: String,
    /// `status.enabled` at open (`:152`).
    pub enabled: bool,
    /// `status.timeout` at open (`:158`).
    pub timeout: String,
}

impl PinForm {
    /// `renderPinForm(wrap,mode,status)`'s initial state: every value empty, the first field active.
    pub fn open(mode: PinMode, status: Option<&Value>) -> PinForm {
        let flag = |k: &str| status.and_then(|s| s.get(k)).and_then(Value::as_bool) == Some(true);
        PinForm {
            mode,
            current_pin: String::new(),
            pin: String::new(),
            confirm: String::new(),
            active: 0,
            notice: String::new(),
            enabled: status.is_some() && flag("enabled"),
            timeout: status
                .and_then(|s| s.get("timeout"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        }
    }

    /// The active field's key (`currentPin` | `pin` | `confirm`).
    pub fn active_key(&self) -> &'static str {
        self.mode.fields().get(self.active).copied().unwrap_or("pin")
    }

    fn slot(&mut self, key: &str) -> Option<&mut String> {
        match key {
            "currentPin" => Some(&mut self.current_pin),
            "pin" => Some(&mut self.pin),
            "confirm" => Some(&mut self.confirm),
            _ => None,
        }
    }

    /// `addDigit(n)`: append to the active field as digits, then clear the notice (`:142-145`).
    pub fn digit(&mut self, d: char) {
        if !d.is_ascii_digit() {
            return;
        }
        let key = self.active_key();
        if let Some(v) = self.slot(key) {
            let mut next = v.clone();
            next.push(d);
            *v = pin::pin_digits(&next);
        }
        self.notice.clear();
    }

    /// `Clear` empties the ACTIVE field only (`:169`).
    pub fn clear(&mut self) {
        let key = self.active_key();
        if let Some(v) = self.slot(key) {
            v.clear();
        }
    }

    /// `Next` (`:171-176`): advance, and on the LAST field submit (`true`).
    pub fn next(&mut self) -> bool {
        let n = self.mode.fields().len();
        if self.active + 1 >= n {
            return true;
        }
        self.active += 1;
        false
    }

    /// `submitPinForm`'s body (`:155-158`).
    pub fn body(&self) -> Value {
        pin::pin_body(&self.current_pin, &self.pin, &self.timeout)
    }

    /// The three gates, in the JS's order. `Some(notice)` = a request must NOT leave.
    pub fn refusal(&self) -> Option<&'static str> {
        if self.mode != PinMode::Remove {
            if pin::pin_digits(&self.pin).len() < 4 {
                return Some("New PIN must be 4\u{2013}8 digits.");
            }
            if self.pin != self.confirm {
                return Some("New PIN and confirmation do not match.");
            }

        }
        if self.mode != PinMode::Set && self.enabled && pin::pin_digits(&self.current_pin).len() < 4 {
            return Some("Enter the current PIN.");
        }
        None
    }
}

/// `set:sec:*` after the prefix. `None` = not this module's tag.
///
/// `now_ms` is unused on purpose: 1.5.26's PIN form has NO window (it stands until `Cancel` or a
/// submit), so this module owns no timer and cannot feed the loop's monotonic clock to a wall-time
/// deadline.
pub(crate) fn tap(c: &mut Control, rest: &str, _now_ms: i64) -> Option<Act> {
    match rest {
        "set-pin" => return Some(open(c, PinMode::Set)),
        "change-pin" => return Some(open(c, PinMode::Change)),
        "remove-pin" => return Some(open(c, PinMode::Remove)),
        "lock-now" => return Some(lock_now(c)),
        _ => {}
    }
    let form = rest.strip_prefix("pin:")?;
    match form {
        "cancel" => {
            // `cbtn("Cancel","",()=>renderCtrlSecurity())` (`:180`) — the form gives way to the card.
            put(c, |s| s.pin = None);
            Some(Act::Rebuild)
        }
        "submit" => Some(submit_pin(c)),
        "next" => {
            let submit_now = c.settingspage.as_mut().and_then(|s| s.pin.as_mut()).is_some_and(PinForm::next);
            Some(if submit_now { submit_pin(c) } else { Act::Rebuild })
        }
        "clear" => {
            put(c, |s| {
                if let Some(f) = s.pin.as_mut() {
                    f.clear();
                }
            });
            Some(Act::Rebuild)
        }
        other => {
            // `pinfield:<key>` re-points the active field; `:` + digit types (`:133`, `:168-170`).
            if let Some(key) = other.strip_prefix("field:") {
                let mode = c.settingspage.as_ref().and_then(|s| s.pin.as_ref()).map(|f| f.mode);
                let idx = mode.and_then(|m| m.fields().iter().position(|k| *k == key));
                if let Some(i) = idx {
                    put(c, |s| {
                        if let Some(f) = s.pin.as_mut() {
                            f.active = i;
                        }
                    });
                }
                return Some(Act::Rebuild);
            }
            if other.len() == 1 && other.as_bytes()[0].is_ascii_digit() {
                let d = other.as_bytes()[0] as char;
                put(c, |s| {
                    if let Some(f) = s.pin.as_mut() {
                        f.digit(d);
                    }
                });
                return Some(Act::Rebuild);
            }
            None
        }
    }
}

/// `renderPinForm(wrap, mode, st)` — `st` is the card's own cached `/api/lock/status`.
fn open(c: &mut Control, mode: PinMode) -> Act {
    let status = c.settingspage.as_ref().and_then(|s| s.security.clone());
    let form = PinForm::open(mode, status.as_ref());
    put(c, |s| s.pin = Some(form));
    Act::Rebuild
}

/// `submitPinForm` (`:146-167`).
///
/// FX57: the three gates stay on the frame thread (they paint a notice and send NOTHING); the
/// request itself and everything composed from its answer — token, merged status, the two lines,
/// the card's own re-read — run on the lane (`settings_adopt::pin`).
fn submit_pin(c: &mut Control) -> Act {
    let Some(form) = c.settingspage.as_ref().and_then(|s| s.pin.clone()) else { return Act::None };
    if let Some(notice) = form.refusal() {
        put(c, |s| {
            if let Some(f) = s.pin.as_mut() {
                f.notice = notice.to_string();
            }
        });
        // No request, no status message, no re-read: `drawNotice(...); return;`.
        return Act::Rebuild;
    }
    let mode = form.mode;
    submit(c, ctl_lane::SET_PIN, mode.path(), form.body(), Some(After::Pin { mode }));
    Act::Rebuild
}

/// `Lock now` (`:224-230`).
///
/// FX57: `revoke` and the card's re-read are SUBMITTED before `closeCtrl()` — the close bumps the
/// lane, which only drops their answers; both requests are already on the worker.
fn lock_now(c: &mut Control) -> Act {
    // `const tok=CTRL_TOKEN; CTRL_TOKEN=""; SAFE_SESSION.remove(…)` then the revoke with `tok`.
    let tok = c.auth.clear_token();
    if !tok.is_empty() {
        ctl_lane::revoke(c.port(), &tok);
    }
    // `CTRL_LOCK_STATUS=await controlLockStatus()` — with the token already dropped.
    super::control::reread_lock(c);
    c.msg = "Dashboard Control locked.".into();
    // `closeCtrl()`; the token is already gone, so the close path owes no second revoke.
    c.close();
    Act::Close
}

impl SettingsState {
    /// The form, while the Security card shows one (`#ctrlsecurity`'s `.pinmanage`).
    pub fn pin_form(&self) -> Option<&PinForm> {
        self.pin.as_ref()
    }
}
