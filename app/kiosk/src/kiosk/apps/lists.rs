//! F12-lists-app — `openListsApp("todo")` as a NATIVE app: the state machine behind the body
//! `scene_build::lists_body` paints and the actions its hits perform.
//!
//! Behaviour, ported from `app/ui/lists-core.js` / `lists-actions.js`:
//! * open → `refreshStatus()` then `loadTasks(listIDForSlot(slot))` (`lists-actions.js:315-330`);
//!   a list that is not mapped paints `Lists are unavailable right now. No … list is available.`
//!   (`lists-core.js:196-203`) and a failed load paints `Lists unavailable · <error>`;
//! * `Add <list> Item` opens the compose card and focuses its input (`promptText`, `:76-140`);
//! * `Save`/the keyboard's submit commits: `POST …/tasks {title}` (add) or
//!   `POST …/tasks/<id> {title}` (edit), and `if(!title)return;` drops an empty value;
//! * the check button QUEUES `{status:"completed"|"notStarted"}` (`:24`) and the 80 ms batch
//!   (`lists_batch.rs`) sends it as `POST …/tasks/batch` — 1.5.26's own route for every checkbox tap;
//! * `Remove` asks first (`confirmDeleteTask`, `:177-186`) and posts `{}` to `/tasks/<id>/delete`;
//! * `Show completed` / `Hide completed` filters client-side (`lists-core.js:421-424`), and the
//!   status line is `${listTitle} · ${listSyncLabel}` (`:174`).
//!
//! FX40: every request this app makes for the OPEN LIST (the load, the SSE reload, `add`/`edit`/
//! `delete` and the checkbox batch) runs on [`crate::kiosk::apps::lists_lane`]'s worker thread — see
//! that module for what the surface paints first and how an answer is adopted. The grocery catalog,
//! `clearCompleted`, response assignment and the people filter still use the blocking
//! [`TodoBackend`] here (FX44's list); the tests drive every one of them against a loopback stub
//! server and assert the bytes each writes.
use crate::data::todo_api::{HttpTodo, ListInfo, Person, Task, TaskCache, TodoBackend, TodoStatus};
use crate::kiosk::apps::lists_batch;
use crate::kiosk::apps::lists_grocery::{self, Grocery};
use crate::kiosk::apps::lists_lane;
use crate::kiosk::apps::lists_people::{self, People};
use crate::kiosk::apps::{self, App};
use crate::kiosk::textfield::TextField;
use crate::render::Replay;
use crate::scene_build::hit::BodyPaint;
use crate::scene_build::lists_body::{self as body, Extra, Prompt, View};

/// What an action asks the host to do after it ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Nothing changed (a tap the app ignores).
    None,
    /// State changed: rebuild the body.
    Rebuild,
    /// The compose card opened: focus its field and raise the keyboard.
    Focus(usize),
}

/// `Lists are unavailable right now. <message>` (`lists-core.js:196-203`).
pub fn open_error(msg: &str) -> String {
    if msg.is_empty() { "Lists are unavailable right now. Try again shortly.".into() } else { format!("Lists are unavailable right now. {msg}") }
}

/// The visible state of one open To Do panel.
pub struct State {
    pub slot: String,
    pub status: Option<TodoStatus>,
    /// `LISTS_STATE.active`.
    pub active: String,
    pub tasks: Vec<Task>,
    /// `showCompleted[active]`.
    pub show_completed: bool,
    /// `LISTS_STATE.prompt`.
    pub prompt: Option<Prompt>,
    /// `#listsapp-status`.
    pub status_line: String,
    /// `listTitle(active)`.
    pub title: String,
    pub origin: String,
    pub sync_active: bool,
    /// `cache.lastError` from the last list read.
    pub last_error: String,
    /// Load/open failure, painted as the `.lists-empty` body instead of rows.
    pub open_error: Option<String>,
    /// Quick add + `Clear completed` state (`lists-grocery.js`).
    pub grocery: Grocery,
    /// Responsibility filter + the task whose assignment is in flight (`lists-people.js`).
    pub people: People,
}

