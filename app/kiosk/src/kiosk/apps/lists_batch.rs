//! F27f-lists-batch — 1.5.26's 80 ms checkbox PATCH BATCH (`app/ui/lists-core.js:138-199`), which is
//! the route a row check REALLY takes: `queueTaskStatusPatch` → one arm timer → one
//! `POST /api/todo/lists/<id>/tasks/batch {"patches":[{"id":…,"patch":{…}},…]}`.
//!
//! Ported one function at a time, so the state names stay greppable:
//! * `listsMutationKey` (`:123`) — `"<active>:<taskId>"` ([`Entry::key`]);
//! * `listsMarkPendingMutation` (`:138-145`) — `None` (the tap is IGNORED) while that key is pending;
//! * `listsMergePendingMutations` (`:128-137`) — [`Batch::merge`] lays each pending patch over the
//!   shown tasks (a task the array does not carry is PUSHED, `:133`);
//! * `listsSchedulePatchBatch` (`:156-162`) — [`ListsApp::arm_batch`]: ONE 80 ms timer, and `if(timer)
//!   return` means a later tap does NOT push it back;
//! * `listsFlushTaskPatchBatch` (`:163-184`) — [`ListsApp::flush_batch`]: every queued entry in
//!   queue order; success = `tasks = listsMergePendingMutations(result.cache.tasks)`, failure =
//!   each entry's ORIGINAL task restored (`listsRestoreBatchEntries`, `:150-155`) plus
//!   `Could not save selected <item>s · <error>` (`:181`);
//! * `listsSettlePendingMutations` (`:185-191`) — [`ListsApp::settle_batch`]. Every caller in 1.5.26:
//!   `clearCompleted` awaits it before it snapshots the completed ids (`lists-actions.js:171-174`).
//!
//! `closeLists` flushes at once and never waits (`lists-actions.js:273`), which is the [`Drop`] below.
//!
//! The LISTS DOCK is a different route and is NOT batched: `dashboardListsDockPatchTask`
//! (`lists-dock.js:240-263`) posts the single `/tasks/<taskId>` patch, and `kiosk/dock.rs` keeps it.
use crate::data::todo_api::{HttpTodo, Patch, Task, TodoBackend};
use crate::kiosk::apps::lists::{Act, ListsApp};
use crate::kiosk::apps::lists_lane;

/// `listsSchedulePatchBatch`'s `setTimeout(…,80)` (`lists-core.js:156-162`).
pub const BATCH_MS: u64 = 80;

/// One queued status tap: `{key, task:{…}, patch:{…}}` (`lists-core.js:142`).
pub struct Entry {
    pub key: String,
    /// The row's task BEFORE the patch — what a failed batch restores (`:150-155`).
    pub task: Task,
    /// The `status` the patch sets (`{status:"completed"|"notStarted"}`, `lists-actions.js:24`).
    pub status: String,
}

/// `LISTS_STATE.pendingMutations`' queue half + `patchBatchTimer`/`patchBatchEntries`.
#[derive(Default)]
pub struct Batch {
    /// `LISTS_STATE.patchBatchEntries` — flush order.
    pub entries: Vec<Entry>,
    /// `LISTS_STATE.patchBatchTimer`, as the absolute ms the loop must flush at. `None` = unarmed.
    pub deadline: Option<u64>,
}

impl Batch {
    /// The timer is armed (`if(timer)return`).
    pub fn armed(&self) -> bool { self.deadline.is_some() }
    /// `Object.keys(pendingMutations).length`.
    pub fn pending(&self) -> bool { !self.entries.is_empty() }

    /// `listsMergePendingMutations(tasks)` (`:128-137`), for the entries of `active` only.
    pub fn merge(&self, active: &str, mut tasks: Vec<Task>) -> Vec<Task> {
        let prefix = format!("{active}:");
        for e in self.entries.iter().filter(|e| e.key.starts_with(&prefix)) {
            match tasks.iter_mut().find(|t| t.id == e.task.id) {
                Some(t) => t.status = e.status.clone(),
                None => {
                    let mut fresh = e.task.clone();
                    fresh.status = e.status.clone();
                    tasks.push(fresh);
                }
            }
        }
        tasks
    }
}

impl ListsApp {
    /// `queueTaskStatusPatch(task, {status})` (`lists-core.js:192-199`): mark the key, push the entry,
    /// merge it into the shown tasks, and re-render. `Act::None` when the key is already pending — the
    /// tap is IGNORED, not re-sent and not toggled back (`listsMarkPendingMutation` returns null).
    pub fn queue_check(&mut self, idx: usize, status: &str) -> Act {
        let Some(task) = self.st.tasks.get(idx).cloned() else { return Act::None };
        let key = format!("{}:{}", self.st.active, task.id);
        if self.batch.entries.iter().any(|e| e.key == key) {
            return Act::None;
        }
        self.batch.entries.push(Entry { key, task, status: status.to_string() });
        self.st.tasks = self.batch.merge(&self.st.active, self.st.tasks.clone());
        Act::Rebuild
    }

    /// `listsSchedulePatchBatch` (`:156-162`): arm the timer 80 ms out, unless it is already armed.
    pub fn arm_batch(&mut self, now: u64) {
        if self.batch.deadline.is_none() && self.batch.pending() {
            self.batch.deadline = Some(now + BATCH_MS);
        }
    }

    /// The loop's due test — `patchBatchTimer` has fired.
    pub fn batch_due(&self, now: u64) -> bool { self.batch.deadline.is_some_and(|d| now >= d) }

    /// `listsFlushTaskPatchBatch` (`:163-184`). FX40: the ONE `POST …/tasks/batch` goes on the
    /// request lane; the panel repaints at once (the queue already merged the optimistic statuses)
    /// and the answer is adopted by `poll_lane`. True = the panel must repaint.
    pub fn flush_batch(&mut self) -> bool {
        self.batch.deadline = None; // `clearTimeout(LISTS_STATE.patchBatchTimer)` (`:164`)
        let entries = std::mem::take(&mut self.batch.entries); // `splice(0)` (`:165`)
        if entries.is_empty() {
            return false;
        }
        let list = self.st.active.clone();
        let patches: Vec<(String, String)> = entries.iter().map(|e| (e.task.id.clone(), e.status.clone())).collect();
        // The rows as they were BEFORE the patch: a refused batch restores every one of them
        // (`listsRestoreBatchEntries`, `:150-155`).
        let restore: Vec<(String, Task)> = entries.iter().map(|e| (e.task.id.clone(), e.task.clone())).collect();
        let (l2, p2) = (list.clone(), patches.clone());
        self.submit_write(lists_lane::Write::Batch { list, entries: restore }, move |port| {
            let mut http = HttpTodo::new(port);
            let pairs: Vec<(String, Patch<'_>)> = p2.iter().map(|(id, st)| (id.clone(), Patch::Status(st))).collect();
            http.batch(&l2, &pairs)
        });
        true
    }

    /// `listsSettlePendingMutations` (`:185-191`): flush at once and wait for the run. The native
    /// port hands the batch to the lane, so the settled state arrives with its answer.
    pub fn settle_batch(&mut self) -> bool { self.flush_batch() }
}

impl Drop for ListsApp {
    /// `closeLists` (`lists-actions.js:273`): flush a queued batch at once, never awaiting it
    /// (`listsFlushTaskPatchBatch().catch(()=>{})`).
    fn drop(&mut self) {
        if self.batch.pending() {
            self.flush_batch();
        }
    }
}
