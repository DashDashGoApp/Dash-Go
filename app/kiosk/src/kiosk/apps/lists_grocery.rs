//! F13-apps-grocery — the GROCERY state machine: Quick add (chips + the manager view), the
//! `Clear completed (n)` snapshot confirmation, and `openListsApp("grocery")`'s own writes. Ported
//! from `app/ui/lists-grocery.js` (Quick add) and `lists-actions.js:168-200` (`clearCompleted`),
//! all on the routes `todo_grocery_memory_http.go` and `todo_http.go:269` serve.
//!
//! The catalog is LOCAL metadata: every Quick add action posts `/api/todo/grocery-memory` and never
//! touches a task, and a chip's tap posts the ordinary `{title}` add to the Grocery list.
use serde_json::json;

use crate::data::todo_api::GroceryItem;
use crate::kiosk::apps::lists::{Act, ListsApp};
use crate::scene_build::lists_body::{item_lower, Kind, Prompt};

/// `LISTS_STATE.groceryManage` + `groceryMemory` + `clearInFlight`.
#[derive(Default)]
pub struct Grocery {
    pub manage: bool,
    pub memory: Vec<GroceryItem>,
    pub busy: bool,
}


impl Grocery {
    /// `visibleItems(context)` (`lists-grocery.js:3`).
    pub fn visible(&self) -> Vec<&GroceryItem> { self.memory.iter().filter(|i| !i.hidden).collect() }
    /// The hidden suggestions (`:176`).
    pub fn hidden(&self) -> Vec<(usize, &GroceryItem)> { self.memory.iter().enumerate().filter(|(_, i)| i.hidden).collect() }
}

/// A Quick add edit prompt's initial value (`editMemoryItem`'s `item.title||""`, `:57`).
pub fn field_value(app: &ListsApp) -> Option<String> {
    let p = app.st.prompt.as_ref()?;
    if p.kind != Kind::QuickEdit {
        return None;
    }
    Some(app.st.grocery.memory.iter().find(|i| i.key == p.key).map(|i| i.title.clone()).unwrap_or_default())
}

fn idx(tag: &str) -> Option<usize> { tag.split_once(':').and_then(|(_, n)| n.parse().ok()) }

/// One grocery hit. `None` when the tag is not a grocery control.
pub fn tap(app: &mut ListsApp, tag: &str) -> Option<Act> {
    let what = tag.split(':').next().unwrap_or(tag);
    match what {
        // `addQuickItem` (`lists-grocery.js:24-31`): the chip's title is the new task's title.
        "quick" => {
            let i = idx(tag)?;
            let title = app.st.grocery.memory.get(i)?.title.clone();
            let list = app.st.active.clone();
            Some(match app.backend.add(&list, &title) {
                Ok(c) => {
                    app.adopt_pub(c);
                    Act::Rebuild
                }
                Err(e) => {
                    app.st.status_line = format!("Could not add {} · {e}", item_lower(&app.st.title));
                    Act::Rebuild
                }
            })
        }
        "gmanage" => {
            app.st.grocery.manage = true;
            app.grocery_title();
            Some(Act::Rebuild)
        }
        "gdone" => {
            app.st.grocery.manage = false;
            app.st.title = app.lists_title();
            Some(Act::Rebuild)
        }
        "gadd" => {
            app.st.prompt = Some(Prompt::new(Kind::QuickAdd, "Add Quick add item".into(), "Cancel"));
            Some(Act::Focus(0))
        }
        "gedit" => {
            let i = idx(tag)?;
            let item = app.st.grocery.memory.get(i)?;
            let mut p = Prompt::new(Kind::QuickEdit, "Edit Quick add item".into(), "Cancel");
            p.key = item.key.clone();
            app.st.prompt = Some(p);
            Some(Act::Focus(0))
        }
        "gpin" => {
            let i = idx(tag)?;
            let item = app.st.grocery.memory.get(i)?.clone();
            let pinned = !item.pinned;
            let body = json!({ "action": "pin", "key": item.key, "pinned": pinned });
            let msg = if pinned { format!("Pinned \u{201c}{}\u{201d}.", item.label()) } else { format!("Unpinned \u{201c}{}\u{201d}.", item.label()) };
            Some(app.mutate_memory(body, &msg))
        }
        "ghide" => {
            let i = idx(tag)?;
            let item = app.st.grocery.memory.get(i)?.clone();
            let mut p = Prompt::new(Kind::QuickHide, format!("Remove \u{201c}{}\u{201d} from Quick add?", item.label()), "Keep suggestion");
            p.detail = Some("Grocery items already on your list are unchanged. You can restore this suggestion later.".into());
            p.confirm = Some("Remove from Quick add".into());
            p.key = item.key.clone();
            app.st.prompt = Some(p);
            Some(Act::Rebuild)
        }
        "grestore" => {
            let i = idx(tag)?;
            let item = app.st.grocery.memory.get(i)?.clone();
            let body = json!({ "action": "restore", "key": item.key });
            let msg = format!("Restored \u{201c}{}\u{201d} to Quick add.", item.label());
            Some(app.mutate_memory(body, &msg))
        }
        "gdel" => {
            let i = idx(tag)?;
            let item = app.st.grocery.memory.get(i)?.clone();
            let mut p = Prompt::new(Kind::QuickDelete, format!("Delete \u{201c}{}\u{201d} from hidden suggestions?", item.label()), "Keep suggestion");
            p.detail = Some("This permanently removes the Quick add suggestion and its remembered aliases. Grocery items already on your list are unchanged. A future completed Grocery item with this name may be learned again.".into());
            p.confirm = Some("Delete suggestion".into());
            p.key = item.key.clone();
            app.st.prompt = Some(p);
            Some(Act::Rebuild)
        }
        // `clearCompleted` (`lists-actions.js:168-200`): the SNAPSHOT is taken before the question.
        "clear" => {
            // `clearCompleted` settles a queued checkbox batch BEFORE it snapshots the completed ids
            // (`lists-actions.js:171-174`): the tap that just queued a check is in the snapshot.
            if app.batch.pending() {
                app.st.status_line = "Finishing selected changes before clearing completed items…".into();
                app.settle_batch();
            }
            let ids: Vec<String> = app.st.tasks.iter().filter(|t| t.done()).map(|t| t.id.clone()).filter(|i| !i.is_empty()).collect();
            if ids.is_empty() {
                return Some(Act::None);
            }
            let n = ids.len();
            let lower = item_lower(&app.st.title);
            let plural = if n == 1 { "" } else { "s" };
            let mut p = Prompt::new(Kind::Clear, format!("Clear {n} completed {lower}{plural}?"), "Keep items");
            p.detail = Some("This removes only the completed items shown when you opened this confirmation. Items checked afterward stay on this list.".into());
            p.confirm = Some(format!("Clear {n} item{}", if n == 1 { "" } else { "s" }));
            p.ids = ids;
            app.st.prompt = Some(p);
            Some(Act::Rebuild)
        }
        _ => None,
    }
}

