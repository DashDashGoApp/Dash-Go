//! F27f — the Lists app's checkbox writes go through 1.5.26's 80 ms PATCH BATCH.
//!
//! 1.5.26 (`app/ui/lists-core.js`): a row check calls `queueTaskStatusPatch` (`:192-199`) — it marks a
//! pending mutation for `active:taskId` (`:138-145`; a tap whose key is already pending is IGNORED),
//! pushes the entry, merges the patch into the shown tasks, re-renders and arms ONE 80 ms timer
//! (`listsSchedulePatchBatch`, `:156-162`; later taps do NOT re-arm it). The timer fires
//! `listsFlushTaskPatchBatch` (`:163-184`): every queued entry in queue order as
//! `POST /api/todo/lists/<id>/tasks/batch {"patches":[{"id":…,"patch":{…}},…]}`; on success the shown
//! tasks become `listsMergePendingMutations(result.cache.tasks)`, on failure each entry's ORIGINAL
//! task is restored and the status line reads
//! `Could not save selected <list> items · <error>` (`:181`). `closeLists` flushes at once
//! (`lists-actions.js:273`) and `clearCompleted` settles first (`lists-actions.js:171-174`).
//!
//! The stub is a loopback HTTP/1.1 server (the kiosk's literal-IPv4 dial rule) that answers the batch
//! route with the fresh cache and records every request, so the bytes on the wire are what is asserted.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::render::{load_faces, Replay};
use serde_json::{json, Value};

const VP: (f64, f64) = (1920.0, 1080.0);
const LIST: &str = "local-todo";

fn replay() -> Replay {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as the other gates)");
    };
    Replay::new(load_faces(&dir))
}

// ---- the stub control server ----------------------------------------------------------------

#[derive(Debug, Clone)]
struct Req {
    method: String,
    path: String,
    body: String,
}

struct Stub {
    port: u16,
    reqs: Arc<Mutex<Vec<Req>>>,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
}

struct State {
    tasks: Vec<Value>,
    /// Answer the batch route `500 {"error":"boom"}` (the failure-restore gate).
    fail_batch: bool,
    /// Append ` (server)` to every title the batch answer carries (the adopted-cache gate).
    rename: bool,
}

impl Stub {
    fn start(titles: &[(&str, &str)]) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let reqs = Arc::new(Mutex::new(Vec::new()));
        let state = Arc::new(Mutex::new(State {
            tasks: titles.iter().map(|(id, t)| json!({"id": id, "title": t, "status": "notStarted"})).collect(),
            fail_batch: false,
            rename: false,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        {
            let (reqs, state, stop) = (reqs.clone(), state.clone(), stop.clone());
            thread::spawn(move || {
                for conn in listener.incoming() {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    if let Ok(c) = conn {
                        handle(c, &reqs, &state);
                    }
                }
            });
        }
        Stub { port, reqs, state, stop }
    }

    fn fail_batch(&self) {
        self.state.lock().unwrap().fail_batch = true;
    }

    fn rename(&self) {
        self.state.lock().unwrap().rename = true;
    }

    fn reqs(&self) -> Vec<Req> {
        self.reqs.lock().unwrap().clone()
    }

    /// The POST requests, in order, as `(path, body)`.
    fn writes(&self) -> Vec<(String, String)> {
        self.reqs().into_iter().filter(|r| r.method == "POST").map(|r| (r.path, r.body)).collect()
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn read_request(c: &mut TcpStream) -> Option<Req> {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = c.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&buf[..n]);
        if let Some(p) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&raw[..p]).to_string();
            let len: usize = head
                .lines()
                .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0)))
                .unwrap_or(0);
            while raw.len() < p + 4 + len {
                let n = c.read(&mut buf).ok()?;
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
            }
            let body = String::from_utf8_lossy(&raw[p + 4..]).to_string();
            let mut line = head.lines().next().unwrap_or("").split(' ');
            let method = line.next().unwrap_or("").to_string();
            let path = line.next().unwrap_or("").to_string();
            return Some(Req { method, path, body });
        }
    }
    None
}

fn handle(mut c: TcpStream, reqs: &Arc<Mutex<Vec<Req>>>, state: &Arc<Mutex<State>>) {
    let Some(req) = read_request(&mut c) else { return };
    let (status, body) = route(&req, state);
    reqs.lock().unwrap().push(req);
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = c.write_all(head.as_bytes()).and_then(|()| c.write_all(body.as_bytes()));
}

fn cache(s: &State) -> Value {
    json!({"version": 1, "listId": LIST, "displayName": "To Do", "tasks": s.tasks})
}

