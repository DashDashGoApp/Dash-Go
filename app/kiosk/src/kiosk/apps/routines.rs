//! F16 — the Routines app as a PURE state machine over `/api/routines` + `/api/routines/day`.
//!
//! 1.5.26 (`app/ui/routines.js` at tag v1.5.26):
//! * `openRoutines` (`:68`) resets `date`, `view:"today"`, the form, the confirm, the expansion set;
//! * `load()` (`:21`) reads `/api/routines` then `/api/routines/day?date=…`; the date controls
//!   (`:28`) re-run `load()` for the new day;
//! * `todayView` (`:61`) groups the day by person; a person header toggles its expansion and the
//!   first person holding an incomplete active session is expanded on open (`:61`);
//! * `sessionCard` (`:56`) paints the steps, the progress line and the Complete / Skip actions;
//! * `queueRoutineStep` (`:52`) posts `{op:"steps",…,steps:[{stepId,checked}]}`;
//! * `routinesView` (`:63`) lists the active + archived items with Edit / Archive / Delete / Restore;
//! * `settingsView` (`:66`) toggles calendar output and the 28/56/84-day horizon;
//! * Escape (`bindShell`, `:70`): confirm → form → close.
use serde_json::{json, Value};

use crate::data::routines_api::{self as api, RData};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View { Today, Routines, History, Settings }

impl View {
    pub fn id(self) -> &'static str {
        match self { View::Today => "today", View::Routines => "routines", View::History => "history", View::Settings => "settings" }
    }
    pub fn label(self) -> &'static str {
        match self { View::Today => "Today", View::Routines => "Routines", View::History => "History", View::Settings => "Settings" }
    }
    pub fn all() -> [View; 4] { [View::Today, View::Routines, View::History, View::Settings] }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    None,
    Rebuild,
    Close,
    /// `GET /api/routines/day?date=…` (the date controls re-run `load()`).
    Day(String),
    Write { path: String, body: Value },
}

/// `state.form` — the create/edit draft (`defaultDraft`, `:62`).
#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    pub kind: &'static str,
    pub id: String,
    pub title: String,
    pub note: String,
    pub steps: String,
    /// `assignments` keyed by person id, values kept verbatim (schedule + calendarEnabled).
    pub assignments: Vec<(String, Value)>,
}

pub struct RoutinesApp {
    pub data: RData,
    pub date: String,
    pub view: View,
    pub form: Option<Form>,
    pub confirm: Option<(String, String)>,
    pub expanded: std::collections::BTreeSet<String>,
    pub status: String,
    /// The one-shot "expand the first person with work left" flag (`initialDayExpansion`).
    pub initial_expansion: bool,
    /// FX51: the app's request lane (`routines.js:24,26`) — the write and the day read leave the
    /// frame thread here.
    pub lane: crate::kiosk::req_lane::Lane<crate::kiosk::maint_routines_lane::RoutReply>,
}

impl RoutinesApp {
    pub fn open(data: RData, date: &str) -> RoutinesApp {
        RoutinesApp {
            status: data.status_line(), data, date: api::date_key(date), view: View::Today,
            form: None, confirm: None, expanded: Default::default(), initial_expansion: true,
            lane: crate::kiosk::req_lane::Lane::new("routines"),
        }
    }

    pub fn build_body(&self, key: &str, r: [f64; 4], rp: &mut crate::render::Replay) -> crate::scene_build::routines::RoutinesBody {
        crate::scene_build::routines::build(key, r, self, rp)
    }

    /// [`build_body`] under the ACTIVE theme (F25-4).
    pub fn build_body_themed(&self, key: &str, r: [f64; 4], theme: &str, rp: &mut crate::render::Replay) -> crate::scene_build::routines::RoutinesBody {
        crate::scene_build::routines::build_themed(key, r, self, theme, rp)
    }

    /// `state.expanded` seeding on the first Today render (`:61`).
    pub fn seed_expansion(&mut self) {
        if !self.initial_expansion { return }
        let first = self.data.day_people().into_iter().find(|p| {
            p.get("sessions").and_then(Value::as_array).map(|ss| ss.iter().any(|s| {
                s.get("state").and_then(Value::as_str) == Some("active") && { let (d, t) = api::progress(s); d < t }
            })).unwrap_or(false)
        });
        if let Some(p) = first { self.expanded.insert(api::text(p.get("id"))); }
        self.initial_expansion = false;
    }

