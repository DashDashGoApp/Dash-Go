//! FX40 gate — the dashboard Lists dock's check-off, driven through the REAL loop (`kiosk::run`):
//!
//! * it fires on the RELEASE, not the press (`tap.js:110-172` `validRelease`: ≤24 px travel and
//!   <1200 ms hold) — a press dragged 40 px off is a cancel and writes nothing;
//! * the frame is PRESENTED with the optimistic state while the (fake, SLOW — it may only answer
//!   when a frame has been presented) server still holds the request, so the tap never waits on the
//!   network;
//! * the answer is adopted afterwards, and when the server's cache disagrees with the optimistic
//!   flip the row goes back to what the server holds (1.5.26's `taskError` path).
//!
//! The stub pins the wire: ONE `POST /api/todo/lists/<id>/tasks/<task>` with `{"status":"completed"}`.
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
use dashgo_kiosk::kiosk::{Host, LiveScene, Loader, RunOpts, SceneSource, run};
use dashgo_kiosk::render::Scene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};
use tiny_skia::Pixmap;

const VP: (u32, u32) = (1920, 1080);

// ---- the synthetic control server ---------------------------------------------------------------

struct Stub {
    port: u16,
    /// `POST /api/todo/lists/…/tasks/…` requests seen (the check-off).
    writes: Arc<AtomicUsize>,
    /// The request is in hand and the answer is being HELD.
    got: Arc<AtomicBool>,
    /// Set by the HOST, from `present`: the answer may go out now — i.e. a frame was presented with
    /// the request still unanswered.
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

    fn writes(&self) -> usize { self.writes.load(Ordering::SeqCst) }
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
            // 404 = "no OAuth presentation" (`oauth-display.js:26-34` drops the panel): a 200 would
            // raise the full-screen scrim and swallow every press.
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
                // The server REFUSED the change (t2 is still open): the optimistic flip must revert.
                json!({ "listId": "list-home", "displayName": "Home Chores", "lastError": "",
                    "tasks": [
                        { "id": "t2", "title": "Sort the recycling", "status": "notStarted" },
                        { "id": "t1", "title": "Water the plants", "status": "notStarted" },
                        { "id": "t3", "title": "Clean the filter", "status": "completed" }
                    ] }).to_string()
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

/// A virtual clock that advances ~25 Hz per empty wake with a real 1 ms sleep, so the lane's worker
/// thread gets wall time to run while the loop keeps its own cadence.
struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    presented: usize,
    /// Presents that happened while the server was still HOLDING the answer.
    early: usize,
    /// The answer was let out (set once, on the first present after the request arrived).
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
        // The FIRST frame presented after the check-off reached the server is the optimistic one:
        // the loop never waited for that answer, so the test may let it out now.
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

/// `t2`'s painted status in a dock summary.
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

/// The dashboard payload this test drives: the shipped dashboard with the dock ON and the capture's
/// dock summary EXPANDED (so every row carries its check box).
fn data() -> DashboardData {
    let summary = json_at("payload/dockexp.json")["summary"].clone();
    let mut d = DashboardData::default();
    d.settings.raw = json!({ "timezone": "America/Chicago", "clock24": true, "todo": { "dashboardDock": true } });
    d.settings.profile = "lite".into();
    d.todo_dock.raw = summary;
    d.dock_ui = DockUi { expanded: true, slot: "home".into() };
    d
}

/// The centre of the painted box whose owner key ends with `suffix`.
fn centre(items: &[Arc<dashgo_kiosk::render::Item>], suffix: &str) -> (f64, f64) {
    let want = format!(">{suffix}");
    let it = items.iter().find(|i| i.owner.as_deref().is_some_and(|o| o.ends_with(&want)) && i.bbox[2] > i.bbox[0]);
    let it = it.unwrap_or_else(|| {
        panic!("no painted item ending with {want}; painted: {:?}", items.iter().filter_map(|i| i.owner.clone()).collect::<Vec<_>>())
    });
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
fn the_dock_check_fires_on_release_and_the_frame_never_waits_for_the_write() {
    let Some(src_live) = live() else { return };
    let stub = Stub::start();
    let d = data();
    let probe = |suffix: &str| {
        let mut p = LiveScene::load(VP, &fix("")).expect("probe source");
        let (scene, _) = p.build(&d, 1_781_050_400_000);
        centre(&scene.items, suffix)
    };
    // The painted check box of the FIRST dock row.
    let (cx, cy) = probe("article.listsdock-task[0]>button.listsdock-check[0]");
    // The ticker (an Expand action): the third gesture only exists to make the loop adopt the
    // write's answer — the seam drains the dock's lane on any press.
    let (tx, ty) = probe("button.listsdock-ticker[0]");

    let queue = vec![
        // the check: press, then release where the finger went down (a TAP)
        (600, ptr("down", cx, cy, 600)),
        (680, ptr("up", cx, cy, 680)),
        // a press on the ticker 3.4 s later: this is where the loop adopts the write's answer
        (4_000, ptr("down", tx, ty, 4_000)),
        (4_080, ptr("up", tx, ty, 4_080)),
        // press a check box, DRAG 40 px off it (1.5.26 `moveTol` is 24 px), release: no toggle
        (6_000, ptr("down", cx, cy, 6_000)),
        (6_080, ptr("move", cx, cy + 40.0, 6_080)),
        (6_160, ptr("up", cx, cy + 40.0, 6_160)),
    ];
    let mut host = FakeHost { t: 0, queue, presented: 0, early: 0, released: false, got: stub.got.clone(), release: stub.release.clone() };
    let mut src = Rec { live: src_live, seen: Vec::new() };
    let opts = RunOpts { port: Some(stub.port), seconds: Some(12_000), scene: None, png: None, messages: None };
    // The loop reads its dashboard payload from the loader (it starts from `DashboardData::default()`
    // otherwise), so the dock summary has to arrive through it.
    let payload = data();
    let loader: Loader = std::sync::Arc::new(move || payload.clone());
    let sum = run(&mut host, &opts, &mut src, Some(loader));

    assert!(stub.got.load(Ordering::SeqCst), "the release sent its check-off");
    assert!(host.early > 0, "the frame was PRESENTED while the server still held the answer");
    let painted = &src.seen;
    assert!(painted.iter().any(|s| s == "completed"), "the optimistic check is what was painted: {painted:?}");
    let first = painted.iter().position(|s| s == "completed");
    let revert = painted.iter().rposition(|s| s == "notStarted");
    assert!(revert > first, "the server's cache was ADOPTED (the row went back): {painted:?}");
    assert_eq!(stub.writes(), 1, "ONE check-off left, and the 40 px drag-off wrote nothing");
    assert!(sum.frames > 0, "the loop really ran");
    assert!(host.presented >= 2, "at least the optimistic and the adopted frame");
}
