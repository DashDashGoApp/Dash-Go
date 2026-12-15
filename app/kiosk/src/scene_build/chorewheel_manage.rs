//! F16 — the Chore Wheel's MANAGE view, its chore FORM, the confirm dialog and the native pickers
//! that stand in for the two `<select>` controls 1.5.26 renders (`chore-wheel.js:154-178`).
//!
//! Geometry, each cited from `chore-wheel.css`:
//! * `.cw-manage-row{display:grid;grid-template-columns:minmax(0,1fr) auto;gap:10px;align-items:center;
//!   padding:10px 0;border-top:1px solid var(--line-soft)}` (`:11`), copy column `display:grid;gap:4px`,
//!   label `font-size:16px;line-height:1.25`, detail (`small`) `14px;line-height:1.3`.
//! * `.cw-manage-row>div{display:flex;gap:8px;flex-wrap:wrap;justify-content:flex-end}` (`:13`).
//! * `.cw-form{display:grid;gap:10px;padding-top:4px}`; labels `display:grid;gap:6px`, 14 px 800
//!   `var(--dim)`; inputs/selects `min-height:52px;border-radius:14px`, `font:700 17px/1.2 var(--sans)`,
//!   select padding `0 44px 0 13px`; `fieldset{display:flex;gap:10px;flex-wrap:wrap;border:1px solid
//!   var(--line);border-radius:14px;padding:10px}`; `.cw-check input{width:22px;height:22px}` (`:13`).
//! * `.cw-confirm{position:absolute;inset:0;z-index:3;display:grid;place-items:center;padding:18px;
//!   background:rgba(0,0,0,.55)}`, card `width:min(460px,100%)` (`:13`) — absolute inside `.cw-body`,
//!   i.e. centred in the BODY viewport and unaffected by its scroll offset.
//! * `.cw-row-actions select{min-height:48px;border-radius:14px;padding:0 44px 0 13px;font:700 15px
//!   var(--sans)}` (`:10`) — the manual-assign picker; its option list is native, so the painted
//!   menu below reuses the same font and the select's own width rule (widest option + padding).
use crate::data::chores_api::{self, State};
use crate::render::Replay;
use crate::scene_build::keys::seg;

use super::chorewheel::{FormProps, Menu, Props};
use super::chorewheel_kit::*;
use super::chorewheel_views::{card_style, chip, note_style, Ctx};
use super::{Builder, Rect};

/// `.cw-form` field metrics.
const FIELD_H: f64 = 52.0;

/// A labelled form field: the label line (6 px gap) above `FIELD_H`.
fn field_label(b: &mut Builder, c: &Strs, rp: &mut Replay, runs: &mut Vec<(String, f64, f64)>, key: &str, x: f64, y: f64, w: f64, text: &str) -> f64 {
    let C = c;
    let lh = line_box(14.0 * 1.3);
    let st = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "800"));
    run(b, rp, runs, &format!("{key}>~label"), &st, [x, y, w, lh], lh, text, false);
    y + lh + 6.0
}

/// A painted `<select>`: 52 px box, 17 px 700 label, 44 px right padding reserved for the caret.
fn select_box(b: &mut Builder, c: &Strs, rp: &mut Replay, runs: &mut Vec<(String, f64, f64)>, key: &str, x: f64, y: f64, w: f64, label: &str, h: f64, px: f64) -> Rect {
    let C = c;
    let r = [x, y, w, h];
    let st = style(C.card, 1.0, C.line, 14.0, C.fg, font("Libre Franklin", px, "700"));
    b.push_box(r, &st, key);
    run(b, rp, runs, &format!("{key}>~v"), &st, [x + 13.0, y + (h - line_box(px * 1.2)) / 2.0, w - 57.0, line_box(px * 1.2)], line_box(px * 1.2), label, false);
    r
}

/// The caret the select's two 7x7 gradients paint (`background-image:linear-gradient(45deg…)`).
fn caret(b: &mut Builder, key: &str, r: Rect) {
    let cx = r[0] + r[2] - 22.0;
    let cy = r[1] + r[3] / 2.0;
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 7 7\"><path d=\"M0 0h3.5v3.5z\" fill=\"rgb(232,232,234)\"/><path d=\"M3.5 0H7v3.5z\" fill=\"rgb(232,232,234)\" opacity=\"0\"/></svg>";
    b.push_svg([cx, cy - 3.5, 7.0, 7.0], svg, &format!("{key}>~caret"));
}

