//! FX44 gate (FX40 follow-up) — a dock check-off's answer is adopted PER FRAME, with no further
//! press.
//!
//! FX40 put the dock's write on `kiosk::req_lane`, but only `Seam::press` drained the lane, so the
//! optimistic tick stayed on the glass until the household happened to press something else: the row
//! showed a status the server had already refused. 1.5.26's `dashboardListsDockPatchTask`
//! (`lists-dock.js:239-263`) awaits its own summary and paints it, with no further input.
//!
//! This test presses ONE check box, releases, and then never touches the screen again. The stub
//! HOLDS its answer until a frame has been presented, so:
//! * the press/release frame is presented while the request is still out (no waiting on the wire);
//! * the answer is then taken by the LOOP (`dock_lane::stats().landed`) and the row goes back to the
//!   status the server holds — with no second press.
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
use dashgo_kiosk::kiosk::{dock_lane, Host, LiveScene, Loader, RunOpts, SceneSource, run};
use dashgo_kiosk::render::Scene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};
use tiny_skia::Pixmap;

const VP: (u32, u32) = (1920, 1080);

// ---- the synthetic control server ---------------------------------------------------------------

struct Stub {
    port: u16,
    writes: Arc<AtomicUsize>,
    got: Arc<AtomicBool>,
    release: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    fn start() -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").expect("loopback listener");
        let port = listener.local_addr().unwrap().port();
        let (writes, got) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let (release, stop) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        {
            let (writes, got, release, stop) = (writes.clone(), got.clone(), release.clone(), stop.clone());
            thread::spawn(move || {
                for conn in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    if let Ok(c) = conn {
                        handle(c, &writes, &got, &release);
                    }
                }
            });
        }
        Stub { port, writes, got, release, stop }
    }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::SeqCst); }
}

fn handle(mut c: TcpStream, writes: &Arc<AtomicUsize>, got: &Arc<AtomicBool>, release: &Arc<AtomicBool>) {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let Ok(n) = c.read(&mut buf) else { return };
        if n == 0 {
            return;
        }
        raw.extend_from_slice(&buf[..n]);
        if let Some(p) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&raw[..p]).to_string();
            let mut line = head.lines().next().unwrap_or("").split(' ');
            let (method, path) = (line.next().unwrap_or("").to_string(), line.next().unwrap_or("").to_string());
            if path.starts_with("/api/oauth-display") {
                let _ = c.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                return;
            }
            let body = if method == "POST" && path.starts_with("/api/todo/lists/") && path.contains("/tasks/") {
                writes.fetch_add(1, Ordering::SeqCst);
                got.store(true, Ordering::SeqCst);
                // HOLD the answer until a frame has been presented (5 s is only a safety net).
                let until = Instant::now() + Duration::from_secs(5);
                while !release.load(Ordering::SeqCst) && Instant::now() < until {
                    thread::sleep(Duration::from_millis(1));
                }
                // The server did NOT take the change: `t2` is still open, so the optimistic tick
                // must be undone — and nothing else will be pressed to trigger that.
                json!({ "listId": "list-home", "displayName": "Home Chores", "lastError": "",
                    "tasks": [
                        { "id": "t2", "title": "Sort the recycling", "status": "notStarted" },
                        { "id": "t1", "title": "Water the plants", "status": "notStarted" },
                        { "id": "t3", "title": "Clean the filter", "status": "completed" }
                    ] }).to_string()
            } else if path.starts_with("/api/todo/stream") {
                // The SSE lane: answer 404 so no dock refetch is ever submitted — this test is about
                // the WRITE lane's adoption, and a debounced refetch would mask it.
                let _ = c.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                return;
            } else {
                "{}".to_string()
            };
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            let _ = c.write_all(resp.as_bytes());
            return;
        }
    }
}

// ---- the fake host ------------------------------------------------------------------------------

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    presented: usize,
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
        if !self.released && self.got.load(Ordering::SeqCst) {
            self.released = true;
            self.release.store(true, Ordering::SeqCst);
        }
    }
}

/// The live scene source, recording what the dock summary said at every build.
struct Rec {
    live: LiveScene,
    seen: Vec<String>,
}

impl SceneSource for Rec {
    fn build(&mut self, data: &DashboardData, epoch_ms: i64) -> (Scene, f64) {
        self.seen.push(status_of(&data.todo_dock.raw));
        self.live.build(data, epoch_ms)
    }

    fn styles(&self) -> Option<&StyleTable> { self.live.styles() }
}

fn status_of(raw: &Value) -> String {
    raw["slots"]
        .as_array()
        .and_then(|a| a.iter().find(|s| s["listId"] == json!("list-home")))
        .and_then(|s| s["items"].as_array())
        .and_then(|a| a.iter().find(|t| t["id"] == json!("t2")))
        .and_then(|t| t["status"].as_str())
        .unwrap_or("")
        .to_string()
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

fn data() -> DashboardData {
    let summary = json_at("payload/dockexp.json")["summary"].clone();
    let mut d = DashboardData::default();
    d.settings.raw = json!({ "timezone": "America/Chicago", "clock24": true, "todo": { "dashboardDock": true } });
    d.settings.profile = "lite".into();
    d.todo_dock.raw = summary;
    d.dock_ui = DockUi { expanded: true, slot: "home".into() };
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
        "move" => InputEvent::PointerMove { button: 1, x, y, t_ms: t },
        _ => InputEvent::PointerUp { button: 1, x, y, t_ms: t },
    }
}

// ---- the gate -----------------------------------------------------------------------------------

#[test]
fn a_dock_check_answer_is_adopted_with_no_further_press() {
    let Some(src_live) = live() else { return };
    let stub = Stub::start();
    let d = data();
    let (cx, cy) = {
        let mut p = LiveScene::load(VP, &fix("")).expect("probe source");
        let (scene, _) = p.build(&d, 1_781_050_400_000);
        centre(&scene.items, "article.listsdock-task[0]>button.listsdock-check[0]")
    };
    // ONE tap. After the release the household touches nothing: the loop must adopt the answer.
    let queue = vec![(600, ptr("down", cx, cy, 600)), (680, ptr("up", cx, cy, 680))];
    let mut host = FakeHost { t: 0, queue, presented: 0, early: 0, released: false, got: stub.got.clone(), release: stub.release.clone() };
    let mut src = Rec { live: src_live, seen: Vec::new() };
    let opts = RunOpts { port: Some(stub.port), seconds: Some(6_000), scene: None, png: None, messages: None };
    let payload = data();
    let loader: Loader = std::sync::Arc::new(move || payload.clone());
    let landed0 = dock_lane::stats().landed;
    let sum = run(&mut host, &opts, &mut src, Some(loader));

    assert!(stub.got.load(Ordering::SeqCst), "the release sent its check-off");
    assert!(host.early > 0, "a frame was presented while the server still HELD the answer");
    assert_eq!(stub.writes.load(Ordering::SeqCst), 1, "ONE check-off left");
    assert_eq!(dock_lane::stats().landed, landed0 + 1, "the LOOP took the answer (no press drained the lane)");
    // What the glass showed: the optimistic tick, then the server's row coming back.
    let first = src.seen.iter().position(|s| s == "completed");
    let revert = src.seen.iter().rposition(|s| s == "notStarted");
    assert!(first.is_some(), "the optimistic check was painted: {:?}", src.seen);
    assert!(revert > first, "the server's cache was adopted with NO further press: {:?}", src.seen);
    assert!(sum.frames > 2, "the loop really ran ({})", sum.frames);
}
