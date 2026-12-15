//! F16 — the Maintenance Tracker BODY (`app/ui/maintenance.js` + `maintenance.css` at tag v1.5.26),
//! painted inside the F8 shell's `main.maintenance-body#maintenance-body` port.
//!
//! Geometry, each cited from `maintenance.css`:
//! * `.mt-panel{grid-template-rows:auto auto minmax(0,1fr)}` — head / **tabs** / body, so the
//!   `.mt-tabs` strip (`padding:0 18px 12px`, 48 px pills) is NOT part of the scroller; the body
//!   builder paints it in the 60 px gap the shell leaves between the head and the port.
//! * `.mt-view,.mt-form{display:grid;gap:12px}`; `.mt-card{display:grid;gap:12px;padding:14px;
//!   border:1px solid;border-radius:16px}`; `.mt-card-title{font:850 18px/1.2}` (22 px box).
//! * `.mt-task{grid-template-columns:minmax(0,1fr) auto;gap:12px;align-items:center;padding:14px}`;
//!   `.mt-task-main{display:grid;gap:5px}` with `strong{17px/1.35}` (22 px), `small{14px/1.35}`
//!   (18 px), `.mt-note{14px/1.4}` (19 px).
//! * `.mt-tab,.mt-action{min-height:48px;border-radius:14px;padding:0 14px;font:800 15px/1.2}`
//!   (`.mt-person-filter` is the 42 px pill variant, radius 999).
//! * `.mt-add{width:100%}` — inside `.mt-actions` (flex, wrap, gap 8, justify-end) it takes the
//!   whole line, so "Manage people" wraps onto its own row.
//!
//! Text bars: boxes <= 1 px, glyphs <= 1.5 px (`tests/maint_capture.rs`, WebKit unit `maintenance`).
use std::sync::Arc;
use serde_json::Value;

use crate::data::maint_api::{self as api};
use crate::kiosk::apps::maint::{MaintApp, View};
use crate::render::scene::Item;
use crate::render::Replay;

use super::app_theme::Colors;
use super::chorewheel_kit::{font, style};
use super::hit::Hit;
use super::{Builder, Rect};
use super::keys::seg;


pub const TAB_H: f64 = 48.0; pub const GAP: f64 = 12.0; pub const PAD: f64 = 14.0; pub const ACTION_H: f64 = 48.0;
pub const NOTE_LH: f64 = 19.0; pub const SMALL_LH: f64 = 18.0; pub const STRONG_LH: f64 = 22.0;
/// `.mt-card-title{font:850 18px/1.2}` -> 21.6 floors to 21.
pub const CARD_TITLE_LH: f64 = 21.0;
/// `.mt-tabs{padding:0 18px 12px;}` above a 48 px pill = the 60 px between head and port.
pub const TABS_BAND: f64 = 60.0;
/// `#maintenance-status` line box: `15px` on `line-height:1.35` = 20 px, `margin:5px 0 0`.
pub const STATUS_LH: f64 = 20.0;

/// Everything one body build hands back.
pub struct MaintBody {
    pub items: Vec<Arc<Item>>,
    pub content_h: f64,
    pub hits: Vec<Hit>,
    /// Text input content boxes, in OSK focus order (`title`, `note`, `every`, `due` / the date).
    pub fields: Vec<Rect>,
    /// Text runs for the capture gate: `(owner, pen x, line-box top)`.
    pub runs: Vec<(String, f64, f64)>,
    /// F25-4b: the palette this body painted from (`maintenance.css` is all `var(--)`).
    pub colors: Colors,
}

impl Default for MaintBody {
    fn default() -> Self { MaintBody { items: Vec::new(), content_h: 0.0, hits: Vec::new(), fields: Vec::new(), runs: Vec::new(), colors: Colors::basic() } }
}

/// A card/row stack cursor (`.mt-view`'s 12 px grid gap).
pub struct Cursor { pub x: f64, pub y: f64, pub w: f64 }

