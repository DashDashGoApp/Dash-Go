//! F16 — the Chore Wheel's PLAN and HISTORY views (`chore-wheel.js:137-151,179-182`), painted into
//! the same body the Today view uses.
//!
//! Plan (`renderPlan`): a controls card (title `Plan ahead`, note, the `Planning horizon: N days.`
//! selection line, `.cw-horizon` buttons 7/14/30 with `aria-pressed` on the current horizon, and the
//! `Generate missing assignments` primary action) then the `Next N days` card with one
//! `.cw-plan-row` per (day, due chore) in day order — `grid-template-columns:110px minmax(0,1fr)
//! auto auto;gap:10px;padding:8px 0;border-top:1px solid var(--line-soft);font-size:14px`
//! (`chore-wheel.css:12`).
//!
//! History (`renderHistory`): `recentAssignments(data,60)` as `.cw-assignment` articles — the same
//! row shape as Today's, whose copy line is `${date} · ${choreName||"Chore"} — ${personName||
//! "Unassigned"}` plus the status chip, and the row actions `assignmentControls(item,false)`.
use crate::data::chores_api::{self, State};
use crate::render::Replay;
use crate::scene_build::keys::seg;

use super::chorewheel_kit::*;
use super::{Builder, Rect};

/// The body geometry every view starts from (the frame in `chorewheel.rs` computes it once).
pub struct Ctx {
    pub body_key: String,
    pub inner_x: f64,
    pub inner_w: f64,
    pub top: f64,
    /// `.cw-card-title`'s line box (`18*1.2` floored).
    pub title_lh: f64,
    /// F25-4b: the palette the whole body paints from.
    pub colors: Colors,
}

/// One card's fill: `background:var(--card);border:1px solid var(--line);border-radius:16px;
/// padding:14px` (`chore-wheel.css:8`).
pub(crate) fn card_style(c: &Strs) -> crate::visual::styles::PaintStyle {
    let C = c;
    style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"))
}
pub(crate) fn title_style(c: &Strs) -> crate::visual::styles::PaintStyle {
    let C = c;
    style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 18.0, "850"))
}
pub(crate) fn note_style(c: &Strs) -> crate::visual::styles::PaintStyle {
    let C = c;
    style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "400"))
}

/// One `.cw-status` chip (`chore-wheel.css:12`): min-height 24, padding 0 8, radius 999, 12 px 800,
/// `var(--dim)`; `completed` takes the accent, `skipped` is line-through.
pub(crate) fn chip(b: &mut Builder, c: &Strs, rp: &mut Replay, runs: &mut Vec<(String, f64, f64)>, key: &str, x: f64, y: f64, status: &str) -> Rect {
    let C = c;
    let label = match status { "completed" => "Done", "skipped" => "Skipped", _ => "Assigned" };
    let w = js_round(width(rp, label, "Libre Franklin", 800, 12.0)) + 18.0;
    let accent = status == "completed";
    // `cw-status-skipped{text-decoration:line-through}` — the ink is the renderer's; the box and the
    // label are what this builder owns.
    let st = style("transparent", 1.0, if accent { C.accent } else { C.line }, 999.0, if accent { C.accent } else { C.dim }, font("Libre Franklin", 12.0, "800"));
    let r = [x, y, w, 24.0];
    b.push_box(r, &st, key);
    run(b, rp, runs, &format!("{key}~t0"), &st, r, 24.0, label, true);
    r
}

