//! F13 gate — the GROCERY app (`openListsApp("grocery")`) and the people layer end to end against a
//! LOOPBACK STUB of the Go todo routes: open it from its launcher tile, add a Quick add chip, add a
//! task through the on-screen keyboard, clear the completed snapshot, pin/hide/restore a Quick add
//! item, assign a person, and refresh on the SSE burst.
//!
//! The stub coins the exact request bodies compared here, so a wire regression fails: `{title}` for a
//! task add (`lists-actions.js:231`), `{action,key,pinned}` for a Quick add pin
//! (`lists-grocery.js:66-70`), `{action:"hide",key}` (`:80`), `{listId,taskIds}` for
//! `/lists/clear-completed` (`lists-actions.js:186`), `{personId}` for `/tasks/<id>/assignment`
//! (`lists-people.js:96`), and `{action:"add",title}` for the manager's own add.
//!
//! Mutations: a Quick add body with an extra field must fail the body check, and a body MISSING the
//! `pinned` field (the one field the action cannot infer) must be caught too.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::osk_host::TapOut;
use dashgo_kiosk::render::{load_faces, Replay};
use serde_json::{json, Value};

const VP: (f64, f64) = (1920.0, 1080.0);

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
    memory: Vec<Value>,
    next_id: u32,
    writes: u32,
}

impl Stub {
    fn start() -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let state = Arc::new(Mutex::new(State {
            tasks: vec![
                json!({"id": "g1", "title": "Porridge oats", "status": "notStarted"}),
                json!({"id": "g2", "title": "Tinned pears", "status": "notStarted",
                       "dashgoAssignment": {"personId": "p1", "personNameSnapshot": "Ada Sample"}}),
                json!({"id": "g3", "title": "Dish soap", "status": "completed"}),
            ],
            memory: vec![
                json!({"key": "porridge oats", "title": "Porridge oats", "uses": 3, "pinned": true}),
                json!({"key": "tinned pears", "title": "Tinned pears", "uses": 1}),
                json!({"key": "fennel seed", "title": "Fennel seed", "uses": 0, "hidden": true}),
            ],
            next_id: 9,
            writes: 0,
        }));
        let reqs = Arc::new(Mutex::new(Vec::new()));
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

    fn reqs(&self) -> Vec<Req> { self.reqs.lock().unwrap().clone() }
    fn writes(&self) -> u32 { self.state.lock().unwrap().writes }

