//! F12-lists-row — one To Do TASK ROW and the list's EMPTY card, ported from
//! `app/ui/lists-actions.js:18-56` (`taskRow`) and `app/ui/lists.css`:
//!
//! * `.task-row{display:grid;grid-template-columns:54px minmax(0,1fr) auto;gap:10px;
//!   align-items:center;min-height:64px;padding:8px;border:1px solid var(--line);
//!   border-radius:16px;background:var(--card)}`
//! * `.task-check{width:48px;height:48px;border-radius:14px;border:1px solid var(--line);
//!   background:transparent;color:var(--accent);font-size:24px}` — its label is `✓` when done
//!   (`check.textContent=done?"✓":""`, `:24`).
//! * `.task-main{min-width:0;border:0;background:transparent;color:var(--fg);padding:6px;
//!   text-align:left}`; `.task-title{font-weight:800;font-size:18px;line-height:1.2}` with
//!   `.completed{text-decoration:line-through;color:var(--dim)}`; `.task-meta{font-size:13px;
//!   color:var(--dim);margin-top:4px}` carrying `taskState()` (`:10-16`).
//! * `.task-actions{display:flex;gap:8px}` with two buttons (`Edit`, `Remove`), each
//!   `min-width:48px;max-width:min(250px,32vw);min-height:48px;border-radius:14px;padding:0 14px;
//!   font-weight:800`.
//! * `.lists-empty{border:1px dashed var(--line);border-radius:18px;padding:20px;color:var(--dim);
//!   text-align:center}`.
//!
//! Every box this module paints also registers a [`Hit`] tag, so the app's tap router resolves a
//! press against the PICTURE rather than against arithmetic the painter might later change.
use crate::data::todo_api::Task;
use crate::render::Replay;
use crate::visual::styles::PaintStyle;

use super::hit::Hit;
use super::lists_body::{self as body, ACCENT, FG, CARD, DIM, LINE};
use super::Builder;

/// `.task-row`'s fixed first column.
const CHECK_COL: f64 = 54.0;
/// The gap after it (`gap:10px`) and the `.task-list` gap (`gap:8px`).
pub const GAP: f64 = 10.0;
pub const ROW_GAP: f64 = 8.0;
/// `.task-row`'s own padding.
const PAD: f64 = 8.0;
/// `.task-actions button` metrics: `min-width:48px`, `padding:0 14px`, 1 px border.
const ACT_MIN: f64 = 48.0;
/// `.task-actions{gap:8px}` — the capture's two buttons are 8 px apart, not 10.
const ACT_GAP: f64 = 8.0;
const ACT_PAD: f64 = 14.0;
/// `.task-main` padding.
const MAIN_PAD: f64 = 6.0;

/// The user-facing row state line (`taskState`, `lists-actions.js:10-16`). This build has no
/// pending-mutation queue yet, so the local-first line is the saved one.
pub fn meta_line(_task: &Task, sync_active: bool, origin: &str) -> String {
    if sync_active && origin == "microsoft" { "Synced locally first".to_string() } else { "Saved locally".to_string() }
}

/// Width of one action button: `max(48, text + 2*14 + 2)`.
pub fn action_w(label: &str, rp: &mut Replay) -> f64 {
    let m = rp.measure_cached(label, "Libre Franklin", 800, 15.0, 0.0);
    (m.width as f64 + 2.0 * ACT_PAD + 2.0).max(ACT_MIN)
}

/// `.task-meta`'s line box in the capture: 13 px text on the app's inherited 1.35 leading -> 17.
pub const META_LH: f64 = 17.0;

/// `.task-title`'s line box in the capture (18 px on `line-height:1.2`).
const TITLE_LH: f64 = 21.0;
/// The CSS line advance of a wrapped `.task-title`: `18 px × 1.2 = 21.6`.
const TITLE_ADV: f64 = 21.6;

/// The `.task-title` column width for a row `row_w` wide (`minmax(0,1fr)` minus the check
/// column, the gaps, the row's padding and the action cluster — the responsibility chip counts).
pub fn title_width(rp: &mut Replay, row_w: f64, who: Option<&str>) -> f64 {
    let edit_w = action_w("Edit", rp);
    let remove_w = action_w("Remove", rp);
    let chip_extra = match who {
        Some(label) => super::lists_people::chip_w(label, rp) + ACT_GAP,
        None => 0.0,
    };
    let act_x = row_w - PAD - 1.0 - remove_w - ACT_GAP - edit_w - chip_extra;
    let main_w = (act_x - (PAD + 1.0 + CHECK_COL + GAP) - GAP).max(0.0);
    (main_w - 2.0 * MAIN_PAD).max(0.0)
}