/// A chip painted with an ALREADY-resolved style (the Today rows' 14 px chip, `chore-wheel.css:12`
/// via `.cw-assignment span`), for callers that need their own metrics.
pub(crate) fn chip_at(b: &mut Builder, rp: &mut Replay, runs: &mut Vec<(String, f64, f64)>, key: &str, x: f64, y: f64, status: &str, st: &crate::visual::styles::PaintStyle) {
    let label = match status { "completed" => "Done", "skipped" => "Skipped", _ => "Assigned" };
    // `.cw-assignment span{font-size:14px}` outranks `.cw-status{font-size:12px}` (0,1,1 > 0,1,0), and
    // the label resolves to the UA/`Sans` face here — the capture reads Done 53 and Skipped 76 px.
    let w = js_round(width(rp, label, "DejaVu Sans", 800, 14.0)) + 18.0;
    b.push_box([x, y, w, 24.0], st, key);
    run(b, rp, runs, &format!("{key}~t0"), st, [x, y, w, 24.0], 24.0, label, true);
}

/// One `.cw-assignment` row's action cluster (`assignmentControls`): `Remove` when the row is no
/// longer active, else `Done`/`Skip`/`Reassign`/`More`. Returns the cluster width.
pub(crate) fn row_controls(
    b: &mut Builder, c: &Strs, rp: &mut Replay, runs: &mut Vec<(String, f64, f64)>, hits: &mut Vec<(String, Rect)>,
    parent: &str, x_right: f64, y: f64, id: &str, status: &str,
) -> f64 {
    let C = c;
    let labels: &[(&str, &str)] = if status == "assigned" {
        &[("Done", "complete"), ("Skip", "skip"), ("Reassign", "reassign"), ("More", "remove")]
    } else {
        &[("Remove", "remove")]
    };
    let key = format!("{parent}>div.cw-row-actions[1]");
    let mut widths: Vec<f64> = labels.iter().map(|(l, _)| js_round(width(rp, l, "DejaVu Sans", 800, 13.0)) + 30.0).collect();
    let total: f64 = widths.iter().sum::<f64>() + 8.0 * (labels.len() as f64 - 1.0);
    let mut cx = x_right - total;
    for (i, (label, kind)) in labels.iter().enumerate() {
        let r = button(b, C, rp, runs, &format!("{key}>{}", seg("button", &[], None, i)), cx, y, label, false, None, 14.0);
        hits.push((format!("assign:{kind}:{id}"), r));
        cx += widths.remove(0) + 8.0;
        let _ = &r;
    }
    total
}

/// A button sized from the SHAPED advance (`rp.measure`), not the hinted one: `.cw-horizon`'s three
/// buttons are the one place the sub-pixel drift accumulates past the 1 px bar (the capture reads
/// 77.609 / 86.609 / 86.609 px wide, i.e. LayoutUnits, where the hinted model gives 77 / 86 / 86 and
/// the third button's LEFT edge is 1.22 px off).
fn shaped_button(b: &mut Builder, c: &Strs, rp: &mut Replay, runs: &mut Vec<(String, f64, f64)>, key: &str, x: f64, y: f64, label: &str, accent: bool) -> Rect {
    let C = c;
    let tw = rp.measure_cached(label, "DejaVu Sans", 800, 13.0, 0.0).width as f64;
    let r = [x, y, tw + 2.0 * 14.0 + 2.0, 48.0];
    let st_box = style(C.card, 1.0, C.line, 14.0, C.fg, font("DejaVu Sans", 13.0, "800"));
    b.push_box(r, &st_box, key);
    let t = style("transparent", 0.0, C.line, 0.0, if accent { C.accent } else { C.fg }, font("DejaVu Sans", 13.0, "800"));
    run(b, rp, runs, &format!("{key}~t0"), &t, r, 48.0, label, true);
    r
}

/// `.cw-empty` (`chore-wheel.css:8`): a dashed 16 px box, 20 px padding, centred dim 16 px.
pub(crate) fn empty(b: &mut Builder, c: &Strs, rp: &mut Replay, runs: &mut Vec<(String, f64, f64)>, key: &str, x: f64, y: f64, w: f64, text: &str) -> f64 {
    let C = c;
    let lh = normal_lh(rp, "Libre Franklin", 400, 16.0);
    let h = 20.0 + lh + 20.0 + 2.0;
    let mut st = style("transparent", 1.0, C.line, 16.0, C.dim, font("Libre Franklin", 16.0, "400"));
    st.border_style = [(); 4].map(|_| "dashed".into());
    b.push_box([x, y, w, h], &st, key);
    run(b, rp, runs, &format!("{key}~t0"), &st, [x, y + 21.0, w, lh], lh, text, true);
    h
}