    /// The household changed elsewhere (the SSE case).
    fn push_remote(&self, title: &str) {
        let mut s = self.state.lock().unwrap();
        let id = format!("g{}", s.next_id);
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
            return Some(Req {
                method: line.next().unwrap_or("").to_string(),
                path: line.next().unwrap_or("").to_string(),
                headers: head.clone(),
                body,
            });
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
    json!({"version": 1, "listId": "local-grocery", "displayName": "Grocery", "tasks": s.tasks})
}

fn status_payload(s: &State) -> Value {
    json!({
        "map": {"todo": "local-todo", "grocery": "local-grocery"},
        "lists": [{"id": "local-todo", "displayName": "To Do", "origin": "local"},
                  {"id": "local-grocery", "displayName": "Grocery", "origin": "local"}],
        "syncActive": false,
        "people": [{"id": "p1", "name": "Ada Sample", "state": "active"},
                   {"id": "p2", "name": "Robin Sample", "state": "active"}],
        "groceryMemory": s.memory,
    })
}

fn route(req: &Req, state: &Arc<Mutex<State>>) -> (u16, String) {
    // Todo task routes are PUBLIC in 1.5.26: a token on any of them is a behaviour change.
    if req.headers.to_ascii_lowercase().contains("x-dashboard-token") {
        return (401, json!({"error": "locked"}).to_string());
    }
    let path = req.path.as_str();
    if req.method == "GET" && path == "/api/todo/status" {
        let s = state.lock().unwrap();
        return (200, status_payload(&s).to_string());
    }
    let mut s = state.lock().unwrap();
    if req.method == "GET" && path == "/api/todo/lists/local-grocery/tasks" {
        return (200, cache(&s).to_string());
    }
    if req.method == "POST" && path == "/api/todo/lists/local-grocery/tasks" {
        let v: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
        let id = format!("g{}", s.next_id);
        s.next_id += 1;
        s.tasks.push(json!({"id": id, "title": v["title"].as_str().unwrap_or(""), "status": "notStarted"}));
        // 1.5.26 learns a completed grocery item into the Quick add catalog; the add path answers
        // with the plain cache, so nothing else moves here.
        s.writes += 1;
        return (200, cache(&s).to_string());
    }
    if req.method == "POST" && path == "/api/todo/grocery-memory" {
        let v: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
        let action = v["action"].as_str().unwrap_or("");
        let key = v["key"].as_str().unwrap_or("");
        match action {
            "add" => {
                let title = v["title"].as_str().unwrap_or("");
                s.memory.push(json!({"key": title.to_lowercase(), "title": title, "uses": 0}));
            }
            "edit" => {
                if let Some(it) = s.memory.iter_mut().find(|i| i["key"] == json!(key)) {
                    it["title"] = v["title"].clone();
                }
            }
            "pin" => {
                if let Some(it) = s.memory.iter_mut().find(|i| i["key"] == json!(key)) {
                    it["pinned"] = v["pinned"].clone();
                }
            }
            "hide" => {
                if let Some(it) = s.memory.iter_mut().find(|i| i["key"] == json!(key)) {
                    it["hidden"] = json!(true);
                }
            }
            "restore" => {
                if let Some(it) = s.memory.iter_mut().find(|i| i["key"] == json!(key)) {
                    it["hidden"] = json!(false);
                }
            }
            "delete" => s.memory.retain(|i| i["key"] != json!(key)),
            _ => return (400, json!({"error": "unknown quick add action"}).to_string()),
        }
        s.writes += 1;
        return (200, json!({"ok": true, "groceryMemory": s.memory}).to_string());
    }
    if req.method == "POST" && path == "/api/todo/lists/clear-completed" {
        let v: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
        let ids: Vec<String> = v["taskIds"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect();
        if v["listId"].as_str() != Some("local-grocery") {
            return (400, json!({"error": "listId required"}).to_string());
        }
        let before = s.tasks.len();
        s.tasks.retain(|t| !ids.iter().any(|i| t["id"].as_str() == Some(i.as_str())));
        let cleared = before - s.tasks.len();
        s.writes += 1;
        return (200, json!({"ok": true, "cleared": cleared, "cache": cache(&s), "groceryMemory": s.memory}).to_string());
    }
    if req.method == "POST" && path.starts_with("/api/todo/lists/local-grocery/tasks/") {
        let rest = &path["/api/todo/lists/local-grocery/tasks/".len()..];
        let v: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
        if let Some(id) = rest.strip_suffix("/assignment") {
            if let Some(t) = s.tasks.iter_mut().find(|t| t["id"].as_str() == Some(id)) {
                let pid = v["personId"].as_str().unwrap_or("");
                if pid.is_empty() {
                    t.as_object_mut().unwrap().remove("dashgoAssignment");
                } else {
                    let name = match pid {
                        "p1" => "Ada Sample",
                        "p2" => "Robin Sample",
                        _ => "Sample Person",
                    };
                    t["dashgoAssignment"] = json!({"personId": pid, "personNameSnapshot": name});
                }
            }
            s.writes += 1;
            return (200, cache(&s).to_string());
        }
        if let Some(t) = s.tasks.iter_mut().find(|t| t["id"].as_str() == Some(rest)) {
            if let Some(st) = v["status"].as_str() {
                t["status"] = json!(st);
            }
        }
        s.writes += 1;
        return (200, cache(&s).to_string());
    }
    (404, json!({"error": "unknown todo endpoint"}).to_string())
}

// ---- helpers --------------------------------------------------------------------------------

fn centre(items: &[std::sync::Arc<dashgo_kiosk::render::Item>], suffix: &str) -> (f64, f64) {
    let want = format!(">{suffix}");
    let it = items
        .iter()
        .find(|i| i.owner.as_deref().is_some_and(|o| o.ends_with(&want)))
        .unwrap_or_else(|| panic!("no painted item ending with {want}"));
    let [x0, y0, x1, y1] = it.bbox;
    ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0)
}

fn has(items: &[std::sync::Arc<dashgo_kiosk::render::Item>], suffix: &str) -> bool {
    let want = format!(">{suffix}");
    items.iter().any(|i| i.owner.as_deref().is_some_and(|o| o.ends_with(&want)))
}

fn submit_key(s: &Session) -> (f64, f64) {
    let g = s.host.geom.as_ref().expect("the keyboard is up");
    let k = g.rows.iter().flat_map(|r| r.keys.iter()).find(|k| k.cls.split_whitespace().any(|c| c == "osksubmit")).expect("a submit cap");
    let lu = 1.0 / 64.0;
    ((k.rect.x as f64 + k.rect.w as f64 / 2.0) * lu, (k.rect.y as f64 + k.rect.h as f64 / 2.0) * lu)
}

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

fn writes(stub: &Stub) -> Vec<(String, String)> {
    stub.reqs().into_iter().filter(|r| r.method == "POST").map(|r| (r.path, r.body)).collect()
}

fn body_is(body: &str, want: Value) -> bool { body == want.to_string() }

// ---- the gate -------------------------------------------------------------------------------

/// FX40: the list load and every list write run on the app's request lane, so a test that asserts
/// what the SERVER's answer paints has to let the loop's own adoption happen once (the frame step
/// does exactly this every frame via `Session::tick`).
fn settle(s: &mut Session, rp: &mut Replay) { s.settle_lanes(rp, 5_000); }

#[test]
fn grocery_app_matches_1_5_26() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = Session::open("grocery", Some(stub.port), VP, "balanced", "basic", &mut rp).expect("the Grocery app opens");
    settle(&mut s, &mut rp);
    // Open: the grocery slot's list, its Quick add chips, the responsibility filters and the
    // `Clear completed (1)` button (`lists-core.js:245-251`).
    assert_eq!(s.lists.st.title, "Grocery");
    assert_eq!(s.lists.visible(), vec![("Porridge oats".into(), false), ("Tinned pears".into(), false)]);
    assert!(has(&s.items, "button.grocery-quick-manage[0]"), "Quick add paints its Manage pill");
    assert!(has(&s.items, "button.lists-clear-completed[2]"), "grocery paints Clear completed");
    assert!(has(&s.items, "button.lists-person-filter[1]"), "both slots paint the responsibility row");
    assert!(has(&s.items, "button.task-person.assigned[0]"), "an assigned row carries its chip");