/// `renderManage` — returns the body's content bottom.
pub fn manage(b: &mut Builder, rp: &mut Replay, runs: &mut Vec<(String, f64, f64)>, hits: &mut Vec<(String, Rect)>, c: &Ctx, st: &State, props: &Props) -> f64 {
    let cl = c.colors.clone(); let C = cl.strs();
    let card_x = c.inner_x;
    let card_w = c.inner_w;
    let inner = card_x + 1.0 + 14.0;
    let inner_w = card_w - 2.0 - 28.0;
    let note_lh = line_box(14.0 * 1.4);
    let row_lh = line_box(16.0 * 1.25);
    let small_lh = line_box(14.0 * 1.3);

    // ---- People card.
    let pk = format!("{}>{}", c.body_key, seg("section", &["cw-card"], None, 0));
    let note = "People are shared with Routines, To Do, Grocery, and Maintenance. Manage the household roster in Dashboard Control.";
    let note_lines = wrap(rp, note, "Libre Franklin", 400, 14.0, inner_w);
    let mut y = c.top + 1.0 + 14.0;
    let title_y = y;
    y += c.title_lh + 12.0;
    let note_y = y;
    y += note_lh * note_lines.len() as f64 + 12.0;
    let row_h = 10.0 + row_lh + 4.0 + small_lh + 10.0 + 1.0;
    let mut rows_y = y;
    for (i, p) in st.people.iter().enumerate() {
        let rk = format!("{pk}>{}", seg("div", &["cw-manage-row"], None, i + 1));
        b.push_box([inner, rows_y, inner_w, row_h], &top_border(style("rgba(0, 0, 0, 0)", 0.0, C.line_soft, 0.0, C.fg, font("Libre Franklin", 16.0, "400"))), &rk);
        let copy = format!("{rk}>span[0]");
        let dim_st = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "400"));
        run(b, rp, runs, &format!("{copy}>span[0]~t0"), &dim_st, [inner, rows_y + 10.0, inner_w, row_lh], row_lh, &p.name, false);
        run(b, rp, runs, &format!("{copy}>small[1]~t0"), &dim_st, [inner, rows_y + 10.0 + row_lh + 4.0, inner_w, small_lh], small_lh, "Shared household person", false);
        rows_y += row_h + 12.0;
    }
    if st.people.is_empty() {
        let h = super::chorewheel_views::empty(b, &C, rp, runs, &format!("{pk}>div.cw-empty[1]"), inner, rows_y, inner_w, "No household people are configured yet.");
        rows_y += h;
    } else { rows_y -= 12.0 }
    let pa = format!("{pk}>div.cw-primary-actions[{}]", st.people.len() + 1);
    let pa_y = rows_y + 12.0 + 12.0;
    let r = button(b, &C, rp, runs, &format!("{pa}>{}", seg("button", &[], None, 0)), inner, pa_y, "Manage people", true, None, 14.0);
    hits.push(("manage-people".into(), r));
    let people_h = (pa_y + 48.0 + 14.0 + 1.0) - c.top;
    b.push_box([card_x, c.top, card_w, people_h], &card_style(&C), &pk);
    run(b, rp, runs, &format!("{pk}>div.cw-card-title[0]~t0"), &super::chorewheel_views::title_style(&C), [inner, title_y, inner_w, c.title_lh], c.title_lh, "People", false);
    for (i, line) in note_lines.iter().enumerate() {
        run(b, rp, runs, &format!("{pk}>p.cw-note[3]~t{i}"), &note_style(&C), [inner, note_y + note_lh * i as f64, inner_w, note_lh], note_lh, line, false);
    }

    // ---- Chores card.
    let ck_y = c.top + people_h + 12.0;
    let ck = format!("{}>{}", c.body_key, seg("section", &["cw-card"], None, 1));
    let mut cy = ck_y + 1.0 + 14.0 + c.title_lh + 12.0;
    let flow_y;
    let mut painted_any = false;
    if let Some(f) = props.form.as_ref() {
        flow_y = form(b, &C, rp, runs, hits, &ck, inner, inner_w, cy, f, st);
        painted_any = true;
    } else if st.people.is_empty() {
        let lh = line_box(14.0 * 1.4);
        let pk = format!("{ck}>p.cw-prereq#cw-chore-prereq[1]");
        let lines = wrap(rp, "Add people in Dashboard Control. Each chore needs at least one eligible person.", "Libre Franklin", 400, 14.0, inner_w - 26.0);
        let h = 10.0 + lh * lines.len() as f64 + 10.0 + 2.0;
        b.push_box([inner, cy, inner_w, h], &style("rgb(10, 10, 13)", 1.0, C.line_soft, 12.0, C.dim, font("Libre Franklin", 14.0, "400")), &pk);
        for (i, l) in lines.iter().enumerate() {
            run(b, rp, runs, &format!("{pk}~t{i}"), &note_style(&C), [inner + 13.0, cy + 11.0 + lh * i as f64, inner_w - 26.0, lh], lh, l, false);
        }
        let pa = format!("{ck}>div.cw-primary-actions[2]");
        let pa_y = cy + h + 12.0;
        let r = button(b, &C, rp, runs, &format!("{pa}>{}", seg("button", &[], None, 0)), inner, pa_y, "Manage people", true, None, 14.0);
        hits.push(("manage-people".into(), r));
        let r2 = button(b, &C, rp, runs, &format!("{pa}>{}", seg("button", &[], None, 1)), r[0] + r[2] + 8.0, pa_y, "Add chore", false, None, 14.0);
        hits.push(("add-chore".into(), r2));
        flow_y = pa_y + 48.0;
        painted_any = true;
    } else {
        for (i, ch) in st.chores.iter().enumerate() {
            let rk = format!("{ck}>{}", seg("div", &["cw-manage-row"], None, i + 1));
            let rh = 10.0 + row_lh + 4.0 + small_lh + 10.0 + 1.0;
            b.push_box([inner, cy, inner_w, rh], &top_border(style("rgba(0, 0, 0, 0)", 0.0, C.line_soft, 0.0, C.fg, font("Libre Franklin", 16.0, "400"))), &rk);
            let copy = format!("{rk}>span[0]");
            let strong_st = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 16.0, "700"));
            run(b, rp, runs, &format!("{copy}>strong[0]~t0"), &strong_st, [inner, cy + 10.0, inner_w, row_lh], row_lh, &ch.name, false);
            let eff = match ch.effort { 3 => "Big", 1 => "Quick", _ => "Normal" };
            let detail = format!("{} · {} · {} eligible", ch.cadence.label(), eff, st.eligible_people(ch).len());
            run(b, rp, runs, &format!("{copy}>small[1]~t0"), &note_style(&C), [inner, cy + 10.0 + row_lh + 4.0, inner_w, small_lh], small_lh, &detail, false);
            // `.cw-manage-row>div` — the actions cluster, right-aligned.
            let aw = js_round(width(rp, "Edit", "DejaVu Sans", 800, 13.0)) + 30.0;
            let bw = js_round(width(rp, "Remove", "DejaVu Sans", 800, 13.0)) + 30.0;
            let ax = inner + inner_w - aw - 8.0 - bw;
            let ek = format!("{rk}>div[0]");
            let re = button(b, &C, rp, runs, &format!("{ek}>{}", seg("button", &[], None, 0)), ax, cy + (rh - 48.0) / 2.0, "Edit", false, None, 14.0);
            hits.push((format!("edit-chore:{}", ch.id), re));
            let rr = button(b, &C, rp, runs, &format!("{ek}>{}", seg("button", &[], None, 1)), ax + aw + 8.0, cy + (rh - 48.0) / 2.0, "Remove", false, None, 14.0);
            hits.push((format!("remove-chore:{}", ch.id), rr));
            cy += rh + 12.0;
            painted_any = true;
        }
        if st.chores.is_empty() {
            let h = super::chorewheel_views::empty(b, &C, rp, runs, &format!("{ck}>div.cw-empty[1]"), inner, cy, inner_w, "Add chores with their own cadence.");
            cy += h + 12.0;
            painted_any = true;
        }
        let pa = format!("{ck}>div.cw-primary-actions[{}]", if st.chores.is_empty() { 2 } else { st.chores.len() + 1 });
        let pa_y = if painted_any { cy - 12.0 + 12.0 } else { cy };
        let r = button(b, &C, rp, runs, &format!("{pa}>{}", seg("button", &[], None, 0)), inner, pa_y, "Add chore", true, None, 14.0);
        hits.push(("add-chore".into(), r));
        flow_y = pa_y + 48.0;
    }
    let _ = painted_any;
    let chores_h = (flow_y + 14.0 + 1.0) - ck_y;
    b.push_box([card_x, ck_y, card_w, chores_h], &card_style(&C), &ck);
    run(b, rp, runs, &format!("{ck}>div.cw-card-title[0]~t0"), &super::chorewheel_views::title_style(&C), [inner, ck_y + 1.0 + 14.0, inner_w, c.title_lh], c.title_lh, "Chores", false);
    ck_y + chores_h
}

