//! FX40 — the Lists app's REQUEST LANE: `openListsApp`'s load, the SSE reload and every list write,
//! off the frame thread (`kiosk::req_lane`, the same shape `kiosk::dock_lane` uses).
//!
//! What moves off the press/frame path (`apps/lists.rs`, one site at a time):
//! * `opened()` — `refreshStatus()` then `loadTasks()` (`lists-actions.js:315-330`): the surface
//!   paints AT ONCE in 1.5.26's own loading state (`<title> · Loading…`, the empty card) and the two
//!   GETs run on the lane; the answer is adopted on a later frame.
//! * `refresh()` — the SSE `todo`/`sync.state` burst (`scheduleStreamRefresh` → `loadTasks`,
//!   `:258-270`). 1.5.26 sent THREE requests here (status, then `load()`'s own status, then tasks);
//!   this port sends the two it needs.
//! * `commit()`'s writes (`add`/`patch`/`delete`, `:206-252`) and the 80 ms checkbox BATCH
//!   (`lists_batch.rs`): each submits its request and paints its OPTIMISTIC state first (a new row's
//!   title, an edited title, a removed row — the ones the browser shows immediately), then adopts
//!   the server's cache; a refused write puts the row back and prints the same status line 1.5.26
//!   would (`Could not save … · <error>`).
//!
//! ONE load in flight per control server (`key("lists-load", port)`); a write burst is allowed to
//! run concurrently (`lists-write:<port>:<n>`), because 1.5.26 never drops a write the user made.
//!
//! Left on the old blocking path on purpose (FX44's list, not this chunk): the grocery catalog
//! (`lists-grocery.js` memory writes), `clearCompleted`, the responsibility assignment and
//! `lists_people`'s filter — they keep `ListsApp::backend`.
use crate::data::todo_api::{HttpTodo, Patch, Task, TaskCache, TodoBackend, TodoStatus};
use crate::kiosk::apps::lists::{body_title, ListsApp};
use crate::kiosk::req_lane::{self, Lane};
use crate::scene_build::lists_body::item_lower;

/// One LOAD's answer: `GET /api/todo/status`, the slot's list id, then that list's tasks.
///
/// The three Results are kept apart because 1.5.26 paints a different thing for each failure: no
/// status at all is `Lists unavailable · <e>`, a status with no mapped list is
/// `No <label> list is available.`, and a failed tasks read keeps the title the status named.
pub struct Fetched {
    pub status: Result<TodoStatus, String>,
    pub active: Option<String>,
    pub tasks: Option<Result<TaskCache, String>>,
}

/// One write `apps/lists.rs` sends itself (`lists-actions.js:206-252`) or the 80 ms batch
/// (`lists-core.js:163-184`).
pub enum Write {
    Add { list: String, title: String },
    Edit { list: String, task: String, title: String },
    /// `was` is the row the optimistic removal took off the panel — put back if the server says no.
    Delete { list: String, task: String, was: Task },
    /// The checkbox batch, in queue order: `(task id, the row before the patch)`.
    Batch { list: String, entries: Vec<(String, Task)> },
}

/// What the lane carried back.
pub enum Reply {
    Loaded(Fetched),
    Wrote { write: Write, res: Result<TaskCache, String> },
}

/// The blocking transport, unchanged in what it asks (`data::http`, 127.0.0.1 only) — it just runs
/// on the lane's worker thread now.
pub fn fetch(port: u16, slot: &str) -> Fetched {
    let mut http = HttpTodo::new(port);
    let status = http.status();
    let active = status.as_ref().ok().and_then(|s| s.list_id_for(slot).map(str::to_string));
    let tasks = active.as_ref().map(|a| http.tasks(a));
    Fetched { status, active, tasks }
}

impl ListsApp {
    /// The control server this app talks to (the lane builds its own client per request).
    pub fn lane_port(&self) -> Option<u16> { self.port }

    /// Is a request out on the lane?
    pub fn busy(&self) -> bool { self.lane.inflight() > 0 }

    /// Start ONE load on the lane (`opened()` and `refresh()` both land here). A second load while
    /// one is out is REFUSED — its answer is the fresher one anyway.
    pub fn submit_load(&mut self) {
        let Some(port) = self.port else {
            let f = self.fetch_sync();
            self.apply_fetch(f);
            return;
        };
        let slot = self.st.slot.clone();
        self.lane.submit(req_lane::key("lists-load", port), move || Reply::Loaded(fetch(port, &slot)));
    }

    /// A write goes out on its own key, so a burst of household taps all leave (1.5.26 never drops
    /// one). `job` runs on the worker; the caller has already painted the optimistic state.
    pub fn submit_write(&mut self, write: Write, job: impl FnOnce(u16) -> Result<TaskCache, String> + Send + 'static) -> bool {
        let Some(port) = self.port else { return false };
        self.seq += 1;
        let key = format!("lists-write:{port}:{}", self.seq);
        self.lane.submit(key, move || Reply::Wrote { write, res: job(port) })
    }

    /// The frame step's pickup: adopt every answer the lane has. True = the panel must repaint.
    pub fn poll_lane(&mut self) -> bool {
        let mut changed = false;
        while let Some(landed) = self.lane.poll() {
            match landed.reply {
                Reply::Loaded(f) => changed |= self.apply_fetch(f),
                Reply::Wrote { write, res } => changed |= self.apply_write(write, res),
            }
        }
        changed
    }

