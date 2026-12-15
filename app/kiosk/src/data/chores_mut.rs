//! F16 — the Chore Wheel's MUTATIONS and their exact POST bodies, split out of `chores_api` so the
//! read model keeps its size. Every function here mirrors one `saveChange`/`setPlanningHorizon`
//! closure in 1.5.26 `app/ui/chore-wheel.js` (tag v1.5.26) and returns `(next state, POST body)`.
//!
//! The body is always `core.normalize(state.data)` — the JS mutates its in-memory model and POSTs the
//! whole normalized object (`:210` `state.data=core.normalize(await api("/api/chore-wheel","POST",
//! state.data))`), so a body here is `State::normalize` over the mutated state, never a patch.
//!
//! Failure classification (`saveChange`'s catch, `:211`): a 409 takes the
//! `reloadAfterChoreConflict` branch (re-GET, status "Chores changed elsewhere. Loaded the latest
//! plan."); every other status restores the pre-write model and shows `error.message`. The shared
//! HTTP client reports a non-200 as `HTTP <code> for <path>: <body snippet>`, so the status is read
//! back off that message and the server's `error` field is what the status line shows
//! (`payload.error||"Chore Wheel is unavailable."`, `:21`).
use serde_json::Value;

use super::chores_api::{self, Assignment, Chore, Person, State};

/// `saveChange`'s two failure arms.
#[derive(Clone, Debug, PartialEq)]
pub enum SaveErr {
    /// HTTP 409 — the revision lock moved (`http_routes_post.go` -> `StatusConflict`).
    Conflict,
    /// Anything else, carrying `error.message`.
    Failed(String),
}

/// `api()`'s message for a failed response (`chore-wheel.js:21`): the server's `error` field, else
/// the app's own fallback sentence.
pub fn error_message(snippet: &str) -> String {
    let fallback = "Chore Wheel is unavailable.".to_string();
    let body = snippet.split_once(": ").map(|(_, b)| b).unwrap_or(snippet);
    let Ok(v) = serde_json::from_str::<Value>(body.trim()) else { return fallback };
    match v.get("error").and_then(Value::as_str) {
        Some(s) if !s.trim().is_empty() => s.trim().to_string(),
        _ => fallback,
    }
}

/// Classify one client error message into `saveChange`'s arms.
pub fn classify(msg: &str) -> SaveErr {
    if let Some(rest) = msg.strip_prefix("HTTP ") {
        let code: u16 = rest.split_whitespace().next().and_then(|c| c.parse().ok()).unwrap_or(0);
        if code == 409 { return SaveErr::Conflict }
        if code != 0 { return SaveErr::Failed(error_message(msg)) }
    }
    SaveErr::Failed(msg.to_string())
}

/// `saveChange`'s POST with the status preserved: `api("/api/chore-wheel","POST",state.data)`.
pub fn http_save_checked(port: u16, body: &Value) -> Result<Value, SaveErr> {
    let bytes = serde_json::to_vec(body).map_err(|e| SaveErr::Failed(format!("encode: {e}")))?;
    let raw = crate::data::http::post_json(port, chores_api::PATH, &bytes, 1 << 20).map_err(|e| classify(&e.0))?;
    serde_json::from_slice(&raw).map_err(|e| SaveErr::Failed(format!("chore-wheel json: {e}")))
}

/// `normalize(state.data)` after a mutation — `(state, body)` in one value.
pub fn commit(st: &State) -> (State, Value) {
    let next = State::normalize(&st.to_value());
    let body = next.to_value();
    (next, body)
}

/// `data.assignments.push(makeAssignment(...))` (`spin`, `manual`, `batch`, `plan`).
pub fn push_assignment(st: &State, chore: &Chore, person: &Person, key: &str, source: &str) -> (State, Value) {
    let mut next = st.clone();
    next.assignments.push(chores_api::make_assignment(chore, person, key, source));
    commit(&next)
}

/// `setPlanningHorizon`: `state.data.settings.horizonDays = target` (`:220`).
pub fn set_horizon(st: &State, days: i64) -> (State, Value) {
    let mut next = st.clone();
    next.settings.horizon_days = days.clamp(1, 30);
    commit(&next)
}

/// `setCalendarOutput`: `{owner:"chore-wheel",enabled}` to `/api/calendars/manage/app-output`.
pub fn calendar_output_body(enabled: bool) -> Value {
    serde_json::json!({ "owner": "chore-wheel", "enabled": enabled })
}
/// The route `setCalendarOutput` posts to.
pub const CALENDAR_OUTPUT_PATH: &str = "/api/calendars/manage/app-output";

/// `assignmentMutation("remove")`: drop the row (`:249`).
pub fn remove_assignment(st: &State, id: &str) -> (State, Value) {
    let mut next = st.clone();
    next.assignments.retain(|a| a.id != id);
    commit(&next)
}

/// `assignmentMutation("complete"|"skip")`: `row.status = …` (`:250`).
pub fn set_assignment_status(st: &State, id: &str, kind: &str) -> (State, Value) {
    let mut next = st.clone();
    if let Some(row) = next.assignments.iter_mut().find(|a| a.id == id) {
        row.status = if kind == "complete" { "completed".into() } else { "skipped".into() };
    }
    commit(&next)
}

