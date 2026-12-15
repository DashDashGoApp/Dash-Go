//! F10 — the PIN pad reducer, pinned to 1.5.26's own strings and rules
//! (`control-people-pin-keypad.js:63-93`, `control-location-lock.js:284-328`).
//!
//! Non-vacuity: the notices are the frozen app's sentences, character for character (the en dash in
//! `4–8` included, and the note that `--warn` is undefined so the notice is only *styled* as a
//! warning by class, not painted amber).
use dashgo_kiosk::kiosk::pinpad::{digits, valid, Key, PadOutcome, PinPad};
use dashgo_kiosk::scene_build::pinpad::PadKind;

fn open(kind: PadKind) -> PinPad {
    PinPad::new(kind)
}

fn type_pin(pad: &mut PinPad, s: &str) {
    for c in s.chars() {
        pad.press(Key::Digit(c.to_digit(10).expect("digit") as u8));
    }
}

#[test]
fn digits_append_mask_and_cap_at_eight() {
    let mut pad = open(PadKind::People);
    assert_eq!(pad.display(), "\u{2014}", "zero digits paint the em dash");
    type_pin(&mut pad, "482");
    assert_eq!(pad.value(), "482");
    assert_eq!(pad.display(), "\u{2022}\u{2022}\u{2022}");
    type_pin(&mut pad, "61597");
    assert_eq!(pad.value().len(), 8);
    type_pin(&mut pad, "3");
    assert_eq!(pad.value(), "48261597", "the ninth digit is refused");
    assert_eq!(pad.notice(), "A personal inbox PIN can have at most 8 digits.");
}

#[test]
fn backspace_and_clear_edit_and_quiet_the_notice() {
    let mut pad = open(PadKind::People);
    type_pin(&mut pad, "4826");
    pad.press(Key::Backspace);
    assert_eq!(pad.value(), "482");
    assert_eq!(pad.notice(), "");
    pad.press(Key::Clear);
    assert_eq!(pad.value(), "");
    assert_eq!(pad.display(), "\u{2014}");
}

#[test]
fn ok_requires_four_to_eight_digits_with_the_frozen_message() {
    for kind in [PadKind::People, PadKind::Control] {
        let mut pad = open(kind);
        type_pin(&mut pad, "482");
        assert_eq!(pad.press(Key::Ok), None, "3 digits stay open");
        let want = if kind == PadKind::People { "Enter 4\u{2013}8 digits, or tap Cancel." } else { "Enter 4\u{2013}8 digits." };
        assert_eq!(pad.notice(), want);
        pad.press(Key::Digit(6));
        assert_eq!(pad.press(Key::Ok), Some(PadOutcome::Commit("4826".into())));
        assert_eq!(pad.value(), "", "the value is handed over, not kept");
    }
}

#[test]
fn wrong_pin_clears_the_entry_and_shows_the_control_message() {
    let mut pad = open(PadKind::Control);
    type_pin(&mut pad, "1111");
    pad.set_wrong_pin();
    assert_eq!(pad.value(), "");
    assert_eq!(pad.notice(), "Wrong passcode. Try again.");
}

#[test]
fn lockout_notice_matches_1_5_26_pluralisation() {
    let mut pad = open(PadKind::Control);
    type_pin(&mut pad, "12");
    pad.set_lockout(1);
    assert_eq!(pad.notice(), "Too many wrong passcode attempts. Try again in 1 second.");
    pad.set_lockout(42);
    assert_eq!(pad.notice(), "Too many wrong passcode attempts. Try again in 42 seconds.");
    assert_eq!(pad.value(), "", "a lockout clears the entry");
}

#[test]
fn validation_and_digit_sanitising_match_the_js() {
    assert!(valid("4826"));
    assert!(valid("48261597"));
    assert!(!valid("482"));
    assert!(!valid("4826a"));
    assert!(!valid(""));
    assert_eq!(digits(" 4a8-2 6 1234567890"), "48261234", "non-digits stripped, 8 kept");
}
