//! F16 — the Routines BODY (`app/ui/routines.js` + `routines.css` at tag v1.5.26), painted inside
//! the shell's `div.rt-body#routines-body` port.
//!
//! Geometry (all cited from `routines.css`):
//! * `.rt-panel{grid-template-rows:auto auto minmax(0,1fr)}` — head / tabs / body, so `.rt-tabs`
//!   (`padding:0 18px 12px`, 48 px pills) sits in the 60 px band above the port.
//! * `.rt-view,.rt-form{display:grid;gap:12px}`; `.rt-card,.rt-person,.rt-session{display:grid;
//!   gap:12px;padding:14px;border:1px solid;border-radius:16px}`.
//! * `.rt-person-toggle{min-height:56px;width:100%;border:0;background:transparent;
//!   font:850 18px/1.2;text-align:left}`.
//! * `.rt-session{background:var(--panel)}`; `.rt-session-title{font:850 18px/1.25}` (22 px);
//!   `.rt-steps{display:grid;gap:8px}`; `.rt-step{display:flex;align-items:center;gap:9px;
//!   line-height:1.35}` with a 22 px checkbox; `.rt-progress{font-size:14px;font-weight:800}`.
//! * `.rt-action` = the same 48 px pill as `.mt-action`; `.rt-date-controls{display:flex;gap:8px;
//!   flex-wrap:wrap}`.
use std::sync::Arc;
use serde_json::Value;

use crate::data::routines_api::{self as api};
use crate::kiosk::apps::routines::{RoutinesApp, View};
use crate::render::scene::Item;
use crate::render::Replay;

use super::app_theme::Colors;
use super::chorewheel_kit::{font, style};
use super::hit::Hit;
use super::keys::seg;
use super::maint::{button_w, note, run, Cursor, NOTE_LH, STATUS_LH, TAB_H};
use super::{Builder, Rect};


pub const GAP: f64 = 12.0;
pub const PAD: f64 = 14.0;
pub const ACTION_H: f64 = 48.0;
pub const TOGGLE_H: f64 = 56.0;
pub const TITLE_LH: f64 = 22.0;
pub const STEP_LH: f64 = 21.0;
pub const PROGRESS_LH: f64 = 19.0;

pub struct RoutinesBody {
    pub items: Vec<Arc<Item>>,
    pub content_h: f64,
    pub hits: Vec<Hit>,
    pub fields: Vec<Rect>,
    pub runs: Vec<(String, f64, f64)>,
    /// F25-4: the palette this body painted from (`routines.css` is all `var(--)`); every helper
    /// below reads it, and the themed gate reads it back.
    pub colors: Colors,
}

impl Default for RoutinesBody {
    fn default() -> Self { RoutinesBody { items: Vec::new(), content_h: 0.0, hits: Vec::new(), fields: Vec::new(), runs: Vec::new(), colors: Colors::basic() } }
}

pub fn build(body_key: &str, body: Rect, app: &RoutinesApp, rp: &mut Replay) -> RoutinesBody {
    build_themed(body_key, body, app, "basic", rp)
}

