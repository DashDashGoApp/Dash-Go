//! `keysyms` — X11 keysym → DOM `key` string (T4 D4). Pure table, no X connection.
//!
//! X11 keysym numeric values are fixed by the X11 protocol (X11/keysymdef.h); the DOM
//! `key` strings are the ones 1.5.26's listeners compare against (`keys::Key`).
//! Latin-1 keysyms 0x0020..=0x00FF equal their Unicode code point by protocol, and
//! 0x01000000+cp keysyms carry a full code point; both are handled arithmetically.
//! Keysyms we name map to a stable DOM `key`; the rest become `Key::Other` names
//! ("F13" style for function keys, `Unmapped(0x…)` for unknown) so the dispatch layer
//! (D2) sees exactly what WebKit's keydown would have carried.

/// X11/keysymdef.h values this module names explicitly (protocol constants, verbatim).
pub mod ks {
    pub const BACKSPACE: u32 = 0xff08;
    pub const TAB: u32 = 0xff09;
    pub const CLEAR: u32 = 0xff0b;
    pub const ENTER: u32 = 0xff0d;
    pub const PAUSE: u32 = 0xff13;
    pub const ESCAPE: u32 = 0xff1b;
    pub const PAGE_UP: u32 = 0xff55;
    pub const PAGE_DOWN: u32 = 0xff56;
    pub const END: u32 = 0xff57;
    pub const HOME: u32 = 0xff50;
    pub const LEFT: u32 = 0xff51;
    pub const UP: u32 = 0xff52;
    pub const RIGHT: u32 = 0xff53;
    pub const DOWN: u32 = 0xff54;
    pub const INSERT: u32 = 0xff63;
    pub const DELETE: u32 = 0xffff;
    pub const KP_SPACE: u32 = 0xff80;
    pub const KP_TAB: u32 = 0xff89;
    pub const KP_ENTER: u32 = 0xff8d;
    pub const KP_BEGIN: u32 = 0xff8e;
    pub const KP_HOME: u32 = 0xff95;
    pub const KP_LEFT: u32 = 0xff96;
    pub const KP_UP: u32 = 0xff97;
    pub const KP_RIGHT: u32 = 0xff98;
    pub const KP_DOWN: u32 = 0xff99;
    pub const KP_END: u32 = 0xff9d;
    // 0xff9e is KP_Prior/Page_Up AND KP_Insert (X11 alias); we name it Insert.
    pub const KP_INSERT: u32 = 0xff9e;
    // 0xff9f is KP_Next/Page_Down AND KP_Delete (X11 alias); we name it Delete.
    pub const KP_DELETE: u32 = 0xff9f;
    pub const KP_ADD: u32 = 0xffab;
    pub const KP_SUBTRACT: u32 = 0xffad;
    pub const KP_MULTIPLY: u32 = 0xffaa; // 0xffaa is KP_Multiply AND KP_Separator
    pub const KP_DIVIDE: u32 = 0xffaf;
    pub const F1: u32 = 0xffbe;
    pub const F12: u32 = 0xffc9;
    pub const F13: u32 = 0xffca;
    pub const F24: u32 = 0xffe0;
    pub const SHIFT_L: u32 = 0xffe1;
    pub const SHIFT_R: u32 = 0xffe2;
    pub const CONTROL_L: u32 = 0xffe3;
    pub const CONTROL_R: u32 = 0xffe4;
    pub const CAPS_LOCK: u32 = 0xffe5;
    pub const SHIFT_L_LOCK: u32 = 0xffe6;
    pub const META_L: u32 = 0xffe7;
    pub const META_R: u32 = 0xffe8;
    pub const ALT_L: u32 = 0xffea;
    pub const ALT_R: u32 = 0xffeb;
    pub const SUPER_L: u32 = 0xffec;
    pub const SUPER_R: u32 = 0xffed;
    pub const HYPER_L: u32 = 0xffee;
    pub const HYPER_R: u32 = 0xffef;
    pub const NUM_LOCK: u32 = 0xff7f;
    /// Empty slot in a keycode→keysym table (`NoSymbol`).
    pub const NO_SYMBOL: u32 = 0;
}

