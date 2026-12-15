//! F23-5 — the Family Message Board's `@media(max-width:760px)` branch
//! (`app/ui/family-board.css:16,26`):
//!
//! ```css
//! @media(max-width:760px){
//!   .fb-panel{width:100%;height:98vh;max-height:98vh;border-radius:18px}
//!   .fb-head{padding:14px}  .fb-tabs{padding:0 14px 10px}  .fb-body{padding:0 14px 14px}
//!   .fb-note-row{grid-template-columns:1fr}
//!   .fb-row-actions{justify-content:flex-start}
//!   .fb-row-actions .fb-action{flex:1}
//! }
//! @media(max-width:760px){ .fb-inbox-card{grid-template-columns:1fr}
//!                          .fb-inbox-card .fb-action{width:100%} }
//! ```
//!
//! The panel/head/tab/body half is already carried by `scene_build::appshell` (`narrow`); this
//! module owns the two things that change INSIDE a row: a note row becomes a single column with
//! its actions on their own line, stretched to equal shares, and an inbox card's action goes
//! full width. The same 760 px panel rule exists for `maintenance.css`, `routines.css` and
//! `chore-wheel.css`, which is why the shell (not this module) owns it.
use super::family::{ACTION_H, GAP, PAD};
use crate::render::Replay;

/// Greedy word wrap at `w` for Libre Franklin at `px`/`weight` — `.fb-note-main strong`
/// (17 px / 400, `line-height:1.35`) and `small` (14 px) wrap at the text column's width and the
/// row grows to fit (`overflow-wrap:anywhere`). The 14 px copy lines (`family::wrap`) use it too.
pub fn wrap_at(text: &str, w: f64, px: f64, weight: u32, rp: &mut Replay) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        let cand = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        let m = rp.measure_cached(&cand, "Libre Franklin", weight, px as f32, 0.0);
        if m.width as f64 > w && !line.is_empty() {
            lines.push(std::mem::replace(&mut line, word.to_string()));
        } else {
            line = cand;
        }
    }
    if !line.is_empty() { lines.push(line) }
    lines
}

/// [`wrap_at`] that never returns an empty vector (an empty string is one empty line).
pub fn wrap_or_empty(text: &str, w: f64, px: f64, weight: u32, rp: &mut Replay) -> Vec<String> {
    let lines = wrap_at(text, w, px, weight, rp);
    if lines.is_empty() { vec![String::new()] } else { lines }
}

/// `@media(max-width:760px)` is INCLUSIVE.
pub const BREAK: f64 = 760.0;

/// `true` when `vw` takes the branch (the CSS keys on the VIEWPORT, never the row width).
pub fn narrow(vw: f64) -> bool { vw <= BREAK }

/// A note row's resolved layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteRow {
    /// `grid-template-columns:minmax(0,1fr) auto` / `1fr` (stacked).
    pub stacked: bool,
    /// The text column's width (`minmax(0,1fr)`).
    pub main_w: f64,
    /// The action buttons' width each (the `auto` column above 760, `flex:1` below it).
    pub act_w_each: f64,
    /// The row's border-box height.
    pub h: f64,
    /// The action row's top (the row's own top + this).
    pub act_dy: f64,
}

/// Lay a note row out. `row_w` is the row's border-box width, `inner` the text block's height
/// (badges + strong + small), and `acts` the natural widths of its buttons.
pub fn note_row(vw: f64, row_w: f64, inner: f64, acts: &[f64]) -> NoteRow {
    let stacked = narrow(vw);
    let n = acts.len() as f64;
    let gaps = 8.0 * (acts.len().saturating_sub(1)) as f64;
    let act_w: f64 = acts.iter().sum::<f64>() + gaps;
    if stacked {
        // Single column: the text takes the whole content box, then the action row (`.fb-row-actions
        // {justify-content:flex-start}` with `flex:1` children) fills the next grid row, `gap:12px`
        // below it (`.fb-note-row{display:grid;gap:12px}`).
        let content_w = (row_w - 2.0 - 2.0 * PAD).max(1.0);
        let each = if n > 0.0 { ((content_w - gaps) / n).max(1.0) } else { 0.0 };
        NoteRow { stacked, main_w: content_w, act_w_each: each, h: 2.0 + 2.0 * PAD + inner + GAP + ACTION_H, act_dy: 1.0 + PAD + inner + GAP }
    } else {
        NoteRow {
            stacked,
            main_w: row_w - 2.0 - 2.0 * PAD - GAP - act_w,
            act_w_each: 0.0,
            h: 2.0 + 2.0 * PAD + inner.max(ACTION_H),
            act_dy: (2.0 + 2.0 * PAD + inner.max(ACTION_H) - ACTION_H) / 2.0,
        }
    }
}

/// An inbox card's resolved layout: `.fb-inbox-card{grid-template-columns:minmax(0,1fr) auto;
/// align-items:center}` above 760 px, ONE column with `.fb-action{width:100%}` below it
/// (`family-board.css:23,26`). The text block is the 23 px name line + 5 + the 17 px sub-line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InboxCard {
    pub stacked: bool,
    /// The action's width (`auto` above 760, the full content box below it).
    pub act_w: f64,
    /// The card's border-box height.
    pub h: f64,
    /// The action's top, relative to the card's top.
    pub act_dy: f64,
}

/// Lay an inbox card out for `vw`; `natural_w` is the action's label width above 760 px.
pub fn inbox_card(vw: f64, row_w: f64, natural_w: f64) -> InboxCard {
    if narrow(vw) {
        let content_w = (row_w - 2.0 - 2.0 * PAD).max(1.0);
        let text_h = 23.0 + 5.0 + 17.0;
        InboxCard { stacked: true, act_w: content_w, h: 2.0 * PAD + text_h + GAP + ACTION_H, act_dy: PAD + text_h + GAP }
    } else {
        InboxCard { stacked: false, act_w: natural_w, h: 2.0 * PAD + 23.0 + 5.0 + 17.0, act_dy: 0.0 }
    }
}
