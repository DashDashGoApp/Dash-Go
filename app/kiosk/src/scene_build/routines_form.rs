//! F16 — the Routines form (`routines.js:62`) and delete confirmation (`:67`).
//!
//! `.rt-form` is an `.rt-card` (grid, gap 12, padding 14). Each `.rt-field` is a 14 px 800 caption
//! over a 52 px control (`textarea{min-height:92px}`); `.rt-people-picker` is a wrapping flex column
//! of `.rt-mini-check` rows (22 px boxes, 9 px gap). The per-person SCHEDULE editor (`:62`,
//! `scheduleEditor`) is not ported yet: a picked person's schedule is `scheduleDefaults()` on
//! create and the item's own assignment verbatim on edit — recorded in `Dash-Go_2.0.0_Quirks.md`.
use serde_json::Value;

use crate::data::routines_api as api;
use crate::kiosk::apps::routines::{Form, RoutinesApp};
use crate::render::Replay;

use super::chorewheel_kit::{font, style};
use super::keys::seg;
use super::maint::{button_w, note, run, Cursor, NOTE_LH, STATUS_LH};
use super::routines::{action, RoutinesBody, GAP, PAD, PROGRESS_LH, TITLE_LH};
use super::{Builder, Rect};

const FIELD_H: f64 = 52.0;
const AREA_H: f64 = 92.0;
const LABEL_LH: f64 = 17.0;
const CHECK_LH: f64 = 22.0;

pub fn form_view(b: &mut Builder, out: &mut RoutinesBody, cur: &mut Cursor, app: &RoutinesApp, form: &Form, key: &str, rp: &mut Replay) {
    let colors = out.colors.clone();
    let C = colors.strs();
    let steps_n = form.steps.split('\n').filter(|l| !l.trim().is_empty()).count();
    let active: Vec<Value> = app.data.people().into_iter().filter(|p| p.get("state").and_then(Value::as_str) == Some("active")).collect();
    let mut children = vec![LABEL_LH + 6.0 + FIELD_H, LABEL_LH + 6.0 + FIELD_H, LABEL_LH + 6.0 + AREA_H, NOTE_LH, 17.0];
    if active.is_empty() { children.push(NOTE_LH); }
    children.extend(active.iter().map(|_| CHECK_LH));
    children.push(48.0);
    let h = 2.0 + 2.0 * PAD + TITLE_LH + children.iter().map(|c| GAP + c).sum::<f64>();
    let r = cur.row(h);
    let st = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let ckey = format!("{key}>{}", seg("section", &["rt-card", "rt-form"], None, 0));
    b.push_box(r, &st, &ckey);
    let title = if form.kind == "edit" { "Edit routine" } else { "Add routine" };
    let tst = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 18.0, "850"));
    run(b, rp, &mut out.runs, &format!("{ckey}>{}~t0", seg("div", &["rt-card-title"], None, 0)), &tst, [r[0] + PAD, r[1] + 1.0 + PAD, r[2] - 2.0 * PAD, TITLE_LH], TITLE_LH, title, false);
    let x = r[0] + 1.0 + PAD;
    let w = r[2] - 2.0 - 2.0 * PAD;
    let mut y = r[1] + 1.0 + PAD + TITLE_LH + GAP;
    field(b, out, [x, y], w, "Routine name", &form.title, FIELD_H, &ckey, 0, true, rp);
    y += LABEL_LH + 6.0 + FIELD_H + GAP;
    field(b, out, [x, y], w, "Optional note", &form.note, FIELD_H, &ckey, 1, true, rp);
    y += LABEL_LH + 6.0 + FIELD_H + GAP;
    field(b, out, [x, y], w, "Checklist steps", &form.steps, AREA_H, &ckey, 2, true, rp);
    y += LABEL_LH + 6.0 + AREA_H + GAP;
    note(b, &out.colors, &mut out.runs, [x, y, w, NOTE_LH], &format!("{steps_n}/30 steps"), "400", NOTE_LH, &format!("{ckey}>{}", seg("p", &["rt-note"], None, 0)), rp);
    y += NOTE_LH + GAP;
    let cap = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "800"));
    run(b, rp, &mut out.runs, &format!("{ckey}>{}~t0", seg("span", &[], None, 3)), &cap, [x, y, w, LABEL_LH], LABEL_LH, "People and their schedules", false);
    y += 17.0 + GAP;
    if active.is_empty() {
        note(b, &out.colors, &mut out.runs, [x, y, w, NOTE_LH], "Add a shared household person in Dashboard Control first.", "400", NOTE_LH, &format!("{ckey}>{}", seg("p", &["rt-note"], None, 1)), rp);
        y += NOTE_LH + GAP;
    }
    for (i, person) in active.iter().enumerate() {
        let pid = api::text(person.get("id"));
        let on = form.assignments.iter().any(|(id, _)| *id == pid);
        let row = [x, y, w, CHECK_LH];
        let boxr = [x, y, 22.0, 22.0];
        let bst = style(if on { C.accent } else { C.card }, 1.0, if on { C.accent } else { C.line }, 3.0, C.fg, font("Libre Franklin", 16.0, "750"));
        let lkey = format!("{ckey}>{}", seg("label", &["rt-mini-check"], None, i));
        b.push_box(boxr, &bst, &format!("{lkey}>input"));
        if on {
            let tick = style("transparent", 0.0, C.line, 0.0, "rgb(10, 10, 13)", font("Libre Franklin", 15.0, "800"));
            run(b, rp, &mut out.runs, &format!("{lkey}>input~t0"), &tick, boxr, 22.0, "✓", true);
        }
        let t = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 16.0, "750"));
        run(b, rp, &mut out.runs, &format!("{lkey}~t0"), &t, [x + 31.0, y + 0.5, w - 31.0, 21.0], 21.0, &api::text(person.get("name")), false);
        out.hits.push(super::hit::Hit::new(row, format!("person-pick:{pid}")));
        y += CHECK_LH + GAP;
    }
    let (save, kind) = if form.kind == "edit" { ("Save routine", "primary") } else { ("Add routine", "primary") };
    let actions = format!("{ckey}>{}", seg("div", &["rt-actions", "rt-form-actions"], None, 0));
    let sw = action(b, out, [x, y], None, save, "save", kind, &actions, 0, rp);
    action(b, out, [x + sw + 8.0, y], None, "Cancel", "cancel", "", &actions, 1, rp);
}

