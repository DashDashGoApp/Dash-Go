//! FX40 gate — opening the To Do app against a SLOW server, through the real loop (`kiosk::run`).
//!
//! 1.5.26's `openListsApp` renders the panel first and then fills it in (`refreshStatus()` →
//! `loadTasks()`, `lists-actions.js:315-330`). The native port used to make both GETs ON the press,
//! so the surface only appeared once the second answer arrived. Now the press paints 1.5.26's own
//! loading state (`<title> · Loading…`) at once and the two GETs run on the request lane:
//!
//! * the loop PRESENTS a frame while the stub is still holding the status answer;
//! * the session adopts that answer on a later frame and the tasks GET goes out — which is the proof
//!   the loop never blocked on either request;
//! * `Session::open` returns immediately (measured), and the row appears only once the cache lands.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use dashgo_kiosk::data::todo_dock_ui::DockUi;
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{app_route::Session, Host, LiveScene, Loader, RunOpts, SceneSource, run};
use dashgo_kiosk::render::{load_faces, Scene};
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};
use tiny_skia::Pixmap;

const VP: (u32, u32) = (1920, 1080);
const VP_F: (f64, f64) = (1920.0, 1080.0);

// ---- the slow synthetic control server ----------------------------------------------------------

struct Stub {
    port: u16,
    status_reads: Arc<AtomicUsize>,
    tasks_reads: Arc<AtomicUsize>,
    /// A request is in hand and its answer is being HELD.
    got: Arc<AtomicBool>,
    /// Set from the host's `present`: a frame has been presented, answers may go out.
    release: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    fn start(hold_ms: u64) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").expect("loopback listener");
        let port = listener.local_addr().unwrap().port();
        let (s, t) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (got, release) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let stop = Arc::new(AtomicBool::new(false));
        {
            let (s2, t2, g2, r2, st2) = (s.clone(), t.clone(), got.clone(), release.clone(), stop.clone());
            thread::spawn(move || {
                for conn in listener.incoming() {
                    if st2.load(Ordering::SeqCst) {
                        break;
                    }
                    if let Ok(c) = conn {
                        handle(c, &s2, &t2, &g2, &r2, hold_ms);
                    }
                }
            });
        }
        Stub { port, status_reads: s, tasks_reads: t, got, release, stop }
    }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::SeqCst); }
}

fn handle(mut c: TcpStream, s: &Arc<AtomicUsize>, t: &Arc<AtomicUsize>, got: &Arc<AtomicBool>, release: &Arc<AtomicBool>, hold_ms: u64) {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let Ok(n) = c.read(&mut buf) else { return };
        if n == 0 {
            return;
        }
        raw.extend_from_slice(&buf[..n]);
        let Some(p) = raw.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
        let head = String::from_utf8_lossy(&raw[..p]).to_string();
        let path = head.lines().next().unwrap_or("").split(' ').nth(1).unwrap_or("").to_string();
        if path.starts_with("/api/oauth-display") {
            let _ = c.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            return;
        }
        // A slow control server: the answer waits for a presented frame (hold_ms is the safety net).
        got.store(true, Ordering::SeqCst);
        let until = Instant::now() + Duration::from_millis(hold_ms);
        while !release.load(Ordering::SeqCst) && Instant::now() < until {
            thread::sleep(Duration::from_millis(1));
        }
        let body = match path.as_str() {
            "/api/todo/status" => {
                s.fetch_add(1, Ordering::SeqCst);
                json!({
                    "map": { "todo": "local-todo", "grocery": "local-grocery" },
                    "lists": [{ "id": "local-todo", "displayName": "To Do", "origin": "local" }],
                    "syncActive": false, "people": []
                }).to_string()
            }
            p if p.starts_with("/api/todo/lists/local-todo/tasks") => {
                t.fetch_add(1, Ordering::SeqCst);
                json!({ "listId": "local-todo", "displayName": "To Do", "lastError": "",
                    "tasks": [{ "id": "t1", "title": "Water the ferns", "status": "notStarted" }] }).to_string()
            }
            _ => "{}".to_string(),
        };
        let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        let _ = c.write_all(resp.as_bytes());
        return;
    }
}

// ---- the fake host ------------------------------------------------------------------------------

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    presented: usize,
    /// Presents that happened while the stub was still holding an answer.
    early: usize,
    released: bool,
    got: Arc<AtomicBool>,
    release: Arc<AtomicBool>,
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        let step = limit.min(self.t.saturating_add(40));
        let due = self.queue.first().map_or(u64::MAX, |(t, _)| *t);
        if due > step {
            thread::sleep(Duration::from_millis(1));
            self.t = step;
            return Vec::new();
        }
        self.t = self.t.max(due.min(limit));
        let mut out = Vec::new();
        while self.queue.first().is_some_and(|(t, _)| *t <= self.t && *t <= limit) {
            out.push(self.queue.remove(0).1);
        }
        out
    }

    fn present(&mut self, _pm: &Pixmap, rects: &[[i32; 4]]) {
        if rects.is_empty() {
            return;
        }
        self.presented += 1;
        if !self.released {
            self.early += 1;
        }
        // The first frame presented while a request is held is the app's own paint: let it out.
        if !self.released && self.got.load(Ordering::SeqCst) {
            self.released = true;
            self.release.store(true, Ordering::SeqCst);
        }
    }
}

struct Rec {
    live: LiveScene,
    seen: usize,
}

