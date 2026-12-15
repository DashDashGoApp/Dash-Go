//! F16 — the Maintenance Tracker as a PURE state machine over the `/api/maintenance` payload.
//!
//! Every branch is 1.5.26 (`app/ui/maintenance.js` at tag v1.5.26):
//! * `openMaintenance` (`:157`) resets `view:"due"`, the person filter, the form and the confirm
//!   panel, then `load()`s and `render()`s;
//! * `render()` (`:150`) paints one of the four tabs / the form / the delete confirmation;
//! * the tab switch resets `state.form` and `state.confirm` (`:152`);
//! * `taskForm`'s endpoint pick (`:128`) — edit → `/tasks/update`, add → `/tasks/add`, body
//!   `{...draft,id:state.form.id}`;
//! * `dateForm` (`:132`) — complete → `{id,completedOn}`, restore/reschedule → `{id,nextDueOn}`;
//! * `settingsView` (`:146`) — `{dueSoonDays,defaultCalendarEnabled}` and the calendar-output
//!   enable route;
//! * Escape (`bindShell`, `:159`): confirm → form → close.
//!
//! The two `<select>`s (cadence unit, responsible) are native popups in WebKit and not part of the
//! app's own DOM; the kiosk has no popup-menu surface, so a tap CYCLES the option — recorded in
//! `Dash-Go_2.0.0_Quirks.md` as the one substitution.
use serde_json::{json, Value};

use crate::data::maint_api::{self as api, Maint};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View { Due, All, History, Settings }

impl View {
    pub fn id(self) -> &'static str {
        match self { View::Due => "due", View::All => "all", View::History => "history", View::Settings => "settings" }
    }
    pub fn label(self) -> &'static str {
        match self { View::Due => "Due", View::All => "All tasks", View::History => "History", View::Settings => "Settings" }
    }
    pub fn all() -> [View; 4] { [View::Due, View::All, View::History, View::Settings] }
}

/// What one press asks the live loop to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    None,
    Rebuild,
    Close,
    /// A PUBLIC write (`request(path,payload)`), body EXACTLY as 1.5.26 builds it.
    Write { path: String, body: Value },
}

/// `state.form` — an add/edit draft, or a complete/reschedule/restore date panel.
#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    /// `add` | `edit` | `complete` | `reschedule` | `restore`.
    pub kind: &'static str,
    /// `state.form.task` / `state.form.id` — empty for a new task.
    pub task: String,
    pub draft: Value,
    /// The date panel's live value (`nextDueOn` or `completedOn`).
    pub date: String,
}

impl Form {
    pub fn is_task(&self) -> bool { matches!(self.kind, "add" | "edit") }
}

pub struct MaintApp {
    pub data: Maint,
    pub view: View,
    pub form: Option<Form>,
    /// `state.confirm` — the task id awaiting the delete card.
    pub confirm: Option<String>,
    /// `state.personFilter` (`all` | a person id | `unassigned`).
    pub person_filter: String,
    pub status: String,
    pub busy: bool,
    /// FX51: the app's request lane (`maintenance.js:43-48`) — `mutate` leaves the frame thread here.
    pub lane: crate::kiosk::req_lane::Lane<crate::kiosk::maint_routines_lane::MaintReply>,
}

impl MaintApp {
    /// `openMaintenance` with a loaded payload.
    pub fn open(data: Maint) -> MaintApp {
        let status = data.status_line();
        MaintApp {
            data, view: View::Due, form: None, confirm: None, person_filter: "all".into(), status, busy: false,
            lane: crate::kiosk::req_lane::Lane::new("maint"),
        }
    }

    /// The body build for this state (`scene_build::maint`).
    pub fn build_body(&self, key: &str, r: [f64; 4], rp: &mut crate::render::Replay) -> crate::scene_build::maint::MaintBody {
        crate::scene_build::maint::build(key, r, self, rp)
    }

    /// [`build_body`] under the ACTIVE theme (F25-4b).
    pub fn build_body_themed(&self, key: &str, r: [f64; 4], theme: &str, rp: &mut crate::render::Replay) -> crate::scene_build::maint::MaintBody {
        crate::scene_build::maint::build_themed(key, r, self, theme, rp)
    }