/// `(listId, rest)` of a `/api/todo/lists/<id>/<rest>` path.
fn list_path(path: &str) -> Option<(&str, &str)> {
    let rest = path.strip_prefix("/api/todo/lists/")?;
    rest.split_once('/')
}

fn route(req: &Req, state: &Arc<Mutex<State>>) -> (u16, String) {
    let path = req.path.as_str();
    if req.method == "GET" && path == "/api/todo/status" {
        return (200, json!({
            "map": {"todo": LIST, "grocery": "local-grocery"},
            "lists": [{"id": LIST, "displayName": "To Do", "origin": "local"},
                      {"id": "local-grocery", "displayName": "Grocery", "origin": "local"}],
            "syncActive": false, "people": []
        }).to_string());
    }
    let mut s = state.lock().unwrap();
    if req.method == "POST" && path == "/api/todo/lists/clear-completed" {
        let v: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
        let ids: Vec<String> = v["taskIds"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
        let before = s.tasks.len();
        s.tasks.retain(|t| !ids.iter().any(|i| t["id"].as_str() == Some(i.as_str())));
        let cleared = (before - s.tasks.len()) as u64;
        return (200, json!({"ok": true, "cleared": cleared, "cache": cache(&s)}).to_string());
    }
    let list = list_path(path).filter(|(id, _)| *id == LIST || *id == "local-grocery").map(|(_, rest)| rest);
    if req.method == "GET" && list == Some("tasks") {
        return (200, cache(&s).to_string());
    }
    if req.method == "POST" && list == Some("tasks/batch") {
        if s.fail_batch {
            return (500, json!({"error": "boom"}).to_string());
        }
        let v: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
        let mut updated = 0;
        for p in v["patches"].as_array().cloned().unwrap_or_default() {
            let id = p["id"].as_str().unwrap_or("");
            if let Some(t) = s.tasks.iter_mut().find(|t| t["id"].as_str() == Some(id)) {
                if let Some(st) = p["patch"]["status"].as_str() {
                    t["status"] = json!(st);
                    updated += 1;
                }
            }
        }
        if s.rename {
            for t in s.tasks.iter_mut() {
                let title = t["title"].as_str().unwrap_or("").to_string();
                t["title"] = json!(format!("{title} (server)"));
            }
        }
        return (200, json!({"ok": true, "updated": updated, "cache": cache(&s)}).to_string());
    }
    (404, json!({"error": "unknown todo endpoint"}).to_string())
}

// ---- helpers --------------------------------------------------------------------------------

/// The centre of the first painted item whose owner key ends with `suffix`.
fn centre(items: &[std::sync::Arc<dashgo_kiosk::render::Item>], suffix: &str) -> (f64, f64) {
    let want = format!(">{suffix}");
    let it = items
        .iter()
        .find(|i| i.owner.as_deref().is_some_and(|o| o.ends_with(&want)))
        .unwrap_or_else(|| panic!("no painted item ending with {want}; painted: {:?}",
            items.iter().filter_map(|i| i.owner.clone()).collect::<Vec<_>>()));
    let [x0, y0, x1, y1] = it.bbox;
    ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0)
}

fn has(items: &[std::sync::Arc<dashgo_kiosk::render::Item>], suffix: &str) -> bool {
    let want = format!(">{suffix}");
    items.iter().any(|i| i.owner.as_deref().is_some_and(|o| o.ends_with(&want)))
}

fn statuses(s: &Session) -> Vec<String> {
    s.lists.st.tasks.iter().map(|t| t.status.clone()).collect()
}

fn open(stub: &Stub) -> (Session, Replay) {
    let mut rp = replay();
    let mut s = Session::open("todo", Some(stub.port), VP, "balanced", "basic", &mut rp).expect("the To Do app opens");
    s.settle_lanes(&mut rp, 5_000); // FX40: the open's status+tasks read comes back on the request lane
    (s, rp)
}

/// FX40: the batch leaves on the request lane, so waiting for its answer is what lets the server's
/// cache (or its failure) reach the rows. `kiosk::run` does this every frame via `Session::tick`.
fn settle(s: &mut Session, rp: &mut Replay) { s.settle_lanes(rp, 5_000); }