/// `choreForm()` — returns the form's bottom. Fields paint in DOM order; `hidden` ones are skipped,
/// which is what `syncCadenceFields` toggles (`:207`).
fn form(b: &mut Builder, c: &Strs, rp: &mut Replay, runs: &mut Vec<(String, f64, f64)>, hits: &mut Vec<(String, Rect)>, card_key: &str, x: f64, y: f64, w: f64, f: &FormProps, st: &State) -> f64 {
    let C = c;
    let fk = format!("{card_key}>section.cw-form[{}]", if f.editing { 1 } else { 0 });
    let mut cy = y + 4.0;
    // name (an `input.oskfield`, focused through the shell's OSK)
    cy = field_label(b, C, rp, runs, &format!("{fk}>label[0]"), x, cy, w, "Chore name");
    let name_rect = [x, cy, w, FIELD_H];
    b.push_box(name_rect, &style(C.card, 1.0, C.line, 14.0, C.fg, font("Libre Franklin", 17.0, "700")), &format!("{fk}>input.oskfield#cw-chore-name[0]"));
    hits.push(("field:name".into(), name_rect));
    cy += FIELD_H + 10.0;
    // cadence select
    cy = field_label(b, C, rp, runs, &format!("{fk}>label[1]"), x, cy, w, "Cadence");
    let cad_label = match f.cadence.as_str() { "weekdays" => "Weekdays", "weekly" => "Weekly", "days" => "Every N days", _ => "Daily" };
    let cr = select_box(b, C, rp, runs, &format!("{fk}>select#cw-cadence[1]"), x, cy, w, cad_label, FIELD_H, 17.0);
    caret(b, &format!("{fk}>select#cw-cadence[1]"), cr);
    hits.push(("pick:cadence".into(), cr));
    cy += FIELD_H + 10.0;
    if f.cadence == "weekly" {
        let lk = format!("{fk}>label.cw-weekday-field[2]");
        cy = field_label(b, C, rp, runs, &format!("{lk}>~label"), x, cy, w, "Weekly day");
        let r = select_box(b, C, rp, runs, &format!("{lk}>select#cw-weekday[0]"), x, cy, w, chores_api::DAY_NAMES[f.day.clamp(0, 6) as usize], FIELD_H, 17.0);
        caret(b, &format!("{lk}>select#cw-weekday[0]"), r);
        hits.push(("pick:day".into(), r));
        cy += FIELD_H + 10.0;
    }
    if f.cadence == "days" {
        let lk = format!("{fk}>label.cw-every-field[3]");
        cy = field_label(b, C, rp, runs, &format!("{lk}>~label"), x, cy, w, "Every N days");
        let r = select_box(b, C, rp, runs, &format!("{lk}>input#cw-every[0]"), x, cy, w, &f.every.to_string(), FIELD_H, 17.0);
        hits.push(("every:inc".into(), r));
        cy += FIELD_H + 10.0;
    }
    // effort select
    cy = field_label(b, C, rp, runs, &format!("{fk}>label[4]"), x, cy, w, "Effort");
    let eff_label = match f.effort { 1 => "Quick", 3 => "Big", _ => "Normal" };
    let er = select_box(b, C, rp, runs, &format!("{fk}>select#cw-effort[4]"), x, cy, w, eff_label, FIELD_H, 17.0);
    caret(b, &format!("{fk}>select#cw-effort[4]"), er);
    hits.push(("pick:effort".into(), er));
    cy += FIELD_H + 10.0;
    // fieldset: legend + one `.cw-check` per household person
    let legend_lh = line_box(14.0 * 1.3);
    let check_h = 22.0;
    let mut fx = x + 10.0;
    let mut fy = cy + 10.0 + legend_lh + 6.0;
    let mut placed: Vec<Rect> = Vec::new();
    for (i, (id, name, on)) in f.eligible.iter().enumerate() {
        let cw = check_h + 8.0 + width(rp, name, "Libre Franklin", 400, 16.0);
        if fx + cw > x + w - 10.0 && i > 0 { fx = x + 10.0; fy += check_h.max(24.0) + 10.0; }
        let ck = format!("{fk}>fieldset[5]>label.cw-check[{}]", i + 1);
        let r = [fx, fy, cw, check_h.max(24.0)];
        b.push_box([fx, fy, check_h, check_h], &style(C.card, 1.0, C.line, 3.0, C.fg, font("Libre Franklin", 16.0, "400")), &format!("{ck}>input[0]"));
        if *on {
            b.push_svg([fx + 3.0, fy + 3.0, check_h - 6.0, check_h - 6.0], "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\"><path d=\"M2 8l4 4 8-9\" stroke=\"rgb(143,196,166)\" stroke-width=\"2.5\" fill=\"none\"/></svg>", &format!("{ck}>input[0]::check"));
        }
        let label_st = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 16.0, "400"));
        let nw = width(rp, name, "Libre Franklin", 400, 16.0);
        run(b, rp, runs, &format!("{ck}~t0"), &label_st, [fx + check_h + 8.0, fy, nw, check_h.max(24.0)], check_h.max(24.0), name, false);
        hits.push((format!("eligible:{id}"), r));
        placed.push(r);
        fx += cw + 10.0;
        let _ = st;
    }
    let fs_bottom = fy + check_h.max(24.0) + 10.0;
    let fsk = format!("{fk}>fieldset[5]");
    b.push_box([x, cy, w, fs_bottom - cy], &style("transparent", 1.0, C.line, 14.0, C.fg, font("Libre Franklin", 14.0, "800")), &fsk);
    run(b, rp, runs, &format!("{fsk}>legend[0]~t0"), &style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "800")), [x + 16.0, cy + 1.0 + 4.0, w - 32.0, legend_lh], legend_lh, "Eligible people", false);
    if f.eligible.is_empty() {
        let nl = "Manage People in Dashboard Control before adding an eligible person.";
        run(b, rp, runs, &format!("{fsk}>p.cw-note[0]~t0"), &note_style(C), [x + 10.0, cy + 10.0 + legend_lh + 6.0, w - 20.0, legend_lh], legend_lh, nl, false);
    }
    cy = fs_bottom + 10.0;
    // actions: `Manage people`, `Add|Save chore`, `Cancel`
    let ak = format!("{fk}>div.cw-row-actions[6]");
    let mut ax = x;
    let mut i = 0;
    for (tag, label) in [("manage-people", "Manage people"), ("save-chore", if f.editing { "Save chore" } else { "Add chore" }), ("cancel-form", "Cancel")] {
        let r = button(b, C, rp, runs, &format!("{ak}>{}", seg("button", &[], None, i)), ax, cy, label, i == 0, None, 14.0);
        hits.push((tag.to_string(), r));
        ax += r[2] + 8.0;
        i += 1;
    }
    cy + 48.0
}