/// One `.rt-field`; `field_ix` marks it as an OSK target (the host lists them in paint order).
#[allow(clippy::too_many_arguments)]
fn field(b: &mut Builder, out: &mut RoutinesBody, at: [f64; 2], w: f64, label: &str, value: &str, h: f64, key: &str, ix: usize, _osk: bool, rp: &mut Replay) {
    let colors = out.colors.clone();
    let C = colors.strs();
    let cap = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "800"));
    run(b, rp, &mut out.runs, &format!("{key}>{}~t0", seg("span", &[], None, ix)), &cap, [at[0], at[1], w, LABEL_LH], LABEL_LH, label, false);
    let r = [at[0], at[1] + LABEL_LH + 6.0, w, h];
    let st = style(C.card, 1.0, C.line, 14.0, C.fg, font("Libre Franklin", 17.0, "700"));
    let fkey = format!("{key}>{}", seg(if h > 60.0 { "textarea" } else { "input" }, &[], None, ix));
    b.push_box(r, &st, &fkey);
    let mut ly = r[1] + if h > 60.0 { 12.0 } else { 0.0 };
    let avail = w - 26.0;
    let lines: Vec<String> = if h > 60.0 {
        value.split('\n').map(str::to_string).collect()
    } else { vec![value.to_string()] };
    for (i, line) in lines.iter().enumerate() {
        run(b, rp, &mut out.runs, &format!("{fkey}>t{i}~t0"), &st, [r[0] + 13.0, ly, avail, 23.0], 23.0, line, false);
        ly += 23.0;
    }
    out.fields.push(r);
}

/// `confirmation()` (`:67`) — `.rt-confirm{position:absolute;inset:0}` over the body port.
pub fn confirm_view(b: &mut Builder, out: &mut RoutinesBody, app: &RoutinesApp, key: &str, body: Rect, rp: &mut Replay) {
    let colors = out.colors.clone();
    let C = colors.strs();
    let Some((_, title)) = app.confirm.as_ref() else { return };
    let layer = [body[0], body[1], body[2], body[3]];
    let st = style("rgba(0, 0, 0, 0.55)", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let lkey = format!("{key}>{}", seg("div", &["rt-confirm"], None, 0));
    b.push_box(layer, &st, &lkey);
    let copy = "Future generated Routines calendar sessions will be removed. Completed local history remains for the 180-day history window.";
    let cw = 460.0_f64.min(layer[2] - 36.0);
    let lines = super::chorewheel_kit::wrap(rp, copy, "Libre Franklin", 400, 14.0, cw - 2.0 - 2.0 * PAD);
    let h = 2.0 + 2.0 * PAD + 19.0 + GAP + NOTE_LH * lines.len() as f64 + GAP + 48.0;
    let r = [layer[0] + (layer[2] - cw) / 2.0, layer[1] + (layer[3] - h) / 2.0, cw, h];
    let cst = style("rgb(10, 10, 13)", 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let ckey = format!("{lkey}>{}", seg("section", &["rt-card"], None, 0));
    b.push_box(r, &cst, &ckey);
    let strong = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 16.0, "700"));
    run(b, rp, &mut out.runs, &format!("{ckey}>strong~t0"), &strong, [r[0] + PAD, r[1] + 1.0 + PAD, r[2] - 2.0 * PAD, 19.0], 19.0, &format!("Delete {title}?"), false);
    let mut y = r[1] + 1.0 + PAD + 19.0 + GAP;
    for (i, line) in lines.iter().enumerate() {
        note(b, &out.colors, &mut out.runs, [r[0] + PAD, y, r[2] - 2.0 * PAD, NOTE_LH], line, "400", NOTE_LH, &format!("{ckey}>{}", seg("p", &["rt-note"], None, i)), rp);
        y += NOTE_LH;
    }
    y = r[1] + r[3] - 1.0 - PAD - 48.0;
    let acts = format!("{ckey}>{}", seg("div", &["rt-actions"], None, 0));
    let dw = action(b, out, [r[0] + PAD, y], None, "Delete routine", "confirm:delete", "danger", &acts, 0, rp);
    action(b, out, [r[0] + PAD + dw + 8.0, y], None, "Keep routine", "confirm:keep", "", &acts, 1, rp);
    let _ = (button_w, C.today, PROGRESS_LH, STATUS_LH);
}