    /// `emptyMessage(active)` (`:140`).
    pub fn empty_message(&self, active: bool) -> &'static str {
        if self.person_filter != "all" { "No maintenance tasks match this person." }
        else if active { "No active maintenance tasks. Add the first recurring household task." }
        else { "No maintenance tasks yet." }
    }

    /// `matchesPerson(task)`.
    pub fn matches_person(&self, task: &Value) -> bool {
        let f = self.person_filter.as_str();
        if f == "all" { return true }
        if f == "unassigned" { return api::task_person_id(task).is_empty() }
        api::task_person_id(task) == f
    }

    /// `editDraft(task)` (`:136`).
    pub fn edit_draft(task: &Value) -> Value {
        let cadence = task.get("cadence").cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
        json!({
            "title": task.get("title").cloned().unwrap_or_else(|| json!("")),
            "note": task.get("note").cloned().unwrap_or_else(|| json!("")),
            "cadence": cadence,
            "nextDueOn": task.get("nextDueOn").cloned().unwrap_or_else(|| json!("")),
            "calendarEnabled": api::js_truthy(task.get("calendarEnabled").unwrap_or(&Value::Null)),
            "responsiblePersonId": api::task_person_id(task),
            "responsiblePersonNameSnapshot": api::text(task.get("responsiblePersonNameSnapshot").unwrap_or(&Value::Null)),
        })
    }

    /// `dueView`'s Add draft (`:143`): `{cadence:{unit:"months",every:3}, nextDueOn:today, …}`.
    pub fn add_draft(&self) -> Value {
        json!({
            "title": "",
            "note": "",
            "cadence": {"unit": "months", "every": 3},
            "nextDueOn": api::summary_today_of(&self.data.summary),
            "calendarEnabled": self.data.default_calendar_enabled(),
            "responsiblePersonId": "",
            "responsiblePersonNameSnapshot": "",
        })
    }

    pub fn task(&self, id: &str) -> Option<Value> {
        self.data.tasks().into_iter().find(|t| api::text(t.get("id").unwrap_or(&Value::Null)) == id)
    }

    /// The form's save endpoint (`:128`).
    pub fn save_path(&self) -> &'static str {
        match self.form.as_ref().map(|f| f.kind) {
            Some("edit") => "/api/maintenance/tasks/update",
            _ => "/api/maintenance/tasks/add",
        }
    }

    /// Read the OSK fields back into the draft (`title`, then `note`).
    pub fn set_task_text(&mut self, title: &str, note: &str) {
        if let Some(f) = self.form.as_mut()
            && let Some(o) = f.draft.as_object_mut() {
                o.insert("title".into(), Value::String(title.to_string()));
                o.insert("note".into(), Value::String(note.to_string()));
            }
    }

    /// The date panel's typed value.
    pub fn set_date(&mut self, value: &str) {
        if let Some(f) = self.form.as_mut() { f.date = value.to_string(); }
    }

    /// The "Every" / "Next due date" inputs of the task draft, after a save press.
    pub fn set_task_numbers(&mut self, every: &str, due: &str) {
        if let Some(f) = self.form.as_mut()
            && let Some(o) = f.draft.as_object_mut() {
                if let Some(c) = o.get_mut("cadence").and_then(Value::as_object_mut) {
                    c.insert("every".into(), Value::String(every.to_string()));
                }
                o.insert("nextDueOn".into(), Value::String(due.to_string()));
            }
    }

    /// The Save body for the open form (task form reads the draft, date form its field).
    pub fn save_body(&self, field: Option<&str>) -> Option<(String, Value)> {
        let f = self.form.as_ref()?;
        if f.is_task() {
            let id = if f.kind == "edit" { Some(f.task.as_str()) } else { None };
            Some((self.save_path().to_string(), api::task_body(&f.draft, id)))
        } else {
            let value = field.unwrap_or(&f.date);
            Some(match f.kind {
                "complete" => ("/api/maintenance/tasks/complete".into(), api::complete_body(&f.task, value)),
                "restore" => ("/api/maintenance/tasks/restore".into(), api::date_body(&f.task, value)),
                _ => ("/api/maintenance/tasks/reschedule".into(), api::date_body(&f.task, value)),
            })
        }
    }

    /// `tap(tag)` — every control the painted body carries, by its hit tag.
    pub fn tap(&mut self, tag: &str) -> Act {
        if tag == "close" { return Act::Close }
        if let Some(rest) = tag.strip_prefix("tab:") {
            self.view = match rest { "all" => View::All, "history" => View::History, "settings" => View::Settings, _ => View::Due };
            self.form = None;
            self.confirm = None;
            return Act::Rebuild;
        }
        if let Some(rest) = tag.strip_prefix("filter:") {
            self.person_filter = rest.to_string();
            return Act::Rebuild;
        }
        if let Some(rest) = tag.strip_prefix("row:") {
            let (what, id) = rest.split_once(':').unwrap_or((rest, ""));
            return self.row_action(what, id);
        }
        match tag {
            "add" => { self.form = Some(Form { kind: "add", task: String::new(), draft: self.add_draft(), date: String::new() }); self.confirm = None; Act::Rebuild }
            "save" => Act::Rebuild, // the session turns this into a Write via `save_body`
            "cancel" => { self.form = None; Act::Rebuild }
            "confirm:keep" => { self.confirm = None; Act::Rebuild }
            "confirm:delete" => {
                let Some(id) = self.confirm.take() else { return Act::None };
                Act::Write { path: "/api/maintenance/tasks/delete".into(), body: api::id_body(&id) }
            }
            "cal:toggle" => {
                let days = self.data.due_soon_days();
                let next = !self.data.default_calendar_enabled();
                Act::Write { path: "/api/maintenance/settings".into(), body: api::settings_body(days, next) }
            }
            "cal:enable" => Act::Write { path: "/api/calendars/manage/app-output".into(), body: api::calendar_output_body() },
            "cadence:unit" => {
                if let Some(f) = self.form.as_mut() {
                    let units = ["days", "weeks", "months", "years"];
                    let cur = f.draft.get("cadence").and_then(|c| c.get("unit")).and_then(Value::as_str).unwrap_or("months");
                    let i = units.iter().position(|u| *u == cur).unwrap_or(2);
                    let next = units[(i + 1) % units.len()];
                    if let Some(c) = f.draft.get_mut("cadence").and_then(Value::as_object_mut) {
                        c.insert("unit".into(), Value::String(next.into()));
                    }
                }
                Act::Rebuild
            }
            "responsible:next" => { self.cycle_responsible(); Act::Rebuild }
            "cal:check" => {
                if let Some(f) = self.form.as_mut() {
                    let next = !api::js_truthy(f.draft.get("calendarEnabled").unwrap_or(&Value::Null));
                    if let Some(o) = f.draft.as_object_mut() { o.insert("calendarEnabled".into(), Value::Bool(next)); }
                }
                Act::Rebuild
            }
            "people" => Act::Rebuild, // `openDashboardPeopleControl` is not a kiosk surface (see quirks)
            _ => {
                if let Some(rest) = tag.strip_prefix("days:") {
                    let days: i64 = rest.parse().unwrap_or(30);
                    return Act::Write { path: "/api/maintenance/settings".into(), body: api::settings_body(days, self.data.default_calendar_enabled()) };
                }
                Act::None
            }
        }
    }

    /// `personEntries(draft)` + the select's change handler (`:118`): Anyone, the active roster,
    /// then a former member the draft still names.
    pub fn responsible_entries(&self) -> Vec<(String, String)> {
        let mut out = vec![(String::new(), "Anyone".to_string())];
        for p in api::active_people(&self.data.people) {
            out.push((api::text(p.get("id").unwrap_or(&Value::Null)), api::text(p.get("name").unwrap_or(&Value::Null))));
        }
        let cur = self.form.as_ref().and_then(|f| f.draft.get("responsiblePersonId")).map(api::text).unwrap_or_default();
        if !cur.is_empty() && !out.iter().any(|(id, _)| *id == cur) {
            let label = self.form.as_ref().map(|f| api::task_person_label(&f.draft, &self.data.people)).unwrap_or_default();
            let label = if label.is_empty() { "Former: household member".to_string() } else { label };
            out.push((cur, label));
        }
        out
    }

    fn cycle_responsible(&mut self) {
        let entries = self.responsible_entries();
        if entries.is_empty() { return }
        let cur = self.form.as_ref().and_then(|f| f.draft.get("responsiblePersonId")).map(api::text).unwrap_or_default();
        let i = entries.iter().position(|(id, _)| *id == cur).unwrap_or(0);
        let (id, name) = entries[(i + 1) % entries.len()].clone();
        let snapshot = if id.is_empty() { String::new() } else {
            api::person_for(&self.data.people, &id).and_then(|p| p.get("name").cloned()).map(|v| api::text(&v)).unwrap_or(name)
        };
        if let Some(f) = self.form.as_mut()
            && let Some(o) = f.draft.as_object_mut() {
                o.insert("responsiblePersonId".into(), Value::String(id));
                o.insert("responsiblePersonNameSnapshot".into(), Value::String(snapshot));
            }
    }

    /// `taskRow`'s action set (`:137-139`).
    fn row_action(&mut self, what: &str, id: &str) -> Act {
        let Some(task) = self.task(id) else { return Act::None };
        match what {
            "complete" => { self.form = Some(Form { kind: "complete", task: id.into(), draft: Value::Null, date: api::today_key() }); self.confirm = None; Act::Rebuild }
            "reschedule" => {
                let value = api::date_key(task.get("nextDueOn").unwrap_or(&Value::Null));
                self.form = Some(Form { kind: "reschedule", task: id.into(), draft: Value::Null, date: value });
                self.confirm = None; Act::Rebuild
            }
            "restore" => {
                let value = api::date_key(task.get("nextDueOn").unwrap_or(&Value::Null));
                self.form = Some(Form { kind: "restore", task: id.into(), draft: Value::Null, date: value });
                self.confirm = None; Act::Rebuild
            }
            "edit" => { self.form = Some(Form { kind: "edit", task: id.into(), draft: Self::edit_draft(&task), date: String::new() }); self.confirm = None; Act::Rebuild }
            "archive" => Act::Write { path: "/api/maintenance/tasks/archive".into(), body: api::id_body(id) },
            "delete" => { self.confirm = Some(id.to_string()); Act::Rebuild }
            _ => Act::None,
        }
    }

    /// `accept(await request(...))` (`:46`): merge the envelope, clear the form/confirm, restatus.
    pub fn accept(&mut self, resp: Option<Value>) -> bool {
        let Some(v) = resp else { return false };
        self.data.apply(&v);
        self.form = None;
        self.confirm = None;
        self.status = self.data.status_line();
        true
    }

    /// Status text for a failed write.
    pub fn fail(&mut self) { self.status = "Could not save maintenance task.".into(); }

    /// Escape precedence: confirm → form → close.
    pub fn escape(&mut self) -> bool {
        if self.confirm.take().is_some() { return true }
        if self.form.take().is_some() { return true }
        false
    }
}
