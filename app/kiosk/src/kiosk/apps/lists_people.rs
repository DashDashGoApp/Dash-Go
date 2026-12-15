//! F13-apps-people — the responsibility layer used by BOTH slots: `lists-people.js`'s filter row,
//! the picker modal and the one write it makes.
//!
//! * `renderFilters` paints for every lists slot, and the pill row appears only when
//!   `hasAssignmentUI()` — an ACTIVE person exists or a task already carries an assignment.
//! * `setAssignment` (`:88-106`) posts `{personId}` to `…/tasks/<id>/assignment` and paints
//!   `<title> · Responsibility saved locally.`; the save is LOCAL, so no Microsoft payload moves.
//! * A picker choice that equals the current assignment returns without a request (`:90`).
use crate::kiosk::apps::lists::{Act, ListsApp};
use crate::scene_build::lists_body::{Kind, Prompt};

/// `LISTS_STATE.personFilter` + `assignmentBusyTaskID`.
pub struct People {
    pub filter: String,
    pub busy: String,
}

impl Default for People {
    fn default() -> People { People { filter: "all".into(), busy: String::new() } }
}

fn idx(tag: &str) -> Option<usize> { tag.split_once(':').and_then(|(_, n)| n.parse().ok()) }

/// `usesMicrosoftTaskSync()` (`lists-people.js:27-30`) — the picker's note is painted only then.
fn ms_sync(app: &ListsApp) -> bool {
    let Some(status) = app.st.status.as_ref() else { return false };
    status.sync_active && app.st.origin == "microsoft"
}

/// One responsibility hit. `None` when the tag is not a people control.
pub fn tap(app: &mut ListsApp, tag: &str) -> Option<Act> {
    let (what, rest) = tag.split_once(':').unwrap_or((tag, ""));
    match what {
        "pfilter" => {
            app.st.people.filter = if rest.is_empty() { "all".into() } else { rest.to_string() };
            Some(Act::Rebuild)
        }
        "passign" => {
            let i = idx(tag)?;
            let task = app.st.tasks.get(i)?;
            let title = task.label().to_string();
            let mut p = Prompt::new(Kind::Users, format!("Who is responsible for \u{201c}{title}\u{201d}?"), "Cancel");
            if ms_sync(app) {
                p.detail = Some("Responsibility stays on Dash-Go and does not change Microsoft To Do.".into());
            }
            p.selected = task.person_id.clone();
            p.task = Some(task.id.clone());
            app.st.prompt = Some(p);
            Some(Act::Rebuild)
        }
        "pchoose" => {
            let Some(p) = app.st.prompt.clone() else { return Some(Act::None) };
            let Some(task) = p.task.clone() else { return Some(Act::None) };
            app.st.prompt = None;
            let current = app.st.tasks.iter().find(|t| t.id == task).map(|t| t.person_id.clone()).unwrap_or_default();
            if current == rest {
                return Some(Act::Rebuild); // `if(String(personId)===assignedID(task))return;` (`:90`)
            }
            let list = app.st.active.clone();
            app.st.people.busy = task.clone();
            let out = match app.backend.assign(&list, &task, rest) {
                Ok(c) => {
                    let title = app.st.title.clone();
                    app.adopt_pub(c);
                    app.st.status_line = format!("{title} · Responsibility saved locally.");
                    Act::Rebuild
                }
                Err(e) => {
                    app.st.status_line = format!("Could not save responsibility · {e}");
                    Act::Rebuild
                }
            };
            app.st.people.busy.clear();
            Some(out)
        }
        _ => None,
    }
}