impl Cursor {
    pub fn row(&mut self, h: f64) -> Rect { let r = [self.x, self.y, self.w, h]; self.y += h + GAP; r }
    pub fn raw(&mut self, h: f64) -> Rect { let r = [self.x, self.y, self.w, h]; self.y += h; r }
}

/// The whole body. `body_key` is the shell's `main.maintenance-body#maintenance-body` owner path.
pub fn build(body_key: &str, body: Rect, app: &MaintApp, rp: &mut Replay) -> MaintBody {
    build_themed(body_key, body, app, "basic", rp)
}

/// [`build`] painting the ACTIVE theme (`maintenance.css` is all `var(--)`).
pub fn build_themed(body_key: &str, body: Rect, app: &MaintApp, theme: &str, rp: &mut Replay) -> MaintBody {
    let mut b = Builder::new(1920.0, 1080.0);
    let mut out = MaintBody { colors: Colors::of(theme), ..MaintBody::default() }; let cl = out.colors.clone(); let C = cl.strs();
    // `#maintenance-status` is a HEAD child; the shell reserves its row (`status_always_set`) but
    // paints no text, so the body paints the line in the reserved 20 px at the head's bottom.
    // The head (status) and the tab strip live OUTSIDE the `.mt-body` scroller, so their owner
    // paths hang off the PANEL key: `popscroll` translates only `{body_key}`-rooted items.
    let panel_key = body_key.rsplit_once('>').map(|(p, _)| p).unwrap_or(body_key);
    let st = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 15.0, "400"));
    let skey = format!("{panel_key}>{}>{}~t0", seg("header", &["mt-head"], None, 0), seg("p", &[], Some("maintenance-status"), 0));
    run(&mut b, rp, &mut out.runs, &skey, &st, [body[0], body[1] - 12.0 - TABS_BAND - STATUS_LH, body[2], STATUS_LH], STATUS_LH, &app.status, false);
    tabs(&mut b, &mut out, app, panel_key, body, rp);
    let mut cur = Cursor { x: body[0], y: body[1], w: body[2] };
    if let Some(form) = app.form.as_ref() {
        super::maint_form::form_view(&mut b, &mut out, &mut cur, app, form, body_key, rp);
    } else {
        match app.view {
            View::Due => due_view(&mut b, &mut out, &mut cur, app, body_key, rp),
            View::All => all_view(&mut b, &mut out, &mut cur, app, body_key, rp),
            View::History => super::maint_form::history_view(&mut b, &mut out, &mut cur, app, body_key, rp),
            View::Settings => settings_view(&mut b, &mut out, &mut cur, app, body_key, rp),
        }
    }
    if app.confirm.is_some() {
        super::maint_form::confirm_view(&mut b, &mut out, app, body_key, body, rp);
    }
    out.content_h = (cur.y - body[1] - GAP).max(0.0);
    out.items = b.into_items();
    out
}

/// `.mt-tabs` — 48 px pills, 8 px gaps, painted in the head→port band.
fn tabs(b: &mut Builder, out: &mut MaintBody, app: &MaintApp, panel_key: &str, body: Rect, rp: &mut Replay) {
    let cl = out.colors.clone(); let C = cl.strs();
    let y = body[1] - 12.0 - TAB_H;
    let mut x = body[0];
    for (i, v) in View::all().into_iter().enumerate() {
        let w = button_w(v.label(), rp);
        let r = [x, y, w, TAB_H];
        let on = app.view == v && app.form.is_none();
        let st = style(C.card, 1.0, if on { C.accent } else { C.line }, 14.0, if on { C.accent } else { C.fg }, font("Libre Franklin", 15.0, "800"));
        let k = format!("{panel_key}>{}>{}", seg("nav", &["mt-tabs"], Some("maintenance-tabs"), 0), seg("button", &["mt-tab"], None, i));
        b.push_box(r, &st, &k);
        run(b, rp, &mut out.runs, &format!("{k}~t0"), &st, r, TAB_H, v.label(), true);
        out.hits.push(Hit::new(r, format!("tab:{}", v.id())));
        x += w + 8.0;
    }
}

