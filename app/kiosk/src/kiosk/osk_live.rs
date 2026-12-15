//! F9-osk-live — the LIVE on-screen keyboard: the 1.5.26 `shared-osk.js` state machine
//! (`showOSKFor`/`refreshOSKKeys`/`typeChar`/`oskSubmit`, :31-207) driving a real
//! [`TextField`](super::textfield::TextField) through a caret-aware editor.
//!
//! ## State, ported field for field (§2.1 of the K0 matrix)
//! `target` = `_oskTarget`, `layer` = `_oskLayer` (`letters|symbols|numbers`), `shift` =
//! `_oskShift`, `caps` = `_oskCapsLock`, `last_shift_ms` = `_oskLastShiftTap`. State is NOT reset on
//! close (only the target), so a reopen through [`open_for`] is what re-derives layer/shift — the
//! same shape as `hideOSK` (:53-60) followed by `showOSKFor` (:186-207).
//!
//! ## Tap grammar
//! [`press`] takes the token the K0 corpus speaks: a source key label (`"a"`, `"!"`, `"1"`),
//! `"SHIFT"`, `"?123"`, `"ABC"`, `"space"`, `"⌫"`, `"hide"`, `"submit"`, `"↵"` (a multi-line
//! field's newline key, D25-F1) or `"clear"` (the map keyboard). [`token_of`] maps a PAINTED cap
//! (`scene_build::osk::key_at`) onto that same grammar, so a synthetic tap and a recorded corpus
//! tap cannot take different paths.
//!
//! ## Shift / caps (oracle-verified, K0 §2.4)
//! At a SHIFT tap with `Δ = now - last_shift_ms`: `shift && Δ < 700` → `caps = !caps; shift = caps`;
//! else `caps` → both off; else `shift = !shift`. Every tap stores `now`. A typed key while
//! `shift && !caps` clears the shift (:139) — digits and `space` consume it too (A5). Opening a
//! text field latches the one-shot shift ON, a numeric field leaves it off (:190-199).
//!
//! ## D25 deltas
//! **F1** a multi-line field's rows carry `↵` (`layout::osk_rows::osk_tree_live`) and `↵`/Enter
//! insert a newline instead of submitting. **F3** a numeric field (including the promoted
//! `"number"` sites) opens on the digit keypad. **F4** labels are COMPUTED from the live state on
//! every render, so they always match the shift state — 1.5.26's map keyboard kept a build cache
//! that painted the stale label set on a re-open (K0 Q5). **F5** there is no way to clear the
//! target while leaving the keyboard up: [`OskLive::close`]/[`OskLive::clear_target`] are one
//! operation, and `target == None` while `open` is unrepresentable (the struct's invariant).
//!
//! ## Backspace repeat
//! `hold_start`/`hold_tick` give ⌫ a hold: one press immediately, then a repeat after
//! [`REPEAT_DELAY_MS`], every [`REPEAT_EVERY_MS`] after that, all applied through the same
//! caret-aware edit as a tap. D32: the pacing is native (WebKit's era had no repeat at all), the
//! edit result is identical.
use serde_json::Value;

use crate::layout::osk_geom::{KeyBox, OskGeom};
use crate::layout::osk_rows::{is_numeric_mode, osk_mode, osk_submit_label, osk_tree_live};

use super::textfield::{Mode, TextField};

pub const DOUBLE_TAP_MS: i64 = 700; // shared-osk.js:163
pub const REPEAT_DELAY_MS: i64 = 480;
pub const REPEAT_EVERY_MS: i64 = 70;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layer {
    Letters,
    Symbols,
    Numbers,
}

impl Layer {
    pub fn as_str(self) -> &'static str {
        match self {
            Layer::Letters => "letters",
            Layer::Symbols => "symbols",
            Layer::Numbers => "numbers",
        }
    }
}

/// What one key press did. `Changed` = the field's value moved (the host must repaint the body).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edit {
    Idle,
    Changed,
    Newline,
    Hide,
    Submit,
}

#[derive(Clone, Copy, Debug)]
struct Hold {
    /// ms at which the FIRST repeat is due (`press + REPEAT_DELAY_MS`).
    next: i64,
}

/// The live keyboard.
#[derive(Clone, Debug)]
pub struct OskLive {
    pub open: bool,
    /// Index of the field being edited. `Some` exactly while `open` (F5).
    pub target: Option<usize>,
    pub layer: Layer,
    pub shift: bool,
    pub caps: bool,
    pub last_shift_ms: i64,
    /// The target field's mode, mirrored so the rows can be built without borrowing the field.
    pub mode: Mode,
    pub multiline: bool,
    pub submit_label: String,
    /// Count of value-changing presses (diagnostics/non-vacuity for a test).
    pub edits: u32,
    /// How many submits the engine has fired.
    pub submits: u32,
    hold: Option<Hold>,
}

