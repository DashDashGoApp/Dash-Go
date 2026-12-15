//! F13-lists-people — local household responsibility for BOTH lists, ported from
//! `app/ui/lists-people.js`:
//!
//! * `renderFilters` (`:61-83`): `div.lists-people-tools{display:flex;align-items:center;
//!   justify-content:space-between;gap:10px;flex-wrap:wrap;margin:0 0 10px}` holding — only when
//!   `hasAssignmentUI()` (`activePeople().length>0||state.tasks.some(task=>!!assignedID(task))`) —
//!   `nav.lists-people-filters{display:flex;gap:8px;flex-wrap:wrap;margin:0 0 12px}` with one
//!   `All` pill, one pill per ACTIVE person and a trailing `Anyone` (unassigned) pill, then the
//!   `Manage people` pill, which is painted unconditionally (`:81`).
//! * `taskRow` (`:108-122`): with assignment UI on, every row's `.task-actions` gets a `.task-person`
//!   chip PREPENDED (`min-width:86px;min-height:42px;border-radius:999px`), its label `personLabel`
//!   (`Anyone` / the person's name / `Former: <name>`), and an assigned row appends
//!   ` · <label>` to `.task-meta` in `.task-person-label` (accent, weight 800).
//!
//! A `Former:` chip is the saved `personNameSnapshot` for a person the roster no longer lists —
//! `personLabel` (`:16-23`) never drops an assignment the server still reports.
use crate::data::todo_api::{Person, Task};
use crate::render::Replay;

use super::hit::Hit;
use super::lists_body::{line_h, run_center, style, ACCENT, CARD, FG, LINE, PANEL2};
use super::Builder;

/// `.lists-person-filter,.task-person,.lists-person-choice{min-height:42px;…;padding:0 13px}`.
pub const PILL_H: f64 = 42.0;
const PILL_PAD: f64 = 13.0;
const PILL_GAP: f64 = 8.0;
/// `.lists-manage-people{min-height:38px;padding:7px 11px;border-radius:999px}`.
pub const MANAGE_H: f64 = 38.0;
const MANAGE_PAD: f64 = 11.0;

/// `hasAssignmentUI` (`lists-people.js:25`).
pub fn has_ui(people: &[Person], tasks: &[Task]) -> bool {
    !people.is_empty() || tasks.iter().any(|t| !t.person_id.is_empty())
}

/// `personLabel(task)` (`:16-23`): `Anyone`, the roster name, or `Former: <snapshot>`.
pub fn person_label(task: &Task, people: &[Person]) -> String {
    if task.person_id.is_empty() && task.person.is_empty() {
        return "Anyone".into();
    }
    match people.iter().find(|p| p.id == task.person_id) {
        Some(p) if p.state == "active" => p.name.clone(),
        Some(p) => format!("Former: {}", p.name),
        None => {
            let name = if task.person.is_empty() { "Former household member" } else { task.person.as_str() };
            format!("Former: {name}")
        }
    }
}

/// `matchesTask` (`:24-30`) — the client-side responsibility filter.
pub fn matches(task: &Task, filter: &str) -> bool {
    if filter == "all" {
        return true;
    }
    if filter == "unassigned" {
        return task.person_id.is_empty();
    }
    task.person_id == filter
}