/// `renderPlan` — returns the body's content bottom.
#[allow(clippy::too_many_arguments)]
pub fn plan(b: &mut Builder, rp: &mut Replay, runs: &mut Vec<(String, f64, f64)>, hits: &mut Vec<(String, Rect)>, c: &Ctx, st: &State, _today: &str) -> f64 {
    let cl = c.colors.clone(); let C = cl.strs();
    let horizon = st.settings.horizon_days.clamp(1, 30);
    let note_lh = line_box(14.0 * 1.4);
    let sel_lh = line_box(14.0 * 1.4);
    let card_x = c.inner_x;
    let card_w = c.inner_w;
    let inner = card_x + 1.0 + 14.0;
    let inner_w = card_w - 2.0 - 28.0;
    let key = format!("{}>{}", c.body_key, seg("section", &["cw-card"], None, 0));

    // ---- controls card.
    let note = "Existing assignments, completions, skips, and manual choices are kept.";
    let mut y = c.top + 1.0 + 14.0;
    let title_y = y;
    y += c.title_lh + 12.0;
    let note_lines = wrap(rp, note, "Libre Franklin", 400, 14.0, inner_w);
    let note_y = y;
    y += note_lh * note_lines.len() as f64 + 12.0;
    let sel_y = y;
    let strong = format!("Planning horizon: {horizon} days.");
    let tail = " Choose how far ahead to view and create missing assignments.";
    y += sel_lh + 12.0;
    // `.cw-horizon` is a flex row of 7/14/30-day buttons; its height is the 48 px button.
    let hz_y = y;
    let mut hx = inner;
    let mut hz: Vec<Rect> = Vec::new();
    for d in [7i64, 14, 30] {
        let label = format!("{d} days");
        let r = shaped_button(b, &C, rp, runs, &format!("{key}>div.cw-horizon[1]>{}", seg("button", &[], None, hz.len())), hx, hz_y, &label, d == horizon);
        hits.push((format!("horizon:{d}"), r));
        hx += r[2] + 8.0;
        hz.push(r);
    }
    y = hz_y + 48.0;
    // `.cw-primary-actions{margin-top:12px}` + the card's own 12 px grid gap.
    let pa_y = y + 12.0 + 12.0;
    let r = button(b, &C, rp, runs, &format!("{key}>div.cw-primary-actions[2]>{}", seg("button", &[], None, 0)), inner, pa_y, "Generate missing assignments", true, None, 14.0);
    hits.push(("generate".into(), r));
    let card_h = (pa_y + 48.0 + 14.0 + 1.0) - c.top;
    b.push_box([card_x, c.top, card_w, card_h], &card_style(&C), &key);
    run(b, rp, runs, &format!("{key}>div.cw-card-title[0]~t0"), &title_style(&C), [inner, title_y, inner_w, c.title_lh], c.title_lh, "Plan ahead", false);
    for (i, line) in note_lines.iter().enumerate() {
        run(b, rp, runs, &format!("{key}>p.cw-note[1]~t{i}"), &note_style(&C), [inner, note_y + note_lh * i as f64, inner_w, note_lh], note_lh, line, false);
    }
    let sel_st = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 14.0, "400"));
    let strong_st = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 14.0, "700"));
    let sw = width(rp, &strong, "Libre Franklin", 700, 14.0);
    let sel_key = format!("{key}>p.cw-plan-selection[2]");
    run(b, rp, runs, &format!("{sel_key}>strong[0]~t0"), &strong_st, [inner, sel_y, sw, sel_lh], sel_lh, &strong, false);
    run(b, rp, runs, &format!("{sel_key}~t1"), &sel_st, [inner + sw, sel_y, inner_w - sw, sel_lh], sel_lh, tail.trim_start(), false);

    // ---- `Next N days` card.
    let list_y = c.top + card_h + 12.0; // `.cw-body>*+*{margin-top:12px}`
    let list_key = format!("{}>{}", c.body_key, seg("section", &["cw-card"], None, 1));
    let row_lh = normal_lh(rp, "Libre Franklin", 400, 14.0);
    // `.cw-plan-row{padding:8px 0;border-top:1px;font-size:14px}`: the row is a grid whose items are
    // centred, so a row carrying a 24 px chip is 8+24+8+1 = 41 and a plain one 8+17+8+1 = 34.
    let row_h = |chipped: bool| 8.0 + if chipped { 24.0f64.max(row_lh) } else { row_lh } + 8.0 + 1.0;
    let mut ly = list_y + 1.0 + 14.0 + c.title_lh + 12.0;
    let mut painted: Vec<(String, String, String, Option<&chores_api::Assignment>)> = Vec::new();
    for offset in 0..horizon {
        let day = chores_api::add_days(_today, offset);
        for chore in st.due_chores(&day) {
            let item = st.assignment_for(&chore.id, &day);
            painted.push((day.clone(), chore.name.clone(), item.map(|a| a.person_name.clone()).unwrap_or_else(|| "Unassigned".into()), item));
        }
    }
    for (i, (day, name, who, item)) in painted.iter().enumerate() {
        let rk = format!("{list_key}>{}", seg("div", &["cw-plan-row"], None, i + 1));
        let rh = row_h(item.is_some());
        b.push_box([inner, ly, inner_w, rh], &top_border(style("rgba(0, 0, 0, 0)", 0.0, C.line_soft, 0.0, C.fg, font("Libre Franklin", 14.0, "400"))), &rk);
        let strong_st = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 14.0, "700"));
        run(b, rp, runs, &format!("{rk}>strong[0]~t0"), &strong_st, [inner, ly + 8.0, 110.0, row_lh], row_lh, day, false);
        run(b, rp, runs, &format!("{rk}>span[0]~t0"), &note_style(&C), [inner + 120.0, ly + 8.0, inner_w - 120.0, row_lh], row_lh, name, false);
        // The person column is `auto`: its width is the run, right of the name column at `gap:10`.
        let who_w = width(rp, who, "Libre Franklin", 400, 14.0);
        let chip_w = if item.is_some() {
            let label = match item.map(|a| a.status.as_str()).unwrap_or("assigned") { "completed" => "Done", "skipped" => "Skipped", _ => "Assigned" };
            js_round(width(rp, label, "Libre Franklin", 800, 12.0)) + 18.0
        } else { 0.0 };
        let cx = inner + inner_w - who_w - chip_w - if chip_w > 0.0 { 10.0 } else { 0.0 };
        run(b, rp, runs, &format!("{rk}>span[1]~t0"), &note_style(&C), [cx, ly + 8.0, who_w, row_lh], row_lh, who, false);
        if let Some(a) = item {
            chip(b, &C, rp, runs, &format!("{rk}>span.cw-status.cw-status-{}[2]", a.status), inner + inner_w - chip_w, ly + (rh - 24.0) / 2.0, &a.status);
        }
        ly += rh + 12.0;
    }
    let list_h_used = if painted.is_empty() {
        let h = empty(b, &C, rp, runs, &format!("{list_key}>div.cw-empty[1]"), inner, ly, inner_w, "No chores scheduled in this range.");
        ly + h
    } else { ly - 12.0 };
    let list_h = (list_h_used + 14.0 + 1.0) - list_y;
    b.push_box([card_x, list_y, card_w, list_h], &card_style(&C), &list_key);
    run(b, rp, runs, &format!("{list_key}>div.cw-card-title[0]~t0"), &title_style(&C), [inner, list_y + 1.0 + 14.0, inner_w, c.title_lh], c.title_lh, &format!("Next {horizon} days"), false);
    list_y + list_h
}

