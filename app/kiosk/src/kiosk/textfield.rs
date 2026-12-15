//! F9-textfield — the native TEXT FIELD: the value, the caret, the selection, focus, placeholder,
//! `maxlength`, single-line vs multi-line, and the four 1.5.26 digit FORMATTERS. Pure data + pure
//! edits: no painting (that is `kiosk::textfield_paint`) and no keyboard state (that is
//! `kiosk::osk_live`).
//!
//! ## What 1.5.26 has, and what this adds
//! 1.5.26 has no caret model at all (K0 §1 A12): `oskType` appends and ⌫ slices the LAST character
//! of the formatted value (`app/ui/js/shared-osk.js:31-40`). This field is caret-aware — the
//! caret moves, a selection is replaced by the next key — while every observed 1.5.26 result is
//! preserved at `caret == end` (which is where `showOSKFor` leaves it), so the K0 corpus still
//! replays.
//!
//! ## Formatters (1.5.26 `_formatDateDigits`/`_formatTimeDigits`/`_oskSetValue`, :9-30)
//! The WHOLE value is re-normalised on every change: strip every non-digit, keep the mode's digit
//! cap (`date` 8, `mmdd`/`time` 4, `numbers` unbounded), then re-insert the separators. A
//! separator only appears once a following digit exists (`"2026-1"`, never `"2026-"`). Extra
//! digits are dropped silently. Numeric fields are therefore APPEND-ONLY, exactly as in the web
//! kiosk — a caret inside `2026-11-19` is meaningless when the value is rebuilt from its digits.
//!
//! ## D25 deltas (the six ruled fixes; each has a test)
//! * **F1** `multiline` fields take a newline (`insert_newline`) and the live keyboard paints a
//!   `↵` key for them (`layout::osk_rows::osk_tree_live`).
//! * **F2** `maxlen` is ENFORCED here (`maxLength` was unenforced in 1.5.26: it wrote `.value`
//!   programmatically, which HTML does not constrain — K0 §2.6). For a numeric mode the cap
//!   applies to the DIGIT stream, so `maxLength=1` on a "days" field cannot be defeated by the
//!   formatter's dashes.
//! * **F3** `Mode::from_dataset` maps the five `"number"` call sites — and the inbox PIN — onto
//!   the digit keypad; 1.5.26 left them on the full letter keyboard (K0 §1 A2, §6.6).
//! * **F6** `Mode::celebration` always allows a one-time `YYYY-MM-DD` date, because the field's
//!   own help text and validation accept one (K0 §7 Q8 keeps new celebrations on `mmdd`).
//! F4/F5 are not properties of the field: they live in the live keyboard (`osk_live`).
//!
//! ## Caret metrics (T2c)
//! [`caret_x`] measures the line's text up to the caret with `Replay::measure` — the same shaping
//! the painter uses — and takes the boundary at the caret's character index, so the drawn caret and
//! the drawn glyphs cannot disagree. [`caret_at_x`] is its inverse (`render::measure::hit_test`,
//! ties right), which is what a tap on the field uses.
use crate::render::measure::{hit_test, TextMetrics};
use crate::render::Replay;

/// `dataset.oskMode` (`shared-osk.js:8`). `Text` is the fallback for "" / unset / anything the
/// engine does not recognise — except the real-world `"number"`, which D25-F3 promotes to digits.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Text,
    Date,
    Mmdd,
    Time,
    Numbers,
}

impl Mode {
    /// The dataset value → mode. `"number"` (singular, 5 call sites) is a D25-F3 promotion: the
    /// caller ASKED for digits and 1.5.26 silently gave it the letter keyboard.
    ///
    /// Q38 (owner D51, DELIBERATE DELTA): an UNRECOGNISED `oskMode` still falls back to the text
    /// keyboard (1.5.26's behaviour, and the only sensible one) but is now reported ONCE per
    /// process instead of failing silently — a typo in a call site is visible in the kiosk log.
    pub fn from_dataset(raw: &str) -> Mode {
        match raw {
            "date" => Mode::Date,
            "mmdd" => Mode::Mmdd,
            "time" => Mode::Time,
            // Q38/Q43: the two numeric spellings are ONE pad (`layout::osk_rows::is_numeric_mode`).
            "numbers" | "number" => Mode::Numbers,
            "" | "text" => Mode::Text,
            other => {
                crate::layout::osk_rows::warn_unknown_mode(other);
                Mode::Text
            }
        }
    }