/// [`build`] painting the ACTIVE theme.
pub fn build_themed(body_key: &str, body: Rect, app: &RoutinesApp, theme: &str, rp: &mut Replay) -> RoutinesBody {
    let c = Colors::of(theme);
    let C = c.strs();
    let mut b = Builder::new(1920.0, 1080.0);
    let mut out = RoutinesBody { colors: c.clone(), ..RoutinesBody::default() };
    let panel_key = body_key.rsplit_once('>').map(|(p, _)| p).unwrap_or(body_key);
    let st = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 15.0, "400"));
    let skey = format!("{panel_key}>{}>{}~t0", seg("header", &["rt-head"], None, 0), seg("p", &[], Some("routines-status"), 0));
    run(&mut b, rp, &mut out.runs, &skey, &st, [body[0], body[1] - 12.0 - 60.0 - STATUS_LH, body[2], STATUS_LH], STATUS_LH, &app.status, false);
    tabs(&mut b, &mut out, app, panel_key, body, rp);
    let mut cur = Cursor { x: body[0], y: body[1], w: body[2] };
    if let Some(form) = app.form.as_ref() {
        super::routines_form::form_view(&mut b, &mut out, &mut cur, app, form, body_key, rp);
    } else {
        match app.view {
            View::Today => today_view(&mut b, &mut out, &mut cur, app, body_key, rp),
            View::Routines => list_view(&mut b, &mut out, &mut cur, app, body_key, rp),
            View::History => history_view(&mut b, &mut out, &mut cur, app, body_key, rp),
            View::Settings => settings_view(&mut b, &mut out, &mut cur, app, body_key, rp),
        }
    }
    if app.confirm.is_some() {
        super::routines_form::confirm_view(&mut b, &mut out, app, body_key, body, rp);
    }
    out.content_h = (cur.y - body[1] - GAP).max(0.0);
    out.items = b.into_items();
    out
}

fn tabs(b: &mut Builder, out: &mut RoutinesBody, app: &RoutinesApp, panel_key: &str, body: Rect, rp: &mut Replay) {
    let colors = out.colors.clone();
    let C = colors.strs();
    let y = body[1] - 12.0 - TAB_H;
    let mut x = body[0];
    for (i, v) in View::all().into_iter().enumerate() {
        let w = button_w(v.label(), rp);
        let r = [x, y, w, TAB_H];
        let on = app.view == v && app.form.is_none();
        let st = style(C.card, 1.0, if on { C.accent } else { C.line }, 14.0, if on { C.accent } else { C.fg }, font("Libre Franklin", 15.0, "800"));
        let k = format!("{panel_key}>{}>{}", seg("nav", &["rt-tabs"], Some("routines-tabs"), 0), seg("button", &["rt-tab"], None, i));
        b.push_box(r, &st, &k);
        run(b, rp, &mut out.runs, &format!("{k}~t0"), &st, r, TAB_H, v.label(), true);
        out.hits.push(Hit::new(r, format!("tab:{}", v.id())));
        x += w + 8.0;
    }
}

/// One `.rt-action` (same metrics as `.mt-action`).
#[allow(clippy::too_many_arguments)]
pub fn action(b: &mut Builder, out: &mut RoutinesBody, at: [f64; 2], w: Option<f64>, label: &str, tag: &str, kind: &str, key: &str, ix: usize, rp: &mut Replay) -> f64 {
    let colors = out.colors.clone();
    let C = colors.strs();
    let w = w.unwrap_or_else(|| button_w(label, rp));
    let r = [at[0], at[1], w, ACTION_H];
    let (border, color) = match kind { "primary" => (C.accent, C.accent), "danger" => (C.today, C.today), _ => (C.line, C.fg) };
    let classes: Vec<&str> = if kind.is_empty() { vec!["rt-action"] } else { vec!["rt-action", kind] };
    let st = style(C.card, 1.0, border, 14.0, color, font("Libre Franklin", 15.0, "800"));
    let bkey = format!("{key}>{}", seg("button", &classes, None, ix));
    b.push_box(r, &st, &bkey);
    run(b, rp, &mut out.runs, &format!("{bkey}~t0"), &st, r, ACTION_H, label, true);
    out.hits.push(Hit::new(r, tag.to_string()));
    w
}

