//! What a group popup's row press sends (`app-calendar-actions.js:85-131`).
//!
//! A `.appgroup-action-row` is a checkbox plus a handler: tapping it flips the desired state and
//! posts the row's own identifier. The three routes are below; what makes a row press at all is
//! `actionable()` — the server's `actionable` flag and the row's status, NOT the presence of an
//! identifier (see that function for the quoted gate and the reason this port does not tighten it).
//!
//! The builders in `simplepop_group.rs` produce one [`Target`] per painted row, in the payload's
//! own order, and stamp the row's hit id with `ROW_BASE + index`; the act layer looks the target up
//! by that id. Paint order and write order therefore cannot drift apart — the same loop makes both.
//!
//! The JS guards a tap can never reach (`if(!desired) return Promise.reject("This task is not
//! completed.")` on a due row, `if(desired) return Promise.resolve()` on a completed one) are the
//! browser's own checkbox bookkeeping: a native press always toggles, so `desired == !done` and
//! every branch below is the accepted one. They are recorded here rather than ported as dead arms.
use serde_json::{json, Value};

use crate::data::json_body::obj;

/// The hit-id band for group rows. Pending rows are `Btn`s at 500+/600+ and the card's open action
/// is `ACT_OPEN`; a row's press id is `ROW_BASE + its index among the popup's rows`.
pub const ROW_BASE: u16 = 700;

/// `/api/chore-wheel/assignments/status` (`:91`).
pub const CHORE_STATUS_PATH: &str = "/api/chore-wheel/assignments/status";
/// `/api/maintenance/tasks/complete` (`:117`).
pub const MAINT_COMPLETE_PATH: &str = "/api/maintenance/tasks/complete";
/// `/api/maintenance/tasks/undo-complete` (`:125`).
pub const MAINT_UNDO_PATH: &str = "/api/maintenance/tasks/undo-complete";

/// One painted row, with exactly the identifiers its route needs. `None` in a target list means the
/// server gave no identifier for that row: it paints, and it writes nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A chore assignment (`items[]` of `/api/chore-wheel/day`). `done` is the row's state as
    /// painted, so the press can post the flipped one.
    Chore { assignment_id: String, done: bool },
    /// A maintenance task: a due one (`items[]`) or a completed one (`completedItems[]`, which
    /// alone carries `completionId`).
    Maint { id: String, completion_id: Option<String>, done: bool },
}

/// The route and body for one press, the body in the JS literal's key order (`data::json_body::obj`
/// — a `json!` map would post them alphabetically). `day` is the date the popup is showing
/// (`appCalendarActionDate(day)`) and `today` the real current day: `completedOn` is the latter
/// (`appCalendarActionDate(new Date())`), which is exactly why a past day can be marked complete
/// today and why the two are separate arguments.
pub fn request(target: &Target, day: &str, today: &str) -> (&'static str, String) {
    match target {
        // `{assignmentId,date,completed:desired}` — the toggle, in either direction. An identifier
        // the server never sent is left OUT, which is what `JSON.stringify` does with the
        // `undefined` the browser puts there; sending `""` would be a different request.
        Target::Chore { assignment_id, done } => {
            let mut pairs: Vec<(&str, Value)> = Vec::new();
            if !assignment_id.is_empty() {
                pairs.push(("assignmentId", json!(assignment_id)));
            }
            pairs.push(("date", json!(day)));
            pairs.push(("completed", json!(!done)));
            (CHORE_STATUS_PATH, obj(&pairs))
        }
        // A due row can only be completed: `{id,completedOn:today,dayDate:day}`.
        Target::Maint { id, done: false, .. } => (
            MAINT_COMPLETE_PATH,
            obj(&[("id", json!(id)), ("completedOn", json!(today)), ("dayDate", json!(day))]),
        ),
        // A completed row can only be reopened: `{id,completionId,dayDate:day}`. A row whose answer
        // carried no completionId sends the body the browser would send (`completionId` undefined ⇒
        // absent) so the server, not the client, decides what that means.
        Target::Maint { id, completion_id, done: true } => {
            let mut pairs: Vec<(&str, Value)> = vec![("id", json!(id))];
            if let Some(c) = completion_id {
                pairs.push(("completionId", json!(c)));
            }
            pairs.push(("dayDate", json!(day)));
            (MAINT_UNDO_PATH, obj(&pairs))
        }
    }
}

/// 1.5.26's own gate, quoted: `const status=String(item&&item.status||"assigned"),actionable=
/// item&&item.actionable!==false&&(status==="assigned"||status==="completed");`
/// (`app-calendar-actions.js:57`). A row failing it paints normally and its handler restores the
/// checkbox with no request (`:65`: `if(!actionable){check.checked=previous;…;return;}`) — so this
/// is the ONLY thing that separates a pressable row from a decorative one. The identifier is NOT
/// part of the gate: the browser sends the request with an `undefined` id and lets the server
/// reject it, and this port sends the same body rather than inventing a stricter rule.
pub fn actionable(item: &Value) -> bool {
    if item.get("actionable").and_then(Value::as_bool) == Some(false) {
        return false;
    }
    matches!(status_of(item).as_str(), "assigned" | "completed")
}

/// `String(item.status || "assigned")` (`:57`) — an absent or non-string status is "assigned".
pub fn status_of(item: &Value) -> String {
    match item.get("status") {
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        _ => "assigned".to_string(),
    }
}

/// A chore row's target: actionable, and `done` is `status === "completed"` (`:58`).
pub fn chore_target(item: &Value) -> Option<Target> {
    if !actionable(item) {
        return None;
    }
    let done = status_of(item) == "completed";
    Some(Target::Chore { assignment_id: string_of(item, "assignmentId"), done })
}

/// A maintenance row's target. `done` comes from which list the row was painted from — the JS sets
/// `item.status="assigned"` for due rows and `"completed"` for the Completed section (`:114,122`),
/// so both are actionable unless the server says otherwise. `completion_id` is only `Some` when the
/// server actually supplied one.
pub fn maint_target(item: &Value, done: bool) -> Option<Target> {
    if !actionable(item) {
        return None;
    }
    let completion_id = match string_of(item, "completionId") {
        s if s.is_empty() => None,
        s => Some(s),
    };
    Some(Target::Maint { id: string_of(item, "id"), completion_id, done })
}

/// The payload's string field, rendered the way `simplepop_group::s_of` renders it (numbers are
/// stringified, an absent field is empty).
fn string_of(item: &Value, key: &str) -> String {
    match item.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}