/// `.lists-people-tools` + its optional filter pill row. Returns the y below it.
pub fn filters(b: &mut Builder, r: [f64; 4], people: &[Person], filter: &str, key: &str, rp: &mut Replay, hits: &mut Vec<Hit>) -> f64 {
    let tools_key = format!("{key}>div.lists-people-tools[1]");
    let mut row_h = MANAGE_H;
    let y = r[1];
    if !people.is_empty() {
        let nav_key = format!("{tools_key}>nav.lists-people-filters[0]");
        let mut x = r[0];
        let mut entries: Vec<(String, String)> = vec![("All".into(), "all".into())];
        for p in people {
            entries.push((p.name.clone(), p.id.clone()));
        }
        entries.push(("Anyone".into(), "unassigned".into()));
        // The owner index is the button's CHILD POSITION, and a chosen pill's class carries `.on`.
        for (n, (label, id)) in entries.into_iter().enumerate() {
            let w = pill_w(&label, 800, rp);
            if x + w > r[0] + r[2] && x > r[0] {
                break; // one wrapped line is enough for a household roster; extra pills would grow the row
            }
            let on = filter == id;
            let mut st = style(CARD, LINE, 1.0, 999.0, FG, 15.0, "800");
            if on {
                st.border_color = [(); 4].map(|_| ACCENT.to_string());
                st.color = ACCENT.into();
            }
            let pill = [x, y, w, PILL_H];
            let cls = if on { "button.lists-person-filter.on" } else { "button.lists-person-filter" };
            let k = format!("{nav_key}>{cls}[{n}]");
            b.push_box(pill, &st, &k);
            run_center(b, pill, &label, &st, rp, &format!("{k}~t0"));
            hits.push(Hit::new(pill, format!("pfilter:{id}")));
            x += w + PILL_GAP;
        }
        row_h = PILL_H + 12.0;
    }
    // `Manage people` sits on the tools row's far right (`justify-content:space-between`).
    let label = "Manage people";
    let m = rp.measure_cached(label, "Libre Franklin", 700, 15.0, 0.0);
    let mw = m.width as f64 + 2.0 * MANAGE_PAD + 2.0;
    let btn = [r[0] + r[2] - mw, r[1] + (row_h - MANAGE_H) / 2.0, mw, MANAGE_H];
    let st = style(PANEL2, LINE, 1.0, 999.0, FG, 15.0, "700");
    let btn_key = format!("{tools_key}>button.lists-manage-people[0]");
    b.push_box(btn, &st, &btn_key);
    run_center(b, btn, label, &st, rp, &format!("{btn_key}~t0"));
    hits.push(Hit::new(btn, "manage".into()));
    // With the pill row the tools row is `max(pill 42 + its 12 px margin, manage 38)` = 54, and the
    // manage pill is CENTRED in it; without it the row is just the 38 px pill.
    let tools_h = if people.is_empty() { MANAGE_H } else { PILL_H + 12.0 };
    r[1] + tools_h.max(row_h) + 10.0 // `.lists-people-tools{margin:0 0 10px}`
}

/// WebKit's advance for the `.task-meta` separator run `" · "`.
const SEP_ADV: f64 = 8.0;

fn pill_w(label: &str, weight: u32, rp: &mut Replay) -> f64 {
    rp.measure_cached(label, "Libre Franklin", weight, 15.0, 0.0).width as f64 + 2.0 * PILL_PAD + 2.0
}

/// `.task-person` width: `.task-actions button{min-width:48px}` (0,1,1) BEATS `.task-person{
/// min-width:86px}` (0,1,0), so the chip is `text + 2*13 + 2` with a 48 px floor, and its height is
/// the action row's 48 — not `.task-person`'s own 42.
pub fn chip_w(label: &str, rp: &mut Replay) -> f64 {
    pill_w(label, 800, rp).max(48.0)
}
pub const CHIP_H: f64 = 48.0;

/// Paint the `.task-person` chip at `r` (already placed by the row painter).
pub fn chip(b: &mut Builder, r: [f64; 4], label: &str, assigned: bool, key: &str, rp: &mut Replay) {
    let mut st = style(CARD, LINE, 1.0, 999.0, FG, 15.0, "800");
    if assigned {
        st.border_color = [(); 4].map(|_| ACCENT.to_string());
        st.color = ACCENT.into();
    }
    let cls = if assigned { "button.task-person.assigned[0]" } else { "button.task-person[0]" };
    let k = format!("{key}>{cls}");
    b.push_box(r, &st, &k);
    run_center(b, r, label, &st, rp, &format!("{k}~t0"));
}

/// `.task-meta`'s ` · <label>` continuation: the separator is the meta div's SECOND text node
/// (`~t1`, dim) and the label is `.task-person-label`'s own run (accent/800) —
/// `meta?.append(" · ", person)` (`lists-people.js:119-121`).
pub fn meta_suffix(b: &mut Builder, x: f64, y: f64, sep: &str, label: &str, key: &str, rp: &mut Replay) -> f64 {
    let dim = style("transparent", LINE, 0.0, 0.0, super::lists_body::DIM, 15.0, "400");
    let accent = style("transparent", LINE, 0.0, 0.0, ACCENT, 15.0, "800");
    // WebKit's advance for the collapsed `" · "` run is 8 px at this size (the witness puts the span
    // at meta_end + 8); the shaped string is 12.4 px, so the SEPARATOR advance is a measured seam.
    let sw = SEP_ADV;
    b.push_text([x, y, sw, line_h(rp, 15.0, 400)], sep, &dim, rp, &format!("{key}~t1"));
    let lw = rp.measure_cached(label, "Libre Franklin", 800, 15.0, 0.0).width as f64;
    b.push_text([x + sw, y, lw, line_h(rp, 15.0, 800)], label, &accent, rp, &format!("{key}>span.task-person-label[0]~t0"));
    x + sw + lw
}