/// `todayView` (`:61`).
fn today_view(b: &mut Builder, out: &mut RoutinesBody, cur: &mut Cursor, app: &RoutinesApp, key: &str, rp: &mut Replay) {
    let colors = out.colors.clone();
    let C = colors.strs();
    let row = [cur.x, cur.y, cur.w, ACTION_H];
    let mut x = row[0];
    for (i, (label, tag, kind)) in [("‹ Previous", "day:prev", ""), ("Today", "day:today", "primary"), ("Next ›", "day:next", "")].into_iter().enumerate() {
        let tag = if tag == "day:today" && app.date != api::today_key() { "day:today" } else { tag };
        let label = if tag == "day:today" && app.date != api::today_key() { "Go to today" } else { label };
        let w = action(b, out, [x, row[1]], None, label, tag, kind, &format!("{key}>{}", seg("div", &["rt-date-controls"], None, 0)), i, rp);
        x += w + 8.0;
    }
    cur.y += ACTION_H + GAP;
    let overview = if app.date == api::today_key() { format!("Today · {}", api::human_date(&app.date)) } else { api::human_date(&app.date) };
    let r = cur.row(NOTE_LH);
    note(b, &out.colors, &mut out.runs, r, &overview, "400", NOTE_LH, &format!("{key}>{}", seg("div", &["rt-overview"], None, 0)), rp);

    let people = app.data.day_people();
    if people.is_empty() {
        let r = cur.row(2.0 + 40.0 + NOTE_LH);
        let st = style("transparent", 1.0, C.line, 16.0, C.dim, font("Libre Franklin", 14.0, "400"));
        b.push_box(r, &st, &format!("{key}>{}", seg("div", &["rt-empty"], None, 0)));
        note(b, &out.colors, &mut out.runs, [r[0] + 1.0, r[1] + 21.0, r[2] - 2.0, NOTE_LH], "No routines are due on this date.", "400", NOTE_LH, &format!("{key}>{}", seg("div", &["rt-empty"], None, 0)), rp);
        return;
    }
    for (i, person) in people.iter().enumerate() {
        let pid = api::text(person.get("id"));
        let open = app.expanded.contains(&pid);
        let sessions = person.get("sessions").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut h = 2.0 + 2.0 * PAD + TOGGLE_H;
        if open {
            for s in &sessions {
                h += GAP + session_h(s);
            }
        }
        let r = cur.row(h);
        let st = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
        let pkey = format!("{key}>{}", seg("section", &["rt-person"], None, i));
        b.push_box(r, &st, &pkey);
        let head = [r[0] + 1.0 + PAD, r[1] + 1.0 + PAD, r[2] - 2.0 - 2.0 * PAD, TOGGLE_H];
        let tst = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 18.0, "850"));
        let hkey = format!("{pkey}>{}", seg("button", &["rt-person-toggle"], None, 0));
        run(b, rp, &mut out.runs, &format!("{hkey}~t0"), &tst, head, TOGGLE_H, &api::person_summary(person), false);
        out.hits.push(Hit::new(head, format!("person:{pid}")));
        if open {
            let mut y = r[1] + 1.0 + PAD + TOGGLE_H + GAP;
            for (j, s) in sessions.iter().enumerate() {
                session_card(b, out, app, s, [r[0] + 1.0 + PAD, y], r[2] - 2.0 - 2.0 * PAD, &pkey, j, rp);
                y += session_h(s) + GAP;
            }
        }
    }
}

/// `sessionCard`'s height: title, optional note, the step list, the progress line, the actions.
fn session_h(s: &Value) -> f64 {
    let mut h = TITLE_LH;
    if !api::text(s.get("routineNote")).is_empty() { h += GAP + NOTE_LH; }
    let steps = s.get("steps").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
    h += GAP + steps as f64 * STEP_LH + (steps.saturating_sub(1)) as f64 * 8.0;
    h += GAP + PROGRESS_LH;
    if s.get("state").and_then(Value::as_str) == Some("active") { h += GAP + ACTION_H; }
    2.0 + 2.0 * PAD + h
}

