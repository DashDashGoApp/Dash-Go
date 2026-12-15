//! F6 — the APP-CALENDAR GROUP popups: the three actionable household surfaces a grouped month
//! cell (or an agenda row) opens, `showChoresCalendarActionPopup` / `showMaintenance…` /
//! `showRoutines…` (`app/ui/js/app-calendar-actions.js:73-186`).
//!
//! They open in the EVENT popup's own mode (`mode:"eventpop"`, `:75,100,140`), so the shell is
//! [`super::simplepop::Mode::Group`]; the body is `.appgroup-popup` (`calendar.css:189`).
//!
//! Trigger (`calendar-span-helpers.js:21-33`): the group is the event's `appOwner` (or `cal.owner`)
//! when it is one of the three frozen owners, and the popup's title/action come from
//! `DASH_APP_CALENDAR_GROUPS`. Ownership is explicit metadata — never inferred from a title.
//!
//! Row status strings are `appCalendarActionStatus` (`:40-50`); the intro sentences are the
//! post-answer counts (`:86,110,151`). The pending rows painted before the answer are the calendar
//! cell's own titles, read-only and disabled (`appCalendarActionPendingRows`, `:13-22`).
use serde_json::Value;

use super::simplepop_writes::{self as writes, Target};

use super::simplepop::{Block, Btn, BtnKind, Mode, Row, Spec, TextCls};
use super::simplepop_dates::Day;

/// `DASH_APP_CALENDAR_GROUPS` (`calendar-span-helpers.js:25-27`), verbatim.
pub const GROUPS: [(&str, &str, &str); 3] = [
    ("chore-wheel", "Chores", "Open Chore Wheel"),
    ("maintenance", "Maintenance", "Open Maintenance Tracker"),
    ("routines", "Routines", "Open Routines"),
];

pub const ACT_OPEN: u16 = 400;

/// `appCalendarGroupInfo(owner)`.
pub fn info(owner: &str) -> Option<(&'static str, &'static str)> {
    GROUPS.iter().find(|(o, _, _)| *o == owner.to_lowercase()).map(|(_, label, action)| (*label, *action))
}

/// `appCalendarActionStatus(item, date)` (`:40-50`).
pub fn status(item: &Value, date: Day, today: Day) -> String {
    let st = item.get("status").and_then(Value::as_str).unwrap_or("assigned");
    match st {
        "checking" => "Checking…".into(),
        "completed" => {
            if item.get("undoAvailable").and_then(Value::as_bool) == Some(false) {
                let msg = item.get("correctionMessage").and_then(Value::as_str).unwrap_or("");
                if msg.is_empty() { "Completed · review in Maintenance".into() } else { msg.to_string() }
            } else {
                "Done · tap again to reopen".into()
            }
        }
        "skipped" => "Skipped".into(),
        _ => {
            if item.get("actionable").and_then(Value::as_bool) == Some(false) {
                format!("Scheduled for {}", date.iso())
            } else if date < today {
                "Assigned · overdue".into()
            } else {
                "Assigned today".into()
            }
        }
    }
}

/// `appCalendarActionTitle` (`:51`).
fn title(item: &Value) -> String {
    for k in ["title", "choreName"] {
        if let Some(s) = item.get(k).and_then(Value::as_str)
            && !s.is_empty() {
                return s.to_string();
            }
    }
    "household item".into()
}

fn s_of(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn arr<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k).and_then(Value::as_array).map(|a| a.as_slice()).unwrap_or(&[])
}

/// The pending preview rows: the calendar cell's titles, disabled and reading "Checking…".
pub fn pending_rows(titles: &[String], date: Day, today: Day) -> Vec<Row> {
    let mut seen = std::collections::BTreeSet::new();
    titles
        .iter()
        .filter(|t| !t.trim().is_empty() && seen.insert(t.trim().to_string()))
        .map(|t| {
            let item = serde_json::json!({"title": t.trim(), "status": "checking", "actionable": false});
            Row { title: title(&item), detail: status(&item, date, today), state: status(&item, date, today), done: false, press: None }
        })
        .collect()
}