/// `.mt-tab,.mt-action` width: hinted label + 28 px padding + 2 px border, floored at 48.
pub fn button_w(label: &str, rp: &mut Replay) -> f64 {
    // `.mt-tab,.mt-action{padding:0 14px;border:1px}` over the button's intrinsic text width —
    // WebKit keeps the fractional (1/64) advance sum here, so no rounding-up.
    let m = rp.measure_cached(label, "Libre Franklin", 800, 15.0, 0.0);
    super::chorewheel_kit::lu(m.width as f64 + 30.0).max(48.0)
}

/// One `.mt-action` button. `kind` is `""`, `"primary"` or `"danger"`.
#[allow(clippy::too_many_arguments)]
pub fn action(b: &mut Builder, out: &mut MaintBody, at: [f64; 2], label: &str, tag: &str, kind: &str, key: &str, ix: usize, rp: &mut Replay) -> f64 {
    let cl = out.colors.clone(); let C = cl.strs();
    let w = button_w(label, rp);
    let r = [at[0], at[1], w, ACTION_H];
    let (border, color) = match kind { "primary" => (C.accent, C.accent), "danger" => (C.today, C.today), _ => (C.line, C.fg) };
    let classes: Vec<&str> = if kind.is_empty() { vec!["mt-action"] } else { vec!["mt-action", kind] };
    let st = style(C.card, 1.0, border, 14.0, color, font("Libre Franklin", 15.0, "800"));
    let bkey = format!("{key}>{}", seg("button", &classes, None, ix));
    b.push_box(r, &st, &bkey);
    run(b, rp, &mut out.runs, &format!("{bkey}~t0"), &st, r, ACTION_H, label, true);
    out.hits.push(Hit::new(r, tag.to_string()));
    w
}

/// `paint_run_style` with the run's first pen recorded (the capture gate's witness).
#[allow(clippy::too_many_arguments)]
pub fn run(b: &mut Builder, rp: &mut Replay, runs: &mut Vec<(String, f64, f64)>, key: &str, st: &crate::visual::styles::PaintStyle, r: Rect, lh: f64, text: &str, center: bool) {
    let x = if center {
        let tw = super::chorewheel_kit::hinted_width(rp, text, &st.font.family, st.font.weight.parse().unwrap_or(400), st.font.size);
        r[0] + (r[2] - tw) / 2.0
    } else { r[0] };
    super::paint::paint_run_style(b, st, key, [x, r[1], r[2], lh], lh, text, rp);
    runs.push((key.to_string(), x, r[1]));
}

/// `.mt-note` / `.mt-overview` line (14 px, the caller's leading).
pub fn note(b: &mut Builder, colors: &Colors, runs: &mut Vec<(String, f64, f64)>, r: Rect, text: &str, weight: &str, lh: f64, key: &str, rp: &mut Replay) {
    let C = colors.strs();
    let st = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, weight));
    run(b, rp, runs, &format!("{key}~t0"), &st, [r[0], r[1], r[2], lh], lh, text, false);
}