/// `assignmentMutation("reassign")`: `row.personId/personName/status="assigned"` (`:249`).
pub fn reassign_assignment(st: &State, id: &str, person: &Person) -> (State, Value) {
    let mut next = st.clone();
    if let Some(row) = next.assignments.iter_mut().find(|a| a.id == id) {
        row.person_id = person.id.clone();
        row.person_name = person.name.clone();
        row.status = "assigned".into();
    }
    commit(&next)
}

/// `core.removeChoreAssignments(data, id, today)`: drop the chore and every FUTURE `assigned` row
/// (`chore-wheel-core.js:195-203`); past, completed and skipped history stays.
pub fn remove_chore(st: &State, id: &str, today: &str) -> (State, Value) {
    let mut next = st.clone();
    next.chores.retain(|c| c.id != id);
    next.assignments.retain(|a| !(a.chore_id == id && a.status == "assigned" && a.date.as_str() > today));
    commit(&next)
}

/// The `removeChore` confirmation's future count (`:268` `future`).
pub fn future_assigned_count(st: &State, chore_id: &str, today: &str) -> usize {
    st.assignments.iter().filter(|a| a.chore_id == chore_id && a.status == "assigned" && a.date.as_str() > today).count()
}

/// The chore form's resolved values (`saveChore`, `:265-266`).
#[derive(Clone, Debug, PartialEq)]
pub struct ChoreDraft {
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub cadence_type: String,
    pub day: i64,
    pub every: i64,
    pub anchor: String,
    pub effort: i64,
    pub eligible: Vec<String>,
}

/// `saveChore`'s closure: replace the edited row (and re-stamp every assignment's `choreName`), or
/// push the new one (`:266`).
pub fn save_chore(st: &State, d: &ChoreDraft, editing: bool) -> (State, Value) {
    let mut next = st.clone();
    let cadence = chores_api::Cadence {
        kind: d.cadence_type.clone(), day: d.day.clamp(0, 6), every: d.every.clamp(1, 365), anchor: d.anchor.clone(),
    };
    let row = Chore {
        id: d.id.clone(), name: d.name.clone(), created_at: d.created_at.clone(), cadence,
        effort: d.effort.clamp(1, 3), eligible: d.eligible.clone(),
    };
    if editing {
        if let Some(slot) = next.chores.iter_mut().find(|c| c.id == d.id) { *slot = row }
        for a in next.assignments.iter_mut().filter(|a| a.chore_id == d.id) { a.chore_name = d.name.clone() }
    } else {
        next.chores.push(row);
    }
    commit(&next)
}

/// `core.noteFairAssignment` (`chore-wheel-core.js:174-182`): mutate the fairness index as if the
/// row had been appended, so the next pick in the same batch sees it.
pub fn note_assignment(ix: &mut chores_api::FairIndex, chore: &Chore, person: &Person, key: &str) {
    let id = chores_api::assignment_id(chore, person, key);
    let effort = chore.effort.clamp(1, 3);
    if key.chars().take(7).collect::<String>() == ix.month_prefix {
        let v = ix.load_of(&person.id) + effort;
        match ix.load.iter_mut().find(|(p, _)| *p == person.id) { Some(s) => s.1 = v, None => ix.load.push((person.id.clone(), v)) }
    }
    let prior = ix.last_of(&person.id);
    // `ix` is always built FOR `key` (`choreIndexes(data,key)`), so `key<=index.key` holds.
    if key > prior.as_str() { note_or_push(&mut ix.last_by_person, &person.id, key) }
    let cur = ix.last_by_chore.iter().find(|(c, _, _, _)| *c == chore.id).cloned();
    let better = match &cur {
        None => true,
        Some((_, d, i, _)) => key > d.as_str() || (key == d.as_str() && id.as_str() > i.as_str()),
    };
    if better {
        let row = (chore.id.clone(), key.to_string(), id, person.id.clone());
        match ix.last_by_chore.iter_mut().find(|(c, _, _, _)| *c == chore.id) { Some(s) => *s = row, None => ix.last_by_chore.push(row) }
    }
}
fn note_or_push(list: &mut Vec<(String, String)>, id: &str, key: &str) {
    match list.iter_mut().find(|(p, _)| p == id) { Some(s) => s.1 = key.to_string(), None => list.push((id.to_string(), key.to_string())) }
}

/// `assignRemaining` / `generatePlan`: the exact rows the batch would add. `FairIndex` is updated
/// after every pick (`core.noteFairAssignment`, `chore-wheel-core.js:174-182`) so later picks in the
/// same batch see the earlier ones.
pub fn plan_rows(st: &State, start: &str, days: i64, source: &str) -> Vec<Assignment> {
    let mut data = st.clone();
    let mut rows: Vec<Assignment> = Vec::new();
    for offset in 0..days.max(1) {
        let key = chores_api::add_days(start, offset);
        let mut ix = chores_api::FairIndex::build(&data, &key);
        let due: Vec<Chore> = data.due_chores(&key).into_iter().cloned().collect();
        for chore in due {
            if data.assignment_for(&chore.id, &key).is_some() { continue }
            let Some(winner) = chores_api::choose_fair_candidate(&data, &ix, &chore, &key, "").cloned() else { continue };
            let a = chores_api::make_assignment(&chore, &winner, &key, source);
            note_assignment(&mut ix, &chore, &winner, &key);
            data.assignments.push(a.clone());
            rows.push(a);
        }
    }
    rows
}