impl Default for State {
    fn default() -> State {
        State {
            slot: "todo".into(),
            status: None,
            active: String::new(),
            tasks: Vec::new(),
            show_completed: false,
            prompt: None,
            status_line: String::new(),
            title: "To Do".into(),
            origin: "local".into(),
            sync_active: false,
            last_error: String::new(),
            open_error: None,
            grocery: Grocery::default(),
            people: People::default(),
        }
    }
}

/// `listSyncLabel(cache)` (`lists-core.js:59-63`).
pub fn sync_label(last_error: &str, sync_active: bool, origin: &str) -> &'static str {
    if !last_error.is_empty() {
        "Offline cache · will retry Microsoft sync"
    } else if sync_active && origin == "microsoft" {
        "Local first · Microsoft sync active"
    } else {
        "Saved locally on this dashboard"
    }
}

/// The open To Do app.
pub struct ListsApp {
    pub app: &'static App,
    pub st: State,
    /// The SYNC backend, still used by the sites FX44 converts (grocery catalog, `clearCompleted`,
    /// responsibility, the people filter). Every list load/write this file makes goes on the lane.
    pub backend: Box<dyn TodoBackend>,
    /// The control server the lane dials (from `TodoBackend::port`; `None` = no lane, sync reads).
    pub port: Option<u16>,
    /// FX40: the request lane — load, SSE reload, writes and the checkbox batch run on its worker.
    pub lane: crate::kiosk::req_lane::Lane<crate::kiosk::apps::lists_lane::Reply>,
    /// FX40: a per-write key so a burst of taps all leave (`lists-write:<port>:<n>`).
    pub seq: u32,
    /// The queued checkbox patches + their 80 ms timer (`lists_batch.rs`).
    pub batch: lists_batch::Batch,
}

impl ListsApp {
    /// Open `slot` (`todo`/`grocery`) against `backend`.
    pub fn new(slot: &str, backend: Box<dyn TodoBackend>) -> Option<ListsApp> {
        let app = apps::by_id(slot)?;
        let mut st = State::default();
        st.slot = if slot == "grocery" { "grocery".into() } else { "todo".into() };
        st.title = body_title(&st.slot).to_string();
        let port = backend.port();
        Some(ListsApp { app, st, backend, port, lane: lists_lane::new_lane(), seq: 0, batch: lists_batch::Batch::default() })
    }

    /// The app's shell title slot (`LISTS_SLOT_LABELS`, `lists-core.js:6`).
    pub fn slot_label(&self) -> &'static str { body_title(&self.st.slot) }

    /// `openListsImpl`'s data path: status → active list → tasks. FX40: the surface paints AT ONCE in
    /// 1.5.26's own loading state (`<title> · Loading…`, `:156-171`) and the two GETs go on the
    /// request lane; `opened`'s answer is adopted by `poll_lane` on a later frame, so opening the app
    /// never waits for the server.
    pub fn opened(&mut self) -> Act {
        self.st.prompt = None;
        self.st.tasks.clear();
        self.st.active.clear();
        self.st.grocery.manage = false;
        self.st.grocery.busy = false;
        self.st.people = People::default();
        self.st.open_error = None;
        self.st.status_line = format!("{} · Loading…", body_title(&self.st.slot));
        self.submit_load();
        Act::Rebuild
    }

    pub(crate) fn adopt_pub(&mut self, cache: TaskCache) { self.adopt(cache) }

    fn adopt(&mut self, cache: TaskCache) {
        // `listsMergePendingMutations(cache.tasks||[])` (`lists-core.js:117`, `:137`): a read that
        // lands while a checkbox patch is queued keeps the tap's optimistic state.
        let tasks = self.batch.merge(&self.st.active, cache.tasks);
        self.st.tasks = tasks;
        self.st.last_error = cache.last_error;
        self.st.status_line = format!("{} · {}", self.st.title, sync_label(&self.st.last_error, self.st.sync_active, &self.st.origin));
        if self.st.open_error.as_deref().is_some_and(|e| e.starts_with("Lists are unavailable")) {
            self.st.open_error = None;
        }
    }

    /// The SSE `todo`/`sync.state` burst (`lists-core.js:184-194` `scheduleStreamRefresh` →
    /// `loadTasks`). FX40: ONE status read and ONE tasks read, on the lane (1.5.26's port read the
    /// status twice); the panel repaints when the answer is adopted. True = the picture moved.
    pub fn refresh(&mut self) -> bool {
        if self.st.active.is_empty() {
            return false;
        }
        self.submit_load();
        false
    }