impl SceneSource for Rec {
    fn build(&mut self, data: &DashboardData, epoch_ms: i64) -> (Scene, f64) {
        self.seen += 1;
        self.live.build(data, epoch_ms)
    }
    fn styles(&self) -> Option<&StyleTable> { self.live.styles() }
}

// ---- helpers ------------------------------------------------------------------------------------

fn fix(rel: &str) -> std::path::PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json_at(rel: &str) -> Value { serde_json::from_slice(&std::fs::read(fix(rel)).unwrap()).unwrap() }

fn live() -> Option<LiveScene> {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return None;
    }
    Some(LiveScene::load(VP, &fix("")).expect("live scene source"))
}

/// The dock summary this test drives: ONE slot on the `todo` app, so a press on its row resolves to
/// `openListsApp("todo")` (`dashboardListsDockOpenFullList`, `lists-dock.js:217-222`).
fn data() -> DashboardData {
    let mut d = DashboardData::default();
    d.settings.raw = json!({ "timezone": "America/Chicago", "clock24": true, "todo": { "dashboardDock": true } });
    d.settings.profile = "lite".into();
    d.todo_dock.raw = json!({
        "totalOpenCount": 1,
        "slots": [{ "slot": "todo", "listId": "local-todo", "title": "To Do", "openCount": 1,
                    "items": [{ "id": "t1", "title": "Water the ferns", "status": "notStarted" }] }]
    });
    d.dock_ui = DockUi { expanded: true, slot: "todo".into() };
    d
}

fn centre(items: &[Arc<dashgo_kiosk::render::Item>], suffix: &str) -> (f64, f64) {
    let want = format!(">{suffix}");
    let it = items.iter().find(|i| i.owner.as_deref().is_some_and(|o| o.ends_with(&want)) && i.bbox[2] > i.bbox[0]);
    let it = it.unwrap_or_else(|| panic!("no painted item ending with {want}"));
    let [x0, y0, x1, y1] = it.bbox;
    ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0)
}

fn ptr(kind: &str, x: f64, y: f64, t: u64) -> InputEvent {
    match kind {
        "down" => InputEvent::PointerDown { button: 1, x, y, t_ms: t },
        _ => InputEvent::PointerUp { button: 1, x, y, t_ms: t },
    }
}

// ---- the gate -----------------------------------------------------------------------------------

/// A dock task ROW opens `openListsApp(slot)` (`lists-dock.js:217-222`). The surface must paint while
/// the server is still silent, and the app must finish loading without ever having blocked the loop.
#[test]
fn the_app_paints_and_keeps_loading_while_the_server_is_slow() {
    let Some(src_live) = live() else { return };
    let stub = Stub::start(5_000);
    let d = data();
    let (px, py) = {
        let mut probe = LiveScene::load(VP, &fix("")).expect("probe source");
        let (scene, _) = probe.build(&d, 1_781_050_400_000);
        centre(&scene.items, "article.listsdock-task[0]>button.listsdock-task-title[1]>span.listsdock-task-title-label[0]~t0")
    };
    let queue = vec![(600, ptr("down", px, py, 600)), (680, ptr("up", px, py, 680))];
    let mut host = FakeHost { t: 0, queue, presented: 0, early: 0, released: false, got: stub.got.clone(), release: stub.release.clone() };
    let mut src = Rec { live: src_live, seen: 0 };
    let payload = data();
    let loader: Loader = std::sync::Arc::new(move || payload.clone());
    let opts = RunOpts { port: Some(stub.port), seconds: Some(12_000), scene: None, png: None, messages: None };
    let sum = run(&mut host, &opts, &mut src, Some(loader));

    assert!(stub.status_reads.load(Ordering::SeqCst) >= 1, "the open asked /api/todo/status on the lane");
    assert!(host.early > 0, "a frame was PRESENTED while the server still held the answer");
    assert!(
        stub.tasks_reads.load(Ordering::SeqCst) >= 1,
        "the loop adopted the status answer and asked for the list's tasks (it never blocked)"
    );
    assert!(sum.frames > 0, "the loop really ran");
}

/// The same open, measured directly: `Session::open` returns at once (the loading state is what it
/// paints) and the rows only appear when the cache lands.
#[test]
fn opening_paints_the_loading_state_before_the_answer() {
    let Some(_probe) = live() else { return };
    let stub = Stub::start(300);
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = dashgo_kiosk::render::Replay::new(load_faces(&dir));
    let t0 = Instant::now();
    let mut s = Session::open("todo", Some(stub.port), VP_F, "lite", "basic", &mut rp).expect("the app opens");
    let open_ms = t0.elapsed().as_millis();
    assert!(open_ms < 150, "opening must not wait for the server (took {open_ms} ms)");
    assert_eq!(s.lists.st.status_line, "To Do · Loading…", "1.5.26's own first paint");
    assert!(s.lists.visible().is_empty(), "no rows before the answer");
    assert!(s.lists.busy(), "the load is out on the lane");
    assert!(s.settle_lanes(&mut rp, 5_000), "the answer repaints the panel");
    assert!(s.lists.visible().iter().any(|(t, _)| t == "Water the ferns"), "the row arrived");
    assert_eq!(stub.status_reads.load(Ordering::SeqCst), 1, "ONE status read");
    assert_eq!(stub.tasks_reads.load(Ordering::SeqCst), 1, "ONE tasks read");
}