/// Keysyms that ARE modifier keys. A keydown for these still produces a DOM keydown
/// ("Shift", "Control", …) — 1.5.26's Ctrl+Alt+T listener needs the Control/Alt pairs.
pub fn is_modifier_keysym(sym: u32) -> bool {
    (ks::SHIFT_L..=ks::HYPER_R).contains(&sym)
        || matches!(sym, ks::CAPS_LOCK | ks::NUM_LOCK | ks::CLEAR)
}

/// The DOM `key` string for an X keysym (already shift-resolved: X11's shift level is
/// chosen by `select_level`, exactly like `XLookupString` does, so Shift+5 arrives as
/// percent and yields `Char('%')` like the DOM does).
pub fn keysym_to_dom_key(sym: u32) -> String {
    // Latin-1 block == code points; space included (" " like the DOM).
    if (0x0020..=0x007e).contains(&sym) || (0x00a0..=0x00ff).contains(&sym) {
        return (sym as u8 as char).to_string();
    }
    // Unicode-range keysyms: 0x01000000 + code point.
    if (0x0100_0000..=0x0110_ffff).contains(&sym)
        && let Some(c) = char::from_u32(sym - 0x0100_0000) { return c.to_string(); }
    let named: &'static str = match sym {
        ks::BACKSPACE => "Backspace",
        ks::TAB => "Tab",
        ks::CLEAR => "Clear",
        ks::ENTER | ks::KP_ENTER => "Enter",
        ks::PAUSE => "Pause",
        ks::ESCAPE => "Escape",
        ks::PAGE_UP => "Page_Up",
        ks::PAGE_DOWN => "Page_Down",
        ks::END | ks::KP_END => "End",
        ks::HOME | ks::KP_HOME => "Home",
        ks::LEFT => "ArrowLeft",
        ks::UP => "ArrowUp",
        ks::RIGHT => "ArrowRight",
        ks::DOWN => "ArrowDown",
        ks::INSERT | ks::KP_INSERT => "Insert",
        ks::DELETE | ks::KP_DELETE => "Delete",
        ks::KP_SPACE => " ",
        ks::KP_TAB => "Tab",
        ks::KP_BEGIN => "Home",
        ks::KP_LEFT => "ArrowLeft",
        ks::KP_UP => "ArrowUp",
        ks::KP_RIGHT => "ArrowRight",
        ks::KP_DOWN => "ArrowDown",
        ks::KP_ADD => "+",
        ks::KP_SUBTRACT => "-",
        ks::KP_MULTIPLY => "*",
        ks::KP_DIVIDE => "/",
        ks::CAPS_LOCK => "CapsLock",
        ks::NUM_LOCK => "NumLock",
        ks::SHIFT_L | ks::SHIFT_R | ks::SHIFT_L_LOCK => "Shift",
        ks::CONTROL_L | ks::CONTROL_R => "Control",
        ks::META_L | ks::META_R => "Meta",
        ks::ALT_L | ks::ALT_R => "Alt",
        ks::SUPER_L | ks::SUPER_R => "Meta", // WebKit reports Super as `Meta`
        ks::HYPER_L | ks::HYPER_R => "Hyper",
        _ => return named_fallback(sym),
    };
    named.to_string()
}

/// Digits: the DOM `key` for the top row and keypad digits is the digit itself.
pub fn keysym_digit(sym: u32) -> Option<u8> {
    if (0x0030..=0x0039).contains(&sym) { return Some((sym - 0x0030) as u8); }
    if (0xffb0..=0xffb9).contains(&sym) { return Some((sym - 0xffb0) as u8); } // KP_0..KP_9
    None
}

fn named_fallback(sym: u32) -> String {
    if (ks::F1..=ks::F12).contains(&sym) { return format!("F{}", sym - ks::F1 + 1); }
    if (ks::F13..=ks::F24).contains(&sym) { return format!("F{}", sym - ks::F13 + 13); }
    // Dead accents etc.: DOM key is the composed char only after a second key; WebKit
    // reports the dead key name — keep a stable Other name.
    format!("Unmapped(0x{sym:04x})")
}