/// `sessionCard` (`:56`): the step checkboxes post `{op:"steps"}`; Complete/Skip post the occurrence.
fn session_card(b: &mut Builder, out: &mut RoutinesBody, app: &RoutinesApp, s: &Value, at: [f64; 2], w: f64, key: &str, idx: usize, rp: &mut Replay) {
    let colors = out.colors.clone();
    let C = colors.strs();
    let sk = api::session_key(s);
    let h = session_h(s);
    let r = [at[0], at[1], w, h];
    let st = style(C.panel, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let ckey = format!("{key}>{}", seg("section", &["rt-session"], None, idx));
    b.push_box(r, &st, &ckey);
    let mut y = r[1] + 1.0 + PAD;
    let title = format!("{}{}", match s.get("time").and_then(Value::as_str) { Some(t) if !t.is_empty() && s.get("allDay") == Some(&Value::Bool(false)) => format!("{t} · "), _ => String::new() }, match api::text(s.get("routineTitle")) { t if t.is_empty() => "Routine".to_string(), t => t });
    let tst = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 18.0, "850"));
    run(b, rp, &mut out.runs, &format!("{ckey}>{}~t0", seg("div", &["rt-session-title"], None, 0)), &tst, [r[0] + 1.0 + PAD, y, w - 2.0 - 2.0 * PAD, TITLE_LH], TITLE_LH, &title, false);
    y += TITLE_LH;
    let note_text = api::text(s.get("routineNote"));
    if !note_text.is_empty() {
        y += GAP;
        note(b, &out.colors, &mut out.runs, [r[0] + 1.0 + PAD, y, w - 2.0 - 2.0 * PAD, NOTE_LH], &note_text, "400", NOTE_LH, &format!("{ckey}>{}", seg("p", &["rt-note"], None, 0)), rp);
        y += NOTE_LH;
    }
    y += GAP;
    let done = api::completed(s);
    let skipped = s.get("state").and_then(Value::as_str) == Some("skipped");
    let steps = s.get("steps").and_then(Value::as_array).cloned().unwrap_or_default();
    for (i, step) in steps.iter().enumerate() {
        let sid = api::text(step.get("id"));
        let checked = done.contains(&sid);
        let row = [r[0] + 1.0 + PAD, y, w - 2.0 - 2.0 * PAD, STEP_LH];
        let boxr = [row[0], y + (STEP_LH - 22.0) / 2.0, 22.0, 22.0];
        let bst = style(if checked { C.accent } else { C.card }, 1.0, if checked { C.accent } else { C.line }, 3.0, C.fg, font("Libre Franklin", 16.0, "750"));
        let lkey = format!("{ckey}>{}", seg("label", &["rt-step"], None, i));
        b.push_box(boxr, &bst, &format!("{lkey}>input"));
        if checked {
            let tick = style("transparent", 0.0, C.line, 0.0, "rgb(10, 10, 13)", font("Libre Franklin", 15.0, "800"));
            run(b, rp, &mut out.runs, &format!("{lkey}>input~t0"), &tick, boxr, 22.0, "✓", true);
        }
        let t = style("transparent", 0.0, C.line, 0.0, if skipped { C.dim } else { C.fg }, font("Libre Franklin", 16.0, "750"));
        run(b, rp, &mut out.runs, &format!("{lkey}~t0"), &t, [row[0] + 31.0, y + (STEP_LH - 21.0) / 2.0, row[2] - 31.0, 21.0], 21.0, &api::text(step.get("text")), false);
        if !skipped {
            out.hits.push(Hit::new(row, format!("step:{sk}|{sid}|{}", if checked { 0 } else { 1 })));
        }
        y += STEP_LH + 8.0;
    }
    if steps.is_empty() { y -= 8.0; }
    y += if steps.is_empty() { GAP } else { GAP - 8.0 };
    let (d, t) = api::progress(s);
    let summary = match s.get("state").and_then(Value::as_str) {
        Some("completed") => "Complete".to_string(),
        Some("skipped") => "Skipped".to_string(),
        _ => format!("{d}/{t} complete"),
    };
    let pst = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "800"));
    run(b, rp, &mut out.runs, &format!("{ckey}>{}~t0", seg("div", &["rt-progress"], None, 0)), &pst, [r[0] + 1.0 + PAD, y, w - 2.0 - 2.0 * PAD, PROGRESS_LH], PROGRESS_LH, &summary, false);
    y += PROGRESS_LH;
    if s.get("state").and_then(Value::as_str) == Some("active") {
        y += GAP;
        let acts = format!("{ckey}>{}", seg("div", &["rt-actions"], None, 0));
        let mut x = r[0] + 1.0 + PAD;
        if t > 0 && d < t {
            let bw = action(b, out, [x, y], None, "Complete routine", &format!("done:{sk}"), "primary", &acts, 0, rp);
            x += bw + 8.0;
        }
        action(b, out, [x, y], None, "Skip", &format!("skip:{sk}"), "", &acts, 1, rp);
    }
    let _ = app;
    let _ = C.line_soft;
}