/// The manual-assign `<select>` (`assignmentRow`, `:110-113`): option set = [`Assign manually`] then
/// one option per eligible person, width = widest option + `0 44px 0 13px` + 2 px border.
pub(crate) fn manual_select(b: &mut Builder, c: &Strs, rp: &mut Replay, runs: &mut Vec<(String, f64, f64)>, key: &str, x_right: f64, y: f64, chore_id: &str, options: &[(String, String)], chosen: Option<&str>) -> Rect {
    let C = c;
    let mut widest = width(rp, "Assign manually", "Libre Franklin", 700, 15.0);
    for (_, label) in options { widest = widest.max(width(rp, label, "Libre Franklin", 700, 15.0)) }
    let w = js_round(widest) + 44.0 + 13.0 + 2.0;
    let r = [x_right - w, y, w, 48.0];
    let label = chosen.and_then(|id| options.iter().find(|(pid, _)| pid == id).map(|(_, l)| l.clone())).unwrap_or_else(|| "Assign manually".into());
    let st = style(C.card, 1.0, C.line, 14.0, C.fg, font("Libre Franklin", 15.0, "700"));
    b.push_box(r, &st, key);
    run(b, rp, runs, &format!("{key}~t0"), &st, [r[0] + 13.0, y + (48.0 - line_box(15.0 * 1.25)) / 2.0, w - 57.0, line_box(15.0 * 1.25)], line_box(15.0 * 1.25), &label, false);
    let cx = r[0] + r[2] - 22.0;
    b.push_svg([cx, y + 24.0 - 3.5, 7.0, 7.0], "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 7 7\"><path d=\"M0 0h7L3.5 7z\" fill=\"rgb(232,232,234)\"/></svg>", &format!("{key}~caret"));
    let _ = chore_id;
    r
}