    /// The `oskInput` placeholder inference (`control-content-osk.js:95`, lower-cased):
    /// `yyyy-mm-dd` → date, `mm-dd` → mmdd, `hh:mm` → time, else text.
    pub fn infer(placeholder: &str) -> Mode {
        let ph = placeholder.to_lowercase();
        if ph.contains("yyyy-mm-dd") {
            Mode::Date
        } else if ph.contains("mm-dd") {
            Mode::Mmdd
        } else if ph.contains("hh:mm") {
            Mode::Time
        } else {
            Mode::Text
        }
    }

    /// D25-F6: a celebration date field takes `YYYY-MM-DD` whether the item is new or existing.
    /// 1.5.26 gave a NEW celebration `mmdd` and then rejected anything longer than `MM-DD`
    /// (`control-special-feeds.js:89,95`), so a one-time date was unreachable from the OSK.
    pub fn celebration(_existing: Option<&str>) -> Mode { Mode::Date }

    pub fn is_numeric(self) -> bool { !matches!(self, Mode::Text) }

    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Text => "text",
            Mode::Date => "date",
            Mode::Mmdd => "mmdd",
            Mode::Time => "time",
            Mode::Numbers => "numbers",
        }
    }

    /// Digits the formatter keeps (`_formatDateDigits`/`_formatTimeDigits` slice, :9-19).
    pub fn digit_cap(self) -> Option<usize> {
        match self {
            Mode::Date => Some(8),
            Mode::Mmdd | Mode::Time => Some(4),
            _ => None,
        }
    }

    /// `_oskSetValue` (:20-30) for this mode: the value it would write.
    pub fn format(self, raw: &str) -> String {
        let mut d: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
        if let Some(cap) = self.digit_cap() {
            d.truncate(cap);
        }
        match self {
            Mode::Date => match d.len() {
                0..=4 => d,
                5..=6 => format!("{}-{}", &d[..4], &d[4..]),
                _ => format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..]),
            },
            Mode::Mmdd => if d.len() <= 2 { d } else { format!("{}-{}", &d[..2], &d[2..]) },
            Mode::Time => if d.len() <= 2 { d } else { format!("{}:{}", &d[..2], &d[2..]) },
            _ => d,
        }
    }
}

/// One editable field. `caret`/`anchor` are CHARACTER indices (never byte offsets) so a multi-byte
/// value cannot be split mid-glyph; `caret == anchor` means no selection.
#[derive(Clone, Debug)]
pub struct TextField {
    value: String,
    caret: usize,
    anchor: usize,
    pub placeholder: String,
    pub mode: Mode,
    pub multiline: bool,
    /// D25-F2: the declared `maxLength`, now enforced. `None` = unbounded.
    pub maxlen: Option<usize>,
    /// The OSK submit key's label (`dataset.oskSubmitLabel`, `oskSetSubmit`, :61-69).
    pub submit_label: String,
    pub focused: bool,
    /// Every edit bumps this; a host compares it to know whether the body needs rebuilding.
    pub rev: u64,
}

impl TextField {
    pub fn new(placeholder: &str, value: &str, mode: Mode) -> TextField {
        // The initial value is kept VERBATIM: 1.5.26 only re-normalises on the first OSK edit
        // (K0 §2.5 — `"2026/11/19"` + ⌫ → `"2026-11-1"`), and a field built already-formatted would
        // break the corpus cases that start from a raw value (`"2026-11-"` + ⌫ → `"2026-11"`).
        let value = value.to_string();
        let n = value.chars().count();
        TextField {
            value,
            caret: n,
            anchor: n,
            placeholder: placeholder.to_string(),
            mode,
            multiline: false,
            maxlen: None,
            submit_label: "Enter".into(),
            focused: false,
            rev: 0,
        }
    }

    pub fn multiline(mut self, on: bool) -> TextField { self.multiline = on; self }
    pub fn maxlen(mut self, n: usize) -> TextField { self.maxlen = Some(n); self }
    pub fn submit_label(mut self, l: &str) -> TextField { self.submit_label = l.to_string(); self }
    /// `oskInput`'s inference path, for a field built from its placeholder alone.
    pub fn inferred(placeholder: &str, value: &str) -> TextField {
        TextField::new(placeholder, value, Mode::infer(placeholder))
    }

    pub fn value(&self) -> &str { &self.value }
    pub fn caret(&self) -> usize { self.caret }
    pub fn len(&self) -> usize { self.value.chars().count() }
    pub fn is_empty(&self) -> bool { self.value.is_empty() }
    pub fn placeholder_or_value(&self) -> (&str, bool) {
        if self.value.is_empty() { (&self.placeholder, true) } else { (&self.value, false) }
    }