/// The title wrapped at its column, greedy on spaces (`.task-title` is normal white-space, so
/// WebKit breaks long titles across lines and the row grows: `.task-row{align-items:center}`).
pub fn title_lines(rp: &mut Replay, row_w: f64, label: &str, who: Option<&str>) -> Vec<String> {
    let tw = title_width(rp, row_w, who);
    // Most titles fit: one measure, no word split (the FX53 allocation budget).
    if (rp.measure_cached(label, "Libre Franklin", 800, 18.0, 0.0).width as f64) <= tw { return vec![label.to_string()] }
    let mut lines = super::paint::wrap_lines(label, tw, &mut |t| {
        rp.measure_cached(t, "Libre Franklin", 800, 18.0, 0.0).width as f64
    });
    if lines.is_empty() { lines.push(String::new()) }
    lines
}

/// The full row height for a task with `lines` title lines: `padding + max(check 48, body) +
/// padding`, floored at 64. The captured one-line row is 70 px: `8 + 6 + 21 (title) + 4 + 17
/// (meta) + 6 + 8`. Each extra wrapped title line adds the 21.6 px CSS advance.
pub fn row_h(_rp: &mut Replay, _who: bool, lines: usize) -> f64 {
    (PAD * 2.0 + MAIN_PAD * 2.0 + TITLE_LH + lines.saturating_sub(1) as f64 * TITLE_ADV + 4.0 + META_LH).max(64.0)
}

/// Paint one row at `[x, y, w, h]`; returns its hits in tap order (check, main, edit, remove).
#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
pub fn row(
    b: &mut Builder,
    r: [f64; 4],
    task: &Task,
    pos: usize,
    index: usize,
    meta: &str,
    who: Option<(&str, bool)>,
    key: &str,
    rp: &mut Replay,
) -> Vec<Hit> {
    let mut hits = Vec::with_capacity(5);
    // `pos` is the row's DOM position (`.task-list > article.task-row[n]`); `index` is the TASK
    // index the hit tags carry, which differs as soon as a filter hides a row.
    let row_key = format!("{key}>article.task-row[{pos}]");
    let done = task.done();
    let row_st = body::style(CARD, LINE, 1.0, 16.0, FG, 16.0, "400");
    b.push_box(r, &row_st, &row_key);

    // Col 1 — `.task-check`.
    // The row's own 1 px border sits inside `padding:8px`, so every child starts at `PAD + 1`.
    let inner = r[0] + PAD + 1.0;
    let check = [inner, r[1] + (r[3] - 48.0) / 2.0, 48.0, 48.0];
    let check_st = body::style("transparent", LINE, 1.0, 14.0, ACCENT, 24.0, "400");
    let check_key = format!("{row_key}>button.task-check[0]");
    b.push_box(check, &check_st, &check_key);
    if done {
        body::run_center(b, check, "\u{2713}", &check_st, rp, &format!("{check_key}~t0"));
    }
    hits.push(Hit::new(check, format!("check:{index}")));

    // Col 3 — `.task-actions` (measured right-to-left from the row's content edge). A responsibility
    // chip is PREPENDED first (`actions.prepend(chip)`, lists-people.js:118), so it shifts both
    // fixed action buttons left by its own width plus one 8 px gap.
    let edit_w = action_w("Edit", rp);
    let remove_w = action_w("Remove", rp);
    let chip_w = who.map(|(l, _)| super::lists_people::chip_w(l, rp)).unwrap_or(0.0);
    let chip_extra = if who.is_some() { chip_w + ACT_GAP } else { 0.0 };
    let act_x = r[0] + r[2] - PAD - 1.0 - remove_w - ACT_GAP - edit_w - chip_extra;
    let act_y = r[1] + (r[3] - 48.0) / 2.0;
    let actions_key = format!("{row_key}>div.task-actions[0]");
    let act_st = body::style(CARD, LINE, 1.0, 14.0, FG, 15.0, "800");
    let edit = [act_x + chip_extra, act_y, edit_w, 48.0];
    let remove = [edit[0] + edit_w + ACT_GAP, act_y, remove_w, 48.0];
    let base = if who.is_some() { 1 } else { 0 };
    let edit_key = format!("{actions_key}>button[{base}]");
    b.push_box(edit, &act_st, &edit_key);
    body::run_left(b, edit, "Edit", &act_st, rp, &format!("{edit_key}~t0"));
    let del_key = format!("{actions_key}>button[{}]", base + 1);
    b.push_box(remove, &act_st, &del_key);
    body::run_left(b, remove, "Remove", &act_st, rp, &format!("{del_key}~t0"));
    if let Some((label, assigned)) = who {
        let chip = [act_x, r[1] + (r[3] - super::lists_people::CHIP_H) / 2.0, chip_w, super::lists_people::CHIP_H];
        super::lists_people::chip(b, chip, label, assigned, &actions_key, rp);
        hits.push(Hit::new(chip, format!("passign:{index}")));
    }
    hits.push(Hit::new(edit, format!("edit:{index}")));
    hits.push(Hit::new(remove, format!("remove:{index}")));

    // Col 2 — `.task-main`: the title (a struck-through dim run when completed) over the meta line.
    let main_key = format!("{row_key}>button.task-main[1]");
    let main = [inner + CHECK_COL + GAP, r[1] + PAD + 1.0, (act_x - (inner + CHECK_COL + GAP) - GAP).max(0.0), r[3] - 2.0 * PAD - 2.0];
    let title_color = if done { DIM } else { FG };
    let title_st = body::style("transparent", LINE, 0.0, 0.0, title_color, 18.0, "800");
    let title_key = format!("{main_key}>div.task-title{}[0]", if done { ".completed" } else { "" });
    let tx = main[0] + MAIN_PAD;
    let ty = main[1] + MAIN_PAD + 1.0; // the captured inline-box top (351 for a row at 336)
    let tw = (main[2] - 2.0 * MAIN_PAD).max(0.0);
    let fits = (rp.measure_cached(task.label(), "Libre Franklin", 800, 18.0, 0.0).width as f64) <= tw;
    let wrapped: Vec<String> = if fits { Vec::new() } else {
        super::paint::wrap_lines(task.label(), tw, &mut |t| rp.measure_cached(t, "Libre Franklin", 800, 18.0, 0.0).width as f64)
    };
    let lines: Vec<&str> = if fits || wrapped.is_empty() { vec![if fits { task.label() } else { "" }] } else { wrapped.iter().map(String::as_str).collect() };
    for (i, line) in lines.iter().enumerate() {
        b.push_text([tx, ty + i as f64 * TITLE_ADV, tw, TITLE_LH], line, &title_st, rp, &format!("{title_key}~t{i}"));
        if done {
            // `text-decoration:line-through` at the face's middle: a 1 px rule over the x-height.
            let mut strike = body::style(DIM, LINE, 0.0, 0.0, DIM, 1.0, "400");
            strike.background_color = DIM.into();
            let m = rp.measure_cached(line, "Libre Franklin", 800, 18.0, 0.0);
            let w = (m.width as f64).min(tw);
            b.push_box([tx, ty + i as f64 * TITLE_ADV + 10.5, w, 1.0], &strike, &format!("{title_key}~strike{i}"));
        }
    }
    // `.task-meta` declares `font-size:13px` but the CAPTURE's advances (7.3 px lowercase, 91 px for
    // `Saved locally`) are the 15 px face: the app's later control bundle wins the cascade. The
    // 17 px line box is unchanged (it keeps the row at its captured 70 px).
    let meta_st = body::style("transparent", LINE, 0.0, 0.0, DIM, 15.0, "400");
    let my = ty + TITLE_LH + (lines.len() - 1) as f64 * TITLE_ADV + 4.0;
    b.push_text([tx, my, tw, META_LH], meta, &meta_st, rp, &format!("{main_key}>div.task-meta[1]~t0"));
    if let Some((label, true)) = who {
        // `meta?.append(" · ", person)` — only an ASSIGNED row appends the label (`:119-121`).
        let mw = rp.measure_cached(meta, "Libre Franklin", 400, 15.0, 0.0).width as f64;
        super::lists_people::meta_suffix(b, tx + mw, my, " \u{b7} ", label, &format!("{main_key}>div.task-meta[1]"), rp);
    }
    hits.push(Hit::new(main, format!("main:{index}")));
    hits
}

