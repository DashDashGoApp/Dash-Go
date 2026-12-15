//! FX40 — the dock checkbox's WRITE LANE: `dashboardListsDockPatchTask` (`lists-dock.js:240-263`)
//! off the frame thread.
//!
//! 1.5.26's own guard is `if(DASH_LIST_DOCK.pendingTaskKey)return;` — ONE check-off in flight for
//! the whole dock — so the lane is keyed by the port alone ([`req_lane::key`]) and a second press
//! while one is out is REFUSED (nothing painted, nothing sent). The answer comes back as the list's
//! fresh cache, exactly what `/api/todo/lists/<id>/tasks/<task>` answers (`todo_http_tasks.go:82-93`),
//! and `kiosk::dock::adopt` folds it into the painted summary.
//!
//! One lane for the process (`One kiosk per process` — the same posture as `evmap`/`msgopts`), so
//! nothing has to be threaded through `input_route::Seam` or `frame.rs` to reach it. The key carries
//! the control-server port, so two test stubs in one process never share a request slot.
use std::sync::{Mutex, MutexGuard, OnceLock};

use serde_json::Value;

use crate::data::todo_api::{HttpTodo, Patch, TaskCache, TodoBackend};
use crate::data::DashboardData;
use crate::kiosk::dock::apply_cache;
use crate::kiosk::req_lane::{self, Lane};

/// One check-off's answer: which row it was for, what the row held BEFORE the optimistic flip (so a
/// refused write can put it back), and the server's cache or its error.
pub struct PatchReply {
    pub list: String,
    pub task: String,
    pub was: String,
    pub title: String,
    pub res: Result<TaskCache, String>,
}

fn lane() -> MutexGuard<'static, Lane<PatchReply>> {
    static LANE: OnceLock<Mutex<Lane<PatchReply>>> = OnceLock::new();
    LANE.get_or_init(|| Mutex::new(Lane::new("dock"))).lock().unwrap_or_else(|e| e.into_inner())
}

/// Send ONE status patch through the lane. `false` = a check-off is already in flight for this
/// control server (1.5.26 returns before painting) or the worker is gone.
pub fn submit(port: u16, list: &str, task: &str, was: &str, next: &str, title: &str) -> bool {
    let (list, task, was, title) = (list.to_string(), task.to_string(), was.to_string(), title.to_string());
    let (jl, jt, jn) = (list.clone(), task.clone(), next.to_string());
    lane().submit(req_lane::key("dock-check", port), move || {
        let mut http = HttpTodo::new(port);
        let res = http.patch(&jl, &jt, Patch::Status(&jn));
        PatchReply { list, task, was, title, res }
    })
}

/// The frame thread's pickup (`Seam::press` drains this before it routes a press).
pub fn poll() -> Option<PatchReply> { lane().poll().map(|l| l.reply) }

/// Block for the answer — tests and one-shot harnesses only (the frame thread never waits).
pub fn wait(ms: u64) -> Option<PatchReply> { lane().wait_for(ms).map(|l| l.reply) }

/// What the dock's lane has done (the witness a test reads).
pub fn stats() -> req_lane::Stats { lane().stats() }

// ---- the dock summary's local half (moved out of `dock.rs` for the 400-line cap) -----------------

/// `dashboardListsDockPatchTask` (`lists-dock.js:239-263`) on the FX40 request lane.
///
/// The row is flipped to the new status AT ONCE (the optimistic paint the release's rebuild shows)
/// and the `POST` leaves on [`dock_lane`]; the answer is folded in later by [`adopt_raw`]. A refused
/// submit (one check-off already out — 1.5.26's `if(pendingTaskKey)return`) paints nothing.
pub fn check_off(raw: &mut Value, list: &str, task: &str, status: &str, port: Option<u16>, title: &str) -> bool {
    let Some(port) = port else { return false };
    let next = if status == "completed" { "notStarted" } else { "completed" };
    if !submit(port, list, task, status, next, title) {
        return false;
    }
    set_status(raw, list, task, next);
    true
}

