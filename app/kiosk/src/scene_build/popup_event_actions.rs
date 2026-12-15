//! `calendarWritebackEventActions` (`app/ui/js/calendar-writeback.js:106-145`) as the event popup
//! paints it: a `.calendar-writeback-actions` section holding one note and the action row —
//! `Manage event` when `canEdit`, `Manage recurring event` when ANY recurrence capability exists
//! (`:137-138`), and `Delete event` when `canDelete` (`:141`), with the PIN hint replacing Delete
//! when it is unavailable. Split out of `popup_event` to stay inside the 400-line budget.
//!
//! Geometry from `dashboard/calendar-writeback.css:5-10`: section `display:grid; gap:9px;
//! margin-top:14px; padding-top:12px; border-top:1px solid var(--line-soft)`; note 13 px / 1.35
//! (floors to 17); row `flex; gap:8px` with `flex-wrap:wrap`; buttons `min-height:46px;
//! padding:9px 13px; border:1px; border-radius:10px`, font inherited from `#popbody` (17 px / 1.4 ->
//! 23 px line box). A third button can therefore WRAP to a second row and grow the section.
//! Witness: `fixtures/visual/scenes/evpop3_1920x1080.json` in `tests/popup_event_capture.rs`.
use crate::render::Replay;

use super::keys::seg;
use super::popup_event::{font, four, measure, mk_style, paint_run, EventFacts, Tokens, SANS};

impl EventFacts {
    /// Does the writeback section paint at all? 1.5.26's `section` stays `<section hidden>` (nothing
    /// on the glass) until the answer gives it a note OR a button (`calendar-writeback.js:113-144`).
    pub fn wb_section(&self) -> bool {
        self.writeback || self.writeback_recurring || self.writeback_note.is_some()
    }
}

use super::Builder;

/// `.calendar-writeback-note` 13 px / 1.35 (floored to a 17 px line box).
pub(super) const NOTE_FS: f64 = 13.0;
pub(super) const NOTE_LH: f64 = 17.0;
/// `.calendar-writeback-btn` `min-height:46px`.
pub(super) const BTN_H: f64 = 46.0;
/// The row's `gap:8px`.
pub(super) const ROW_GAP: f64 = 8.0;
/// The section box up to (not including) the button row.
pub(super) const SECTION_HEAD: f64 = 1.0 + 12.0 + NOTE_LH + 9.0;

const NOTE: &str = "Dashboard edits save locally first. Remote calendar sync follows.";

/// The note 1.5.26 paints IN PLACE OF Delete when the calendar has no PIN (`:144`).
pub(super) const PIN_HINT: &str = "Set and unlock a Dashboard Control PIN to allow deleting one-time events.";

/// The four NON-READY arms of `calendarWritebackEventActions` (`calendar-writeback.js:122-135`):
/// every one of them paints its note and RETURNS, so the section carries no action row at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WbNote {
    /// `calendarWritebackAttentionNote("Sync conflict", …)` — `:122-125`.
    Conflict,
    /// `calendarWritebackAttentionNote("Connection repair", …)` — `:126-129`.
    Repair,
    /// `div.calendar-writeback-note` "Dashboard calendar edits are off. …" — `:130-133`.
    MasterOff,
    /// `div.calendar-writeback-note` "Dashboard edits are disabled for this calendar. …" — `:134-137`.
    CalendarOff,
}