impl Default for OskLive {
    fn default() -> OskLive {
        OskLive {
            open: false,
            target: None,
            layer: Layer::Letters,
            shift: false,
            caps: false,
            last_shift_ms: 0,
            mode: Mode::Text,
            multiline: false,
            submit_label: "Enter".into(),
            edits: 0,
            submits: 0,
            hold: None,
        }
    }
}

impl OskLive {
    pub fn new() -> OskLive { OskLive::default() }

    /// `showOSKFor(input)` (:186-199): bind the field, blur the previous one, derive the entry
    /// state. A numeric mode opens the digit pad with shift/caps off and does NOT reset the shift
    /// clock; every other mode opens letters with the one-shot shift LATCHED and the clock zeroed.
    pub fn open_for(&mut self, idx: usize, f: &mut TextField, _now_ms: i64) {
        // The host owns the OTHER fields' `focused` flag (there is no global field list here), so
        // retargeting is just rebinding `target` plus this field's own flag.
        f.focused = true;
        self.target = Some(idx);
        self.open = true;
        self.mode = f.mode;
        self.multiline = f.multiline;
        self.submit_label = osk_submit_label(&f.submit_label).to_string();
        self.hold = None;
        if f.mode.is_numeric() {
            self.layer = Layer::Numbers;
            self.shift = false;
            self.caps = false;
        } else {
            self.layer = Layer::Letters;
            self.shift = true;
            self.caps = false;
            self.last_shift_ms = 0;
        }
    }

    /// `hideOSK()` (:53-60) + D25-F5: closing and dropping the target are ONE operation, so a
    /// keyboard can never be left painted over a dead target. The field loses focus here too.
    pub fn close(&mut self) {
        self.open = false;
        self.target = None;
        self.hold = None;
    }

    /// D25-F5 spelled out: clearing the target hides the keyboard. Exists so a caller that used to
    /// write `_oskTarget = null` (5 sites in 1.5.26) has a correct single call to make.
    pub fn clear_target(&mut self) { self.close() }

    /// The focused field is no longer there (the app re-rendered, the form closed): hide.
    pub fn blur(&mut self) { self.close() }

    pub fn is_open(&self) -> bool { self.open && self.target.is_some() }

    /// The row tree the live keyboard paints: `refreshOSKKeys` (:128-178) over the CURRENT state,
    /// plus D25-F1's `↵` key on a multi-line field. Recomputed every call — there is no build
    /// cache to go stale (D25-F4).
    pub fn tree(&self) -> Value {
        osk_tree_live(self.mode.as_str(), self.layer.as_str(), self.shift, self.caps, &self.submit_label, self.multiline)
    }

