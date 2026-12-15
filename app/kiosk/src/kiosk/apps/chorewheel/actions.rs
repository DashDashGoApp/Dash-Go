//! F16 — the Chore Wheel's ACTIONS: the form draft, the confirm prompts, the native picker, the
//! exact write bodies and the tag dispatch behind every press.
//!
//! Each action maps to one 1.5.26 `onAction` branch (`chore-wheel.js:255-263`) and each write to one
//! `saveChange` closure; the bodies themselves come from `data::chores_mut`. Faithfulness notes:
//! * `saveChange`'s label is the status line the action showed while the POST was in flight, and a
//!   successful save keeps it (`:210`), so `apply_saved` sets it BEFORE the action's own after-line.
//! * `idFor(prefix)` is `${prefix}-${Date.now()}-${Math.random().toString(36).slice(2,7)}`; the kiosk
//!   has no RNG seam here, so the id is `${prefix}-<now>-<seq>` with the injected `now` — the shape
//!   the server's id validation accepts (the row id is not otherwise significant).
//! * `setPlanningHorizon` skips the POST when the horizon already equals the target (`:220`).
//! * The `Every N days` input is a numeric field in 1.5.26; with no OSK field in this view the tap
//!   steps it 1..30 (see the final report's gap list).
use serde_json::Value;

use crate::data::chores_api::{self, State};
use crate::data::chores_mut::{self as mu, ChoreDraft, SaveErr};
use crate::scene_build::chorewheel::View;

pub use super::forms::{After, Confirm, ConfirmAct, Form, Pending, PickKind, Picker};

use super::{ChoreWheelApp, Effect, Write};

impl ChoreWheelApp {
    /// `actionButton`'s `data-cw-action` dispatch. `rect` is the pressed box (a picker hangs under it).
    pub fn dispatch(&mut self, tag: &str, rect: [f64; 4]) -> Effect {
        let (head, rest) = tag.split_once(':').unwrap_or((tag, ""));
        match head {
            "view" => {
                // `onAction`'s `view` arm also drops the form and the confirm.
                self.view = match rest { "plan" => View::Plan, "manage" => View::Manage, "history" => View::History, _ => View::Today };
                self.form = None;
                self.confirm = None;
                self.picker = None;
                Effect::View(self.view)
            }
            "view-plan" => { self.view = View::Plan; self.picker = None; Effect::View(View::Plan) }
            "spin-next" => self.begin_spin().unwrap_or(Effect::Redraw),
            "assign-remaining" => self.assign_remaining(),
            "horizon" => self.set_horizon(rest.parse().unwrap_or(14)),
            "generate" => self.generate_plan(),
            "manage-people" => {
                self.status = "People management is unavailable until Dashboard Control loads.".into();
                Effect::Redraw
            }
            "add-chore" => { self.open_form(""); Effect::Redraw }
            "edit-chore" => { self.view = View::Manage; self.open_form(rest); Effect::Redraw }
            "remove-chore" => { self.ask_remove_chore(rest); Effect::Redraw }
            "save-chore" => self.save_chore(),
            "cancel-form" => { self.form = None; Effect::Redraw }
            "field" => Effect::Redraw,
            "pick" => {
                let kind = match rest { "cadence" => PickKind::Cadence, "day" => PickKind::Day, "effort" => PickKind::Effort, _ => return Effect::Redraw };
                self.picker = Some(Picker { kind, anchor: rect });
                Effect::Redraw
            }
            "manual-select" => { self.picker = Some(Picker { kind: PickKind::Manual(rest.into()), anchor: rect }); Effect::Redraw }
            "menu" => self.pick_menu(rest.parse().unwrap_or(0)),
            "manual-assign" => self.manual_assignment(rest),
            "assign" => {
                let (kind, id) = rest.split_once(':').unwrap_or((rest, ""));
                self.assignment_mutation(id, kind)
            }
            "confirm" => match rest {
                "cancel" => { self.confirm = None; Effect::Redraw }
                _ => self.confirm_accept(),
            },
            "every" => {
                if let Some(f) = self.form.as_mut() { f.every = if f.every >= 30 { 1 } else { f.every + 1 } }
                Effect::Redraw
            }
            "eligible" => {
                if let Some(f) = self.form.as_mut() {
                    match f.selected.iter().position(|p| p == rest) {
                        Some(i) => { f.selected.remove(i); }
                        None => f.selected.push(rest.to_string()),
                    }
                }
                Effect::Redraw
            }
            _ => Effect::Redraw,
        }
    }