/// `.appgroup-action-section` sits under the due rows with `margin:6px 0 0` INSIDE the 8 px list;
/// the outer grid (note / list / open action) is 10 px apart.
const SECTION_GAP: f64 = 6.0;

fn open_btn(action: &str) -> Block {
    Block::Buttons { cols: 1, gap: 8.0, btn_h: 48.0, buttons: vec![Btn::new(ACT_OPEN, action).kind(BtnKind::Open)] }
}

/// The `.catch(error=>…)` arm of all three popups (`:94,118,159`): the intro is replaced with the
/// server's own sentence and the host keeps what the PRE-ANSWER body put in it (that path never
/// calls `host.replaceChildren()`), so the pending rows stay. Routines' host was empty and stays so.
pub fn failed_spec(owner: &str, label: &str, action: &str, when: &str, text: &str, titles: &[String], date: Day, today: Day) -> Spec {
    let mut s = pending_spec(owner, label, action, when, titles, date, today);
    if let Some(Block::Text(_, t)) = s.blocks.first_mut() {
        *t = text.to_string();
    }
    s
}

/// The pre-answer body of any group popup (`:79-84,104-109,144-150`): the `Checking …` note, the
/// calendar cell's own titles as read-only rows (chores/maintenance only) and the open action.
pub fn pending_spec(owner: &str, label: &str, action: &str, when: &str, titles: &[String], date: Day, today: Day) -> Spec {
    match owner {
        "chore-wheel" => chores_spec(label, action, when, &Value::Null, date, today, titles).0,
        "maintenance" => maintenance_spec(label, action, when, &Value::Null, date, today, titles).0,
        _ => routines_spec(label, action, when, &Value::Null),
    }
}

fn spec(label: &str, when: &str, blocks: Vec<Block>) -> Spec {
    Spec { mode: Mode::Group, title: label.to_string(), when: when.to_string(), blocks }
}

/// `group.events` (`calendar-grid-rows.js:108`) — the app-calendar events the tapped cell already
/// showed for this owner and day. `appCalendarActionPendingRows` (`:13-22`) paints their titles,
/// DEDUPED and never actionable, until the day payload replaces them.
///
/// The chip's `AppGroupPopup` action carries no event list, so the caller hands the cell's own
/// titles to [`super::super::kiosk::simplepop::open_group`]; this is that list, read off the events
/// cache the cell was painted from (same owner mark, same local day).
pub fn event_titles(data: &crate::data::DashboardData, owner: &str, date: Day, z: &crate::time::tz::Zone) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for ev in &data.events.events {
        if ev.app_owner != owner {
            continue;
        }
        let l = z.local(ev.start_ms);
        if Day::new(l.year, l.month as i64, l.day as i64) != date {
            continue;
        }
        let t = ev.title.trim();
        if t.is_empty() || out.iter().any(|x| x == t) {
            continue;
        }
        out.push(t.to_string());
    }
    out
}

