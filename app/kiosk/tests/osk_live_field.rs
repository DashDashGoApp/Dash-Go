//! F9-field — the text field and the live keyboard's EDIT semantics: caret moves, selection
//! replace, layer switches, enter/newline by field type, and one case per D25 fix.
//!
//! Every case is a unit of behaviour a device tap can reach; the corpus replay
//! (`osk_live_corpus.rs`) is the 1.5.26 oracle and this file is the part 1.5.26 never had.
use std::cell::RefCell;

use dashgo_kiosk::kiosk::osk_live::{Edit, Layer, OskLive, REPEAT_DELAY_MS, REPEAT_EVERY_MS};
use dashgo_kiosk::kiosk::textfield::{caret_at_x, caret_x, Mode, TextField};
use dashgo_kiosk::render::{load_faces, Replay};

fn replay() -> Option<RefCell<Replay>> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(RefCell::new(Replay::new(load_faces(&dir))))
}

/// A field opened on the keyboard at t=1000 (the shift clock needs a value past the 700 ms window).
fn open(f: &mut TextField) -> OskLive {
    let mut o = OskLive::new();
    o.open_for(0, f, 1000);
    o
}

#[test]
fn typing_inserts_at_the_caret_not_at_the_end() {
    let mut f = TextField::new("ph", "hello", Mode::Text);
    let mut o = open(&mut f);
    f.set_caret(2); // between "he" and "llo"
    o.press("x", &mut f, 1100); // shift is latched on open, so this is "X"
    assert_eq!(f.value(), "heXllo");
    assert_eq!(f.caret(), 3, "the caret follows the insertion");
    o.press("y", &mut f, 1200);
    assert_eq!(f.value(), "heXyllo");
}

#[test]
fn a_selection_is_replaced_by_the_next_key() {
    let mut f = TextField::new("ph", "hello", Mode::Text);
    let mut o = open(&mut f);
    f.select(1, 4); // "ell"
    assert_eq!(f.selection(), Some((1, 4)));
    o.press("i", &mut f, 1100);
    assert_eq!(f.value(), "hIo");
    assert_eq!(f.caret(), 2);
    assert!(!f.has_selection(), "the selection is consumed");
}

#[test]
fn move_left_and_right_collapse_the_selection() {
    let mut f = TextField::new("ph", "abc", Mode::Text);
    f.select_all();
    f.move_right();
    assert_eq!((f.caret(), f.has_selection()), (3, false));
    f.move_left();
    f.move_left();
    assert_eq!(f.caret(), 1);
    f.move_word_right();
    assert_eq!(f.caret(), 3);
}

/// MUTATION TARGET 1: `TextField::backspace` must stop at caret 0. The 1.5.26 engine deleted the
/// value's LAST character no matter where the caret was; a native field that kept that rule would
/// silently eat the end of the string from a caret at the start.
#[test]
fn backspace_at_caret_zero_is_a_no_op() {
    let mut f = TextField::new("ph", "abc", Mode::Text);
    f.set_caret(0);
    assert!(!f.backspace(), "nothing to delete before the caret");
    assert_eq!(f.value(), "abc");
    assert!(f.delete_forward(), "Delete still works from caret 0");
    assert_eq!(f.value(), "bc", "Delete removes the character AFTER the caret");
}

#[test]
fn backspace_deletes_the_selection_then_the_character_before_the_caret() {
    let mut f = TextField::new("ph", "hello", Mode::Text);
    f.select(1, 3);
    assert!(f.backspace());
    assert_eq!(f.value(), "hlo");
    assert_eq!(f.caret(), 1);
    assert!(f.backspace());
    assert_eq!(f.value(), "lo");
    f.set_caret(0);
    assert!(!f.backspace());
    assert_eq!(f.value(), "lo");
}