/// `dueView` (`:142-145`).
fn due_view(b: &mut Builder, out: &mut MaintBody, cur: &mut Cursor, app: &MaintApp, key: &str, rp: &mut Replay) {
    let cl = out.colors.clone(); let C = cl.strs();
    let s = &app.data.summary;
    let counts = |k: &str| s.get("counts").and_then(|c| c.get(k)).and_then(Value::as_i64).unwrap_or(0);
    let text = format!("{} overdue · {} due in the next {} days", counts("overdue"), counts("today") + counts("soon"), app.data.due_soon_days());
    // `.mt-overview` sets no line-height: `normal` at 14 px = 17 px (round ascent+descent+gap).
    let lh = super::chorewheel_kit::normal_lh(rp, "Libre Franklin", 750, 14.0);
    let r = cur.row(lh);
    note(b, &out.colors, &mut out.runs, r, &text, "750", lh, &format!("{key}>{}", seg("p", &["mt-overview"], None, 0)), rp);

    // `.mt-actions.mt-overview-actions`: the full-width add, then Manage people on its own line.
    let top = [cur.x, cur.y, cur.w, ACTION_H];
    let st = style(C.card, 1.0, C.accent, 14.0, C.accent, font("Libre Franklin", 15.0, "800"));
    let akey = format!("{key}>{}>{}", seg("div", &["mt-actions", "mt-overview-actions"], None, 0), seg("button", &["mt-action", "primary", "mt-add"], None, 0));
    b.push_box(top, &st, &akey);
    run(b, rp, &mut out.runs, &format!("{akey}~t0"), &st, top, ACTION_H, "Add Maintenance Task", true);
    out.hits.push(Hit::new(top, "add".into()));
    cur.y += ACTION_H + 8.0;
    let mw = button_w("Manage people", rp);
    action(b, out, [cur.x + cur.w - mw, cur.y], "Manage people", "people", "", &format!("{key}>{}", seg("div", &["mt-actions", "mt-overview-actions"], None, 0)), 1, rp);
    cur.y += ACTION_H + GAP;

    if filters_h(app, rp).is_some() { person_filters(b, out, cur, app, key, rp); }
    let groups = [("overdue", "Overdue"), ("today", "Due today"), ("soon", "Due soon"), ("later", "Later")];
    let mut painted = 0usize;
    let mut cards = 0usize;
    for (kind, label) in groups {
        let rows: Vec<Value> = api::active(&app.data.tasks()).into_iter().filter(|t| app.matches_person(t) && api::status(t, s) == kind).collect();
        if rows.is_empty() { continue }
        painted += rows.len();
        card(b, out, cur, label, &rows, false, app, key, cards, rp);
        cards += 1;
    }
    if painted == 0 {
        let r = cur.row(2.0 + 40.0 + NOTE_LH);
        let st = style("transparent", 1.0, C.line, 16.0, C.dim, font("Libre Franklin", 14.0, "400"));
        b.push_box(r, &st, &format!("{key}>{}", seg("div", &["mt-empty"], None, 0)));
        note(b, &out.colors, &mut out.runs, [r[0] + 1.0, r[1] + 21.0, r[2] - 2.0, NOTE_LH], app.empty_message(true), "400", NOTE_LH, &format!("{key}>{}", seg("div", &["mt-empty"], None, 0)), rp);
    }
}

/// `allView` (`:145`).
fn all_view(b: &mut Builder, out: &mut MaintBody, cur: &mut Cursor, app: &MaintApp, key: &str, rp: &mut Replay) {
    let cl = out.colors.clone(); let C = cl.strs();
    person_filters(b, out, cur, app, key, rp);
    let active: Vec<Value> = api::active(&app.data.tasks()).into_iter().filter(|t| app.matches_person(t)).collect();
    let archived: Vec<Value> = app.data.tasks().into_iter()
        .filter(|t| t.get("state").and_then(Value::as_str) == Some("archived") && app.matches_person(t)).collect();
    if active.is_empty() && archived.is_empty() {
        let r = cur.row(2.0 + 40.0 + NOTE_LH);
        let st = style("transparent", 1.0, C.line, 16.0, C.dim, font("Libre Franklin", 14.0, "400"));
        b.push_box(r, &st, &format!("{key}>{}", seg("div", &["mt-empty"], None, 0)));
        note(b, &out.colors, &mut out.runs, [r[0] + 1.0, r[1] + 21.0, r[2] - 2.0, NOTE_LH], app.empty_message(false), "400", NOTE_LH, &format!("{key}>{}", seg("div", &["mt-empty"], None, 0)), rp);
    }
    if !active.is_empty() { card(b, out, cur, "Active", &active, false, app, key, 0, rp); }
    if !archived.is_empty() { card(b, out, cur, "Archived", &archived, true, app, key, 1, rp); }
}