    /// TEST / one-shot door: block (bounded) until the lane is idle, adopting as it goes. The frame
    /// loop never calls this — it uses [`Self::poll_lane`] once per frame.
    pub fn wait_lane(&mut self, ms: u64) -> bool {
        let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
        let mut changed = false;
        loop {
            changed |= self.poll_lane();
            if !self.busy() || std::time::Instant::now() >= end {
                return changed | self.poll_lane();
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// The same three reads the lane makes, on THIS thread — only for a backend that cannot name a
    /// port (`TodoBackend::port` is `None`; `HttpTodo` always names one).
    fn fetch_sync(&mut self) -> Fetched {
        let slot = self.st.slot.clone();
        let status = self.backend.status();
        let active = status.as_ref().ok().and_then(|s| s.list_id_for(&slot).map(str::to_string));
        let tasks = match &active {
            Some(a) => Some(self.backend.tasks(a)),
            None => None,
        };
        Fetched { status, active, tasks }
    }

    /// `load()` (`lists.rs`'s old body), applied to an answer instead of making the calls. True =
    /// the painted panel changed.
    pub(crate) fn apply_fetch(&mut self, f: Fetched) -> bool {
        let before = (self.st.tasks.clone(), self.st.status_line.clone(), self.st.open_error.clone(), self.st.title.clone());
        let status = match f.status {
            Ok(s) => s,
            Err(e) => {
                self.st.status = None;
                self.st.status_line = format!("Lists unavailable · {e}");
                self.st.open_error = Some(crate::kiosk::apps::lists::open_error(&e));
                return Self::moved(&before, self);
            }
        };
        self.st.status_line = format!("{} · Loading…", body_title(&self.st.slot));
        let Some(active) = f.active else {
            let label = body_title(&self.st.slot);
            self.st.status = Some(status);
            self.st.title = label.to_string();
            self.st.status_line = format!("{label} · Lists unavailable");
            self.st.open_error = Some(crate::kiosk::apps::lists::open_error(&format!("No {label} list is available.")));
            return Self::moved(&before, self);
        };
        self.st.open_error = None;
        self.st.title = status.title(&active);
        self.st.origin = status.list(&active).map(|l| l.origin.clone()).unwrap_or_else(|| "local".into());
        self.st.sync_active = status.sync_active;
        self.st.active = active.clone();
        self.st.grocery.memory = status.grocery_memory.clone();
        self.st.status = Some(status);
        match f.tasks {
            Some(Ok(cache)) => self.adopt_pub(cache),
            Some(Err(e)) => {
                self.st.status_line = format!("Lists unavailable · {e}");
                self.st.open_error = Some(crate::kiosk::apps::lists::open_error(&e));
            }
            None => {}
        }
        Self::moved(&before, self)
    }

    fn moved(before: &(Vec<Task>, String, Option<String>, String), now: &ListsApp) -> bool {
        now.st.tasks != before.0 || now.st.status_line != before.1 || now.st.open_error != before.2 || now.st.title != before.3
    }

    /// Fold one write's answer: the server's cache on success, 1.5.26's own status line on a refusal
    /// (and the optimistically removed row put back).
    fn apply_write(&mut self, write: Write, res: Result<TaskCache, String>) -> bool {
        let before = (self.st.tasks.clone(), self.st.status_line.clone());
        match (&write, res) {
            (Write::Batch { list, .. }, Ok(cache)) => {
                // `LISTS_STATE.tasks = listsMergePendingMutations(result.cache.tasks)` (`:172-177`):
                // the queue is empty by now, so the cache IS the painted list.
                if self.st.active == *list {
                    self.st.tasks = cache.tasks;
                }
            }
            (_, Ok(cache)) => {
                let list = match &write {
                    Write::Add { list, .. } | Write::Edit { list, .. } | Write::Delete { list, .. } => list.clone(),
                    Write::Batch { list, .. } => list.clone(),
                };
                if self.st.active == list {
                    self.adopt_pub(cache);
                }
            }
            (Write::Add { .. }, Err(e)) => {
                self.st.status_line = format!("Could not add {} · {e}", item_lower(&self.st.title));
            }
            (Write::Edit { .. }, Err(e)) => {
                self.st.status_line = format!("Could not save {} · {e}", item_lower(&self.st.title));
            }
            (Write::Delete { list, task, was }, Err(e)) => {
                if self.st.active == *list && self.st.tasks.iter().all(|t| t.id != *task) {
                    self.st.tasks.push(was.clone());
                }
                self.st.status_line = format!("Could not delete {} · {e}", item_lower(&self.st.title));
            }
            (Write::Batch { list, entries }, Err(e)) => {
                if self.st.active == *list {
                    // `listsRestoreBatchEntries(entries)` (`:150-155`): every queued row back as it was.
                    for (id, was) in entries {
                        if let Some(slot) = self.st.tasks.iter_mut().find(|t| t.id == *id) {
                            *slot = was.clone();
                        }
                    }
                    self.st.status_line = format!("Could not save selected {}s · {e}", item_lower(&self.st.title));
                }
            }
        }
        self.st.tasks != before.0 || self.st.status_line != before.1
    }
}

/// The lane itself, one per app session (its worker thread ends with the surface).
pub fn new_lane() -> Lane<Reply> { Lane::new("lists") }

/// The `{title}` body every list write sends (`lists-actions.js:231`, `:214`), built on the worker.
pub fn title_patch(title: &str) -> Patch<'_> { Patch::Title(title) }