/// `routinesView` (`:63`).
fn list_view(b: &mut Builder, out: &mut RoutinesBody, cur: &mut Cursor, app: &RoutinesApp, key: &str, rp: &mut Replay) {
    let colors = out.colors.clone();
    let C = colors.strs();
    let add = [cur.x, cur.y, cur.w, ACTION_H];
    let st = style(C.card, 1.0, C.accent, 14.0, C.accent, font("Libre Franklin", 15.0, "800"));
    let akey = format!("{key}>{}", seg("button", &["rt-action", "primary", "rt-add"], None, 0));
    b.push_box(add, &st, &akey);
    run(b, rp, &mut out.runs, &format!("{akey}~t0"), &st, add, ACTION_H, "Add routine", true);
    out.hits.push(Hit::new(add, "add".into()));
    cur.y += ACTION_H + 8.0;
    let mw = button_w("Manage people", rp);
    action(b, out, [cur.x + cur.w - mw, cur.y], None, "Manage people", "people", "", key, 1, rp);
    cur.y += ACTION_H + GAP;

    let routines = app.data.routines();
    let active: Vec<Value> = routines.iter().filter(|r| r.get("state").and_then(Value::as_str) == Some("active")).cloned().collect();
    let archived: Vec<Value> = routines.iter().filter(|r| r.get("state").and_then(Value::as_str) == Some("archived")).cloned().collect();
    if active.is_empty() {
        let r = cur.row(2.0 + 40.0 + NOTE_LH);
        let est = style("transparent", 1.0, C.line, 16.0, C.dim, font("Libre Franklin", 14.0, "400"));
        b.push_box(r, &est, &format!("{key}>{}", seg("div", &["rt-empty"], None, 0)));
        note(b, &out.colors, &mut out.runs, [r[0] + 1.0, r[1] + 21.0, r[2] - 2.0, NOTE_LH], "Create a routine, choose people, then set their schedules.", "400", NOTE_LH, &format!("{key}>{}", seg("div", &["rt-empty"], None, 0)), rp);
    }
    for (i, item) in active.iter().enumerate() {
        let id = api::text(item.get("id"));
        let people = app.data.people();
        let labels: Vec<String> = item.get("assignments").and_then(Value::as_array).cloned().unwrap_or_default().iter().map(|a| {
            let pid = api::text(a.get("personId"));
            let name = people.iter().find(|p| api::text(p.get("id")) == pid).map(|p| api::text(p.get("name"))).filter(|n| !n.is_empty()).unwrap_or_else(|| "Person".into());
            format!("{name}: {}", api::schedule_label(a.get("schedule").unwrap_or(&Value::Null)))
        }).collect();
        let steps_n = item.get("steps").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
        let assigns_n = item.get("assignments").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
        let acts = [("Edit", format!("edit:{id}"), ""), ("Archive", format!("archive:{id}"), ""), ("Delete", format!("delete:{id}"), "danger")];
        let widths: Vec<f64> = acts.iter().map(|(l, _, _)| button_w(l, rp)).collect();
        let act_w: f64 = widths.iter().sum::<f64>() + 8.0 * 2.0;
        let h = 2.0 + 2.0 * PAD + TITLE_LH + GAP + NOTE_LH + GAP + NOTE_LH + GAP + ACTION_H;
        let r = cur.row(h);
        let cst = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
        let ckey = format!("{key}>{}", seg("section", &["rt-card"], None, i));
        b.push_box(r, &cst, &ckey);
        let tst = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 18.0, "850"));
        run(b, rp, &mut out.runs, &format!("{ckey}>{}~t0", seg("div", &["rt-card-title"], None, 0)), &tst, [r[0] + PAD, r[1] + 1.0 + PAD, r[2] - 2.0 * PAD, TITLE_LH], TITLE_LH, &api::text(item.get("title")), false);
        let mut y = r[1] + 1.0 + PAD + TITLE_LH + GAP;
        note(b, &out.colors, &mut out.runs, [r[0] + PAD, y, r[2] - 2.0 * PAD, NOTE_LH], &format!("{steps_n} steps · {assigns_n} people"), "400", NOTE_LH, &format!("{ckey}>p"), rp);
        y += NOTE_LH + GAP;
        note(b, &out.colors, &mut out.runs, [r[0] + PAD, y, r[2] - 2.0 * PAD, NOTE_LH], &labels.join(" · "), "400", NOTE_LH, &format!("{ckey}>p[1]"), rp);
        y += NOTE_LH + GAP;
        let mut x = r[0] + r[2] - 1.0 - PAD - act_w;
        for (j, (label, tag, kind)) in acts.iter().enumerate() {
            action(b, out, [x, y], None, label, tag, kind, &ckey, j, rp);
            x += widths[j] + 8.0;
        }
    }
    if !archived.is_empty() {
        let widths: Vec<f64> = archived.iter().map(|a| button_w(&format!("Restore {}", api::text(a.get("title"))), rp)).collect();
        let h = 2.0 + 2.0 * PAD + TITLE_LH + archived.iter().map(|_| GAP + ACTION_H).sum::<f64>();
        let r = cur.row(h);
        let cst = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
        let ckey = format!("{key}>{}", seg("section", &["rt-card"], None, 1));
        b.push_box(r, &cst, &ckey);
        let tst = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 18.0, "850"));
        run(b, rp, &mut out.runs, &format!("{ckey}>{}~t0", seg("div", &["rt-card-title"], None, 0)), &tst, [r[0] + PAD, r[1] + 1.0 + PAD, r[2] - 2.0 * PAD, TITLE_LH], TITLE_LH, "Archived", false);
        let mut y = r[1] + 1.0 + PAD + TITLE_LH + GAP;
        for (j, a) in archived.iter().enumerate() {
            let id = api::text(a.get("id"));
            action(b, out, [r[0] + PAD, y], Some(widths[j]), &format!("Restore {}", api::text(a.get("title"))), &format!("restore:{id}"), "", &ckey, j, rp);
            y += ACTION_H + GAP;
        }
    }
}