    // Quick add: the chip's title IS the add body — one POST, `{title}` only.
    let (qx, qy) = centre(&s.items, "div.grocery-quick-grid[1]>button[0]");
    s.tap(qx, qy, 1_000, &mut rp);
    let (p, b) = writes(&stub).last().cloned().unwrap();
    assert_eq!(p, "/api/todo/lists/local-grocery/tasks");
    assert!(body_is(&b, json!({"title": "Porridge oats"})), "quick add body was {b}");

    // Add through the on-screen keyboard.
    let (ax, ay) = centre(&s.items, "button.lists-add[0]");
    s.tap(ax, ay, 2_000, &mut rp);
    assert!(s.host.osk.is_open(), "the compose input raised the keyboard");
    assert!(!has(&s.items, "button.lists-add[0]"), "compose-open hides the toolbar");
    type_text(&mut s, "Oat milk");
    let (kx, ky) = submit_key(&s);
    assert_eq!(s.tap(kx, ky, 2_100, &mut rp), TapOut::Submitted);
    settle(&mut s, &mut rp); // FX40: the add leaves on the lane; its cache paints the new row
    let (p, b) = writes(&stub).last().cloned().unwrap();
    assert_eq!(p, "/api/todo/lists/local-grocery/tasks");
    assert!(body_is(&b, json!({"title": "Oat milk"})), "add body was {b}");
    assert!(s.lists.visible().iter().any(|(t, _)| t == "Oat milk"));