    /// `findDaySession(key)`.
    pub fn session(&self, key: &str) -> Option<Value> {
        for p in self.data.day_people() {
            for s in p.get("sessions").and_then(Value::as_array).cloned().unwrap_or_default() {
                if api::session_key(&s) == key { return Some(s) }
            }
        }
        None
    }

    /// `applySessionStep` on the live day payload (`:31`).
    fn apply_step(&mut self, key: &str, step_id: &str, checked: bool) {
        let Some(people) = self.data.day.get_mut("people").and_then(Value::as_array_mut) else { return };
        for p in people.iter_mut() {
            let Some(sessions) = p.get_mut("sessions").and_then(Value::as_array_mut) else { continue };
            for s in sessions.iter_mut() {
                if api::session_key(s) != key { continue }
                let mut done = api::completed(s);
                if checked { done.insert(step_id.to_string()); } else { done.remove(step_id); }
                let total = s.get("steps").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
                let state = if total > 0 && done.len() == total { "completed" } else { "active" };
                if let Some(o) = s.as_object_mut() {
                    o.insert("completedStepIds".into(), Value::Array(done.into_iter().map(Value::String).collect()));
                    o.insert("state".into(), Value::String(state.into()));
                }
            }
        }
    }

    /// `tap(tag)` — every control the painted body carries.
    pub fn tap(&mut self, tag: &str) -> Act {
        if tag == "close" { return Act::Close }
        if let Some(rest) = tag.strip_prefix("tab:") {
            self.view = match rest { "routines" => View::Routines, "history" => View::History, "settings" => View::Settings, _ => View::Today };
            self.form = None;
            self.confirm = None;
            return Act::Rebuild;
        }
        if let Some(rest) = tag.strip_prefix("day:") {
            return match rest {
                "prev" => Act::Day(api::shift(&self.date, -1)),
                "next" => Act::Day(api::shift(&self.date, 1)),
                _ => Act::Day(api::today_key()),
            };
        }
        if let Some(rest) = tag.strip_prefix("person:") {
            if self.expanded.contains(rest) { self.expanded.remove(rest); } else { self.expanded.insert(rest.to_string()); }
            return Act::Rebuild;
        }
        if let Some(rest) = tag.strip_prefix("step:") {
            // `step:<routine>/<assignment>|<stepId>|<0|1>`
            let mut it = rest.splitn(3, '|');
            let key = it.next().unwrap_or("");
            let step = it.next().unwrap_or("");
            let checked = it.next() == Some("1");
            self.apply_step(key, step, checked);
            let (r, a) = key.split_once('/').unwrap_or((key, ""));
            return Act::Write { path: "/api/routines/occurrence".into(), body: api::steps_body(r, a, &self.date, step, checked) };
        }
        if let Some(rest) = tag.strip_prefix("done:") {
            let (r, a) = rest.split_once('/').unwrap_or((rest, ""));
            return Act::Write { path: "/api/routines/occurrence".into(), body: api::occurrence_body("complete", r, a, &self.date) };
        }
        if let Some(rest) = tag.strip_prefix("skip:") {
            let (r, a) = rest.split_once('/').unwrap_or((rest, ""));
            return Act::Write { path: "/api/routines/occurrence".into(), body: api::occurrence_body("skip", r, a, &self.date) };
        }
        match tag {
            "add" => { self.form = Some(Form { kind: "create", id: String::new(), title: String::new(), note: String::new(), steps: String::new(), assignments: Vec::new() }); self.confirm = None; Act::Rebuild }
            "save" => Act::Rebuild,
            "cancel" => { self.form = None; Act::Rebuild }
            "confirm:keep" => { self.confirm = None; Act::Rebuild }
            "confirm:delete" => {
                let Some((id, _)) = self.confirm.take() else { return Act::None };
                Act::Write { path: "/api/routines/items".into(), body: api::item_op_body("delete", &id) }
            }
            "cal:toggle" => {
                let next = !self.data.calendar_output();
                Act::Write { path: "/api/routines/settings".into(), body: api::settings_body(next) }
            }
            "people" => Act::Rebuild,
            _ => {
                if let Some(rest) = tag.strip_prefix("horizon:") {
                    let days: i64 = rest.parse().unwrap_or(56);
                    return Act::Write { path: "/api/routines/settings".into(), body: api::horizon_body(days) };
                }
                if let Some(rest) = tag.strip_prefix("archive:") {
                    return Act::Write { path: "/api/routines/items".into(), body: api::item_op_body("archive", rest) };
                }
                if let Some(rest) = tag.strip_prefix("restore:") {
                    return Act::Write { path: "/api/routines/items".into(), body: api::item_op_body("restore", rest) };
                }
                if let Some(rest) = tag.strip_prefix("edit:")
                    && let Some(item) = self.data.routines().into_iter().find(|x| api::text(x.get("id")) == rest) {
                        self.form = Some(Self::draft_for(&item));
                        self.confirm = None;
                        return Act::Rebuild;
                    }
                if let Some(rest) = tag.strip_prefix("delete:")
                    && let Some(item) = self.data.routines().into_iter().find(|x| api::text(x.get("id")) == rest) {
                        self.confirm = Some((rest.to_string(), api::text(item.get("title"))));
                        return Act::Rebuild;
                    }
                if let Some(rest) = tag.strip_prefix("person-pick:") {
                    if let Some(f) = self.form.as_mut() {
                        if let Some(i) = f.assignments.iter().position(|(id, _)| id == rest) { f.assignments.remove(i); }
                        else { f.assignments.push((rest.to_string(), default_assignment(rest))); }
                    }
                    return Act::Rebuild;
                }
                Act::None
            }
        }
    }