/// `historyView` (`:65`) — one card, up to 120 rows.
fn history_view(b: &mut Builder, out: &mut RoutinesBody, cur: &mut Cursor, app: &RoutinesApp, key: &str, rp: &mut Replay) {
    let colors = out.colors.clone();
    let C = colors.strs();
    let rows = app.data.history();
    let lines: Vec<String> = if rows.is_empty() {
        vec!["No routine history yet.".to_string()]
    } else {
        rows.iter().take(120).map(|row| {
            let date = match row.get("date").and_then(Value::as_str) { Some(d) if !d.is_empty() => api::human_date(d), _ => api::text(row.get("occurredAt")).chars().take(10).collect() };
            let person = match api::text(row.get("personName")) { p if p.is_empty() => "Household member".to_string(), p => p };
            let title = match api::text(row.get("routineTitle")) { t if t.is_empty() => "Routine".to_string(), t => t };
            format!("{date} · {person} · {title} · {}", api::text(row.get("action")))
        }).collect()
    };
    let rows_h: f64 = lines.len() as f64 * (1.0 + 18.0 + 18.0 + GAP);
    let h = 2.0 + 2.0 * PAD + TITLE_LH + GAP + NOTE_LH + GAP + rows_h;
    let r = cur.row(h);
    let cst = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let ckey = format!("{key}>{}", seg("section", &["rt-card"], None, 0));
    b.push_box(r, &cst, &ckey);
    let tst = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 18.0, "850"));
    run(b, rp, &mut out.runs, &format!("{ckey}>{}~t0", seg("div", &["rt-card-title"], None, 0)), &tst, [r[0] + PAD, r[1] + 1.0 + PAD, r[2] - 2.0 * PAD, TITLE_LH], TITLE_LH, "History", false);
    let mut y = r[1] + 1.0 + PAD + TITLE_LH + GAP;
    note(b, &out.colors, &mut out.runs, [r[0] + PAD, y, r[2] - 2.0 * PAD, NOTE_LH], "Completion and skip history is kept locally for 180 days.", "400", NOTE_LH, &format!("{ckey}>p"), rp);
    y += NOTE_LH + GAP;
    for (i, line) in lines.iter().enumerate() {
        let mut hs = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "400"));
        hs.border_width = [1.0, 0.0, 0.0, 0.0];
        hs.border_style = ["solid".into(), "none".into(), "none".into(), "none".into()];
        hs.border_color = [C.line_soft.into(), C.line.into(), C.line.into(), C.line.into()];
        let hkey = format!("{ckey}>{}", seg("div", &["rt-history-row"], None, i));
        b.push_box([r[0] + PAD, y, r[2] - 2.0 * PAD, 37.0], &hs, &hkey);
        note(b, &out.colors, &mut out.runs, [r[0] + PAD, y + 10.0, r[2] - 2.0 * PAD, 18.0], line, "400", 18.0, &hkey, rp);
        y += 37.0 + GAP;
    }
}

