//! F16 — the Chore Wheel's FORM draft, its confirm prompts and the native picker state
//! (`state.form` / `state.confirm` / the `<select>` popups), split out of `actions.rs`.
use crate::data::chores_api::{self, State};
use crate::scene_build::chorewheel::{FormProps, Menu};

use super::ChoreWheelApp;

/// The chore form's draft (`state.form`).
#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    pub id: String,
    pub editing: bool,
    pub name: String,
    pub cadence: String,
    pub day: i64,
    pub every: i64,
    pub effort: i64,
    pub selected: Vec<String>,
}

/// `state.confirm` — one prompt, with the closure it runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Confirm { pub title: String, pub detail: String, pub accept: String, pub run: ConfirmAct }

#[derive(Clone, Debug, PartialEq)]
pub enum ConfirmAct { RemoveAssignment(String), RemoveChore(String) }

/// Which `<select>` is open, and the box it hangs under.
#[derive(Clone, Debug, PartialEq)]
pub struct Picker { pub kind: PickKind, pub anchor: [f64; 4] }

#[derive(Clone, Debug, PartialEq)]
pub enum PickKind { Manual(String), Cadence, Day, Effort }

/// The write in flight: the pre-write model, its label, and what the success/failure adds.
#[derive(Clone, Debug, PartialEq)]
pub struct Pending { pub before: State, pub label: String, pub spin: bool, pub after: After }

#[derive(Clone, Debug, PartialEq)]
pub enum After {
    /// `armWheelSpin` after the spin's write.
    Spin,
    /// `assignRemaining`: `Assigned N chores.` / `No remaining chores could be assigned.`
    Assign(usize),
    /// `generatePlan`: `Created N assignments; M existing choices kept.`
    Generate { created: usize, kept: usize },
    /// `setPlanningHorizon`.
    Horizon(i64),
    /// `saveChore`: closes the form.
    ChoreSaved { editing: bool },
    /// `removeChore`: `Chore removed. Future calendar assignments cleared.`
    ChoreRemoved,
    /// `manualAssignment` / `assignmentMutation`: the label alone.
    Plain,
}

impl Form {
    /// `choreForm`'s draft for `state.form = {kind:"chore", id}`.
    pub fn open(st: &State, id: &str) -> Form {
        let editing = st.chore(id);
        let cadence = editing.map(|c| c.cadence.clone());
        Form {
            id: id.to_string(),
            editing: editing.is_some(),
            name: editing.map(|c| c.name.clone()).unwrap_or_default(),
            cadence: cadence.as_ref().map(|c| c.kind.clone()).unwrap_or_else(|| "daily".into()),
            day: cadence.as_ref().map(|c| c.day).unwrap_or(0),
            every: cadence.as_ref().map(|c| c.every).unwrap_or(1),
            effort: editing.map(|c| c.effort).unwrap_or(2),
            selected: match editing { Some(c) => c.eligible.clone(), None => st.people.iter().map(|p| p.id.clone()).collect() },
        }
    }

    pub fn props(&self, st: &State) -> FormProps {
        FormProps {
            editing: self.editing,
            cadence: self.cadence.clone(),
            day: self.day,
            every: self.every,
            effort: self.effort,
            eligible: st.people.iter().map(|p| (p.id.clone(), p.name.clone(), self.selected.contains(&p.id))).collect(),
        }
    }
}

impl Picker {
    /// The `<select>`'s option list, in the DOM's own order.
    pub fn menu(&self, app: &ChoreWheelApp) -> Menu {
        let (options, selected) = match &self.kind {
            PickKind::Manual(chore_id) => {
                let mut o = vec!["Assign manually".to_string()];
                if let Some(c) = app.state.chore(chore_id) { for p in app.state.eligible_people(c) { o.push(p.name.clone()) } }
                let chosen = app.manual.iter().find(|(c, _)| c == chore_id).map(|(_, p)| p.clone()).unwrap_or_default();
                let sel = match app.state.person(&chosen) { Some(p) => o.iter().position(|x| *x == p.name).unwrap_or(0), None => 0 };
                (o, sel)
            }
            PickKind::Cadence => {
                let o: Vec<String> = ["Daily", "Weekdays", "Weekly", "Every N days"].iter().map(|s| s.to_string()).collect();
                let f = app.form.as_ref();
                let sel = match f.map(|f| f.cadence.as_str()) { Some("weekdays") => 1, Some("weekly") => 2, Some("days") => 3, _ => 0 };
                (o, sel)
            }
            PickKind::Day => (chores_api::DAY_NAMES.iter().map(|s| s.to_string()).collect(), app.form.as_ref().map(|f| f.day.clamp(0, 6) as usize).unwrap_or(0)),
            PickKind::Effort => (vec!["Quick".into(), "Normal".into(), "Big".into()], app.form.as_ref().map(|f| (f.effort.clamp(1, 3) - 1) as usize).unwrap_or(1)),
        };
        Menu { key: "picker".into(), options, selected, anchor: self.anchor }
    }
}