    /// The selection as `(start, end)`, `None` when the caret is collapsed.
    pub fn selection(&self) -> Option<(usize, usize)> {
        if self.caret == self.anchor { None } else { Some((self.caret.min(self.anchor), self.caret.max(self.anchor))) }
    }

    pub fn has_selection(&self) -> bool { self.selection().is_some() }

    /// Byte offset of character index `ci` (clamped to the value's length).
    fn byte_at(&self, ci: usize) -> usize {
        self.value.char_indices().nth(ci).map_or(self.value.len(), |(b, _)| b)
    }

    /// Place the caret (collapsing any selection) — a tap on the field.
    pub fn set_caret(&mut self, ci: usize) {
        self.caret = ci.min(self.len());
        self.anchor = self.caret;
    }

    /// Select `[a, b)` (either order); the caret goes to `b`.
    pub fn select(&mut self, a: usize, b: usize) {
        let n = self.len();
        self.anchor = a.min(n);
        self.caret = b.min(n);
    }

    pub fn select_all(&mut self) { self.anchor = 0; self.caret = self.len(); }

    pub fn move_left(&mut self) { self.set_caret(self.caret.saturating_sub(1)); }
    pub fn move_right(&mut self) { self.set_caret(self.caret + 1); }
    pub fn move_home(&mut self) { self.set_caret(0); }
    pub fn move_end(&mut self) { self.set_caret(self.len()); }

    /// Move to the previous word boundary (whitespace run, then a word) — a long press gesture.
    pub fn move_word_left(&mut self) {
        let chars: Vec<char> = self.value.chars().collect();
        let mut i = self.caret;
        while i > 0 && chars[i - 1].is_whitespace() { i -= 1; }
        while i > 0 && !chars[i - 1].is_whitespace() { i -= 1; }
        self.set_caret(i);
    }
    pub fn move_word_right(&mut self) {
        let chars: Vec<char> = self.value.chars().collect();
        let mut i = self.caret;
        while i < chars.len() && !chars[i].is_whitespace() { i += 1; }
        while i < chars.len() && chars[i].is_whitespace() { i += 1; }
        self.set_caret(i);
    }

    /// Replace the selection (or nothing) with `s`. Returns whether the value changed.
    ///
    /// Numeric modes go through the formatter, so an insertion is really "append the digit and
    /// re-normalise": the value the caller asked for is whatever the digits now spell.
    pub fn insert(&mut self, s: &str) -> bool {
        if s.is_empty() { return false; }
        let before = self.value.clone();
        if self.mode.is_numeric() {
            // Append-only + whole-value formatter (1.5.26 `_oskSetValue`), with the F2 cap applied
            // to the DIGIT stream so a separator never eats a slot.
            let mut digits: String = self.value.chars().filter(|c| c.is_ascii_digit()).collect();
            let add: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
            let room = self.maxlen.map_or(usize::MAX, |m| m.saturating_sub(digits.chars().count()));
            digits.extend(add.chars().take(room));
            self.value = self.mode.format(&digits);
            self.caret = self.len();
            self.anchor = self.caret;
        } else {
            let (start, end) = self.selection().unwrap_or((self.caret, self.caret));
            let text = self.line_safe(s);
            let room = self.maxlen.map_or(usize::MAX, |m| m.saturating_sub(self.len() - (end - start)));
            let take: String = text.chars().take(room).collect();
            if take.is_empty() { return false; }
            let (b0, b1) = (self.byte_at(start), self.byte_at(end));
            self.value.replace_range(b0..b1, &take);
            let n = take.chars().count();
            self.caret = start + n;
            self.anchor = self.caret;
        }
        let changed = self.value != before;
        if changed { self.rev += 1; }
        changed
    }

    /// A single-line field cannot hold a newline (a paste of `"a\nb"` lands as `"ab"`); a
    /// multi-line one keeps it. Tab and other control characters are dropped from both.
    fn line_safe(&self, s: &str) -> String {
        s.chars()
            .filter(|c| c == &'\n' && self.multiline || !c.is_control())
            .collect()
    }

    /// D25-F1: the `↵` key's action. False on a single-line field (the key is not painted there).
    pub fn insert_newline(&mut self) -> bool {
        if !self.multiline { return false; }
        self.insert("\n")
    }