/// `settingsView` (`:66`).
fn settings_view(b: &mut Builder, out: &mut RoutinesBody, cur: &mut Cursor, app: &RoutinesApp, key: &str, rp: &mut Replay) {
    let colors = out.colors.clone();
    let C = colors.strs();
    let enabled = app.data.calendar_output();
    let horizon = app.data.horizon();
    let h = 2.0 + 2.0 * PAD + TITLE_LH + GAP + NOTE_LH + GAP + ACTION_H + GAP + ACTION_H + GAP + ACTION_H;
    let r = cur.row(h);
    let cst = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let ckey = format!("{key}>{}", seg("section", &["rt-card"], None, 0));
    b.push_box(r, &cst, &ckey);
    let tst = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 18.0, "850"));
    run(b, rp, &mut out.runs, &format!("{ckey}>{}~t0", seg("div", &["rt-card-title"], None, 0)), &tst, [r[0] + PAD, r[1] + 1.0 + PAD, r[2] - 2.0 * PAD, TITLE_LH], TITLE_LH, "Routines calendar", false);
    let mut y = r[1] + 1.0 + PAD + TITLE_LH + GAP;
    note(b, &out.colors, &mut out.runs, [r[0] + PAD, y, r[2] - 2.0 * PAD, NOTE_LH], "Routines stay local even when calendar output is off.", "400", NOTE_LH, &format!("{ckey}>p"), rp);
    y += NOTE_LH + GAP;
    let label = if enabled { "Calendar output: On" } else { "Calendar output: Off" };
    action(b, out, [r[0] + PAD, y], None, label, "cal:toggle", if enabled { "primary" } else { "" }, &ckey, 0, rp);
    y += ACTION_H + GAP;
    let mut x = r[0] + PAD;
    for (i, days) in [28, 56, 84].into_iter().enumerate() {
        let kind = if days == horizon { "primary" } else { "" };
        let w = action(b, out, [x, y], None, &format!("{days} day horizon"), &format!("horizon:{days}"), kind, &ckey, i + 1, rp);
        x += w + 8.0;
    }
    y += ACTION_H + GAP;
    action(b, out, [r[0] + PAD, y], None, "Manage people", "people", "", &ckey, 5, rp);
}
