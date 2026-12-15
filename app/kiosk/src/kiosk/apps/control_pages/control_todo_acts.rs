//! F22m — the Settings page's LISTS card writes (`set:todo:*`), the LOCAL half of
//! `renderCtrlTodo` (`control-todo.js:124-289`). Microsoft linking is Do-Not-Port (`D31`); every
//! route here is one the unlinked card itself offers:
//!
//! * `set:todo:dock:on|off` → `setTodoDashboardDockVisible` — `POST /api/todo/dock {enabled}`
//!   (`:266-276`), then the DASHBOARD ticker must re-read its own `/api/todo/dock`
//!   (`dashboardListsDockSetEnabled(next.dashboardDock,next)`): the port raises the console's
//!   reload flag, which is what `refresh::Pickup` turns into a full dashboard load.
//! * `set:todo:slot:<slot>` → `setTodoDashboardDockSlots` — `POST /api/todo/dock/slots {slots}`
//!   (`:277-288`); the last visible slot cannot be hidden (`:166-169`).
//! * `set:todo:src:local|microsoft` → `POST /api/todo/source {syncMode}` (`:179,184`).
//! * `set:todo:save:<slot>` → `todoMapSelect`'s `Save mapping` — `POST /api/todo/map {<slot>:id}`
//!   (`:314-320`).
//! * `set:todo:create` → `POST /api/todo/lists {displayName}` (`:249-260`); the name is the live
//!   OSK field's value, and an empty one paints `Enter a list name first.` + raises the keyboard.
//!
//! Every write is followed by `renderCtrlTodo()`, which re-reads `GET /api/todo/status` — the
//! port's `reload(c, 4)`.
use serde_json::{json, Value};

use crate::data::settings_page as api;

use super::super::control::{Act, Control};

/// One `set:todo:*` press (`rest` is the tag after `set:todo:`).
pub(crate) fn tap(c: &mut Control, rest: &str, now_ms: i64) -> Option<Act> {
    if let Some(which) = rest.strip_prefix("dock:") {
        let enabled = which == "on";
        return Some(dock(c, enabled));
    }
    if let Some(slot) = rest.strip_prefix("slot:") {
        return Some(slot_toggle(c, slot, now_ms));
    }
    if let Some(mode) = rest.strip_prefix("src:") {
        return Some(source(c, mode));
    }
    if let Some(slot) = rest.strip_prefix("save:") {
        return Some(save_mapping(c, slot));
    }
    if rest == "create" {
        let name = c.settingspage.as_ref().map(|s| s.osk.value()).unwrap_or_default();
        return Some(create_list(c, &name));
    }
    None
}

/// `setTodoDashboardDockVisible` (`:266-276`).
fn dock(c: &mut Control, enabled: bool) -> Act {
    let v = match api::todo_dock(&mut c.auth, enabled) {
        Ok(v) => v,
        Err(e) => return relock(c, e, "Could not update the bottom Lists dock."),
    };
    let on = v.get("dashboardDock").and_then(Value::as_bool).unwrap_or(enabled);
    c.msg = if on {
        "Bottom Lists dock is armed. It appears when a selected list has an open item."
    } else {
        "Bottom Lists dock is hidden. The dashboard returned to its full height."
    }
    .into();
    // `dashboardListsDockSetEnabled(!!next.dashboardDock,next)`: the dashboard's own ticker re-reads
    // `/api/todo/dock` on its next load (`data/load.rs` "todo-dock").
    c.reload_calendars = true;
    merge_status(c, &v);
    super::control::load(c, 4);
    Act::Rebuild
}