/// A dropped app flushed its queue into the lane; the worker still runs it, so give it time to land.
fn wait_writes(stub: &Stub, n: usize) -> Vec<(String, String)> {
    for _ in 0..2_000 {
        let w = stub.writes();
        if w.len() >= n { return w; }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    stub.writes()
}

/// Tap the checkbox of the row at DOM position `pos` (`lists_row.rs:80-82`: the painted row index is
/// the row's POSITION, and the hit tag carries the task index, which differs once a filter hides a row).
fn check(s: &mut Session, rp: &mut Replay, pos: usize, now: i64) {
    let (x, y) = centre(&s.items, &format!("article.task-row[{pos}]>button.task-check[0]"));
    s.tap(x, y, now, rp);
}

// ---- the gate -------------------------------------------------------------------------------

/// Two taps inside the 80 ms window leave as ONE batch, in tap order, and never as single patches.
#[test]
fn two_checks_inside_the_window_send_one_batch_in_tap_order() {
    let stub = Stub::start(&[("t1", "Water the ferns"), ("t2", "Label the seed trays")]);
    let (mut s, mut rp) = open(&stub);
    assert!(stub.writes().is_empty(), "opening writes nothing");

    check(&mut s, &mut rp, 0, 1_000);
    // The first tap's optimistic merge hides t1, so t2 is now the FIRST painted row.
    check(&mut s, &mut rp, 0, 1_030);
    assert!(stub.writes().is_empty(), "nothing leaves before the timer: {:?}", stub.writes());
    assert_eq!(statuses(&s), vec!["completed", "completed"], "the patch is merged optimistically");
    assert_eq!(s.wake_step_ms(), Some(80), "the loop is asked back at the batch cadence");

    s.tick(1_080, &mut rp);
    settle(&mut s, &mut rp);
    assert_eq!(
        stub.writes(),
        vec![(
            format!("/api/todo/lists/{LIST}/tasks/batch"),
            r#"{"patches":[{"id":"t1","patch":{"status":"completed"}},{"id":"t2","patch":{"status":"completed"}}]}"#.to_string()
        )],
        "ONE batch, queue order, and no single-task patch"
    );
    assert_eq!(s.wake_step_ms(), None, "the timer is spent");
}

/// `listsMarkPendingMutation` returns null while the key is pending: the second tap is IGNORED.
#[test]
fn a_second_tap_on_a_pending_row_is_ignored() {
    let stub = Stub::start(&[("t1", "Water the ferns"), ("t2", "Label the seed trays")]);
    let (mut s, mut rp) = open(&stub);
    let (tx, ty) = centre(&s.items, "button.lists-toggle[1]");
    s.tap(tx, ty, 900, &mut rp); // Show completed, so a completed row keeps its box
    check(&mut s, &mut rp, 0, 1_000);
    assert_eq!(statuses(&s)[0], "completed");
    check(&mut s, &mut rp, 0, 1_010); // the same row again, inside the window
    assert_eq!(statuses(&s)[0], "completed", "the ignored tap must not flip the optimistic state back");
    s.tick(1_080, &mut rp);
    settle(&mut s, &mut rp);
    assert_eq!(
        stub.writes(),
        vec![(
            format!("/api/todo/lists/{LIST}/tasks/batch"),
            r#"{"patches":[{"id":"t1","patch":{"status":"completed"}}]}"#.to_string()
        )],
        "one entry: the duplicate tap never queued"
    );
}

/// The timer is NOT re-armed by later taps: a tap after the flush opens a NEW batch.
#[test]
fn a_tap_after_the_flush_sends_a_second_batch() {
    let stub = Stub::start(&[("t1", "Water the ferns"), ("t2", "Label the seed trays")]);
    let (mut s, mut rp) = open(&stub);
    check(&mut s, &mut rp, 0, 1_000);
    s.tick(1_080, &mut rp);
    settle(&mut s, &mut rp);
    // t1 is now completed and hidden, so t2 is the FIRST painted row.
    check(&mut s, &mut rp, 0, 1_180);
    s.tick(1_260, &mut rp);
    settle(&mut s, &mut rp);
    let w = stub.writes();
    assert_eq!(w.len(), 2, "two batches: {w:?}");
    assert_eq!(w[0].1, r#"{"patches":[{"id":"t1","patch":{"status":"completed"}}]}"#);
    assert_eq!(w[1].1, r#"{"patches":[{"id":"t2","patch":{"status":"completed"}}]}"#);
    assert_eq!(w[1].0, format!("/api/todo/lists/{LIST}/tasks/batch"));
}

/// A failed batch restores every entry's ORIGINAL task and paints 1.5.26's status line (`:181`).
#[test]
fn a_failed_batch_restores_both_rows_and_paints_the_error() {
    let stub = Stub::start(&[("t1", "Water the ferns"), ("t2", "Label the seed trays")]);
    stub.fail_batch();
    let (mut s, mut rp) = open(&stub);
    check(&mut s, &mut rp, 0, 1_000);
    // The first tap's optimistic merge hides t1, so t2 is now the FIRST painted row.
    check(&mut s, &mut rp, 0, 1_030);
    assert_eq!(statuses(&s), vec!["completed", "completed"]);
    s.tick(1_080, &mut rp);
    settle(&mut s, &mut rp);
    assert_eq!(statuses(&s), vec!["notStarted", "notStarted"], "both rows are back to their original state");
    assert_eq!(
        s.lists.st.status_line,
        r#"Could not save selected To Do items · HTTP 500 for /api/todo/lists/local-todo/tasks/batch: {"error":"boom"}"#
    );
    assert_eq!(s.lists.visible().len(), 2, "both rows are shown again");
    assert!(stub.writes().iter().all(|(p, _)| p.ends_with("/tasks/batch")), "still the batch route");
}

/// `closeLists` flushes a queued batch at once (`lists-actions.js:273`).
#[test]
fn closing_with_a_queued_entry_flushes_it() {
    let stub = Stub::start(&[("t1", "Water the ferns"), ("t2", "Label the seed trays")]);
    let (mut s, mut rp) = open(&stub);
    check(&mut s, &mut rp, 0, 1_000);
    assert!(stub.writes().is_empty());
    drop(s);
    let w = wait_writes(&stub, 1);
    assert_eq!(
        w,
        vec![(
            format!("/api/todo/lists/{LIST}/tasks/batch"),
            r#"{"patches":[{"id":"t1","patch":{"status":"completed"}}]}"#.to_string()
        )],
        "the queued entry leaves on close, not 80 ms later"
    );
}

/// The answer's `cache.tasks` is what the rows show afterwards (`:174-177`).
#[test]
fn the_reply_cache_is_what_the_rows_show_afterwards() {
    let stub = Stub::start(&[("t1", "Water the ferns"), ("t2", "Label the seed trays")]);
    stub.rename();
    let (mut s, mut rp) = open(&stub);
    let (tx, ty) = centre(&s.items, "button.lists-toggle[1]");
    s.tap(tx, ty, 900, &mut rp); // Show completed, so the finished row keeps its box after the answer
    check(&mut s, &mut rp, 0, 1_000);
    s.tick(1_080, &mut rp);
    settle(&mut s, &mut rp);
    let titles: Vec<&str> = s.lists.st.tasks.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, vec!["Water the ferns (server)", "Label the seed trays (server)"], "the server's cache wins");
    assert!(has(&s.items, "div.task-title.completed[0]~t0"), "the panel repainted from the answer");
    assert_eq!(statuses(&s), vec!["completed", "notStarted"]);
}

/// `clearCompleted` settles a queued batch BEFORE it snapshots the completed ids
/// (`lists-actions.js:171-174`), so the row checked a moment ago is in the snapshot.
#[test]
fn clearing_completed_settles_a_queued_batch_first() {
    let stub = Stub::start(&[("t1", "Water the ferns"), ("t2", "Label the seed trays")]);
    // `Clear completed (n)` is the GROCERY slot's control (`lists_body.rs:308-313`), where 1.5.26's
    // `clearCompleted` lives too (`lists-actions.js:166-185`).
    let mut rp = replay();
    let mut s = Session::open("grocery", Some(stub.port), VP, "balanced", "basic", &mut rp).expect("the Grocery app opens");
    settle(&mut s, &mut rp); // FX40: the open's read comes back on the request lane
    check(&mut s, &mut rp, 0, 1_000); // t1 is queued as completed and hides at once
    let (cx, cy) = centre(&s.items, "button.lists-clear-completed[2]");
    s.tap(cx, cy, 1_020, &mut rp);
    // The tap settled the queue first (1.5.26's own status line), then opened the confirmation.
    // FX40: the flush is submitted to the request lane and the old synchronous `await` is gone, so
    // the batch no longer *provably* reaches the server before `clear-completed` — the SNAPSHOT is
    // still taken from the settled local state (that is what this gate is about).
    let w = wait_writes(&stub, 1);
    assert!(
        w.iter().any(|(p, b)| p == "/api/todo/lists/local-grocery/tasks/batch"
            && b == r#"{"patches":[{"id":"t1","patch":{"status":"completed"}}]}"#),
        "the queued batch left: {w:?}"
    );
    let (dx, dy) = centre(&s.items, "button.lists-prompt-delete[1]");
    s.tap(dx, dy, 1_040, &mut rp);
    let w = stub.writes();
    assert_eq!(
        w.last().map(|(p, b)| (p.as_str(), b.as_str())),
        Some(("/api/todo/lists/clear-completed", r#"{"listId":"local-grocery","taskIds":["t1"]}"#)),
        "the snapshot carries the row the settle just completed: {w:?}"
    );
    assert_eq!(s.lists.st.tasks.len(), 1, "only t1 was cleared");
}