/// `showChoresCalendarActionPopup` (`:73-97`): `"{n} chore(s) · {done} complete."` once the day
/// projection answers, `"No chores are assigned for this day."` when it is empty.
pub fn chores_spec(label: &str, action: &str, when: &str, payload: &Value, date: Day, today: Day, titles: &[String]) -> (Spec, Vec<Option<Target>>) {
    let items = arr(payload, "items");
    let done = payload.get("completed").and_then(Value::as_u64).unwrap_or(0);
    let mut blocks = vec![Block::Text(TextCls::GroupNote, String::new())];
    // One entry per PAINTED row, in payload order — `None` where the row carries no assignmentId.
    let mut targets: Vec<Option<Target>> = Vec::new();
    if items.is_empty() && payload.get("items").is_none() {
        // No answer yet: the calendar cell's own titles stand in, read-only. An EMPTY host (no
        // titles) paints nothing at all — `host.replaceChildren()` is only reached `if(pending.length)`
        // (`:84`), so a pre-answer body with no titles is the intro and the open action alone.
        let rows = pending_rows(titles, date, today);
        blocks[0] = Block::Text(TextCls::GroupNote, "Checking chores…".into());
        if !rows.is_empty() {
            blocks.push(Block::Buttons {
                cols: 1,
                gap: 8.0,
                btn_h: 62.0,
                buttons: rows.iter().enumerate().map(|(i, r)| Btn::new(500 + i as u16, &r.title).detail(&r.state)).collect(),
            });
        }
        blocks.push(open_btn(action));
        return (spec(label, when, blocks), targets);
    }
    blocks[0] = Block::Text(TextCls::GroupNote, if items.is_empty() { "No chores are assigned for this day.".into() } else { format!("{} chore{} · {done} complete.", items.len(), if items.len() == 1 { "" } else { "s" }) });
    for item in items {
        let mut it = item.clone();
        let who = s_of(item, "personName");
        let name = s_of(item, "choreName");
        let t = if who.is_empty() { name } else { format!("{name} — {who}") };
        it["title"] = Value::String(t);
        let st = status(&it, date, today);
        it["detail"] = Value::String(st.clone());
        let done = it.get("status").and_then(Value::as_str) == Some("completed");
        let target = writes::chore_target(item);
        targets.push(target.clone());
        let press = target.as_ref().map(|_| writes::ROW_BASE + (targets.len() - 1) as u16);
        blocks.push(Block::Row(Row {
            title: title(&it),
            detail: st.clone(),
            state: st,
            done,
            press,
        }));
    }
    blocks.push(open_btn(action));
    (spec(label, when, blocks), targets)
}

/// `showMaintenanceCalendarActionPopup` (`:98-133`): `"{due} due · {completed} completed."` and a
/// `.appgroup-action-section` "Completed" list under the due rows.
pub fn maintenance_spec(label: &str, action: &str, when: &str, payload: &Value, date: Day, today: Day, titles: &[String]) -> (Spec, Vec<Option<Target>>) {
    let items = arr(payload, "items");
    let completed = arr(payload, "completedItems");
    let mut blocks = vec![Block::Text(TextCls::GroupNote, String::new())];
    if payload.get("items").is_none() && payload.get("completedItems").is_none() {
        let rows = pending_rows(titles, date, today);
        blocks[0] = Block::Text(TextCls::GroupNote, "Checking maintenance tasks…".into());
        if !rows.is_empty() {
            blocks.push(Block::Buttons {
                cols: 1,
                gap: 8.0,
                btn_h: 62.0,
                buttons: rows.iter().enumerate().map(|(i, r)| Btn::new(600 + i as u16, &r.title).detail(&r.state)).collect(),
            });
        }
        blocks.push(open_btn(action));
        return (spec(label, when, blocks), Vec::new());
    }
    blocks[0] = Block::Text(
        TextCls::GroupNote,
        if items.is_empty() && completed.is_empty() {
            "No maintenance tasks are due for this day.".into()
        } else {
            format!("{} due · {} completed.", items.len(), completed.len())
        },
    );
    let mut targets: Vec<Option<Target>> = Vec::new();
    if !items.is_empty() {
        blocks.push(Block::Gap(2.0));
    }
    for item in items {
        let due = s_of(item, "dueOn");
        let cad = s_of(item, "cadence");
        let detail = format!("Due {} · {cad}", if due.is_empty() { date.iso() } else { due });
        let target = writes::maint_target(item, false);
        targets.push(target.clone());
        let press = target.as_ref().map(|_| writes::ROW_BASE + (targets.len() - 1) as u16);
        blocks.push(Block::Row(Row { title: title(item), detail: detail.clone(), state: "Assigned today".into(), done: false, press }));
    }
    if !completed.is_empty() {
        blocks.push(Block::Gap(SECTION_GAP));
        blocks.push(Block::Text(TextCls::Section, "Completed".into()));
        for item in completed {
            let on = s_of(item, "completedOn");
            let next = s_of(item, "nextDueOn");
            let detail = format!("Completed {} · Next due {}", if on.is_empty() { date.iso() } else { on }, if next.is_empty() { "—".into() } else { next });
            let target = writes::maint_target(item, true);
            targets.push(target.clone());
            let press = target.as_ref().map(|_| writes::ROW_BASE + (targets.len() - 1) as u16);
            blocks.push(Block::Row(Row { title: title(item), detail, state: "Done · tap again to reopen".into(), done: true, press }));
        }
    }
    blocks.push(Block::Gap(2.0));
    blocks.push(open_btn(action));
    (spec(label, when, blocks), targets)
}