/// Commit a grocery prompt. `None` when the prompt is not a grocery one.
pub fn commit(app: &mut ListsApp, p: &Prompt, typed: Option<&str>) -> Option<Act> {
    let raw = typed.unwrap_or_default().trim().to_string();
    match p.kind {
        Kind::QuickAdd => {
            app.st.prompt = None;
            if raw.is_empty() {
                return Some(Act::Rebuild); // `if(!title)return;` (`lists-grocery.js:49`)
            }
            let body = json!({ "action": "add", "title": raw });
            let msg = format!("Added \u{201c}{raw}\u{201d} to Quick add.");
            Some(app.mutate_memory(body, &msg))
        }
        Kind::QuickEdit => {
            app.st.prompt = None;
            let old = app.st.grocery.memory.iter().find(|i| i.key == p.key).map(|i| i.title.clone()).unwrap_or_default();
            if raw.is_empty() || raw == old {
                return Some(Act::Rebuild); // `if(!title||title===item.title)return;` (`:58`)
            }
            let body = json!({ "action": "edit", "key": p.key, "title": raw });
            let msg = format!("Quick add item renamed to \u{201c}{raw}\u{201d}.");
            Some(app.mutate_memory(body, &msg))
        }
        Kind::QuickHide => {
            app.st.prompt = None;
            let title = app.st.grocery.memory.iter().find(|i| i.key == p.key).map(|i| i.label().to_string()).unwrap_or_default();
            let body = json!({ "action": "hide", "key": p.key });
            Some(app.mutate_memory(body, &format!("Removed \u{201c}{title}\u{201d} from Quick add.")))
        }
        Kind::QuickDelete => {
            app.st.prompt = None;
            let title = app.st.grocery.memory.iter().find(|i| i.key == p.key).map(|i| i.label().to_string()).unwrap_or_default();
            let body = json!({ "action": "delete", "key": p.key });
            Some(app.mutate_memory(body, &format!("Deleted \u{201c}{title}\u{201d} from hidden suggestions.")))
        }
        Kind::Clear => {
            app.st.prompt = None;
            let (list, ids) = (app.st.active.clone(), p.ids.clone());
            app.st.grocery.busy = true;
            let out = match app.backend.clear_completed(&list, &ids) {
                Ok(c) => {
                    app.adopt_pub(c.cache);
                    if !c.memory.is_empty() {
                        app.st.grocery.memory = c.memory;
                    }
                    let lower = item_lower(&app.st.title);
                    app.st.status_line = if c.cleared > 0 {
                        format!("Cleared {} completed {lower}{}.", c.cleared, if c.cleared == 1 { "" } else { "s" })
                    } else {
                        "No matching completed items remained to clear.".into()
                    };
                    Act::Rebuild
                }
                Err(e) => {
                    app.st.status_line = format!("Could not clear completed items · {e}");
                    Act::Rebuild
                }
            };
            app.st.grocery.busy = false;
            Some(out)
        }
        _ => None,
    }
}

impl ListsApp {
    /// `mutateMemory` (`lists-grocery.js:40-49`): one POST, the catalog replaced, the success line
    /// set. A failure paints the server's message, or `Could not update Quick add.`
    pub(crate) fn mutate_memory(&mut self, body: serde_json::Value, success: &str) -> Act {
        match self.backend.memory(body) {
            Ok(next) => {
                self.st.grocery.memory = next;
                self.st.status_line = success.to_string();
                Act::Rebuild
            }
            Err(e) => {
                self.st.status_line = if e.is_empty() { "Could not update Quick add.".into() } else { e };
                Act::Rebuild
            }
        }
    }

    /// `renderManager`'s `context.setTitle("Quick add items")` (`:148`).
    pub(crate) fn grocery_title(&mut self) { self.st.title = "Quick add items".into(); }

    /// The list's own title (`listTitle(active)`), for `closeManager` (`:31`).
    pub(crate) fn lists_title(&self) -> String {
        self.st.status.as_ref().map(|s| s.title(&self.st.active)).unwrap_or_else(|| self.st.title.clone())
    }
}
