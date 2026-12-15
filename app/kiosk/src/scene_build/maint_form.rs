//! F16 — the Maintenance Tracker's FORM and CONFIRM surfaces (`maintenance.js:118-131,153` +
//! `maintenance.css`): `.mt-form` is a `.mt-card` whose children stack in a 12 px grid, each
//! `.mt-field` a 14 px 800 caption over a 52 px control (`.mt-field input,.mt-field select
//! {min-height:52px}`, `textarea{min-height:92px}`), then the preview line, the calendar check and
//! the action row. `.mt-confirm{position:absolute;inset:0}` is anchored to `.mt-body`, so its scrim
//! is exactly the body port.
use serde_json::Value;

use crate::data::maint_api as api;
use crate::kiosk::apps::maint::{Form, MaintApp};
use crate::render::Replay;

use super::chorewheel_kit::{font, style};
use super::keys::seg;
use super::maint::{action, button_w, note, run, Cursor, MaintBody, GAP, NOTE_LH, PAD, STRONG_LH};
use super::{Builder, Rect};

const FIELD_H: f64 = 52.0;
const AREA_H: f64 = 92.0;
const LABEL_LH: f64 = 17.0;

/// `form()` (`:133`) — a task draft or a date panel.
pub fn form_view(b: &mut Builder, out: &mut MaintBody, cur: &mut Cursor, app: &MaintApp, form: &Form, key: &str, rp: &mut Replay) {
    if form.is_task() { task_form(b, out, cur, app, form, key, rp) } else { date_form(b, out, cur, app, form, key, rp) }
}

fn title_of(form: &Form) -> &'static str {
    match form.kind {
        "edit" => "Edit Maintenance Task",
        _ => "Add Maintenance Task",
    }
}

fn card_open(b: &mut Builder, out: &mut MaintBody, cur: &mut Cursor, h: f64, label: &str, key: &str, rp: &mut Replay) -> (Rect, String) {
    let cl = out.colors.clone(); let C = cl.strs();
    let r = cur.row(h);
    let st = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let ckey = format!("{key}>{}", seg("section", &["mt-card", "mt-form"], None, 0));
    b.push_box(r, &st, &ckey);
    let t = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 18.0, "850"));
    run(b, rp, &mut out.runs, &format!("{ckey}>{}~t0", seg("div", &["mt-card-title"], None, 0)), &t, [r[0] + PAD, r[1] + 1.0 + PAD, r[2] - 2.0 * PAD, STRONG_LH], STRONG_LH, label, false);
    (r, ckey)
}

/// One `.mt-field`: caption + a 52 px control box; the typed value is drawn at the control's
/// `padding:0 13px` inset. `field_ix` (when given) records the control as an OSK target.
#[allow(clippy::too_many_arguments)]
fn field(b: &mut Builder, out: &mut MaintBody, at: [f64; 2], w: f64, label: &str, value: &str, h: f64, key: &str, ix: usize, field_ix: Option<usize>, center_value: bool, rp: &mut Replay) {
    let cl = out.colors.clone(); let C = cl.strs();
    let cap = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "800"));
    run(b, rp, &mut out.runs, &format!("{key}>{}~t0", seg("span", &[], None, ix)), &cap, [at[0], at[1], w, LABEL_LH], LABEL_LH, label, false);
    let r = [at[0], at[1] + LABEL_LH + 6.0, w, h];
    let st = style(C.card, 1.0, C.line, 14.0, C.fg, font("Libre Franklin", 17.0, "700"));
    let fkey = format!("{key}>{}", seg(if h > 60.0 { "textarea" } else { "input" }, &[], None, ix));
    b.push_box(r, &st, &fkey);
    let lh = if h > 60.0 { 23.0 } else { h };
    let ty = if h > 60.0 { r[1] + 12.0 } else { r[1] };
    run(b, rp, &mut out.runs, &format!("{fkey}~t0"), &st, [r[0] + 13.0, ty, w - 26.0, lh], lh, value, center_value);
    if let Some(i) = field_ix { out.fields.push(r); let _ = i; }
}

/// A select box (the caret is a 7 px chevron pair; the kiosk cycles options on tap).
fn select(b: &mut Builder, out: &mut MaintBody, at: [f64; 2], w: f64, label: &str, value: &str, tag: &str, key: &str, ix: usize, rp: &mut Replay) {
    let cl = out.colors.clone(); let C = cl.strs();
    let cap = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "800"));
    run(b, rp, &mut out.runs, &format!("{key}>{}~t0", seg("span", &[], None, ix)), &cap, [at[0], at[1], w, LABEL_LH], LABEL_LH, label, false);
    let r = [at[0], at[1] + LABEL_LH + 6.0, w, FIELD_H];
    let st = style(C.card, 1.0, C.line, 14.0, C.fg, font("Libre Franklin", 17.0, "700"));
    let skey = format!("{key}>{}", seg("select", &[], None, ix));
    b.push_box(r, &st, &skey);
    run(b, rp, &mut out.runs, &format!("{skey}~t0"), &st, [r[0] + 13.0, r[1], w - 57.0, FIELD_H], FIELD_H, value, false);
    out.hits.push(super::hit::Hit::new(r, tag.to_string()));
}

