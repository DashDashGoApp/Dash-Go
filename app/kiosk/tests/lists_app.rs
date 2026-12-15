//! F12 gate — the To Do app (`openListsApp("todo")`) end to end against a LOOPBACK STUB of the Go
//! todo routes: open it from the launcher tile, add a task through the on-screen keyboard, check it
//! off, edit it, delete it, and refresh on the SSE burst.
//!
//! The stub coins the exact request bodies compared here, so a wire regression fails here: `{"title":…}` for an add, `{"status":…}` /
//! `{"title":…}` for a patch, `{}` for a delete — the bodies 1.5.26 sends
//! (`lists-actions.js:231`, `:214`, `:252`). It also REJECTS any request carrying
//! `X-Dashboard-Token`: task routes are public in 1.5.26 (`todo_http.go:45-60`'s `manage` set does
//! not contain them), so a PIN prompt here would be a behaviour change.
//!
//! Mutations: an extra field in the add body must fail the gate helper, and an UNCHANGED stub must
//! not bump the session's rebuild count while a changed one must.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use dashgo_kiosk::kiosk::app_route::{self, Session};
use dashgo_kiosk::kiosk::apps;
use dashgo_kiosk::kiosk::osk_host::TapOut;
use dashgo_kiosk::kiosk::overlay::OverlaySlot;
use dashgo_kiosk::kiosk::surfaces;
use dashgo_kiosk::render::{load_faces, Replay};
use serde_json::{json, Value};

const VP: (f64, f64) = (1920.0, 1080.0);

fn replay() -> Replay {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as the other gates)");
    };
    Replay::new(load_faces(&dir))
}

/// FX40: every list request (open, the SSE reload, a write, the checkbox batch) runs on the app's
/// request lane, so a test that asserts what the SERVER's answer paints has to let the loop's own
/// adoption happen once — `kiosk::run` does exactly this every frame via `Session::tick`.
fn settle(s: &mut Session, rp: &mut Replay) {
    s.settle_lanes(rp, 5_000);
}

/// The same, for a session held in a slot: the surface re-publishes the rebuilt items (what
/// `app_route_seam::tick_open` does when `Session::tick` says the picture moved).
fn settle_app(app: &mut Option<Session>, rp: &mut Replay) {
    if let Some(s) = app.as_mut() {
        settle(s, rp);
    }
}

fn settle_slot(app: &mut Option<Session>, slot: &mut OverlaySlot, rp: &mut Replay) {
    if let Some(s) = app.as_mut() {
        settle(s, rp);
        slot.open(s.overlay());
    }
}

// ---- the stub control server ----------------------------------------------------------------

#[derive(Debug, Clone)]
struct Req {
    method: String,
    path: String,
    headers: String,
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
    next_id: u32,
    /// Bumped by every write, so a test can assert the stub really answered a mutation.
    writes: u32,
}