/// `personFilters()` — a 42 px pill row, `on` = accent (`:113-116`).
fn filters_h(app: &MaintApp, rp: &mut Replay) -> Option<f64> {
    if !api::has_person_ui(&app.data.people, &app.data.tasks()) { return None }
    let mut w = 0.0;
    for (id, label) in filter_choices(app) {
        let tw = super::chorewheel_kit::hinted_width(rp, &label, "Libre Franklin", 800, 14.0);
        w += (tw + 28.0).max(42.0) + 8.0;
        let _ = id;
    }
    Some(w)
}

fn filter_choices(app: &MaintApp) -> Vec<(String, String)> {
    let mut out = vec![("all".to_string(), "All".to_string())];
    for p in api::assignment_people(&app.data.people, &app.data.tasks()) {
        let id = api::text(p.get("id").unwrap_or(&Value::Null));
        let name = api::text(p.get("name").unwrap_or(&Value::Null));
        let label = if p.get("state").and_then(Value::as_str) == Some("active") { name } else { format!("Former: {name}") };
        out.push((id, label));
    }
    out.push(("unassigned".to_string(), "Anyone".to_string()));
    out
}

fn person_filters(b: &mut Builder, out: &mut MaintBody, cur: &mut Cursor, app: &MaintApp, key: &str, rp: &mut Replay) {
    let cl = out.colors.clone(); let C = cl.strs();
    if filters_h(app, rp).is_none() { return }
    let r = [cur.x, cur.y, cur.w, 42.0];
    let nav = format!("{key}>{}", seg("nav", &["mt-people-filters"], None, 0));
    let _ = &r;
    let mut x = cur.x;
    for (i, (id, label)) in filter_choices(app).into_iter().enumerate() {
        let tw = rp.measure_cached(&label, "Libre Franklin", 800, 14.0, 0.0).width as f64;
        let w = super::chorewheel_kit::lu(tw + 28.0).max(42.0);
        let br = [x, cur.y, w, 42.0];
        let on = app.person_filter == id;
        let st = style(C.card, 1.0, if on { C.accent } else { C.line }, 999.0, if on { C.accent } else { C.fg }, font("Libre Franklin", 14.0, "800"));
        let classes: Vec<&str> = if on { vec!["mt-person-filter", "on"] } else { vec!["mt-person-filter"] };
        let k = format!("{nav}>{}", seg("button", &classes, None, i));
        b.push_box(br, &st, &k);
        run(b, rp, &mut out.runs, &format!("{k}~t0"), &st, br, 42.0, &label, true);
        out.hits.push(Hit::new(br, format!("filter:{id}")));
        x += w + 8.0;
    }
    cur.y += 42.0 + GAP;
}

/// One `.mt-card` of task rows (`label` is the card title).
#[allow(clippy::too_many_arguments)]
fn card(b: &mut Builder, out: &mut MaintBody, cur: &mut Cursor, label: &str, rows: &[Value], archived: bool, app: &MaintApp, key: &str, cidx: usize, rp: &mut Replay) {
    let cl = out.colors.clone(); let C = cl.strs();
    let heights: Vec<f64> = rows.iter().map(|t| task_row_h(t, archived, app)).collect();
    // `.mt-card-title{font:850 18px/1.2}` -> an explicit line-height FLOORS to 21 px.
    let h = 2.0 + 2.0 * PAD + CARD_TITLE_LH + heights.iter().map(|x| GAP + x).sum::<f64>();
    let r = cur.row(h);
    let st = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let ckey = format!("{key}>{}", seg("section", &["mt-card"], None, cidx));
    b.push_box(r, &st, &ckey);
    let title = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 18.0, "850"));
    run(b, rp, &mut out.runs, &format!("{ckey}>{}~t0", seg("div", &["mt-card-title"], None, 0)), &title, [r[0] + PAD, r[1] + 1.0 + PAD, r[2] - 2.0 * PAD, CARD_TITLE_LH], CARD_TITLE_LH, label, false);
    let mut y = r[1] + 1.0 + PAD + CARD_TITLE_LH;
    for (i, task) in rows.iter().enumerate() {
        y += GAP;
        task_row(b, out, task, archived, app, [r[0] + 1.0 + PAD, y], r[2] - 2.0 * PAD - 2.0, &ckey, i, rp);
        y += heights[i];
    }
}