    /// Apply one picker choice (the option list's index).
    fn pick_menu(&mut self, index: usize) -> Effect {
        let Some(p) = self.picker.take() else { return Effect::Redraw };
        match p.kind {
            PickKind::Manual(chore_id) => {
                let person = self.state.chore(&chore_id).and_then(|c| self.state.eligible_people(c).get(index.saturating_sub(1)).map(|p| p.id.clone()));
                self.manual.retain(|(c, _)| *c != chore_id);
                if let Some(id) = person { self.manual.push((chore_id, id)) }
                Effect::Redraw
            }
            kind => {
                if let Some(f) = self.form.as_mut() {
                    match kind {
                        PickKind::Cadence => f.cadence = ["daily", "weekdays", "weekly", "days"][index.min(3)].into(),
                        PickKind::Day => f.day = index.min(6) as i64,
                        PickKind::Effort => f.effort = index.min(2) as i64 + 1,
                        PickKind::Manual(_) => {}
                    }
                }
                Effect::Redraw
            }
        }
    }

    /// `openForm("chore", id)` — `""` = a new chore.
    pub fn open_form(&mut self, id: &str) {
        let id = match id.is_empty() {
            true => self.next_id("c"),
            false => id.to_string(),
        };
        self.form = Some(Form::open(&self.state, &id));
    }

    /// `idFor(prefix)` with the injected clock and a per-app sequence.
    pub fn next_id(&mut self, prefix: &str) -> String {
        self.id_seq += 1;
        format!("{prefix}-{}-{}", self.now, chores_api::base36(self.id_seq))
    }

    /// `setPlanningHorizon` (`:219-222`).
    pub fn set_horizon(&mut self, days: i64) -> Effect {
        let target = days.clamp(1, 30);
        let label = format!("Planning horizon: {target} days.");
        if self.state.settings.horizon_days == target || self.busy() {
            self.status = label;
            return Effect::Redraw
        }
        let before = self.state.clone();
        let (next, body) = mu::set_horizon(&self.state, target);
        self.state = next;
        self.status = label.clone();
        self.pending = Some(Pending { before, label: label.clone(), spin: false, after: After::Horizon(target) });
        Effect::Write(Write { body, label, path: chores_api::PATH })
    }

    /// `assignRemaining` (`:232-235`).
    pub fn assign_remaining(&mut self) -> Effect {
        if self.busy() { return Effect::Redraw }
        let rows = mu::plan_rows(&self.state, &self.today, 1, "batch");
        let count = rows.len();
        let mut next = self.state.clone();
        next.assignments.extend(rows);
        let (next, body) = mu::commit(&next);
        self.submit(next, body, "Assigning remaining chores…".into(), After::Assign(count))
    }

    /// `generatePlan` (`:241-244`).
    pub fn generate_plan(&mut self) -> Effect {
        if self.busy() { return Effect::Redraw }
        let horizon = self.state.settings.horizon_days.clamp(1, 30);
        let kept: usize = (0..horizon).map(|o| {
            let key = chores_api::add_days(&self.today, o);
            self.state.due_chores(&key).iter().filter(|c| self.state.assignment_for(&c.id, &key).is_some()).count()
        }).sum();
        let rows = mu::plan_rows(&self.state, &self.today, horizon, "plan");
        let created = rows.len();
        let mut next = self.state.clone();
        next.assignments.extend(rows);
        let (next, body) = mu::commit(&next);
        self.submit(next, body, "Generating missing assignments…".into(), After::Generate { created, kept })
    }

