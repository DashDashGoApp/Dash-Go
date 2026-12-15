//! `keys` — the hardware keydown vocabulary (T4 D2).
//!
//! `KeyEvent` carries exactly what a real `keydown` carries, so the dispatch layer can
//! reproduce 1.5.26's guards. Keysym → `key`-name translation from X `KeyPress` is D4's
//! job; what lives here is the enum itself plus the mapping for the DOM `key` strings the
//! 1.5.26 JS compares against (collected from every live listener, K0 matrix §5 — see
//! `key_dispatch` for the mapping table).
//!
//! Deliberate fidelity notes (all proven by `tests/input_key_dispatch.rs`):
//! * 1.5.26 never looks at `code`, `repeat` or any modifier except in the single
//!   Ctrl+Alt+T listener, and that one lowercases `key` first (`control-lazy-loader.js:97`)
//!   — so Ctrl+Alt+Shift+T fires too. `repeat` is carried but never consulted.
//! * `Key::Char` keeps the shifted symbol exactly as the DOM reports it (`%` for
//!   Shift+5), because the PIN guard tests `/^\d$/` against `event.key`: Shift+5 producing
//!   `%` would NOT append, while a keypad emitting `key:"5"` with Shift held DOES.

/// The DOM `key` values 1.5.26's keydown handlers compare against, plus a catch-all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    Enter,
    Escape,
    Backspace,
    Delete,
    Space,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    Home,
    End,
    /// An unshifted top-row/numpad digit: the DOM `key` is the digit itself.
    Digit(u8),
    /// Any other single-character `key` (shifted symbols included, kept verbatim).
    Char(char),
    /// Multi-character `key` no 1.5.26 handler names (F1.., MediaPlay, Dead, …).
    Other(String),
}

impl Key {
    /// Map a DOM `key` string. Every arm except `Other` is a string some live 1.5.26
    /// listener actually compares against.
    pub fn from_dom_key(k: &str) -> Key {
        match k {
            "Enter" => Key::Enter,
            "Escape" => Key::Escape,
            "Backspace" => Key::Backspace,
            "Delete" => Key::Delete,
            " " => Key::Space,
            "ArrowLeft" => Key::ArrowLeft,
            "ArrowRight" => Key::ArrowRight,
            "ArrowUp" => Key::ArrowUp,
            "ArrowDown" => Key::ArrowDown,
            "Home" => Key::Home,
            "End" => Key::End,
            _ => {
                let mut it = k.chars();
                let a = it.next();
                let b = it.next();
                match (a, b) {
                    (Some(c), None) if c.is_ascii_digit() => Key::Digit(c as u8 - b'0'),
                    (Some(c), None) => Key::Char(c),
                    _ => Key::Other(k.to_string()),
                }
            }
        }
    }

    /// The DOM `key` string for this key (used by the recorder-side fixtures and by D4
    /// when it needs to hand a `KeyPress` back to a JS-parity layer).
    pub fn dom_key(&self) -> String {
        match self {
            Key::Enter => "Enter",
            Key::Escape => "Escape",
            Key::Backspace => "Backspace",
            Key::Delete => "Delete",
            Key::Space => " ",
            Key::ArrowLeft => "ArrowLeft",
            Key::ArrowRight => "ArrowRight",
            Key::ArrowUp => "ArrowUp",
            Key::ArrowDown => "ArrowDown",
            Key::Home => "Home",
            Key::End => "End",
            Key::Digit(d) => return char::from(b'0' + d).to_string(),
            Key::Char(c) => return c.to_string(),
            Key::Other(s) => s,
        }
        .to_string()
    }

    pub fn digit(&self) -> Option<u8> {
        match self {
            Key::Digit(d) => Some(*d),
            _ => None,
        }
    }

    /// The D37 (Q7) hardware editing set: Left/Right/Home/End/Delete. Routed to a
    /// `TextEdit` action by `key_dispatch`; the caret behaviour itself is D8/D9.
    pub fn is_edit_key(&self) -> bool {
        matches!(self, Key::ArrowLeft | Key::ArrowRight | Key::Home | Key::End | Key::Delete)
    }
}

/// One hardware keydown, as the 1.5.26 listeners see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: Key,
    /// The X KEYCODE the event came from (`8` where a US layout's `1` sits). Carried for D4/D8;
    /// 1.5.26 reads `key` only, so no guard in `key_dispatch` consults it. FX44: a bare `u16`, not
    /// a `format!("Key{code}")` String — decoding an event is on the input path and must not
    /// allocate. [`Self::code_str`] renders the DOM-ish label for the probe line only.
    pub code: u16,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
    /// Auto-repeat. Carried; no 1.5.26 handler inspects it (proven by the `repeat` rows).
    pub repeat: bool,
}

impl KeyEvent {
    /// Build a synthetic event from a DOM `key` string (tests, fixtures, D4 glue).
    pub fn synthetic(key: &str) -> KeyEvent {
        KeyEvent { key: Key::from_dom_key(key), code: 0, ctrl: false, alt: false, shift: false, meta: false, repeat: false }
    }

    /// The `code` label the input probe prints (`"Key38"`), empty for a synthetic event. Allocates,
    /// so it is called from diagnostics only, never per event.
    pub fn code_str(&self) -> String {
        if self.code == 0 { String::new() } else { format!("Key{}", self.code) }
    }

    pub fn with_mods(mut self, ctrl: bool, alt: bool, shift: bool) -> KeyEvent {
        self.ctrl = ctrl;
        self.alt = alt;
        self.shift = shift;
        self
    }

    pub fn repeating(mut self) -> KeyEvent {
        self.repeat = true;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dom_key_round_trips_every_name_1526_compares() {
        for k in ["Enter", "Escape", "Backspace", "Delete", " ", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End", "0", "7", "t", "%"] {
            let key = Key::from_dom_key(k);
            assert_eq!(key.dom_key(), k, "round trip {k}");
        }
        assert_eq!(Key::from_dom_key("F1"), Key::Other("F1".to_string()));
        assert_eq!(Key::from_dom_key("ab"), Key::Other("ab".to_string()));
        assert_eq!(Key::from_dom_key("5").digit(), Some(5));
        assert_eq!(Key::from_dom_key("%").digit(), None);
        assert!(Key::Delete.is_edit_key() && Key::ArrowRight.is_edit_key() && !Key::Backspace.is_edit_key());
    }
}