fn checkbox(b: &mut Builder, out: &mut MaintBody, at: [f64; 2], w: f64, label: &str, on: bool, tag: &str, key: &str, ix: usize, rp: &mut Replay) {
    let cl = out.colors.clone(); let C = cl.strs();
    let r = [at[0], at[1], w, 22.0];
    let k = format!("{key}>{}", seg("label", &["mt-check"], None, ix));
    let boxr = [at[0], at[1], 22.0, 22.0];
    let st = style(if on { C.accent } else { C.card }, 1.0, if on { C.accent } else { C.line }, 3.0, C.fg, font("Libre Franklin", 16.0, "750"));
    b.push_box(boxr, &st, &format!("{k}>input"));
    if on {
        let tick = style("transparent", 0.0, C.line, 0.0, "rgb(10, 10, 13)", font("Libre Franklin", 15.0, "800"));
        run(b, rp, &mut out.runs, &format!("{k}>input~t0"), &tick, boxr, 22.0, "✓", true);
    }
    let t = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 16.0, "750"));
    run(b, rp, &mut out.runs, &format!("{k}~t0"), &t, [at[0] + 30.0, at[1] + (22.0 - 19.0) / 2.0, w - 30.0, 19.0], 19.0, label, false);
    out.hits.push(super::hit::Hit::new(r, tag.to_string()));
    let _ = rp;
}

/// `taskForm` (`:118-131`).
fn task_form(b: &mut Builder, out: &mut MaintBody, cur: &mut Cursor, app: &MaintApp, form: &Form, key: &str, rp: &mut Replay) {
    let d = &form.draft;
    let s = |k: &str| api::text(d.get(k).unwrap_or(&Value::Null));
    let cadence = d.get("cadence").cloned().unwrap_or(Value::Null);
    let unit = cadence.get("unit").and_then(Value::as_str).unwrap_or("months");
    let every = match cadence.get("every") {
        Some(Value::String(v)) => v.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => "1".to_string(),
    };
    let unit_label = match unit { "days" => "Days", "weeks" => "Weeks", "years" => "Years", _ => "Months" };
    let preview = format!("Next: {} · Then {}", if s("nextDueOn").is_empty() { "Choose a date".into() } else { s("nextDueOn") }, api::cadence_label(d));
    let entries = app.responsible_entries();
    let cur_id = s("responsiblePersonId");
    let resp_label = entries.iter().find(|(id, _)| *id == cur_id).map(|(_, n)| n.clone()).unwrap_or_else(|| "Anyone".into());
    let inner_w = cur.w - 2.0 - 2.0 * PAD;
    // Children: title, note, [unit, every] (single column grid), due, responsible, manage, preview,
    // check, actions — each separated by the card's 12 px grid gap.
    let mut children = vec![LABEL_LH + 6.0 + FIELD_H, LABEL_LH + 6.0 + AREA_H];
    // cadence, every, due, responsible — four 52 px controls in the single-column grid.
    children.extend([LABEL_LH + 6.0 + FIELD_H; 4]);
    children.push(48.0);
    children.push(NOTE_LH);
    children.push(22.0);
    children.push(48.0);
    let h = 2.0 + 2.0 * PAD + STRONG_LH + children.iter().map(|c| GAP + c).sum::<f64>();
    let (r, ckey) = card_open(b, out, cur, h, title_of(form), key, rp);
    let mut y = r[1] + 1.0 + PAD + STRONG_LH + GAP;
    let x = r[0] + 1.0 + PAD;
    field(b, out, [x, y], inner_w, "Task name", &s("title"), FIELD_H, &ckey, 0, Some(0), false, rp);
    y += LABEL_LH + 6.0 + FIELD_H + GAP;
    field(b, out, [x, y], inner_w, "Optional note", &s("note"), AREA_H, &ckey, 1, Some(1), false, rp);
    y += LABEL_LH + 6.0 + AREA_H + GAP;
    select(b, out, [x, y], inner_w, "How often", unit_label, "cadence:unit", &ckey, 2, rp);
    y += LABEL_LH + 6.0 + FIELD_H + GAP;
    field(b, out, [x, y], inner_w, "Every", &every, FIELD_H, &ckey, 3, Some(2), false, rp);
    y += LABEL_LH + 6.0 + FIELD_H + GAP;
    field(b, out, [x, y], inner_w, "Next due date", &s("nextDueOn"), FIELD_H, &ckey, 4, Some(3), false, rp);
    y += LABEL_LH + 6.0 + FIELD_H + GAP;
    select(b, out, [x, y], inner_w, "Responsible", &resp_label, "responsible:next", &ckey, 5, rp);
    y += LABEL_LH + 6.0 + FIELD_H + GAP;
    let mw = button_w("Manage people", rp);
    action(b, out, [x, y], "Manage people", "people", "", &ckey, 6, rp);
    y += 48.0 + GAP;
    note(b, &out.colors, &mut out.runs, [x, y, inner_w, NOTE_LH], &preview, "400", NOTE_LH, &format!("{ckey}>{}", seg("p", &["mt-note"], None, 0)), rp);
    y += NOTE_LH + GAP;
    checkbox(b, out, [x, y], inner_w, "Show on Maintenance calendar", api::js_truthy(d.get("calendarEnabled").unwrap_or(&Value::Null)), "cal:check", &ckey, 0, rp);
    y += 22.0 + GAP;
    let save = if form.kind == "edit" { "Save Maintenance Task" } else { "Add Maintenance Task" };
    let actions = format!("{ckey}>{}", seg("div", &["mt-actions"], None, 0));
    let sw = action(b, out, [x, y], save, "save", "primary", &actions, 0, rp);
    action(b, out, [x + sw + 8.0, y], "Cancel", "cancel", "", &actions, 1, rp);
    let _ = mw;
}