/// `renderHistory` — returns the body's content bottom.
pub fn history(b: &mut Builder, rp: &mut Replay, runs: &mut Vec<(String, f64, f64)>, hits: &mut Vec<(String, Rect)>, c: &Ctx, st: &State) -> f64 {
    let cl = c.colors.clone(); let C = cl.strs();
    let card_x = c.inner_x;
    let card_w = c.inner_w;
    let inner = card_x + 1.0 + 14.0;
    let inner_w = card_w - 2.0 - 28.0;
    let key = format!("{}>{}", c.body_key, seg("section", &["cw-card"], None, 0));
    let rows = chores_api::recent_assignments(st, 60);
    let strong_lh = line_box(16.0 * 1.25);
    let row_h = 10.0 + strong_lh.max(24.0).max(48.0) + 10.0 + 1.0;
    let mut y = c.top + 1.0 + 14.0 + c.title_lh + 12.0;
    for (i, a) in rows.iter().enumerate() {
        let rk = format!("{key}>{}", seg("article", &["cw-assignment"], None, i));
        b.push_box([inner, y, inner_w, row_h], &top_border(style("rgba(0, 0, 0, 0)", 0.0, C.line_soft, 0.0, C.fg, font("Libre Franklin", 16.0, "400"))), &rk);
        let copy = format!("{rk}>div[0]");
        let label = format!("{} · {} — {}", a.date, if a.chore_name.is_empty() { "Chore" } else { a.chore_name.as_str() }, if a.person_name.is_empty() { "Unassigned" } else { a.person_name.as_str() });
        let strong_st = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 16.0, "700"));
        // The copy column shrinks to the action cluster (`grid-template-columns:minmax(0,1fr) auto`).
        let act_w = controls_width(rp, &a.status);
        run(b, rp, runs, &format!("{copy}>strong[0]~t0"), &strong_st, [inner, y + 10.0, inner_w - act_w - 10.0, strong_lh], strong_lh, &label, false);
        // The copy column's only span child is the chip (`span.cw-status…[0]`); in an
        // `.cw-assignment` it takes `.cw-assignment span`'s 14 px and the `Sans` face.
        let chip_st = style("transparent", 1.0, if a.status == "completed" { C.accent } else { C.line }, 999.0, if a.status == "completed" { C.accent } else { C.dim }, font("DejaVu Sans", 14.0, "800"));
        chip_at(b, rp, runs, &format!("{copy}>span.cw-status.cw-status-{}[0]", a.status), inner, y + 10.0 + strong_lh + 5.0, &a.status, &chip_st);
        row_controls(b, &C, rp, runs, hits, &rk, inner + inner_w, y + (row_h - 48.0) / 2.0, &a.id, &a.status);
        y += row_h + 12.0;
    }
    let bottom = if rows.is_empty() {
        let h = empty(b, &C, rp, runs, &format!("{key}>div.cw-empty[1]"), inner, y, inner_w, "No assignments yet.");
        y + h
    } else { y - 12.0 };
    let card_h = (bottom + 14.0 + 1.0) - c.top;
    b.push_box([card_x, c.top, card_w, card_h], &card_style(&C), &key);
    run(b, rp, runs, &format!("{key}>div.cw-card-title[0]~t0"), &title_style(&C), [inner, c.top + 1.0 + 14.0, inner_w, c.title_lh], c.title_lh, "History", false);
    c.top + card_h
}

pub(crate) fn controls_width(rp: &mut Replay, status: &str) -> f64 {
    let labels: &[&str] = if status == "assigned" { &["Done", "Skip", "Reassign", "More"] } else { &["Remove"] };
    labels.iter().map(|l| js_round(width(rp, l, "DejaVu Sans", 800, 13.0)) + 30.0).sum::<f64>() + 8.0 * (labels.len() as f64 - 1.0)
}