    /// `defaultDraft(existing)` (`:62`): the item's own fields, its steps joined by newline, and the
    /// existing assignments kept verbatim.
    pub fn draft_for(item: &Value) -> Form {
        let assignments = item.get("assignments").and_then(Value::as_array).cloned().unwrap_or_default().into_iter()
            .filter_map(|a| {
                let pid = api::text(a.get("personId"));
                if pid.is_empty() { None } else { Some((pid, a)) }
            }).collect();
        let steps = item.get("steps").and_then(Value::as_array).cloned().unwrap_or_default().into_iter()
            .map(|s| api::text(s.get("text"))).collect::<Vec<_>>().join("\n");
        Form {
            kind: "edit", id: api::text(item.get("id")), title: api::text(item.get("title")),
            note: api::text(item.get("note")), steps, assignments,
        }
    }

    /// The Save body (`:62`): `op`, `id`, `title`, `note`, `steps:[{text}]`, `assignments`.
    pub fn save_body(&self, title: &str, note: &str, steps: &str) -> Value {
        let Some(f) = self.form.as_ref() else { return Value::Null };
        let op = if f.kind == "edit" { "update" } else { "create" };
        let assigns: Vec<Value> = f.assignments.iter().map(|(pid, a)| {
            let mut s = a.get("schedule").cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
            if let Some(o) = s.as_object_mut() {
                o.insert("every".into(), json!(a.get("schedule").and_then(|x| x.get("every")).and_then(Value::as_f64).unwrap_or(1.0).max(1.0)));
                o.insert("day".into(), json!(a.get("schedule").and_then(|x| x.get("day")).and_then(Value::as_f64).unwrap_or(1.0).max(1.0)));
                o.insert("month".into(), json!(a.get("schedule").and_then(|x| x.get("month")).and_then(Value::as_f64).unwrap_or(1.0).max(1.0)));
            }
            json!({
                "id": api::text(a.get("id")),
                "personId": pid,
                "calendarEnabled": a.get("calendarEnabled") != Some(&Value::Bool(false)),
                "schedule": s,
            })
        }).collect();
        api::item_body(op, &f.id, title, note, api::steps_from_text(steps), assigns)
    }

    /// `accept(await request(...))` (`:19`).
    pub fn accept(&mut self, resp: Option<Value>) -> bool {
        let Some(v) = resp else { return false };
        self.data.apply(&v);
        self.form = None;
        self.confirm = None;
        self.status = self.data.status_line();
        true
    }

    pub fn accept_day(&mut self, day: Option<Value>) -> bool {
        let Some(d) = day else { return false };
        self.data.day = d;
        true
    }

    pub fn fail(&mut self) { self.status = "Could not save Routines.".into(); }

    pub fn escape(&mut self) -> bool {
        if self.confirm.take().is_some() { return true }
        if self.form.take().is_some() { return true }
        false
    }
}

/// A newly picked person's schedule: `scheduleDefaults()` (`:61`).
pub fn default_assignment(person_id: &str) -> Value {
    json!({
        "id": "",
        "personId": person_id,
        "calendarEnabled": true,
        "schedule": {"kind":"weekdays","every":1,"weekdays":["MO","TU","WE","TH","FR"],"startOn":api::today_key(),"endOn":"","time":"","allDay":true,"month":1,"day":1},
    })
}