/// `dateForm` (`:132`): Complete / Reschedule / Restore.
fn date_form(b: &mut Builder, out: &mut MaintBody, cur: &mut Cursor, app: &MaintApp, form: &Form, key: &str, rp: &mut Replay) {
    let task = app.task(&form.task).unwrap_or(Value::Null);
    let title = api::text(task.get("title").unwrap_or(&Value::Null));
    let label = match form.kind {
        "complete" => format!("Complete {title}"),
        "restore" => format!("Restore {title}"),
        _ => format!("Reschedule {title}"),
    };
    let inner_w = cur.w - 2.0 - 2.0 * PAD;
    let h = 2.0 + 2.0 * PAD + STRONG_LH + GAP + (LABEL_LH + 6.0 + FIELD_H) + GAP + 48.0;
    let (r, ckey) = card_open(b, out, cur, h, &label, key, rp);
    let mut y = r[1] + 1.0 + PAD + STRONG_LH + GAP;
    let x = r[0] + 1.0 + PAD;
    let cap = if form.kind == "complete" { "Completed on" } else { "Next due date" };
    field(b, out, [x, y], inner_w, cap, &form.date, FIELD_H, &ckey, 0, Some(0), false, rp);
    y += LABEL_LH + 6.0 + FIELD_H + GAP;
    let (save, kind) = match form.kind {
        "complete" => ("Mark complete", "primary"),
        "restore" => ("Restore task", "primary"),
        _ => ("Save date", "primary"),
    };
    let actions = format!("{ckey}>{}", seg("div", &["mt-actions"], None, 0));
    let sw = action(b, out, [x, y], save, "save", kind, &actions, 0, rp);
    action(b, out, [x + sw + 8.0, y], "Cancel", "cancel", "", &actions, 1, rp);
}