    /// The rendered labels, row by row — what a test (or a screenshot diff) reads.
    pub fn labels(&self) -> Vec<Vec<String>> {
        let t = self.tree();
        t["rows"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .map(|r| {
                        r["k"].as_array()
                            .map(|ks| ks.iter().filter_map(|k| k[0].as_str().map(str::to_string)).collect())
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Does this state paint a numeric pad? (`oskRowsForMode`, :118-122.)
    pub fn numeric(&self) -> bool { is_numeric_mode(osk_mode(self.mode.as_str())) }

    /// The SHIFT state machine (:161-169).
    fn tap_shift(&mut self, now_ms: i64) {
        if self.shift && now_ms - self.last_shift_ms < DOUBLE_TAP_MS {
            self.caps = !self.caps;
            self.shift = self.caps;
        } else if self.caps {
            self.shift = false;
            self.caps = false;
        } else {
            self.shift = !self.shift;
        }
        self.last_shift_ms = now_ms;
    }

    /// One key press from the K0 corpus' token grammar. The field is the live target — a press with
    /// no target is a no-op (:32 `if(!_oskTarget) return;`).
    pub fn press(&mut self, tok: &str, f: &mut TextField, now_ms: i64) -> Edit {
        self.last_press(tok, f, now_ms, true)
    }

    /// A press that came from a HELD key (the repeat driver): no hold bookkeeping of its own.
    fn last_press(&mut self, tok: &str, f: &mut TextField, now_ms: i64, allow_hold: bool) -> Edit {
        if !self.is_open() { return Edit::Idle; }
        let _ = allow_hold;
        match tok {
            "SHIFT" | "CAPS" => {
                self.tap_shift(now_ms);
                Edit::Idle
            }
            "?123" => {
                self.layer = Layer::Symbols;
                Edit::Idle
            }
            "ABC" => {
                self.layer = Layer::Letters;
                Edit::Idle
            }
            "space" => self.type_text(" ", f),
            "⌫" | "backspace" => {
                if f.backspace() {
                    self.edits += 1;
                    Edit::Changed
                } else {
                    Edit::Idle
                }
            }
            "hide" | "Done" => {
                self.close();
                Edit::Hide
            }
            "submit" => {
                // `oskSubmit` (:70-81) hides FIRST, then runs the handler.
                self.close();
                self.submits += 1;
                Edit::Submit
            }
            "↵" | "newline" | "enter" => {
                if f.multiline {
                    if f.insert_newline() {
                        self.edits += 1;
                        Edit::Newline
                    } else {
                        Edit::Idle
                    }
                } else {
                    // Enter on a single-line field IS submit (D25-F1 draws the line at the field's
                    // own type, not at the key).
                    self.close();
                    self.submits += 1;
                    Edit::Submit
                }
            }
            "clear" => {
                f.select_all();
                if f.backspace() {
                    self.edits += 1;
                    Edit::Changed
                } else {
                    Edit::Idle
                }
            }
            ch => self.type_text(ch, f),
        }
    }

    /// `typeChar` (:133-140): uppercase a letter on the letters layer while shift∨caps, insert,
    /// then release a one-shot shift.
    fn type_text(&mut self, ch: &str, f: &mut TextField) -> Edit {
        let mut out = ch.to_string();
        let single = ch.chars().count() == 1;
        let c = ch.chars().next().unwrap_or(' ');
        if single && self.layer == Layer::Letters && c.is_ascii_lowercase() && (self.shift || self.caps) {
            out = c.to_ascii_uppercase().to_string();
        }
        let changed = f.insert(&out);
        if self.shift && !self.caps {
            self.shift = false; // (:139) — ANY typed key consumes the one-shot shift
        }
        if changed {
            self.edits += 1;
            Edit::Changed
        } else {
            Edit::Idle
        }
    }

    /// A tap on a painted cap at `(x, y)`. `None` when the point is not a key of this keyboard.
    pub fn tap(&mut self, geom: &OskGeom, x: f64, y: f64, f: &mut TextField, now_ms: i64) -> Option<Edit> {
        let k = crate::scene_build::osk::key_at(geom, x, y)?;
        let tok = token_of(k)?;
        Some(self.press(&tok, f, now_ms))
    }

    // ---- hold-to-repeat (⌫) ------------------------------------------------------------------

    /// Press-and-hold start: applies the first press immediately and arms the repeat.
    pub fn hold_start(&mut self, tok: &str, f: &mut TextField, now_ms: i64) -> Edit {
        let e = self.press(tok, f, now_ms);
        self.hold = Some(Hold { next: now_ms + REPEAT_DELAY_MS });
        e
    }

    /// Advance a hold: applies every repeat that is due at `now_ms`, returns how many ran.
    pub fn hold_tick(&mut self, now_ms: i64, f: &mut TextField) -> u32 {
        let Some(mut h) = self.hold else { return 0 };
        let mut n = 0;
        while h.next <= now_ms {
            h.next += REPEAT_EVERY_MS;
            if self.last_press("⌫", f, now_ms, false) != Edit::Changed {
                break; // nothing left to delete: the repeat stops
            }
            n += 1;
            if n > 256 { break; } // a bounded burst, never an unbounded loop
        }
        self.hold = Some(h);
        n
    }

    pub fn hold_end(&mut self) { self.hold = None; }
    pub fn holding(&self) -> bool { self.hold.is_some() }
}

/// A painted cap → the corpus token that presses it. `None` for a cap with no action (the label
/// rows always map, so `None` means a key this build does not know).
pub fn token_of(k: &KeyBox) -> Option<String> {
    let cls = |want: &str| k.cls.split_whitespace().any(|c| c == want);
    if cls("space") {
        return Some("space".into());
    }
    if cls("osksubmit") {
        return Some("submit".into());
    }
    match k.label.as_str() {
        "⌫" => Some("⌫".into()),
        "hide" => Some("hide".into()),
        "↵" => Some("↵".into()),
        "?123" => Some("?123".into()),
        "ABC" => Some("ABC".into()),
        "SHIFT" | "CAPS" => Some("SHIFT".into()),
        // A label is painted UPPERCASE while shift∨caps; the SOURCE key is the lowercase letter, so
        // the token is the lowercase form and `type_text` re-applies the shift itself.
        l if l.chars().count() == 1 => Some(l.to_lowercase()),
        _ => None,
    }
}