/// MUTATION TARGET 2: the one-shot shift is consumed by the FIRST typed key (`shared-osk.js:139`).
/// A keyboard that forgot to release it would type "AB" where 1.5.26 types "Ab".
#[test]
fn shift_auto_releases_after_one_letter() {
    let mut f = TextField::new("ph", "", Mode::Text);
    let mut o = open(&mut f);
    assert!(o.shift, "a text field opens with the one-shot shift latched");
    o.press("a", &mut f, 1100);
    assert_eq!(f.value(), "A");
    assert!(!o.shift, "the shift is consumed by the letter");
    o.press("b", &mut f, 1200);
    assert_eq!(f.value(), "Ab");
    // The same rule for a digit and for space (K0 §1 A5).
    o.shift = true;
    o.press("1", &mut f, 1300);
    assert_eq!(f.value(), "Ab1");
    assert!(!o.shift);
    o.shift = true;
    o.press("space", &mut f, 1400);
    assert_eq!(f.value(), "Ab1 ", "space consumes the shift too");
    assert!(!o.shift);
}

#[test]
fn caps_lock_survives_until_it_is_toggled_off() {
    let mut f = TextField::new("ph", "", Mode::Text);
    let mut o = open(&mut f);
    // Three quick SHIFT taps from the latched open state reach caps lock (K0 §2.4).
    for i in 0..3 {
        o.press("SHIFT", &mut f, 1100 + i * 100);
    }
    assert!(o.caps && o.shift);
    o.press("a", &mut f, 1500);
    o.press("b", &mut f, 1600);
    assert_eq!(f.value(), "AB");
    assert_eq!(o.labels()[1][0], "Q", "the caps row reads uppercase");
    o.press("SHIFT", &mut f, 1700); // caps on → off
    assert!(!o.caps && !o.shift);
    o.press("c", &mut f, 1800);
    assert_eq!(f.value(), "ABc");
}

#[test]
fn layer_switch_reaches_symbols_and_back() {
    let mut f = TextField::new("ph", "", Mode::Text);
    let mut o = open(&mut f);
    o.press("?123", &mut f, 1100);
    assert_eq!(o.layer, Layer::Symbols);
    assert_eq!(o.labels()[0][0], "!");
    o.press("!", &mut f, 1200);
    o.press("ABC", &mut f, 1300);
    assert_eq!(o.layer, Layer::Letters);
    o.press("a", &mut f, 1400);
    assert_eq!(f.value(), "!a");
}

#[test]
fn enter_submits_a_single_line_field_and_inserts_a_newline_in_a_textarea() {
    let mut f = TextField::new("ph", "ok", Mode::Text);
    let mut o = open(&mut f);
    assert_eq!(o.press("submit", &mut f, 1100), Edit::Submit);
    assert!(!o.open && o.target.is_none(), "submit hides the keyboard first");
    assert_eq!(o.submits, 1);

    let mut m = TextField::new("ph", "one", Mode::Text).multiline(true);
    let mut mo = open(&mut m);
    assert_eq!(mo.press("enter", &mut m, 1100), Edit::Newline);
    assert_eq!(m.value(), "one\n");
    assert_eq!(m.line_col(), (1, 0), "the caret is on the new second line");
    assert!(mo.open, "a newline does not submit");
    assert_eq!(mo.submits, 0);
}

/// D25-F1: the `↵` key exists on a multi-line TEXT field only.
#[test]
fn the_newline_key_is_painted_only_on_a_multiline_text_field() {
    let mut f = TextField::new("ph", "", Mode::Text);
    let mut o = open(&mut f);
    assert!(!o.labels().iter().flatten().any(|l| l == "↵"), "no newline key on a single-line field");

    let mut m = TextField::new("ph", "", Mode::Text).multiline(true);
    let mut mo = open(&mut m);
    let row = mo.labels().last().cloned().unwrap();
    assert!(row.contains(&"↵".to_string()), "the actions row carries ↵: {row:?}");
    assert_eq!(row.last().map(String::as_str), Some("Enter"), "the submit key keeps the right edge");

    // A numeric field can never take one, even if it were marked multi-line.
    let mut n = TextField::new("ph", "", Mode::Numbers).multiline(true);
    let mut no = open(&mut n);
    assert!(!no.labels().iter().flatten().any(|l| l == "↵"));
}