    /// `manualAssignment(choreId)` (`:245`) — the select's chosen value, else nothing.
    pub fn manual_assignment(&mut self, chore_id: &str) -> Effect {
        if self.busy() { return Effect::Redraw }
        let Some(person_id) = self.manual.iter().find(|(c, _)| c == chore_id).map(|(_, p)| p.clone()) else { return Effect::Redraw };
        let (Some(chore), Some(person)) = (self.state.chore(chore_id).cloned(), self.state.person(&person_id).cloned()) else { return Effect::Redraw };
        let (next, body) = mu::push_assignment(&self.state, &chore, &person, &self.today, "manual");
        let label = format!("Assigned {} to {}.", person.name, chore.name);
        self.submit(next, body, label, After::Plain)
    }

    /// `assignmentMutation(id, kind)` (`:246-251`).
    pub fn assignment_mutation(&mut self, id: &str, kind: &str) -> Effect {
        if self.busy() { return Effect::Redraw }
        let Some(item) = self.state.assignments.iter().find(|a| a.id == id).cloned() else { return Effect::Redraw };
        match kind {
            "remove" => {
                self.confirm = Some(Confirm {
                    title: format!("Remove “{} — {}”?", if item.chore_name.is_empty() { "Chore" } else { &item.chore_name }, if item.person_name.is_empty() { "Unassigned" } else { &item.person_name }),
                    detail: "This removes this calendar assignment. The chore remains available for scheduling.".into(),
                    accept: "Remove assignment".into(),
                    run: ConfirmAct::RemoveAssignment(id.to_string()),
                });
                Effect::Redraw
            }
            "reassign" => {
                let Some(chore) = self.state.chore(&item.chore_id).cloned() else { return Effect::Redraw };
                let ix = chores_api::FairIndex::build(&self.state, &item.date);
                let Some(winner) = chores_api::choose_fair_candidate(&self.state, &ix, &chore, &item.date, &item.person_id).cloned() else {
                    self.status = "No alternate eligible person is available.".into();
                    return Effect::Redraw
                };
                let (next, body) = mu::reassign_assignment(&self.state, id, &winner);
                let label = format!("Reassigned {} to {}.", chore.name, winner.name);
                self.submit(next, body, label, After::Plain)
            }
            _ => {
                let (next, body) = mu::set_assignment_status(&self.state, id, kind);
                let label = if kind == "complete" { "Chore marked done." } else { "Chore skipped." };
                self.submit(next, body, label.into(), After::Plain)
            }
        }
    }

    /// `removeChore` (`:268`) — the confirm's own text, then the removal.
    pub fn ask_remove_chore(&mut self, id: &str) {
        let Some(chore) = self.state.chore(id).cloned() else { return };
        let future = mu::future_assigned_count(&self.state, id, &self.today);
        let detail = if future > 0 {
            format!("{future} future assigned {} be removed from the Chores calendar. Past, completed, and skipped history remains in Chore Wheel.", if future == 1 { "instance will" } else { "instances will" })
        } else {
            "Future scheduling stops. Past, completed, and skipped history remains in Chore Wheel.".into()
        };
        self.confirm = Some(Confirm {
            title: format!("Remove “{}”?", chore.name), detail, accept: "Remove chore".into(),
            run: ConfirmAct::RemoveChore(id.to_string()),
        });
    }

    /// `accept-confirm`: run the prompt's closure (and clear the prompt first, as `:262` does).
    pub fn confirm_accept(&mut self) -> Effect {
        let Some(run) = self.confirm.take().map(|c| c.run) else { return Effect::Redraw };
        match run {
            ConfirmAct::RemoveAssignment(id) => {
                let (next, body) = mu::remove_assignment(&self.state, &id);
                self.submit(next, body, "Assignment removed.".into(), After::Plain)
            }
            ConfirmAct::RemoveChore(id) => {
                let (next, body) = mu::remove_chore(&self.state, &id, &self.today);
                self.submit(next, body, "Chore removed. Future calendar assignments cleared.".into(), After::ChoreRemoved)
            }
        }
    }