impl Stub {
    fn start(titles: &[(&str, &str)]) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let reqs = Arc::new(Mutex::new(Vec::new()));
        let state = Arc::new(Mutex::new(State {
            tasks: titles.iter().map(|(id, t)| json!({"id": id, "title": t, "status": "notStarted"})).collect(),
            next_id: titles.len() as u32 + 1,
            writes: 0,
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

    fn reqs(&self) -> Vec<Req> {
        self.reqs.lock().unwrap().clone()
    }

    fn writes(&self) -> u32 { self.state.lock().unwrap().writes }

    /// Add a task on the SERVER side (the SSE case: the household changed elsewhere).
    fn push_remote(&self, title: &str) {
        let mut s = self.state.lock().unwrap();
        let id = format!("t{}", s.next_id);
        s.next_id += 1;
        s.tasks.push(json!({"id": id, "title": title, "status": "notStarted"}));
    }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); }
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
            return Some(Req { method, path, headers: head.clone(), body });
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
    json!({"version": 1, "listId": "local-todo", "displayName": "To Do", "tasks": s.tasks})
}

fn route(req: &Req, state: &Arc<Mutex<State>>) -> (u16, String) {
    // The kiosk must never send a control token on a todo task route: it is public in 1.5.26.
    if req.headers.to_ascii_lowercase().contains("x-dashboard-token") {
        return (401, json!({"error": "locked"}).to_string());
    }
    let path = req.path.as_str();
    if req.method == "GET" && path == "/api/todo/status" {
        return (200, json!({
            "map": {"todo": "local-todo", "grocery": "local-grocery"},
            "lists": [{"id": "local-todo", "displayName": "To Do", "origin": "local"},
                       {"id": "local-grocery", "displayName": "Grocery", "origin": "local"}],
            "syncActive": false, "people": []
        }).to_string());
    }
    let mut s = state.lock().unwrap();
    if req.method == "GET" && path == "/api/todo/lists/local-todo/tasks" {
        return (200, cache(&s).to_string());
    }
    if req.method == "POST" && path == "/api/todo/lists/local-todo/tasks" {
        let v: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
        let id = format!("t{}", s.next_id);
        s.next_id += 1;
        s.tasks.push(json!({"id": id, "title": v["title"].as_str().unwrap_or(""), "status": "notStarted"}));
        s.writes += 1;
        return (200, cache(&s).to_string());
    }
    if req.method == "POST" && path == "/api/todo/lists/local-todo/tasks/batch" {
        // 1.5.26's checkbox route (`lists-core.js:176-178`): every queued patch, in queue order.
        let v: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
        for p in v["patches"].as_array().cloned().unwrap_or_default() {
            let id = p["id"].as_str().unwrap_or("");
            if let Some(t) = s.tasks.iter_mut().find(|t| t["id"].as_str() == Some(id)) {
                if let Some(st) = p["patch"]["status"].as_str() {
                    t["status"] = json!(st);
                }
            }
        }
        s.writes += 1;
        return (200, json!({"ok": true, "updated": 1, "cache": cache(&s)}).to_string());
    }
    if req.method == "POST" && path.starts_with("/api/todo/lists/local-todo/tasks/") {
        let rest = &path["/api/todo/lists/local-todo/tasks/".len()..];
        let v: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
        if let Some(id) = rest.strip_suffix("/delete") {
            s.tasks.retain(|t| t["id"].as_str() != Some(id));
        } else if let Some(t) = s.tasks.iter_mut().find(|t| t["id"].as_str() == Some(rest)) {
            if let Some(st) = v["status"].as_str() {
                t["status"] = json!(st);
            }
            if let Some(tt) = v["title"].as_str() {
                t["title"] = json!(tt);
            }
        }
        s.writes += 1;
        return (200, cache(&s).to_string());
    }
    (404, json!({"error": "unknown todo endpoint"}).to_string())
}

// ---- helpers --------------------------------------------------------------------------------

/// The painted box of the first item whose owner key ends with `suffix`, as a CENTRE point.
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

/// The centre of the keyboard's submit cap (`button.osksubmit`).
fn submit_key(s: &Session) -> (f64, f64) {
    let g = s.host.geom.as_ref().expect("the keyboard is up");
    let k = g.rows.iter().flat_map(|r| r.keys.iter()).find(|k| k.cls.split_whitespace().any(|c| c == "osksubmit")).expect("a submit cap");
    let lu = 1.0 / 64.0;
    ((k.rect.x as f64 + k.rect.w as f64 / 2.0) * lu, (k.rect.y as f64 + k.rect.h as f64 / 2.0) * lu)
}

/// Type `text` into the focused field through the LIVE keyboard state machine (the same
/// `press(token, field)` a cap tap runs).
fn type_text(s: &mut Session, text: &str) {
    let i = s.host.osk.target.expect("a focused field");
    for ch in text.chars() {
        let tok = ch.to_string();
        let mut f = s.host.fields[i].clone();
        s.host.osk.press(&tok, &mut f, 1_000);
        s.host.fields[i] = f;
    }
    s.rebuild(&mut replay());
}

/// The recorded write requests, in order, as `(path, body)`.
fn writes(stub: &Stub) -> Vec<(String, String)> {
    stub.reqs().into_iter().filter(|r| r.method == "POST").map(|r| (r.path, r.body)).collect()
}

fn add_body_ok(body: &str, title: &str) -> bool { body == json!({"title": title}).to_string() }

// ---- the gate -------------------------------------------------------------------------------

#[test]
fn todo_app_lifecycle_matches_1_5_26() {
    let stub = Stub::start(&[("t1", "Water the ferns"), ("t2", "Label the seed trays")]);
    let mut rp = replay();
    let mut s = Session::open("todo", Some(stub.port), VP, "balanced", "basic", &mut rp).expect("the To Do app opens");
    // FX40: the surface paints its loading state first; the lane's answer lands on the next frame.
    settle(&mut s, &mut rp);
    // Open: status → active list → tasks, painted inside the shell's body port.
    assert_eq!(s.lists.visible(), vec![("Water the ferns".into(), false), ("Label the seed trays".into(), false)]);
    assert!(has(&s.items, "button.lists-add[0]"), "the toolbar is painted");
    assert!(has(&s.items, "article.task-row[0]") && has(&s.items, "article.task-row[1]"));
    assert!(has(&s.items, "div.task-meta[1]~t0"), "each row carries taskState()");
    assert_eq!(s.lists.st.status_line, "To Do · Saved locally on this dashboard");

    // Add through the on-screen keyboard: tap `Add To Do Item`, type, tap the submit cap.
    let (ax, ay) = centre(&s.items, "button.lists-add[0]");
    assert_eq!(s.tap(ax, ay, 1_000, &mut rp), TapOut::Edited);
    assert!(s.host.osk.is_open(), "the compose input focused and the keyboard came up");
    assert!(!has(&s.items, "button.lists-add[0]"), "compose-open hides the toolbar (lists.css:26)");
    assert!(has(&s.items, "section.lists-prompt[0]"));
    type_text(&mut s, "Sharpen the plane blade");
    let (kx, ky) = submit_key(&s);
    assert_eq!(s.tap(kx, ky, 1_200, &mut rp), TapOut::Submitted);
    settle(&mut s, &mut rp); // the POST left on the lane; its cache is what paints the new row
    assert_eq!(writes(&stub).last().map(|(p, b)| (p.as_str(), b.as_str())), Some(("/api/todo/lists/local-todo/tasks", json!({"title": "Sharpen the plane blade"}).to_string().as_str())));
    assert!(s.lists.visible().iter().any(|(t, _)| t == "Sharpen the plane blade"), "the new row appeared");
    assert!(!s.host.osk.is_open(), "submit closed the keyboard");

    // Check it off: the tap QUEUES `{status:"completed"}` and the 80 ms batch sends it as ONE
    // `POST …/tasks/batch` — 1.5.26's route for every checkbox tap (`lists-core.js:156-199`).
    let queued = writes(&stub).len();
    let (cx, cy) = centre(&s.items, "article.task-row[1]>button.task-check[0]");
    s.tap(cx, cy, 2_000, &mut rp);
    assert_eq!(writes(&stub).len(), queued, "nothing leaves before the 80 ms timer");
    s.tick(2_080, &mut rp);
    settle(&mut s, &mut rp); // the batch's one POST went out on the lane; adopt its cache
    let (p, b) = writes(&stub).last().cloned().unwrap();
    assert_eq!((p.as_str(), b.as_str()), ("/api/todo/lists/local-todo/tasks/batch", r#"{"patches":[{"id":"t2","patch":{"status":"completed"}}]}"#));
    assert_eq!(s.lists.visible(), vec![("Water the ferns".into(), false), ("Sharpen the plane blade".into(), false)], "completed rows hide by default");
    // ... and `Show completed` brings it back, struck through.
    let (tx, ty) = centre(&s.items, "button.lists-toggle[1]");
    s.tap(tx, ty, 2_100, &mut rp);
    assert!(has(&s.items, "div.task-title.completed[0]~t0"), "the completed row paints a struck title");

    // Edit: the compose card opens with the task's own title and patches `{title}`.
    let (ex, ey) = centre(&s.items, "article.task-row[0]>div.task-actions[0]>button[0]");
    s.tap(ex, ey, 3_000, &mut rp);
    assert_eq!(s.host.fields[0].value(), "Water the ferns", "the edit prompt seeds the current title");
    type_text(&mut s, "!");
    let (kx, ky) = submit_key(&s);
    s.tap(kx, ky, 3_100, &mut rp);
    settle(&mut s, &mut rp);
    let (p, b) = writes(&stub).last().cloned().unwrap();
    assert_eq!((p.as_str(), b.as_str()), ("/api/todo/lists/local-todo/tasks/t1", json!({"title": "Water the ferns!"}).to_string().as_str()));

    // Delete: `Remove` asks first (the confirmation card), then posts `{}`.
    let before = writes(&stub).len();
    let (rx, ry) = centre(&s.items, "article.task-row[0]>div.task-actions[0]>button[1]");
    s.tap(rx, ry, 4_000, &mut rp);
    assert!(has(&s.items, "button.lists-prompt-delete[1]"), "Remove opens the confirmation");
    // `confirmListsAction` is a MODAL (`div.lists-modal-backdrop` + `section.lists-prompt.lists-confirm`),
    // not an inline card: its label is a `div`, and the body behind it keeps its rows (`lists.css:47`).
    assert!(has(&s.items, "div.lists-modal-backdrop[0]"), "the confirmation paints the backdrop");
    assert!(has(&s.items, "div.lists-prompt-label[0]~t0"), "confirmListsAction's title run is painted");
    assert!(!has(&s.items, "button.lists-add[0]"), "compose-open hides the toolbar");
    assert!(has(&s.items, "article.task-row[0]"), "the rows stay painted behind the modal");
    let (dx, dy) = centre(&s.items, "button.lists-prompt-delete[1]");
    s.tap(dx, dy, 4_100, &mut rp);
    settle(&mut s, &mut rp);
    let new: Vec<(String, String)> = writes(&stub).into_iter().skip(before).collect();
    assert_eq!(new, vec![("/api/todo/lists/local-todo/tasks/t1/delete".to_string(), "{}".to_string())]);
    assert!(!s.lists.visible().iter().any(|(t, _)| t == "Water the ferns!"), "the row is gone");

    // Every write in this run was a public POST (the stub answers 401 to a token).
    assert!(stub.writes() >= 4, "the stub really mutated ({} writes)", stub.writes());
}

#[test]
fn opens_from_the_launcher_tile_and_dismisses_outside() {
    let stub = Stub::start(&[("t1", "Sort the recycling")]);
    let mut rp = replay();
    let mut slot = OverlaySlot::new();
    let base = dashgo_kiosk::render::Scene::from_json(&serde_json::json!({"bodyBg": "rgb(10,10,13)", "items": []}));
    let data = dashgo_kiosk::data::DashboardData::default();
    assert!(surfaces::open(&mut slot, &data, VP, &mut rp), "the launcher opens");
    // Tile 2 is `todo` (`apps::APPS` order: chalkboard, radar, todo, …).
    let (tx, ty) = centre(slot.active().unwrap().items(), "button.app-launcher-tile[2]");
    let mut app: Option<Session> = None;
    assert!(surfaces::tap_app(&mut slot, tx, ty, &dashgo_kiosk::time::tz::Zone::load_default(), None, &base, VP, "balanced", "basic", true, &mut rp, &mut app, Some(stub.port), 1_000));
    settle_app(&mut app, &mut rp);
    let s = app.as_ref().expect("tapping To Do mounts the live app");
    assert_eq!(s.lists.visible(), vec![("Sort the recycling".into(), false)], "the app loaded its list through the tile tap");
    assert!(has(&s.items, "article.task-row[0]"));
    // A press OUTSIDE the panel is the slot's dismiss and drops the session with the surface.
    surfaces::tap_app(&mut slot, 4.0, 4.0, &dashgo_kiosk::time::tz::Zone::load_default(), None, &base, VP, "balanced", "basic", true, &mut rp, &mut app, Some(stub.port), 1_100);
    assert!(app.is_none() && !slot.is_open(), "an outside press closes the app");
    let _ = apps::by_id("todo");
}

#[test]
fn sse_burst_refetches_only_when_the_list_changed() {
    let stub = Stub::start(&[("t1", "Water the ferns")]);
    let mut rp = replay();
    let mut s = Session::open("todo", Some(stub.port), VP, "balanced", "basic", &mut rp).unwrap();
    settle(&mut s, &mut rp);
    let mut slot = OverlaySlot::new();
    slot.open(s.overlay());
    let mut app = Some(s);
    let builds = app.as_ref().unwrap().builds;
    // 1.5.26's `todo` event → `scheduleStreamRefresh` → `loadTasks` (`lists-actions.js:258-270`):
    // the frame loop calls exactly this from its dock-refetch branch. FX40: the reload runs on the
    // lane, so the burst itself paints nothing — the adopted answer does.
    app_route::refresh_open(&mut slot, &mut app, &mut rp);
    settle_app(&mut app, &mut rp);
    assert_eq!(app.as_ref().unwrap().builds, builds, "an unchanged list is not repainted");
    stub.push_remote("Clean the bird feeder");
    app_route::refresh_open(&mut slot, &mut app, &mut rp);
    settle_slot(&mut app, &mut slot, &mut rp);
    let s = app.as_ref().unwrap();
    assert!(s.builds > builds, "a changed list repaints");
    assert!(s.lists.visible().iter().any(|(t, _)| t == "Clean the bird feeder"), "the SSE row arrived");
    assert!(has(slot.active().unwrap().items(), "article.task-row[1]"), "and the open surface shows it");
}

#[test]
fn empty_list_paints_the_no_items_card() {
    let stub = Stub::start(&[]);
    let mut rp = replay();
    let mut s = Session::open("todo", Some(stub.port), VP, "balanced", "basic", &mut rp).unwrap();
    settle(&mut s, &mut rp);
    assert!(has(&s.items, "div.lists-empty[2]"));
    assert!(has(&s.items, "div.lists-empty[2]~t0"), "the empty card's own text run");
    assert!(!has(&s.items, "article.task-row[0]"));
}

// ---- mutations: the gate must fail when the contract is broken -------------------------------

#[test]
fn mutation_wrong_body_is_caught() {
    let stub = Stub::start(&[("t1", "Water the ferns")]);
    let mut rp = replay();
    let mut s = Session::open("todo", Some(stub.port), VP, "balanced", "basic", &mut rp).unwrap();
    let (ax, ay) = centre(&s.items, "button.lists-add[0]");
    s.tap(ax, ay, 1_000, &mut rp);
    type_text(&mut s, "Oil the hinge");
    let (kx, ky) = submit_key(&s);
    s.tap(kx, ky, 1_100, &mut rp);
    settle(&mut s, &mut rp);
    let (_, body) = writes(&stub).last().cloned().unwrap();
    assert!(add_body_ok(&body, "Oil the hinge"), "the real body matches: {body}");
    // Mutation: one extra key (`status`) is a DIFFERENT contract — the helper must reject it.
    let wrong = json!({"title": "Oil the hinge", "status": "notStarted"}).to_string();
    assert!(!add_body_ok(&wrong, "Oil the hinge"), "the gate helper rejects an extra field");
    assert!(!add_body_ok(&body, "Oil the hIngE"), "and a different title");
}

#[test]
fn mutation_no_refetch_on_sse_is_caught() {
    let stub = Stub::start(&[("t1", "Water the ferns")]);
    let mut rp = replay();
    let mut s = Session::open("todo", Some(stub.port), VP, "balanced", "basic", &mut rp).unwrap();
    settle(&mut s, &mut rp);
    let mut slot = OverlaySlot::new();
    slot.open(s.overlay());
    let mut app = Some(s);
    let builds = app.as_ref().unwrap().builds;
    // A "refresh" that never refetches leaves the build count alone...
    let unchanged = !app_route::refresh_open(&mut slot, &mut app, &mut rp);
    settle_app(&mut app, &mut rp);
    assert!(unchanged && app.as_ref().unwrap().builds == builds);
    // ... and the mutation (a list that DID change but is not refetched) is what the SSE test's
    // second half proves: after a real change the count must move.
    stub.push_remote("Wipe the sill");
    let _ = app_route::refresh_open(&mut slot, &mut app, &mut rp);
    settle_app(&mut app, &mut rp);
    assert!(app.as_ref().unwrap().builds > builds, "a changed list MUST repaint — this is the mutation the SSE test guards");
}