/// D25-F2: `maxLength` is enforced on OSK input (1.5.26 wrote `.value` directly, which HTML does
/// not constrain — K0 §2.6).
#[test]
fn maxlength_is_enforced_on_text_and_on_the_digit_stream() {
    let mut f = TextField::new("ph", "", Mode::Text).maxlen(3);
    let mut o = open(&mut f);
    for (i, tok) in ["a", "b", "c", "d", "e"].iter().enumerate() {
        o.press(tok, &mut f, 1100 + i as i64 * 100);
    }
    assert_eq!(f.value(), "Abc", "the 4th and 5th characters are refused");

    // A numeric field's cap applies to DIGITS: a "days" field with maxLength=1 cannot be given two.
    let mut n = TextField::new("ph", "", Mode::Numbers).maxlen(1);
    let mut no = open(&mut n);
    no.press("7", &mut n, 1100);
    no.press("9", &mut n, 1200);
    assert_eq!(n.value(), "7");
}

/// D25-F3 + Q38/Q43 (owner D51): the five `"number"` call sites get the digit pad (1.5.26 gave
/// them letters), and an UNRECOGNISED mode still falls back to the text keyboard but is reported
/// once — a mistyped `oskMode` shows up in the kiosk log instead of failing silently.
#[test]
fn number_mode_gets_the_digit_keypad() {
    assert_eq!(Mode::from_dataset("number"), Mode::Numbers);
    assert_eq!(Mode::from_dataset("numbers"), Mode::Numbers);
    assert_eq!(Mode::from_dataset(""), Mode::Text);
    assert_eq!(Mode::from_dataset("text"), Mode::Text);
    assert_eq!(Mode::from_dataset("Number"), Mode::Text, "the dataset value is case-sensitive (1.5.26)");
    assert!(dashgo_kiosk::layout::osk_rows::unknown_mode_warned(), "Q38: the unknown mode was reported");
    let mut f = TextField::new("PIN", "", Mode::from_dataset("number"));
    let mut o = open(&mut f);
    for (i, tok) in ["1", "2", "a", "3"].iter().enumerate() {
        o.press(tok, &mut f, 1100 + i as i64 * 100);
    }
    assert_eq!(f.value(), "123", "letters are not accepted and no letter key is painted");
    assert!(o.numeric());
}

/// D25-F6: a celebration date field takes a one-time `YYYY-MM-DD` (1.5.26 gave it `mmdd` and then
/// rejected anything longer than `MM-DD`).
#[test]
fn a_celebration_field_accepts_a_one_time_date() {
    let m = Mode::celebration(None);
    assert_eq!(m, Mode::Date);
    let mut f = TextField::new("YYYY-MM-DD", "", m);
    let mut o = open(&mut f);
    for (i, d) in "20261225".chars().enumerate() {
        o.press(&d.to_string(), &mut f, 1100 + i as i64 * 100);
    }
    assert_eq!(f.value(), "2026-12-25");
    assert!(o.numeric(), "a date renders the keypad");
}

/// D25-F4: labels always match the LIVE shift state — they are computed per render, so a re-open
/// (or a shift change) can never paint the stale set the map keyboard's build cache produced.
#[test]
fn labels_follow_the_shift_state_on_every_render() {
    let mut f = TextField::new("ph", "", Mode::Text);
    let mut o = open(&mut f);
    assert_eq!(o.labels()[1][0], "Q", "opened with shift latched");
    o.press("a", &mut f, 1100); // consumes the shift
    assert_eq!(o.labels()[1][0], "q", "no rebuild call needed: the labels move with the state");
    o.press("SHIFT", &mut f, 1200);
    assert_eq!(o.labels()[1][0], "Q");
    // A re-open after a session: still derived, never cached.
    o.close();
    o.open_for(0, &mut f, 5000);
    assert_eq!(o.labels()[1][0], "Q", "a re-open latches the shift and its labels agree");
}