/// `setTodoDashboardDockSlots` (`:277-288`), with the last-visible-slot refusal (`:166-169`).
fn slot_toggle(c: &mut Control, slot: &str, _now_ms: i64) -> Act {
    let Some(model) = c.settingspage.as_ref().and_then(|s| s.todo.clone()) else { return Act::None };
    let (t, g) = api::dock_slots(&model);
    let (nt, ng) = match slot {
        "todo" => (!t, g),
        "grocery" => (t, !g),
        _ => return Act::None,
    };
    if (slot == "todo" && t && !g) || (slot == "grocery" && g && !t) {
        c.msg = api::SLOT_REFUSAL.into();
        return Act::Rebuild;
    }
    let slots = json!({ "todo": nt, "grocery": ng });
    let v = match api::todo_dock_slots(&mut c.auth, &slots) {
        Ok(v) => v,
        Err(e) => return relock(c, e, "Could not update the lists shown in the Bottom Lists dock."),
    };
    let (st, sg) = model.get("dashboardDockSlots").map(|_| api::dock_slots(&v)).unwrap_or((nt, ng));
    c.msg = format!("Bottom Lists dock now follows {}.", api::slots_named(st, sg));
    c.reload_calendars = true;
    merge_status(c, &v);
    super::control::load(c, 4);
    Act::Rebuild
}

/// `POST /api/todo/source {syncMode}` (`:179,184`).
fn source(c: &mut Control, mode: &str) -> Act {
    if mode != "local" && mode != "microsoft" {
        return Act::None;
    }
    let v = match api::todo_source(&mut c.auth, mode) {
        Ok(v) => v,
        Err(e) => return relock(c, e, "Could not update the list source."),
    };
    c.msg = if mode == "local" {
        "Local Lists are active. Existing Microsoft tokens were left untouched."
    } else {
        "Microsoft sync is prepared. Enter a client ID and link the account below."
    }
    .into();
    merge_status(c, &v);
    super::control::load(c, 4);
    Act::Rebuild
}

/// `todoMapSelect`'s `Save mapping` (`:314-320`): the CURRENT mapping for that slot is the closed
/// select's selected option (there is no picker widget: see `control_set_todo`).
fn save_mapping(c: &mut Control, slot: &str) -> Act {
    let Some(model) = c.settingspage.as_ref().and_then(|s| s.todo.clone()) else { return Act::None };
    let fallback = if slot == "todo" { "local-todo" } else { "local-grocery" };
    let want = model.get("map").and_then(|m| m.get(slot)).and_then(|v| v.as_str()).unwrap_or(fallback);
    let v = match api::todo_map(&mut c.auth, slot, want) {
        Ok(v) => v,
        Err(e) => return relock(c, e, "The list destination could not be updated."),
    };
    c.msg = format!("{} destination updated.", if slot == "todo" { "To Do" } else { "Grocery" });
    merge_status(c, &v);
    c.reload_calendars = true;
    super::control::load(c, 4);
    Act::Rebuild
}

/// `Create list` (`:249-260`): the OSK field's value, or `Enter a list name first.` + the keyboard
/// raised on the field (`showOSKFor(newList)`).
pub(crate) fn create_list(c: &mut Control, name: &str) -> Act {
    let name = name.trim().to_string();
    if name.is_empty() {
        c.msg = "Enter a list name first.".into();
        super::control_osk::focus_tag(c, "osk:todo:new", c.now_ms);
        return Act::Rebuild;
    }
    match api::todo_create_list(&mut c.auth, &name) {
        Ok(v) => merge_status(c, &v),
        Err(e) => return relock(c, e, "The list could not be created."),
    }
    super::control::load(c, 4);
    Act::Rebuild
}

/// The writes answer the fresh status document (`ctrlMsg` + `renderCtrlTodo`'s read); when the
/// answer carries one, the card paints it before the explicit re-read lands.
fn merge_status(c: &mut Control, v: &Value) {
    if v.get("lists").is_some() || v.get("source").is_some() || v.get("dashboardDock").is_some() {
        let mut cur = c.settingspage.as_ref().and_then(|s| s.todo.clone()).unwrap_or_else(|| json!({}));
        if let (Some(dst), Some(src)) = (cur.as_object_mut(), v.as_object()) {
            for (k, val) in src {
                dst.insert(k.clone(), val.clone());
            }
        }
        super::control::put(c, |s| s.todo = Some(cur));
    }
}

fn relock(c: &mut Control, e: crate::data::auth::AuthError, intro: &str) -> Act {
    if e == crate::data::auth::AuthError::Locked {
        c.relock();
    } else {
        c.msg = format!("{intro}: {}", e.message());
    }
    Act::Rebuild
}