/// `confirmation()` (`:153`): `.mt-confirm{position:absolute;inset:0}` over the body port.
pub fn confirm_view(b: &mut Builder, out: &mut MaintBody, app: &MaintApp, key: &str, body: Rect, rp: &mut Replay) {
    let cl = out.colors.clone(); let C = cl.strs();
    let Some(id) = app.confirm.as_ref() else { return };
    let task = app.task(id).unwrap_or(Value::Null);
    let title = api::text(task.get("title").unwrap_or(&Value::Null));
    let layer = [body[0], body[1], body[2], body[3]];
    let st = style("rgba(0, 0, 0, 0.55)", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let lkey = format!("{key}>{}", seg("div", &["mt-confirm"], None, 0));
    b.push_box(layer, &st, &lkey);
    let copy = "This removes the task and its generated Maintenance calendar event. A bounded local history record will remain.";
    let cw = 460.0_f64.min(layer[2] - 36.0);
    let lines = wrap(copy, cw - 2.0 - 2.0 * PAD, rp);
    let h = 2.0 + 2.0 * PAD + 19.0 + GAP + NOTE_LH * lines.len() as f64 + GAP + 48.0;
    let r = [layer[0] + (layer[2] - cw) / 2.0, layer[1] + (layer[3] - h) / 2.0, cw, h];
    let cst = style("rgb(10, 10, 13)", 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let ckey = format!("{lkey}>{}", seg("section", &["mt-card"], None, 0));
    b.push_box(r, &cst, &ckey);
    let strong = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 16.0, "700"));
    run(b, rp, &mut out.runs, &format!("{ckey}>strong~t0"), &strong, [r[0] + PAD, r[1] + 1.0 + PAD, r[2] - 2.0 * PAD, 19.0], 19.0, &format!("Delete {title}?"), false);
    let mut y = r[1] + 1.0 + PAD + 19.0 + GAP;
    for (i, line) in lines.iter().enumerate() {
        note(b, &out.colors, &mut out.runs, [r[0] + PAD, y, r[2] - 2.0 * PAD, NOTE_LH], line, "400", NOTE_LH, &format!("{ckey}>{}", seg("p", &["mt-note"], None, i)), rp);
        y += NOTE_LH;
    }
    y = r[1] + r[3] - 1.0 - PAD - 48.0;
    let acts = format!("{ckey}>{}", seg("div", &["mt-actions"], None, 0));
    let dw = action(b, out, [r[0] + PAD, y], "Delete Maintenance Task", "confirm:delete", "danger", &acts, 0, rp);
    action(b, out, [r[0] + PAD + dw + 8.0, y], "Keep Maintenance Task", "confirm:keep", "", &acts, 1, rp);
}

/// Greedy word wrap at `w` with the measured 14 px advance.
pub fn wrap(text: &str, w: f64, rp: &mut Replay) -> Vec<String> {
    super::chorewheel_kit::wrap(rp, text, "Libre Franklin", 400, 14.0, w)
}

/// `historyView` (`:147`): one card, up to 80 rows "date · title · action[ · owner]".
pub fn history_view(b: &mut Builder, out: &mut MaintBody, cur: &mut Cursor, app: &MaintApp, key: &str, rp: &mut Replay) {
    let cl = out.colors.clone(); let C = cl.strs();
    let rows = app.data.history();
    let names: std::collections::BTreeMap<String, String> = app.data.tasks().into_iter()
        .map(|t| (api::text(t.get("id").unwrap_or(&Value::Null)), api::text(t.get("title").unwrap_or(&Value::Null)))).collect();
    let lines: Vec<String> = if rows.is_empty() {
        vec!["No maintenance history yet.".to_string()]
    } else {
        rows.iter().take(80).map(|row| {
            let id = api::text(row.get("taskId").unwrap_or(&Value::Null));
            let title = names.get(&id).cloned().unwrap_or_else(|| "Removed maintenance task".into());
            let owner = api::text(row.get("responsiblePersonNameSnapshot").unwrap_or(&Value::Null));
            let mut line = format!("{} · {} · {}", api::text(row.get("occurredOn").unwrap_or(&Value::Null)), title, api::text(row.get("action").unwrap_or(&Value::Null)));
            if !owner.is_empty() { line.push_str(&format!(" · {owner}")); }
            line
        }).collect()
    };
    let rows_h: f64 = lines.iter().map(|_| 1.0 + 18.0 + 18.0).sum::<f64>() + GAP * lines.len() as f64;
    let h = 2.0 + 2.0 * PAD + STRONG_LH + GAP + rows_h;
    let r = cur.row(h);
    let st = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let ckey = format!("{key}>{}", seg("section", &["mt-card"], None, 0));
    b.push_box(r, &st, &ckey);
    let title = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 18.0, "850"));
    run(b, rp, &mut out.runs, &format!("{ckey}>{}~t0", seg("div", &["mt-card-title"], None, 0)), &title, [r[0] + PAD, r[1] + 1.0 + PAD, r[2] - 2.0 * PAD, STRONG_LH], STRONG_LH, "History", false);
    let mut y = r[1] + 1.0 + PAD + STRONG_LH + GAP;
    for (i, line) in lines.iter().enumerate() {
        let st_h = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "400"));
        let mut hs = st_h.clone();
        hs.border_width = [1.0, 0.0, 0.0, 0.0];
        hs.border_style = ["solid".into(), "none".into(), "none".into(), "none".into()];
        hs.border_color = [C.line_soft.into(), C.line.into(), C.line.into(), C.line.into()];
        let hkey = format!("{ckey}>{}", seg("div", &["mt-history-row"], None, i));
        b.push_box([r[0] + PAD, y, r[2] - 2.0 * PAD, 37.0], &hs, &hkey);
        note(b, &out.colors, &mut out.runs, [r[0] + PAD, y + 10.0, r[2] - 2.0 * PAD, 18.0], line, "400", 18.0, &hkey, rp);
        y += 37.0 + GAP;
    }
}