/// D25-F5: clearing the target hides the keyboard — there is no "open with no target" state.
#[test]
fn clearing_the_target_hides_the_keyboard() {
    let mut f = TextField::new("ph", "", Mode::Text);
    let mut o = open(&mut f);
    assert!(o.is_open());
    o.clear_target();
    assert!(!o.open && o.target.is_none() && !o.is_open());
    // A press on a dead keyboard is inert (1.5.26's `if(!_oskTarget) return`), and cannot resurrect it.
    assert_eq!(o.press("a", &mut f, 1100), Edit::Idle);
    assert_eq!(f.value(), "");
    assert!(!o.open);
    o.open_for(0, &mut f, 2000);
    o.blur(); // the app re-rendered / the form closed
    assert!(!o.is_open());
}

#[test]
fn holding_backspace_repeats_after_the_delay() {
    let mut f = TextField::new("ph", "abcdefghij", Mode::Text);
    let mut o = open(&mut f);
    assert_eq!(o.hold_start("⌫", &mut f, 1000), Edit::Changed);
    assert_eq!(f.value(), "abcdefghi", "the first press lands immediately");
    assert_eq!(o.hold_tick(1000 + REPEAT_DELAY_MS - 1, &mut f), 0, "nothing before the delay");
    let n = o.hold_tick(1000 + REPEAT_DELAY_MS + REPEAT_EVERY_MS * 3, &mut f);
    assert_eq!(n, 4, "four repeats are due by then");
    assert_eq!(f.value(), "abcde");
    o.hold_end();
    assert!(!o.holding());
    assert_eq!(o.hold_tick(9999, &mut f), 0, "an ended hold never repeats");
}

/// T2c caret metrics: the caret's x is the shaped measurement of the line up to the caret, so it
/// starts at 0, ends at the run width, never goes backwards, and survives the round trip through a
/// tap (`caret_at_x`) at glyph centres.
#[test]
fn caret_metrics_track_the_measured_run() {
    let Some(rp) = replay() else {
        eprintln!("DASHGO_KIOSK_FONTS unset — skipping the caret-metric case");
        return;
    };
    let (sans, _) = dashgo_kiosk::render::fontpresets::preset_stacks("default");
    let mut f = TextField::new("ph", "Hello world", Mode::Text);
    let mut rp = rp.borrow_mut();
    let m = rp.measure("Hello world", sans, 700, 17.0, 0.0);
    f.set_caret(0);
    assert_eq!(caret_x(&f, &mut rp, sans, 700, 17.0, 0.0), 0.0);
    f.set_caret(f.len());
    assert!((caret_x(&f, &mut rp, sans, 700, 17.0, 0.0) - m.width).abs() < 0.01, "the caret at the end is the run width");
    let mut last = -1.0f32;
    for ci in 0..=f.len() {
        f.set_caret(ci);
        let x = caret_x(&f, &mut rp, sans, 700, 17.0, 0.0);
        assert!(x >= last, "caret x is monotonic ({ci})");
        last = x;
    }
    // A tap at the midpoint of a glyph lands on that glyph's boundary; a round trip is stable.
    let mut hits = 0;
    for ci in 1..f.len() {
        f.set_caret(ci);
        let x = caret_x(&f, &mut rp, sans, 700, 17.0, 0.0);
        f.set_caret(0);
        let back = caret_at_x(&f, &mut rp, sans, 700, 17.0, 0.0, x);
        if back == ci {
            hits += 1;
        }
    }
    assert!(hits + 1 >= f.len(), "caret_at_x inverts caret_x at {hits}/{} boundaries", f.len() - 1);
}