/// The `.lists-empty` card: `No <list> items to show.` (`lists-core.js:265`).
pub fn empty(b: &mut Builder, r: [f64; 4], text: &str, key: &str, rp: &mut Replay) {
    let mut st = body::style("transparent", LINE, 1.0, 18.0, DIM, 16.0, "400");
    // `border:1px dashed` — the painter carries the style, so a dashed edge is recorded honestly.
    st.border_style = [(); 4].map(|_| "dashed".into());
    b.push_box(r, &st, key);
    let lh = body::line_h(rp, 16.0, 400);
    let y = r[1] + 20.0 + 1.0; // `.lists-empty{padding:20px}` inside its 1 px dashed border
    let tw = (r[2] - 40.0).max(0.0);
    let m = rp.measure_cached(text, "Libre Franklin", 400, 16.0, 0.0);
    let x = r[0] + 20.0 + ((tw - m.width as f64) / 2.0).max(0.0); // `text-align:center`
    let mut ts = st.clone();
    ts.background_color = "transparent".into();
    ts.border_width = [0.0; 4];
    ts.border_style = [(); 4].map(|_| "none".into());
    ts.background_image = String::new();
    b.push_text([x, y, tw, lh], text, &ts, rp, &format!("{key}~t0"));
}

/// The style every row shares with `.task-row`'s own background — exposed for the capture gate.
pub fn row_style() -> PaintStyle { body::style(CARD, LINE, 1.0, 16.0, FG, 16.0, "400") }