    /// `saveChore` (`:264-267`) — the form's own values; `name` comes from the OSK field.
    pub fn save_chore(&mut self) -> Effect {
        if self.busy() { return Effect::Redraw }
        let Some(f) = self.form.clone() else { return Effect::Redraw };
        let name = f.name.trim().to_string();
        if name.is_empty() {
            self.status = "Enter a chore name.".into();
            return Effect::Redraw
        }
        let existing = self.state.chore(&f.id).cloned();
        let anchor = existing.as_ref().map(|c| c.cadence.anchor.clone()).unwrap_or_else(|| self.today.clone());
        let created_at = existing.as_ref().map(|c| c.created_at.clone()).unwrap_or_else(|| format!("{}T12:00:00.000Z", self.today));
        let draft = ChoreDraft {
            id: f.id.clone(), name, created_at, cadence_type: f.cadence.clone(), day: f.day,
            every: f.every, anchor, effort: f.effort, eligible: f.selected.clone(),
        };
        let (next, body) = mu::save_chore(&self.state, &draft, f.editing);
        let label = if f.editing { "Chore updated." } else { "Chore added." };
        self.submit(next, body, label.into(), After::ChoreSaved { editing: f.editing })
    }

    /// One `saveChange`: snapshot, apply, POST (`:208-213`).
    fn submit(&mut self, next: State, body: Value, label: String, after: After) -> Effect {
        if self.busy() { return Effect::Redraw }
        self.pending = Some(Pending { before: self.state.clone(), label: label.clone(), spin: false, after });
        self.state = next;
        Effect::Write(Write { body, label, path: chores_api::PATH })
    }

    /// The POST landed: `state.data = normalize(response)`, the label kept, then the after-line.
    pub fn apply_saved(&mut self, payload: &Value, now: i64) {
        self.state = State::normalize(payload);
        let Some(p) = self.pending.take() else { return };
        self.status = p.label.clone();
        match p.after {
            After::Spin => self.arm(now, false),
            After::Assign(n) => {
                self.status = if n > 0 { format!("Assigned {n} chore{}.", if n == 1 { "" } else { "s" }) } else { "No remaining chores could be assigned.".into() }
            }
            After::Generate { created, kept } => {
                self.status = format!("Created {created} assignment{}; {kept} existing choice{} kept.",
                    if created == 1 { "" } else { "s" }, if kept == 1 { "" } else { "s" });
            }
            After::Horizon(_) => {}
            After::ChoreSaved { .. } => { self.form = None }
            After::ChoreRemoved => {}
            After::Plain => {}
        }
    }

    /// The POST failed: `saveChange`'s catch restores the pre-write model and shows the message.
    pub fn apply_failed(&mut self, err: &SaveErr) {
        let Some(p) = self.pending.take() else { return };
        self.state = p.before;
        self.spin = None;
        self.status = match err { SaveErr::Conflict => "Chores changed elsewhere. Reloading the latest plan.".into(), SaveErr::Failed(m) => m.clone() };
    }

    /// `reloadAfterChoreConflict` (`:24-27`): the re-GET's two arms.
    pub fn apply_conflict(&mut self, reloaded: Result<Value, String>) {
        let Some(p) = self.pending.take() else { return };
        self.spin = None;
        match reloaded {
            Ok(v) => {
                self.state = State::normalize(&v);
                self.status = "Chores changed elsewhere. Loaded the latest plan.".into();
            }
            Err(msg) => {
                self.state = p.before;
                self.status = msg;
            }
        }
    }

    /// `setCalendarOutput` — the one action that posts to another route (`:214-218`).
    pub fn enable_calendar(&mut self) -> Effect {
        if self.busy() { return Effect::Redraw }
        let before = self.state.clone();
        let mut next = self.state.clone();
        next.settings.calendar_output_enabled = true;
        let (next, body) = mu::commit(&next);
        self.state = next;
        self.pending = Some(Pending { before, label: "Enabling Chores calendar…".into(), spin: false, after: After::Plain });
        Effect::Write(Write { body, label: "Enabling Chores calendar…".into(), path: mu::CALENDAR_OUTPUT_PATH })
    }

    /// The calendar-output route answers `{state:…}`; fold it like `setCalendarOutput` does.
    pub fn apply_calendar_saved(&mut self, payload: &Value) {
        let state = payload.get("state").cloned().unwrap_or_else(|| self.state.to_value());
        self.state = State::normalize(&state);
        self.pending = None;
        self.status = "Chores calendar output enabled.".into();
    }
}