    // Clear completed: the confirmation is a PANEL MODAL, and its body is the id SNAPSHOT.
    let (cx, cy) = centre(&s.items, "button.lists-clear-completed[2]");
    s.tap(cx, cy, 3_000, &mut rp);
    assert!(has(&s.items, "div.lists-modal-backdrop[0]"), "Clear completed is a modal");
    assert_eq!(s.lists.st.prompt.as_ref().map(|p| p.ids.clone()), Some(vec!["g3".to_string()]));
    let (dx, dy) = centre(&s.items, "button.lists-prompt-delete[1]");
    s.tap(dx, dy, 3_100, &mut rp);
    let (p, b) = writes(&stub).last().cloned().unwrap();
    assert_eq!(p, "/api/todo/lists/clear-completed");
    assert!(body_is(&b, json!({"listId": "local-grocery", "taskIds": ["g3"]})), "clear body was {b}");
    assert_eq!(s.lists.st.status_line, "Cleared 1 completed Grocery item.");

    // Responsibility: tap an existing chip, pick another person, and the write is `{personId}`.
    let (px, py) = centre(&s.items, "article.task-row[1]>div.task-actions[0]>button.task-person.assigned[0]");
    s.tap(px, py, 4_000, &mut rp);
    assert!(has(&s.items, "section.lists-prompt.lists-person-picker.lists-modal[0]"), "the picker is a modal");
    let before = writes(&stub).len();
    let (ux, uy) = centre(&s.items, "button.lists-person-choice[p2]");
    s.tap(ux, uy, 4_200, &mut rp);
    let new: Vec<(String, String)> = writes(&stub).into_iter().skip(before).collect();
    assert_eq!(new.len(), 1, "exactly one assignment request");
    assert_eq!(new[0].0, "/api/todo/lists/local-grocery/tasks/g2/assignment");
    assert!(body_is(&new[0].1, json!({"personId": "p2"})), "assignment body was {}", new[0].1);
    assert_eq!(s.lists.st.status_line, "Grocery · Responsibility saved locally.");

    // Re-picking the CURRENT assignment is a no-op (`if(String(personId)===assignedID(task))return;`,
    // lists-people.js:90): the picker closes and nothing is posted.
    let (px2, py2) = centre(&s.items, "article.task-row[1]>div.task-actions[0]>button.task-person.assigned[0]");
    s.tap(px2, py2, 5_000, &mut rp);
    let before2 = writes(&stub).len();
    let (ux2, uy2) = centre(&s.items, "button.lists-person-choice[p2]");
    s.tap(ux2, uy2, 5_100, &mut rp);
    assert_eq!(writes(&stub).len(), before2, "an unchanged assignment posts nothing");
    assert!(!has(&s.items, "div.lists-modal-backdrop[0]"), "the picker closed");

    // Every write in this run was a public POST (the stub answers 401 to a token).
    assert!(stub.writes() >= 4, "the stub really mutated ({} writes)", stub.writes());
}