    /// The compose field's label and initial value while a prompt is up (`promptText`,
    /// `lists-actions.js:76-140`: `oskInput(label, initial, {})`).
    pub fn prompt_field(&self) -> Option<(String, String)> {
        let p = self.st.prompt.as_ref()?;
        if !p.has_field() {
            return None;
        }
        if let Some(v) = lists_grocery::field_value(self) {
            return Some((p.label.clone(), v));
        }
        let value = p.task.as_ref().and_then(|id| self.st.tasks.iter().find(|t| &t.id == id)).map(|t| t.title.clone()).unwrap_or_default();
        Some((p.label.clone(), value))
    }

    /// The painted body for the shell's port `rect`; `field` is the host's live compose input.
    pub fn paint(&mut self, key: &str, rect: [f64; 4], panel: [f64; 4], field: Option<&TextField>, rp: &mut Replay) -> BodyPaint {
        if let Some(err) = &self.st.open_error {
            return paint_error(key, rect, &self.st.title, err, rp);
        }
        let people: Vec<Person> = self.st.status.as_ref().map(|s| s.active_people().into_iter().cloned().collect()).unwrap_or_default();
        let extra = Extra {
            panel,
            grocery: self.st.slot == "grocery",
            manage: self.st.grocery.manage,
            memory: &self.st.grocery.memory,
            people: &people,
            person_filter: &self.st.people.filter,
            clear_busy: self.st.grocery.busy,
        };
        let view = View {
            title: &self.st.title,
            origin: &self.st.origin,
            sync_active: self.st.sync_active,
            tasks: &self.st.tasks,
            show_completed: self.st.show_completed,
            status: &self.st.status_line,
            prompt: self.st.prompt.as_ref(),
            extra: &extra,
        };
        let field = if self.st.prompt.as_ref().is_some_and(|p| p.has_field()) { field } else { None };
        body::build(key, rect, &view, field, rp)
    }

    /// One hit of the last paint. The tag vocabulary is `scene_build::lists_body`'s.
    pub fn tap(&mut self, tag: &str) -> Act {
        let (what, idx) = match tag.split_once(':') {
            Some((a, b)) => (a, b.parse::<usize>().ok()),
            None => (tag, None),
        };
        match what {
            "add" => {
                self.st.prompt = Some(Prompt::add(&self.st.title));
                Act::Focus(0)
            }
            "toggle" => {
                self.st.show_completed = !self.st.show_completed;
                Act::Rebuild
            }
            "manage" => {
                // `lists-people.js:46-48` when Dashboard Control is not reachable from here.
                self.st.status_line = "People management is unavailable until Dashboard Control loads.".into();
                Act::Rebuild
            }
            "check" => match idx.and_then(|i| self.st.tasks.get(i)) {
                Some(t) => {
                    let next = if t.done() { "notStarted" } else { "completed" };
                    // `patchTask`'s status branch → `queueTaskStatusPatch` (`lists-core.js:192-199`).
                    let i = idx.unwrap_or(0);
                    self.queue_check(i, next)
                }
                None => Act::None,
            },
            "main" | "edit" => match idx.and_then(|i| self.st.tasks.get(i)).cloned() {
                Some(t) => {
                    self.st.prompt = Some(Prompt::edit(&self.st.title, &t.id));
                    Act::Focus(0)
                }
                None => Act::None,
            },
            "remove" => match idx.and_then(|i| self.st.tasks.get(i)).cloned() {
                Some(t) => {
                    self.st.prompt = Some(Prompt::delete(&self.st.title, &t.id, &t.title));
                    Act::Rebuild
                }
                None => Act::None,
            },
            "cancel" => {
                self.st.prompt = None;
                Act::Rebuild
            }
            "save" => Act::None,
            // Every F13 control lives in its own layer; `None` means the tag is not ours.
            _ => lists_grocery::tap(self, tag).or_else(|| lists_people::tap(self, tag)).unwrap_or(Act::None),
        }
    }

    /// The keyboard's `Submit` (or `Enter` on the compose input) — `oskSubmit` runs the prompt's
    /// `Save` handler (`lists-actions.js:118-121`).
    pub fn submit(&mut self, _field: usize, value: &str) -> Act { self.commit(Some(value)) }