/// Fold whatever the write lane has answered into the dock summary. True = the summary changed.
///
/// Success takes the server's cache (`await dashboardListsDockLoadSummary()`, `:255-259`); a REFUSED
/// write puts the row back to the status the server still holds and prints the failure
/// (`DASH_LIST_DOCK.taskError`, `:258-259`) — never swallowed, never left optimistically checked.
pub fn adopt_raw(raw: &mut Value) -> bool {
    match poll() {
        Some(r) => apply_reply(raw, r),
        None => false,
    }
}

/// TEST / harness door: block for the lane's answer (bounded) and fold it. The frame thread never
/// calls this — it uses [`adopt_raw`].
pub fn wait_adopt(raw: &mut Value, ms: u64) -> bool {
    match wait(ms) {
        Some(r) => apply_reply(raw, r),
        None => false,
    }
}

/// Fold ONE answer: the server's cache on success, the reverted row (+ the printed failure) on a
/// refused write. True = the summary changed.
pub(crate) fn apply_reply(raw: &mut Value, r: PatchReply) -> bool {
    let before = raw.clone();
    match r.res {
        Ok(cache) => apply_cache(raw, &r.list, &cache),
        Err(e) => {
            // FX78-2: one line per refused patch is a line per press, and a dock whose writes all
            // fail prints at tap rate; `lograte` keeps the first and summarises the rest a minute.
            static SLOT: std::sync::Mutex<crate::lograte::Limiter> = std::sync::Mutex::new(crate::lograte::Limiter::new());
            crate::lograte::throttle(&SLOT, || format!("DOCK patch failed for {:?}: {e}", r.title));
            set_status(raw, &r.list, &r.task, &r.was);
        }
    }
    *raw != before
}

/// The dashboard-level pickup the open-press seam calls before it routes a press.
pub fn adopt(d: &mut DashboardData) -> bool { adopt_raw(&mut d.todo_dock.raw) }

/// Set ONE task's status in the dock summary and move the counts by the delta — the LOCAL half of
/// the fold for the optimistic flip (and the revert of a refused write).
///
/// The counts are adjusted INCREMENTALLY, never recomputed from the painted items: a dock slot
/// carries at most `DASH_LIST_DOCK_TICKER_MAX_ITEMS` rows but its `openCount` is the LIST's own
/// total (`dashboardListsDockSummarySlots`), so counting the array would understate it.
pub fn set_status(raw: &mut Value, list: &str, task: &str, status: &str) {
    let Some(slot) = raw
        .get_mut("slots")
        .and_then(Value::as_array_mut)
        .and_then(|slots| slots.iter_mut().find(|s| s.get("listId").and_then(Value::as_str) == Some(list)))
    else {
        return;
    };
    let Some(items) = slot.get_mut("items").and_then(Value::as_array_mut) else { return };
    let Some(t) = items.iter_mut().find(|t| t.get("id").and_then(Value::as_str) == Some(task)) else { return };
    let was_open = t.get("status").and_then(Value::as_str) != Some("completed");
    let now_open = status != "completed";
    t["status"] = Value::from(status);
    if was_open == now_open {
        return;
    }
    let delta = if now_open { 1 } else { -1 };
    if let Some(n) = slot.get("openCount").and_then(Value::as_i64) {
        slot["openCount"] = Value::from((n + delta).max(0));
    }
    if let Some(o) = raw.as_object_mut() {
        let total = o.get("totalOpenCount").and_then(Value::as_i64).unwrap_or(0);
        let total = (total + delta).max(0);
        o.insert("totalOpenCount".into(), Value::from(total));
        // An expanded dock whose last item closed collapses (`dashboardListsDockSetVisible`:
        // `if(!visible)DASH_LIST_DOCK.expanded=false`).
        if total <= 0 {
            o.insert("expanded".into(), Value::from(false));
        }
    }
}