/// `taskRow`'s action list (`:137-139`).
pub fn row_actions(archived: bool) -> Vec<(&'static str, &'static str, &'static str)> {
    if archived {
        vec![("Restore", "restore", ""), ("Delete task", "delete", "danger")]
    } else {
        vec![("Complete", "complete", "primary"), ("Reschedule", "reschedule", ""), ("Edit", "edit", ""), ("Archive", "archive", "")]
    }
}

/// The main column's line count decides the row height (`align-items:center` over the 48 px column).
fn task_row_h(task: &Value, archived: bool, app: &MaintApp) -> f64 {
    let mut h = STRONG_LH + 5.0 + SMALL_LH;
    if !archived && api::js_truthy(task.get("lastCompletedOn").unwrap_or(&Value::Null)) { h += 5.0 + SMALL_LH; }
    if !api::task_person_label(task, &app.data.people).is_empty() { h += 5.0 + SMALL_LH; }
    if !api::text(task.get("note").unwrap_or(&Value::Null)).is_empty() { h += 5.0 + NOTE_LH; }
    2.0 + 2.0 * PAD + h.max(ACTION_H)
}

fn task_row(b: &mut Builder, out: &mut MaintBody, task: &Value, archived: bool, app: &MaintApp, at: [f64; 2], inner_w: f64, key: &str, idx: usize, rp: &mut Replay) {
    let cl = out.colors.clone(); let C = cl.strs();
    let id = api::text(task.get("id").unwrap_or(&Value::Null));
    let acts = row_actions(archived);
    let widths: Vec<f64> = acts.iter().map(|(l, _, _)| button_w(l, rp)).collect();
    let act_w: f64 = widths.iter().sum::<f64>() + 8.0 * acts.len().saturating_sub(1) as f64;
    let h = task_row_h(task, archived, app);
    let r = [at[0], at[1], inner_w, h];
    let st = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let rkey = format!("{key}>{}", seg("article", &["mt-task"], None, idx));
    b.push_box(r, &st, &rkey);
    let main_w = inner_w - 2.0 - 2.0 * PAD - GAP - act_w;
    let strong = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 17.0, "400"));
    let mut y = r[1] + 1.0 + PAD;
    let title = api::text(task.get("title").unwrap_or(&Value::Null));
    run(b, rp, &mut out.runs, &format!("{rkey}>strong~t0"), &strong, [r[0] + 1.0 + PAD, y, main_w, STRONG_LH], STRONG_LH, &title, false);
    y += STRONG_LH + 5.0;
    let small = if archived {
        format!("Archived {}", api::text(task.get("archivedAt").unwrap_or(&Value::Null)).chars().take(10).collect::<String>())
    } else {
        format!("{} · {}", api::due_label(task, &app.data.summary), api::cadence_label(task))
    };
    let sst = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "400"));
    run(b, rp, &mut out.runs, &format!("{rkey}>small~t0"), &sst, [r[0] + 1.0 + PAD, y, main_w, SMALL_LH], SMALL_LH, &small, false);
    y += SMALL_LH;
    if !archived && api::js_truthy(task.get("lastCompletedOn").unwrap_or(&Value::Null)) {
        y += 5.0;
        let text = format!("Last completed {}", api::date_label(task.get("lastCompletedOn").unwrap_or(&Value::Null)));
        run(b, rp, &mut out.runs, &format!("{rkey}>small[1]~t0"), &sst, [r[0] + 1.0 + PAD, y, main_w, SMALL_LH], SMALL_LH, &text, false);
        y += SMALL_LH;
    }
    let owner = api::task_person_label(task, &app.data.people);
    if !owner.is_empty() {
        y += 5.0;
        let pst = style("transparent", 0.0, C.line, 0.0, C.accent, font("Libre Franklin", 14.0, "800"));
        run(b, rp, &mut out.runs, &format!("{rkey}>{}~t0", seg("small", &["mt-person-line"], None, 2)), &pst, [r[0] + 1.0 + PAD, y, main_w, SMALL_LH], SMALL_LH, &format!("Responsible: {owner}"), false);
        y += SMALL_LH;
    }
    let note_text = api::text(task.get("note").unwrap_or(&Value::Null));
    if !note_text.is_empty() {
        y += 5.0;
        note(b, &out.colors, &mut out.runs, [r[0] + 1.0 + PAD, y, main_w, NOTE_LH], &note_text, "400", NOTE_LH, &format!("{rkey}>p"), rp);
    }
    let mut x = r[0] + r[2] - 1.0 - PAD - act_w;
    for (i, (label, what, kind)) in acts.iter().enumerate() {
        action(b, out, [x, r[1] + (h - ACTION_H) / 2.0], label, &format!("row:{what}:{id}"), kind, &rkey, i, rp);
        x += widths[i] + 8.0;
    }
}