/// The open picker menu (the `<select>`'s native option list): one row per option, 40 px, anchored
/// under its select box and clamped into the body viewport.
pub fn menu(b: &mut Builder, c: &Strs, rp: &mut Replay, runs: &mut Vec<(String, f64, f64)>, hits: &mut Vec<(String, Rect)>, m: &Menu, view: Rect) {
    let C = c;
    let lh = line_box(15.0 * 1.25);
    let mut w = 0.0f64;
    for o in &m.options { w = w.max(width(rp, o, "Libre Franklin", 700, 15.0)) }
    let w = (js_round(w) + 26.0).max(m.anchor[2]).min(view[2] - 4.0);
    let h = 6.0 + m.options.len() as f64 * 40.0 + 6.0;
    let mut x = m.anchor[0];
    let mut y = m.anchor[1] + m.anchor[3] + 4.0;
    if y + h > view[1] + view[3] { y = (m.anchor[1] - h - 4.0).max(view[1]) }
    if x + w > view[0] + view[2] { x = view[0] + view[2] - w }
    let key = format!("{}>div.cw-menu[0]", m.key);
    b.push_box([x, y, w, h], &style("rgb(10, 10, 13)", 1.0, C.line, 14.0, C.fg, font("Libre Franklin", 15.0, "700")), &key);
    for (i, o) in m.options.iter().enumerate() {
        let r = [x + 1.0, y + 6.0 + 40.0 * i as f64, w - 2.0, 40.0];
        if i == m.selected {
            b.push_box(r, &style(C.card, 0.0, C.line, 8.0, C.fg, font("Libre Franklin", 15.0, "700")), &format!("{key}>{i}"));
        }
        let st = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 15.0, "700"));
        run(b, rp, runs, &format!("{key}>{}~t0", seg("div", &[], None, i)), &st, [x + 13.0, r[1] + (40.0 - lh) / 2.0, w - 26.0, lh], lh, o, false);
        hits.push((format!("menu:{}", i), r));
    }
}