    /// Row labels for a test: `(title, completed)` of every task the panel currently shows.
    pub fn visible(&self) -> Vec<(String, bool)> {
        self.st.tasks.iter().filter(|t| self.st.show_completed || !t.done()).map(|t| (t.title.clone(), t.done())).collect()
    }

    /// Commit the open prompt: delete when it is the confirmation, else add/patch with the title.
    /// `typed` is the compose field's value (`Save`); the confirmation carries no input.
    pub fn commit(&mut self, typed: Option<&str>) -> Act {
        let Some(p) = self.st.prompt.clone() else { return Act::None };
        if let Some(act) = lists_grocery::commit(self, &p, typed) {
            return act;
        }
        if p.is_confirm() {
            let Some(task) = p.task.clone() else { return Act::None };
            self.st.prompt = None;
            let list = self.st.active.clone();
            // FX40: the confirmed row leaves the panel AT ONCE (a delete cannot un-ask; the browser
            // re-renders from the answer) and the POST leaves on the lane. A refused delete puts the
            // row back with 1.5.26's own line (`Could not delete … · <error>`).
            let Some(pos) = self.st.tasks.iter().position(|t| t.id == task) else { return Act::Rebuild };
            let was = self.st.tasks.remove(pos);
            let (l2, t2) = (list.clone(), task.clone());
            self.submit_write(lists_lane::Write::Delete { list, task, was }, move |port| {
                let mut http = HttpTodo::new(port);
                http.delete(&l2, &t2)
            });
            return Act::Rebuild;
        }
        let raw = typed.unwrap_or_default();
        let title = raw.trim().to_string();
        if title.is_empty() {
            return Act::None; // `if(!title)return;` (`lists-actions.js:229`, `:207`)
        }
        self.st.prompt = None;
        let list = self.st.active.clone();
        match p.task {
            // Edit: `if(!title||title===task.title)return;` then the title patch (`:206-208`).
            Some(task) => {
                if self.st.tasks.iter().any(|t| t.id == task && t.title == title) {
                    return Act::Rebuild;
                }
                // FX40: the new title is painted before the PATCH goes out.
                if let Some(t) = self.st.tasks.iter_mut().find(|t| t.id == task) {
                    t.title = title.clone();
                }
                let (l2, t2, n2) = (list.clone(), task.clone(), title.clone());
                self.submit_write(lists_lane::Write::Edit { list, task, title }, move |port| {
                    let mut http = HttpTodo::new(port);
                    http.patch(&l2, &t2, lists_lane::title_patch(&n2))
                });
                Act::Rebuild
            }
            // Add: the row appears when the server's cache arrives (1.5.26 awaits the POST too).
            None => {
                let (l2, t2) = (list.clone(), title.clone());
                self.submit_write(lists_lane::Write::Add { list, title }, move |port| {
                    let mut http = HttpTodo::new(port);
                    http.add(&l2, &t2)
                });
                Act::Rebuild
            }
        }
    }

    /// The lists the status payload carries (a test reads the mapping back).
    pub fn lists(&self) -> &[ListInfo] { self.st.status.as_ref().map(|s| s.lists.as_slice()).unwrap_or(&[]) }
}

/// `LISTS_SLOT_LABELS` (`lists-core.js:6`).
pub(crate) fn body_title(slot: &str) -> &'static str { if slot == "grocery" { "Grocery" } else { "To Do" } }

/// The unavailable card: `renderOpenError` (`lists-core.js:196-203`) — one `.lists-empty` div that
/// REPLACES the app body's content (`body.replaceChildren(...)`), so nothing else is painted.
fn paint_error(key: &str, rect: [f64; 4], _title: &str, msg: &str, rp: &mut Replay) -> BodyPaint {
    let mut b = crate::scene_build::Builder::new(rect[0] + rect[2], rect[1] + rect[3]);
    b.push_clip(rect);
    let lh = body::line_h(rp, 16.0, 400);
    let h = 40.0 + 2.0 + lh;
    crate::scene_build::lists_row::empty(&mut b, [rect[0], rect[1], rect[2], h], msg, key, rp);
    b.pop_clip();
    BodyPaint { items: b.into_items(), content_h: h, hits: Vec::new(), fields: Vec::new() }
}