/// `settingsView` (`:148-149`).
fn settings_view(b: &mut Builder, out: &mut MaintBody, cur: &mut Cursor, app: &MaintApp, key: &str, rp: &mut Replay) {
    let cl = out.colors.clone(); let C = cl.strs();
    let current = app.data.due_soon_days();
    let on = app.data.default_calendar_enabled();
    let off = !app.data.calendar_output_enabled();
    let opts_w: f64 = [14, 30, 45, 60].iter().map(|d| button_w(&format!("{d} days"), rp) + 8.0).sum();
    let mut h = 2.0 + 2.0 * PAD + STRONG_LH + GAP + NOTE_LH + GAP + ACTION_H + GAP + ACTION_H + GAP + ACTION_H;
    let _ = opts_w;
    if off { h += GAP + NOTE_LH + GAP + ACTION_H; }
    let r = cur.row(h);
    let st = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let ckey = format!("{key}>{}", seg("section", &["mt-card"], None, 0));
    b.push_box(r, &st, &ckey);
    let title = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 18.0, "850"));
    run(b, rp, &mut out.runs, &format!("{ckey}>{}~t0", seg("div", &["mt-card-title"], None, 0)), &title, [r[0] + PAD, r[1] + 1.0 + PAD, r[2] - 2.0 * PAD, STRONG_LH], STRONG_LH, "Settings", false);
    let mut y = r[1] + 1.0 + PAD + STRONG_LH + GAP;
    note(b, &out.colors, &mut out.runs, [r[0] + PAD, y, r[2] - 2.0 * PAD, NOTE_LH], "Choose the ordinary due-soon window for this app.", "400", NOTE_LH, &format!("{ckey}>p"), rp);
    y += NOTE_LH + GAP;
    let mut x = r[0] + PAD;
    for (i, days) in [14, 30, 45, 60].into_iter().enumerate() {
        let kind = if days == current { "primary" } else { "" };
        let w = action(b, out, [x, y], &format!("{days} days"), &format!("days:{days}"), kind, &ckey, i, rp);
        x += w + 8.0;
    }
    y += ACTION_H + GAP;
    let label = if on { "New tasks show on calendar: On" } else { "New tasks show on calendar: Off" };
    action(b, out, [r[0] + PAD, y], label, "cal:toggle", "", &ckey, 4, rp);
    y += ACTION_H + GAP;
    action(b, out, [r[0] + PAD, y], "Manage people", "people", "", &ckey, 5, rp);
    y += ACTION_H + GAP;
    if off {
        note(b, &out.colors, &mut out.runs, [r[0] + PAD, y, r[2] - 2.0 * PAD, NOTE_LH], "Calendar output is off. Tasks and history remain local until you enable the Maintenance calendar again.", "400", NOTE_LH, &format!("{ckey}>{}", seg("p", &["mt-note", "mt-calendar-output-off"], None, 0)), rp);
        y += NOTE_LH + GAP;
        action(b, out, [r[0] + PAD, y], "Enable Maintenance calendar", "cal:enable", "primary", &ckey, 6, rp);
    }
}