#[test]
fn grocery_manager_pin_hide_restore_bodies() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = Session::open("grocery", Some(stub.port), VP, "balanced", "basic", &mut rp).expect("the Grocery app opens");
    settle(&mut s, &mut rp);
    let (mx, my) = centre(&s.items, "button.grocery-quick-manage[0]");
    s.tap(mx, my, 1_000, &mut rp);
    assert_eq!(s.lists.st.title, "Quick add items", "renderManager retitles the shell");
    assert!(has(&s.items, "button.grocery-memory-add[0]") && has(&s.items, "button.grocery-memory-done[1]"), "the manager paints Add item / Done");
    assert!(has(&s.items, "div.grocery-memory-hidden-title[0]~t0"), "hidden suggestions are sectioned");

    // Pin -> `{action:"pin",key,pinned:false}` (the item starts pinned).
    let (px, py) = centre(&s.items, "article.grocery-memory-row[0]>div.grocery-memory-actions[1]>button[1]");
    s.tap(px, py, 2_000, &mut rp);
    let (p, b) = writes(&stub).last().cloned().unwrap();
    assert_eq!(p, "/api/todo/grocery-memory");
    assert!(body_is(&b, json!({"action": "pin", "key": "porridge oats", "pinned": false})), "pin body was {b}");
    assert_eq!(s.lists.st.status_line, "Unpinned \u{201c}Porridge oats\u{201d}.");

    // Hide -> confirm modal -> `{action:"hide",key}`.
    let (hx, hy) = centre(&s.items, "article.grocery-memory-row[0]>div.grocery-memory-actions[1]>button[2]");
    s.tap(hx, hy, 3_000, &mut rp);
    assert_eq!(s.lists.st.prompt.as_ref().map(|p| p.cancel_label.clone()), Some("Keep suggestion".to_string()));
    let (dx, dy) = centre(&s.items, "button.lists-prompt-delete[1]");
    s.tap(dx, dy, 3_100, &mut rp);
    let (p, b) = writes(&stub).last().cloned().unwrap();
    assert_eq!(p, "/api/todo/grocery-memory");
    assert!(body_is(&b, json!({"action": "hide", "key": "porridge oats"})), "hide body was {b}");

    // Restore the hidden one -> `{action:"restore",key}`.
    let (rx, ry) = centre(&s.items, "article.grocery-memory-row.grocery-memory-hidden[2]>div.grocery-memory-actions[1]>button[0]");
    s.tap(rx, ry, 4_000, &mut rp);
    let (p, b) = writes(&stub).last().cloned().unwrap();
    assert_eq!(p, "/api/todo/grocery-memory");
    assert!(body_is(&b, json!({"action": "restore", "key": "fennel seed"})), "restore body was {b}");

    // Done restores the list title.
    let (dx2, dy2) = centre(&s.items, "button.grocery-memory-done[1]");
    s.tap(dx2, dy2, 5_000, &mut rp);
    assert_eq!(s.lists.st.title, "Grocery");
}

#[test]
fn mutation_wrong_or_missing_field_is_caught() {
    // The body helpers the gate uses are EXACT: an extra field and a missing field both fail.
    let want = json!({"action": "pin", "key": "porridge oats", "pinned": false});
    assert!(body_is(&want.to_string(), want.clone()));
    let extra = json!({"action": "pin", "key": "porridge oats", "pinned": false, "uses": 3});
    assert!(!body_is(&extra.to_string(), want.clone()), "an extra field must fail the body check");
    let missing = json!({"action": "pin", "key": "porridge oats"});
    assert!(!body_is(&missing.to_string(), want), "a missing `pinned` must fail the body check");
    // And the real wire body has no extra field: the manager's pin is exactly three keys.
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = Session::open("grocery", Some(stub.port), VP, "balanced", "basic", &mut rp).expect("opens");
    settle(&mut s, &mut rp);
    let (mx, my) = centre(&s.items, "button.grocery-quick-manage[0]");
    s.tap(mx, my, 1_000, &mut rp);
    let (px, py) = centre(&s.items, "article.grocery-memory-row[0]>div.grocery-memory-actions[1]>button[1]");
    s.tap(px, py, 2_000, &mut rp);
    let body = writes(&stub).last().cloned().unwrap().1;
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v.as_object().map(|o| o.len()), Some(3), "pin body keys: {body}");
}

#[test]
fn sse_burst_refetches_the_open_grocery_list() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = Session::open("grocery", Some(stub.port), VP, "balanced", "basic", &mut rp).expect("opens");
    settle(&mut s, &mut rp);
    // An unchanged cache must not bump the rebuild count (`scheduleStreamRefresh` → `loadTasks`).
    // FX40: the burst submits ONE status+tasks read on the lane (1.5.26's port read the status twice
    // here), so the repaint follows the ADOPTED answer, exactly as the frame step sees it.
    let builds = s.builds;
    assert!(!s.lists.refresh(), "the burst itself paints nothing");
    assert!(!s.settle_lanes(&mut rp, 5_000), "an unchanged cache repaints nothing");
    assert_eq!(s.builds, builds);
    stub.push_remote("Fennel seed");
    assert!(!s.lists.refresh(), "the burst itself paints nothing");
    assert!(s.settle_lanes(&mut rp, 5_000), "a changed cache asks for a repaint");
    assert!(s.lists.visible().iter().any(|(t, _)| t == "Fennel seed"));
}