impl WbNote {
    /// `cap.state` → the arm it paints (`calendarWritebackEventCapability`, `:52-82`).
    pub fn of(state: &str) -> Option<WbNote> {
        match state {
            "conflict" => Some(WbNote::Conflict),
            "repair-needed" => Some(WbNote::Repair),
            "master-off" => Some(WbNote::MasterOff),
            "calendar-off" => Some(WbNote::CalendarOff),
            _ => None,
        }
    }
    /// `calendarWritebackAttentionNote`'s `strong.calendar-writeback-note-title` — the boxed arms
    /// only (`:52-56`).
    pub fn title(self) -> Option<&'static str> {
        match self {
            WbNote::Conflict => Some("Sync conflict"),
            WbNote::Repair => Some("Connection repair"),
            WbNote::MasterOff | WbNote::CalendarOff => None,
        }
    }
    /// The sentence: the `span.calendar-writeback-note-copy`, or the plain note div's own text.
    pub fn copy(self) -> &'static str {
        match self {
            WbNote::Conflict => "Normal event changes are paused to protect both versions. Resolve this calendar in Calendar Manager.",
            WbNote::Repair => "This calendar needs one deliberate repair before it can sync. Use Repair connection in Calendar Manager.",
            WbNote::MasterOff => "Dashboard calendar edits are off. Turn them on in Calendar Manager to edit this private calendar.",
            WbNote::CalendarOff => "Dashboard edits are disabled for this calendar. Enable them in Calendar Manager to change this event.",
        }
    }
    /// `.calendar-writeback-note.error` (`dashboard/calendar-writeback.css:6`): a boxed `--panel`
    /// card with a 1 px `--danger` border, a 4 px left edge, 10/12 padding and a 4 px grid gap.
    pub fn is_error(self) -> bool {
        self.title().is_some()
    }
}

/// `.calendar-writeback-note-title` 13 px / 1.2 (15.6 FLOORED).
const TITLE_LH: f64 = 15.0;
/// `.calendar-writeback-note-copy` 13 px / 1.38 (17.94 FLOORED).
const COPY_LH: f64 = 17.0;
/// `.calendar-writeback-note.error`'s `padding:10px 12px` / `gap:4px` / `border-left:4px`.
const ERR_PAD_Y: f64 = 10.0;
const ERR_PAD_X: f64 = 12.0;
const ERR_GAP: f64 = 4.0;
const ERR_EDGE: f64 = 4.0;
/// Everything the error box paints ABOVE its wrapped copy: 1 px top + 1 px bottom border, the
/// 10 px padding, the 15 px title box and the 4 px grid gap.
const ERR_HEAD: f64 = 2.0 + 2.0 * ERR_PAD_Y + TITLE_LH + ERR_GAP;

/// The width the note's copy wraps into: the boxed arm loses its borders (4 left + 1 right) and
/// both 12 px paddings (`calendar-writeback.css:6`); a plain note wraps at the body width.
fn note_w(w: f64, note: WbNote) -> f64 {
    if note.is_error() { (w - ERR_EDGE - 1.0 - 2.0 * ERR_PAD_X).max(20.0) } else { w }
}

fn copy_lines(rp: &mut Replay, w: f64, note: WbNote) -> Vec<String> {
    super::paint::wrap_lines(note.copy(), w, &mut |s| super::popup_event::measure(rp, s, SANS, 400, NOTE_FS))
}

/// Row ids the router reads back (`0` = Manage event, `1` = Manage recurring event, `2` = Delete).
pub(super) const HIT_MANAGE: u16 = 0;
pub(super) const HIT_RECUR: u16 = 1;
pub(super) const HIT_DELETE: u16 = 2;

/// The buttons this capability paints, in JS append order (`:139-142`).
fn labels(facts: &EventFacts) -> Vec<(u16, &'static str, &'static str)> {
    let mut out = Vec::new();
    if facts.writeback {
        out.push((HIT_MANAGE, "Manage event", "primary"));
    }
    if facts.writeback_recurring {
        out.push((HIT_RECUR, "Manage recurring event", "primary"));
    }
    if facts.writeback && !facts.writeback_pin {
        out.push((HIT_DELETE, "Delete event", "danger"));
    }
    out
}

