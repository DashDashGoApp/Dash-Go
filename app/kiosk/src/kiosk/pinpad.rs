//! F10 — the PIN pad's STATE MACHINE and its link to [`crate::data::auth`].
//!
//! The pad is a pure reducer: a key press mutates `value`/`notice` and, on a valid submit, hands
//! the digits to the caller. 1.5.26's rules, verbatim (`control-people-pin-keypad.js:63-93`):
//! * a digit appends while the value is shorter than 8, otherwise the notice reads
//!   `A personal inbox PIN can have at most 8 digits.`;
//! * backspace and Clear both empty the notice as they edit;
//! * OK accepts only `^\d{4,8}$`, otherwise `Enter 4–8 digits, or tap Cancel.` and the pad stays
//!   open (the Control pad says `Enter 4–8 digits.`, `control-location-lock.js:297`);
//! * the display is `"•".repeat(n)`, or `"—"` at zero (`:69`).
//!
//! A wrong PIN is NOT an animation in 1.5.26: the pad clears the entry and shows
//! `Wrong passcode. Try again.` as a warn notice (`control-location-lock.js:325-328`), which is a
//! resting frame. A lockout shows
//! `Too many wrong passcode attempts. Try again in N second(s).` (`:284-289`).
use crate::data::auth::{AuthClient, AuthError, Unlock};

use crate::scene_build::pinpad::PadKind;

/// One press on the pad (or the physical keyboard: digits, Backspace, Enter, Escape —
/// `control-people-pin-keypad.js:107-113`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Digit(u8),
    Clear,
    Backspace,
    Cancel,
    Ok,
}

/// What a press made the pad do. `None` from [`PinPad::press`] = stay open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PadOutcome {
    /// A valid 4–8 digit value: the caller closes the pad and applies it.
    Commit(String),
    /// Cancel/Escape (`closePeopleInboxPINKeypad`).
    Cancel,
}

/// The pad's live state.
#[derive(Clone, Debug)]
pub struct PinPad {
    pub kind: PadKind,
    value: String,
    notice: String,
    max_digits: usize,
}

impl PinPad {
    pub fn new(kind: PadKind) -> PinPad {
        PinPad { kind, value: String::new(), notice: String::new(), max_digits: 8 }
    }

    /// Reopen on an existing value (`peopleOpenInboxPINKeypad({value})` keeps it, `:44`).
    pub fn with_value(kind: PadKind, value: &str) -> PinPad {
        let mut p = PinPad::new(kind);
        p.value = digits(value);
        p
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn notice(&self) -> &str {
        &self.notice
    }

    /// `"•"` per digit, `"—"` when empty — the display row's text.
    pub fn display(&self) -> String {
        if self.value.is_empty() {
            "\u{2014}".to_string()
        } else {
            "\u{2022}".repeat(self.value.len())
        }
    }

    pub fn set_notice(&mut self, text: &str) {
        self.notice = text.to_string();
    }

    /// The `wrong passcode` state: clear the entry, show the Control pad's message.
    pub fn set_wrong_pin(&mut self) {
        self.value.clear();
        self.notice = "Wrong passcode. Try again.".into();
    }

    /// The `429` state: clear the entry and show the countdown notice.
    pub fn set_lockout(&mut self, seconds: u32) {
        self.value.clear();
        let s = if seconds == 1 { "" } else { "s" };
        self.notice = format!("Too many wrong passcode attempts. Try again in {seconds} second{s}.");
    }

    /// One press. A pad that has nothing to submit stays open.
    pub fn press(&mut self, key: Key) -> Option<PadOutcome> {
        match key {
            Key::Digit(d) if d <= 9 => {
                if self.value.len() >= self.max_digits {
                    self.notice = "A personal inbox PIN can have at most 8 digits.".into();
                } else {
                    self.value.push(char::from(b'0' + d));
                    self.notice.clear();
                }
                None
            }
            Key::Digit(_) => None,
            Key::Backspace => {
                self.value.pop();
                self.notice.clear();
                None
            }
            Key::Clear => {
                self.value.clear();
                self.notice.clear();
                None
            }
            Key::Cancel => Some(PadOutcome::Cancel),
            Key::Ok => {
                if !valid(&self.value) {
                    self.notice = match self.kind {
                        PadKind::People => "Enter 4\u{2013}8 digits, or tap Cancel.".into(),
                        PadKind::Control => "Enter 4\u{2013}8 digits.".into(),
                    };
                    return None;
                }
                Some(PadOutcome::Commit(std::mem::take(&mut self.value)))
            }
        }
    }
}

/// `^\d{4,8}$` (`control-people.js:110`, `control-people-pin-keypad.js:84`).
pub fn valid(value: &str) -> bool {
    (4..=8).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit())
}

/// `String(v).replace(/\D/g,"").slice(0,8)` (`control-people-pin-keypad.js:4`).
pub fn digits(value: &str) -> String {
    value.chars().filter(char::is_ascii_digit).take(8).collect()
}

/// Why a PIN unlock did not produce a token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PinResult {
    /// A token is now held in memory by the client.
    Unlocked(Unlock),
    /// `401 wrong passcode` — the pad already shows `Wrong passcode. Try again.`.
    WrongPin,
    /// `429` — the pad already shows the countdown notice.
    Lockout { seconds: u32 },
    /// The server refused for another reason (`503` PIN configuration unavailable, no lock
    /// enabled, transport failure) — the caller shows `message`.
    Unavailable(String),
}

/// Submit the pad's value to `POST /api/lock/unlock` and fold the answer back into the pad, so the
/// UI never has to translate an [`AuthError`] itself.
pub fn unlock(auth: &mut AuthClient, pad: &mut PinPad) -> PinResult {
    let value = pad.value().to_string();
    if !valid(&value) {
        pad.press(Key::Ok); // paints the pad's own "Enter 4–8 digits" notice
        return PinResult::Unavailable(pad.notice().to_string());
    }
    match auth.unlock(&value) {
        Ok(u) => PinResult::Unlocked(u),
        Err(AuthError::WrongPin(_)) => {
            pad.set_wrong_pin();
            PinResult::WrongPin
        }
        Err(AuthError::Lockout { seconds, .. }) => {
            pad.set_lockout(seconds);
            PinResult::Lockout { seconds }
        }
        Err(e) => {
            pad.set_notice(&e.message());
            PinResult::Unavailable(e.message())
        }
    }
}
