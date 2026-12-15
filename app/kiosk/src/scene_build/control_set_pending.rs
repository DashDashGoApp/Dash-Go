//! FX59 — the Settings card's PRE-ANSWER body: what 1.5.26 has in `#ctrlsecbody` between the press
//! that opens a `data-lazy` card and the answer to its read.
//!
//! FX57 moved every card read onto the console's request lane, so the press now returns before the
//! wire is quiet and the opening frame was painted with an EMPTY body (the card frame was the
//! 127 px closed header, `control_set.rs::card`). 1.5.26 is never empty in that window: each
//! renderer paints something SYNCHRONOUSLY before it awaits, and only the Security card clears its
//! wrap at all (`wrap.innerHTML=""` comes AFTER `await controlLockStatus()`, `:201-204`):
//!
//! (Performance profile's loading state went with its card: D52/OT6.)
//! * people — `if(!CTRL_PEOPLE_STATE.payload)root.replaceChildren(ctrlStateCard("loading","Loading
//!   People","Reading the local household roster."))` (`control-people.js:353`);
//! * lists — `wrap.replaceChildren(ctrlStateCard("loading","Loading Lists","Checking local Lists
//!   state. Microsoft To Do is optional."))` (`control-todo.js:128`);
//! * location — `renderCtrlLocation` (`control-location-lock.js:17-26`) never awaits at all: the
//!   whole `.loccard` is built from `CONFIG.lat/lon/locationName`. The port's source for those
//!   values is `GET /api/location` (F22j), so the opening
//!   frame paints that card with its own pre-read placeholders (`Configured location` /
//!   `Coordinates unavailable`) at the capture's geometry, and the answer only fills the values in;
//! * security — nothing: the reference's first open has an empty wrap until the answer, which is
//!   what the 127 px opening frame already was.
//!
//! The state cards are `ctrlStateCard(kind,title,detail)` — the same painter every other console
//! state card uses (`control_disp_ui::state_card`), so their size is the capture's.
use super::control::{ControlSpec, Painter};
use super::control_disp_ui::state_card;
use super::control_set::SettingsView;
use serde_json::Value;

/// The card's body while its read is out. Returns the body HEIGHT (`section`'s contract).
pub(crate) fn body(p: &mut Painter, spec: &ControlSpec, sv: Option<&SettingsView<'_>>, i: usize, parent: &str, x: f64, w: f64, y: f64) -> f64 {
    match i {
        2 => state_card(p, parent, 0, "loading", "Loading People", "Reading the local household roster.", x, w, y) - y,
        3 => state_card(p, parent, 0, "loading", "Loading Lists", "Checking local Lists state. Microsoft To Do is optional.", x, w, y) - y,
        // The saved-location card itself, from the values the console holds (`CONFIG`'s place):
        // an empty document makes `control_set_loc::body` paint its placeholders, so the ANSWER only
        // replaces text and never re-lays the card out.
        1 => {
            let _ = spec;
            super::control_set_loc::body(p, Some(&Value::Null), None,
                sv.is_some_and(|s| s.loc_editing), sv.and_then(|s| s.osk), parent, x, w, y)
        }
        // Security: the reference paints nothing before the answer (see the module doc).
        _ => 0.0,
    }
}