    /// ⌫: delete the selection, else the character BEFORE the caret (caret-aware — 1.5.26 always
    /// sliced the value's last character; at `caret == end` the two agree, which is why every K0
    /// corpus case still replays). False at caret 0 with no selection: nothing happens.
    pub fn backspace(&mut self) -> bool {
        if let Some((a, b)) = self.selection() {
            return self.delete_range(a, b);
        }
        if self.mode.is_numeric() {
            // 1.5.26's rule verbatim (`oskType("\b")` → `_oskSetValue(value.slice(0,-1))`): drop the
            // last character of the FORMATTED value, then re-normalise. That is why ⌫ "removes
            // exactly one digit" (`"08:0"` → `"08"`) yet is a no-op-looking drop on a trailing
            // separator (`"2026-11-"` → `"2026-11"`) — a numeric field is append-only, so the caret
            // is always at the end and this is also its caret-aware form.
            let mut chars: Vec<char> = self.value.chars().collect();
            if chars.pop().is_none() { return false; }
            let raw: String = chars.into_iter().collect();
            let before = self.value.clone();
            self.value = self.mode.format(&raw);
            self.caret = self.len();
            self.anchor = self.caret;
            let changed = self.value != before;
            if changed { self.rev += 1; }
            return changed;
        }
        if self.caret == 0 { return false; }
        self.delete_range(self.caret - 1, self.caret)
    }

    /// `Delete`: the character AFTER the caret.
    pub fn delete_forward(&mut self) -> bool {
        if let Some((a, b)) = self.selection() {
            return self.delete_range(a, b);
        }
        if self.caret >= self.len() { return false; }
        self.delete_range(self.caret, self.caret + 1)
    }

    fn delete_range(&mut self, a: usize, b: usize) -> bool {
        let (b0, b1) = (self.byte_at(a), self.byte_at(b));
        let before = self.value.clone();
        self.value.replace_range(b0..b1, "");
        if self.mode.is_numeric() {
            // The formatter owns the shape: re-normalise the digits that are left.
            let digits: String = self.value.chars().filter(|c| c.is_ascii_digit()).collect();
            self.value = self.mode.format(&digits);
        }
        self.caret = a;
        self.anchor = a;
        let changed = self.value != before;
        if changed { self.rev += 1; }
        changed
    }

    /// `(line, column)` of the caret in a multi-line value (`\n`-separated).
    pub fn line_col(&self) -> (usize, usize) {
        let mut line = 0;
        let mut col = 0;
        for (i, ch) in self.value.chars().enumerate() {
            if i >= self.caret { break; }
            if ch == '\n' { line += 1; col = 0; } else { col += 1; }
        }
        (line, col)
    }

    /// Put the caret at the start of line `line` of a multi-line value (a tap on that line).
    pub fn set_caret_line(&mut self, line: usize) {
        let start: usize = self.value.split('\n').take(line).map(|l| l.chars().count() + 1).sum();
        self.set_caret(start.min(self.len()));
    }

    /// The caret's own line's text (the run the caret is drawn after).
    pub fn caret_line_text(&self) -> String {
        self.value.split('\n').nth(self.line_col().0).unwrap_or("").to_string()
    }
}

/// T2c: the caret's x inside its line, from the SAME shaped measurement the painter uses.
/// `caret[boundary_at_char(col)]` — a ligature or a combining cluster puts the caret on the
/// interpolated cluster boundary WebKit uses, not on a per-code-point guess.
pub fn caret_x(f: &TextField, rp: &mut Replay, stack: &str, weight: u32, px: f32, ls: f32) -> f32 {
    let (_, col) = f.line_col();
    let text = f.caret_line_text();
    if text.is_empty() {
        return 0.0;
    }
    let m = rp.measure(&text, stack, weight, px, ls);
    let b = m.boundary_at_char(col.min(text.chars().count()));
    line_caret_x(&m, b)
}

/// The caret x for boundary `b` of a measured line (0 at the start, `width` at the end).
pub fn line_caret_x(m: &TextMetrics, b: usize) -> f32 { m.caret_x(b) }

/// The reverse of [`caret_x`]: a tap at run-local `x` on the caret's line → the character index the
/// caret should take (`hit_test`, ties right).
pub fn caret_at_x(f: &TextField, rp: &mut Replay, stack: &str, weight: u32, px: f32, ls: f32, x: f32) -> usize {
    let text = f.caret_line_text();
    if text.is_empty() {
        return f.caret();
    }
    let m = rp.measure(&text, stack, weight, px, ls);
    let b = hit_test(&m, x);
    let ci = m.boundaries.get(b).copied().unwrap_or(0) as usize;
    // Line-relative → absolute: add the characters of every line before this one.
    let line = f.line_col().0;
    let before: usize = f.value().split('\n').take(line).map(|l| l.chars().count() + 1).sum();
    (before + ci).min(f.len())
}