/// The confirm layer (`confirmPanel`, `:183-187`): a centred card over the body viewport.
pub fn confirm(b: &mut Builder, c: &Strs, rp: &mut Replay, runs: &mut Vec<(String, f64, f64)>, hits: &mut Vec<(String, Rect)>, title: &str, detail: &str, accept: &str, view: Rect) {
    let C = c;
    let lk = "confirm-layer";
    b.push_box(view, &style("rgba(0, 0, 0, 0.55)", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 16.0, "400")), lk);
    let cw = 460.0f64.min(view[2] - 36.0);
    let strong_lh = line_box(16.0 * 1.25);
    let det_lh = line_box(16.0 * 1.4);
    let det_lines = wrap(rp, detail, "Libre Franklin", 400, 16.0, cw - 2.0 - 28.0);
    let h = 14.0 + strong_lh + 12.0 + det_lh * det_lines.len() as f64 + 12.0 + 48.0 + 14.0 + 2.0;
    let x = view[0] + (view[2] - cw) / 2.0;
    let y = view[1] + (view[3] - h) / 2.0;
    let key = format!("{lk}>div.cw-card[0]");
    b.push_box([x, y, cw, h], &style("rgb(10, 10, 13)", 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400")), &key);
    run(b, rp, runs, &format!("{key}>strong[0]~t0"), &style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 16.0, "700")), [x + 15.0, y + 15.0, cw - 30.0, strong_lh], strong_lh, title, false);
    for (i, l) in det_lines.iter().enumerate() {
        run(b, rp, runs, &format!("{key}>p[1]~t{i}"), &note_style(C), [x + 15.0, y + 15.0 + strong_lh + 12.0 + det_lh * i as f64, cw - 30.0, det_lh], det_lh, l, false);
    }
    let ay = y + h - 14.0 - 48.0;
    let mut ax = x + 15.0;
    let r = button(b, C, rp, runs, &format!("{key}>div.cw-row-actions[2]>{}", seg("button", &[], None, 0)), ax, ay, "Cancel", false, None, 14.0);
    hits.push(("confirm:cancel".into(), r));
    ax += r[2] + 8.0;
    let r2 = button(b, C, rp, runs, &format!("{key}>div.cw-row-actions[2]>{}", seg("button", &[], None, 1)), ax, ay, accept, false, None, 14.0);
    hits.push(("confirm:accept".into(), r2));
    let _ = chip;
}