/// How many flex rows the wrapped button row needs at width `w` (`flex-wrap:wrap; gap:8px`).
fn row_lines(rp: &mut Replay, w: f64, facts: &EventFacts) -> f64 {
    let (mut lines, mut x) = (1.0, 0.0);
    for (_, label, _) in labels(facts) {
        let bw = lu(measure(rp, label, SANS, 760, 17.0) + 28.0); // 9+13 padding + 1+1 border per side
        if x > 0.0 && x + bw > w {
            lines += 1.0;
            x = 0.0;
        }
        x += bw + ROW_GAP;
    }
    lines
}

/// The section's own height: for a NON-READY state just the note under the `padding-top:12px`
/// (plus the error card's border, padding, title and gap); otherwise the fixed head, the wrapped
/// button rows, and — when Delete is unavailable — the `9px` grid gap plus the wrapped PIN hint
/// (`div.calendar-writeback-note`).
pub(super) fn section_h(rp: &mut Replay, w: f64, facts: &EventFacts) -> f64 {
    if let Some(note) = facts.writeback_note {
        let lines = copy_lines(rp, note_w(w, note), note).len().max(1) as f64;
        return 1.0 + 12.0
            + if note.is_error() { ERR_HEAD + lines * COPY_LH } else { lines * NOTE_LH };
    }
    let rows = row_lines(rp, w, facts);
    let mut h = SECTION_HEAD + rows * BTN_H + (rows - 1.0) * ROW_GAP;
    if facts.writeback_pin {
        let lines = super::paint::wrap_lines(PIN_HINT, w, &mut |s| super::popup_event::measure(rp, s, SANS, 400, NOTE_FS)).len().max(1) as f64;
        h += 9.0 + lines * NOTE_LH;
    }
    h
}

/// The note-only section: `root.appendChild(calendarWritebackAttentionNote(…))` (`:122-125`,
/// `:126-129`) or the plain `div.calendar-writeback-note` (`:130-137`). Nothing else is painted —
/// each of those arms RETURNS before the action row, so no button is ever hit here.
fn paint_note(b: &mut Builder, tk: &Tokens, rp: &mut Replay, key: &str, ox: f64, y: f64, w: f64, note: WbNote) {
    let top = y + 1.0 + 12.0;
    if !note.is_error() {
        let k = format!("{key}>{}", seg("div", &["calendar-writeback-note"], None, 0));
        for (i, line) in copy_lines(rp, w, note).iter().enumerate() {
            paint_run(b, &format!("{k}~t{i}"), &tk.dim, SANS, NOTE_FS, "400", NOTE_LH, ox, top + i as f64 * NOTE_LH, line, rp);
        }
        return;
    }
    // `div.calendar-writeback-note.error`: `border:1px solid var(--danger)` + `border-left:4px`,
    // `border-radius:10px`, `background:var(--panel)`, `padding:10px 12px`, `gap:4px`.
    let box_key = format!("{key}>{}", seg("div", &["calendar-writeback-note", "error"], None, 0));
    let lines = copy_lines(rp, note_w(w, note), note).len().max(1) as f64;
    b.push_box(
        [ox, top, w, ERR_HEAD + lines * COPY_LH],
        &mk_style(&tk.panel, [1.0, 1.0, 1.0, ERR_EDGE], four(&tk.danger), [10.0; 4], "", font(SANS, 13.0, "400", COPY_LH)),
        &box_key,
    );
    let tx = ox + ERR_EDGE + ERR_PAD_X;
    if let Some(title) = note.title() {
        // `strong.calendar-writeback-note-title`: 13 / 1.2, weight 850, `var(--danger)`.
        let tk_key = format!("{box_key}>{}", seg("strong", &["calendar-writeback-note-title"], None, 0));
        paint_run(b, &format!("{tk_key}~t0"), &tk.danger, SANS, NOTE_FS, "850", TITLE_LH, tx, top + 1.0 + ERR_PAD_Y, title, rp);
    }
    // `span.calendar-writeback-note-copy`: `var(--fg)`, 1.38.
    let ck = format!("{box_key}>{}", seg("span", &["calendar-writeback-note-copy"], None, 1));
    let cy = top + 1.0 + ERR_PAD_Y + TITLE_LH + ERR_GAP;
    for (i, line) in copy_lines(rp, note_w(w, note), note).iter().enumerate() {
        paint_run(b, &format!("{ck}~t{i}"), &tk.fg, SANS, NOTE_FS, "400", COPY_LH, tx, cy + i as f64 * COPY_LH, line, rp);
    }
}