/// One person's routine progress (`routineCalendarProgress`, `:134-137`).
fn progress(session: &Value) -> (usize, usize) {
    let steps = arr(session, "steps");
    let done: std::collections::BTreeSet<String> = arr(session, "completedStepIds").iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect();
    let n = steps.iter().filter(|s| s.get("id").map(|id| done.contains(&id.to_string())).unwrap_or(false)).count();
    (n, steps.len())
}

/// `showRoutinesCalendarActionPopup` (`:138-186`): per-person cards, each with its own
/// `{done}/{total} complete` summary; the first person with an active session starts expanded.
pub fn routines_spec(label: &str, action: &str, when: &str, payload: &Value) -> Spec {
    if payload.get("people").is_none() {
        // No answer yet. Routines paint NO placeholder rows: routine rows are per-person CARDS, so
        // the calendar cell's titles cannot preview them without a jarring reshape on arrival
        // (`:145-150`) — the honest note stands, with the host empty, until the day lands.
        return spec(label, when, vec![
            Block::Text(TextCls::GroupNote, "Checking person-centered routine checklists…".into()),
            open_btn(action),
        ]);
    }
    let people = arr(payload, "people");
    let mut all_done = 0;
    let mut all_steps = 0;
    let mut sessions = 0;
    for p in people {
        for s in arr(p, "sessions") {
            let (d, t) = progress(s);
            all_done += d;
            all_steps += t;
            sessions += 1;
        }
    }
    let intro = if people.is_empty() {
        "No routines are due.".to_string()
    } else {
        format!("{} {} · {sessions} routine{} · {all_done}/{all_steps} complete.", people.len(), if people.len() == 1 { "person" } else { "people" }, if sessions == 1 { "" } else { "s" })
    };
    let mut blocks = vec![Block::Text(TextCls::GroupNote, intro)];
    let mut auto_expanded = false;
    for person in people {
        let sessions = arr(person, "sessions");
        let (mut done, mut total, mut complete) = (0, 0, 0);
        for s in sessions {
            let (d, t) = progress(s);
            done += d;
            total += t;
            if s.get("state").and_then(Value::as_str) == Some("completed") {
                complete += 1;
            }
        }
        let summary = if !sessions.is_empty() && complete == sessions.len() { "Complete".to_string() } else { format!("{done}/{total} complete") };
        let incomplete = sessions.iter().any(|s| s.get("state").and_then(Value::as_str) == Some("active"));
        let open = incomplete && !auto_expanded;
        if open {
            auto_expanded = true;
        }
        let name = s_of(person, "name");
        let name = if name.is_empty() { "Household member".to_string() } else { name };
        blocks.push(Block::Card {
            title: format!("{name} · {} routine{} · {summary}", sessions.len(), if sessions.len() == 1 { "" } else { "s" }),
            detail: String::new(),
        });
        for s in sessions {
            let (d, t) = progress(s);
            let state = s.get("state").and_then(Value::as_str).unwrap_or("");
            let time = s_of(s, "time");
            let all_day = s.get("allDay").and_then(Value::as_bool).unwrap_or(false);
            let head = if !time.is_empty() && !all_day { format!("{time} · ") } else { String::new() };
            let rt = s_of(s, "routineTitle");
            let st = match state {
                "completed" => "Complete".to_string(),
                "skipped" => "Skipped".to_string(),
                _ => format!("{d}/{t} complete"),
            };
            blocks.push(Block::Row(Row {
                title: format!("{head}{}", if rt.is_empty() { "Routine".into() } else { rt }),
                detail: st.clone(),
                state: st,
                done: state == "completed",
                press: None, // a routine session has no row route; only the tracker's own page writes it
            }));
        }
    }
    blocks.push(open_btn(action));
    spec(label, when, blocks)
}