/// Paint the actions section at `(ox, y)`, width `w`; returns every button box it painted.
pub(super) fn paint_actions(b: &mut Builder, tk: &Tokens, rp: &mut Replay, body_key: &str, ox: f64, y: f64, w: f64, facts: &EventFacts) -> Vec<(u16, [f64; 4])> {
    let mut out: Vec<(u16, [f64; 4])> = Vec::new();
    let key = format!("{body_key}>{}", seg("section", &["calendar-writeback-actions"], None, 0));
    // Only the top edge paints: `border-top:1px solid var(--line-soft)` over no background.
    b.push_box(
        [ox, y, w, section_h(rp, w, facts)],
        &mk_style("rgba(0, 0, 0, 0)", [1.0, 0.0, 0.0, 0.0], [tk.line_soft.clone(), String::new(), String::new(), String::new()], [0.0; 4], "", font(SANS, 13.0, "400", NOTE_LH)),
        &key,
    );
    if let Some(note) = facts.writeback_note {
        paint_note(b, tk, rp, &key, ox, y, w, note);
        return out;
    }
    let note = format!("{key}>{}~t0", seg("div", &["calendar-writeback-note"], None, 0));
    paint_run(b, &note, &tk.dim, SANS, NOTE_FS, "400", NOTE_LH, ox, y + 1.0 + 12.0, NOTE, rp);
    let row = format!("{key}>{}", seg("div", &["calendar-writeback-action-row"], None, 1));
    let row_y = y + 1.0 + 12.0 + NOTE_LH + 9.0;
    let (mut bx, mut by) = (ox, row_y);
    for (n, (id, label, cls)) in labels(facts).iter().enumerate() {
        let bw = lu(measure(rp, label, SANS, 760, 17.0) + 28.0);
        if bx > ox && bx + bw > ox + w {
            bx = ox;
            by += BTN_H + ROW_GAP;
        }
        let color = if *cls == "danger" { &tk.danger } else { &tk.accent };
        let bkey = format!("{row}>{}", seg("button", &["calendar-writeback-btn", cls], None, n));
        b.push_box([bx, by, bw, BTN_H], &mk_style(&tk.card, [1.0; 4], four(if *cls == "danger" { &tk.danger } else { &tk.line_soft }), [10.0; 4], "", font(SANS, 17.0, "400", 23.0)), &bkey);
        paint_run(b, &format!("{bkey}~t0"), color, SANS, 17.0, "760", 23.0, bx + 14.0, by + 11.5, label, rp);
        out.push((*id, [bx, by, bw, BTN_H]));
        bx += bw + ROW_GAP;
    }
    if facts.writeback_pin {
        let note = format!("{key}>{}~t0", seg("div", &["calendar-writeback-note"], None, 2));
        let ny = row_y + row_lines(rp, w, facts) * BTN_H + (row_lines(rp, w, facts) - 1.0) * ROW_GAP + 9.0;
        for (i, line) in super::paint::wrap_lines(PIN_HINT, w, &mut |s| super::popup_event::measure(rp, s, SANS, 400, NOTE_FS)).iter().enumerate() {
            let k = if i == 0 { note.clone() } else { format!("{key}>{}~t{i}", seg("div", &["calendar-writeback-note"], None, 2)) };
            paint_run(b, &k, &tk.dim, SANS, NOTE_FS, "400", NOTE_LH, ox, ny + i as f64 * NOTE_LH, line, rp);
        }
    }
    out
}

fn lu(v: f64) -> f64 { (v * 64.0).round() / 64.0 }
