//! FX51 gate — the FAMILY BOARD's write, driven through the REAL loop (`kiosk::run` + a FakeHost
//! feeding pointer events): the press must not wait for the wire.
//!
//! 1.5.26 (`family-board.js:100-112`): the Archive button calls `mutate(path,{id},success)`, which
//! paints `Saving…` into `#familyboard-status` and awaits the POST — the browser keeps painting
//! while it is out. The port did the POST on the frame thread (`family_route.rs:120`), so a slow
//! Go handler stopped input, the clock and the glass for up to READ_TIMEOUT.
//!
//! The gate: the stub HOLDS the write's answer; the loop must keep PRESENTING (RED on the base: the
//! press blocks and no frame reaches the glass), the answer must be adopted with NO further press,
//! and the body on the wire must still be exactly 1.5.26's `{"id":"fb_1001"}`.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions::Date;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::apps;
use dashgo_kiosk::kiosk::overlay::OverlaySlot;
use dashgo_kiosk::kiosk::regions;
use dashgo_kiosk::kiosk::surfaces;
use dashgo_kiosk::kiosk::{Host, LiveScene, Loader, RunOpts, SceneSource, run};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{json, Value};
use tiny_skia::Pixmap;

const VP: (f64, f64) = (1920.0, 1080.0);

// ---- the loopback control stub (holds the write) ------------------------------------------------

type Seen = Arc<Mutex<Vec<String>>>;

struct Stub {
    port: u16,
    seen: Seen,
    got: Arc<AtomicBool>,
    release: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    fn start() -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").expect("loopback listener");
        let port = listener.local_addr().unwrap().port();
        let (seen, got, release, stop) = (Seen::default(), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        {
            let (seen, got, release, stop) = (seen.clone(), got.clone(), release.clone(), stop.clone());
            thread::spawn(move || {
                for conn in listener.incoming() {
                    if stop.load(Ordering::SeqCst) { break }
                    if let Ok(c) = conn { handle(c, &seen, &got, &release) }
                }
            });
        }
        Stub { port, seen, got, release, stop }
    }

    fn requests(&self) -> Vec<String> { self.seen.lock().unwrap().clone() }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::SeqCst); }
}

fn handle(mut c: TcpStream, seen: &Seen, got: &Arc<AtomicBool>, release: &Arc<AtomicBool>) {
    let mut raw = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let Ok(n) = c.read(&mut buf) else { return };
        if n == 0 { return }
        raw.extend_from_slice(&buf[..n]);
        if let Some(p) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&raw[..p]).to_string();
            let body = String::from_utf8_lossy(&raw[p + 4..]).to_string();
            let mut line = head.lines().next().unwrap_or("").split(' ');
            let (method, path) = (line.next().unwrap_or("").to_string(), line.next().unwrap_or("").to_string());
            seen.lock().unwrap().push(format!("{method} {path}\n{head}\n\n{body}\n"));
            if method == "POST" && path.starts_with("/api/family-board/") {
                // HOLD the answer until a frame has been presented while it is out.
                got.store(true, Ordering::SeqCst);
                let until = Instant::now() + Duration::from_secs(10);
                while !release.load(Ordering::SeqCst) && Instant::now() < until {
                    thread::sleep(Duration::from_millis(1));
                }
            }
            let out = payload();
            let b = serde_json::to_vec(&out).unwrap();
            let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len()).as_bytes());
            let _ = c.write_all(&b);
            return;
        }
    }
}

fn payload() -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/payload/family.json");
    serde_json::from_slice(&std::fs::read(p).expect("family payload")).expect("json")
}

// ---- the fake host ------------------------------------------------------------------------------

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    presented: usize,
    held_presents: usize,
    after_release: usize,
    released: bool,
    got: Arc<AtomicBool>,
    release: Arc<AtomicBool>,
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        let step = limit.min(self.t.saturating_add(20));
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
        if rects.is_empty() { return }
        self.presented += 1;
        // The press's own frame can beat the server's accept by a hair; let the request land before
        // asking whether it is being held.
        let until = Instant::now() + Duration::from_millis(500);
        while self.queue.is_empty() && !self.released && !self.got.load(Ordering::SeqCst) && Instant::now() < until {
            thread::sleep(Duration::from_millis(1));
        }
        if self.released {
            self.after_release += 1;
        } else if self.got.load(Ordering::SeqCst) {
            // A frame reached the glass while the server was HOLDING the write's answer: the press
            // did not block the loop. Release, so the answer can land and be adopted.
            self.held_presents += 1;
            self.released = true;
            self.release.store(true, Ordering::SeqCst);
        }
    }
}

struct Src { live: LiveScene }

impl SceneSource for Src {
    fn build(&mut self, data: &DashboardData, epoch_ms: i64) -> (Scene, f64) { self.live.build(data, epoch_ms) }
    fn styles(&self) -> Option<&dashgo_kiosk::visual::styles::StyleTable> { self.live.styles() }
}

// ---- geometry: the launcher, the family tile, the Archive row -----------------------------------

fn fonts() -> Option<String> {
    match std::env::var("DASHGO_KIOSK_FONTS") {
        Ok(f) => Some(f),
        Err(_) => { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)"); None }
    }
}

fn data() -> DashboardData {
    let mut d = DashboardData::default();
    d.settings.raw = json!({ "timezone": "America/Chicago", "clock24": true, "profile": "lite" });
    d.settings.profile = "lite".into();
    d
}

fn centre(r: [f64; 4]) -> (f64, f64) { (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0) }

/// The three press targets, each read off the SAME painters the loop uses: `#cblaunch`, the
/// launcher's family-board tile, and the Archive button of the `fb_1001` row.
fn geometry(port: u16, rp: &mut Replay) -> ((f64, f64), (f64, f64), (f64, f64)) {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual");
    let mut src = LiveScene::load((VP.0 as u32, VP.1 as u32), &fixtures).expect("live scene source");
    let d = data();
    let (sc, _) = src.build(&d, 1_781_050_400_000);
    let launch = sc.items.iter().find(|i| i.owner.as_deref().is_some_and(|o| o.contains("button.cb-launch#cblaunch"))).map(|i| i.bbox).expect("#cblaunch paints");
    // The launcher is opened through the production seam, exactly as the frame loop does.
    let z = Zone::load_default();
    let today = Date::new(2026, 11, 19);
    let mut slot = OverlaySlot::new();
    let mut regs = regions::detect_scene(&sc, &[]);
    let line = surfaces::dispatch(&dashgo_kiosk::kiosk::actions::Action::AppLauncher, &mut slot, &d, &z, today, None, &sc, &sc, VP, &mut regs, rp);
    assert!(line.is_empty(), "the launcher opened: {line:?}");
    let idx = apps::all().iter().position(|a| a.id == "family-board").expect("family-board is registered");
    let want = format!(">button.app-launcher-tile[{idx}]");
    let r = slot.active().expect("launcher open").items().iter()
        .find(|i| i.owner.as_deref().is_some_and(|k| k.ends_with(&want)))
        .and_then(|i| i.box_geom().map(|g| g.0))
        .unwrap_or_else(|| panic!("no painted tile for family-board ({want})"));
    let tile = ((r[0] + r[2] / 2.0) as f64, (r[1] + r[3] / 2.0) as f64);
    assert_eq!(apps::tile_at(slot.active().expect("launcher open").items(), tile.0, tile.1), Some("family-board"));
    // The row's Archive button: a probe session over the same stub, whose body is the same painter.
    let mut s = Session::open("family-board", Some(port), VP, "lite", "basic", rp).expect("session");
    let hit = s.family_body.as_ref().expect("body").hits.iter().find(|h| h.tag == "note:archive:fb_1001").map(|h| h.rect)
        .unwrap_or_else(|| panic!("no Archive hit; have {:?}", s.family_body.as_ref().unwrap().hits.iter().map(|h| h.tag.clone()).collect::<Vec<_>>()));
    (((launch[0] + launch[2]) as f64 / 2.0, (launch[1] + launch[3]) as f64 / 2.0), tile, centre(hit))
}

fn tap_at(q: &mut Vec<(u64, InputEvent)>, t: u64, p: (f64, f64)) {
    q.push((t, InputEvent::PointerDown { button: 1, x: p.0, y: p.1, t_ms: t }));
    q.push((t + 60, InputEvent::PointerUp { button: 1, x: p.0, y: p.1, t_ms: t + 60 }));
}

// ---- the gate -----------------------------------------------------------------------------------

#[test]
fn an_archive_press_never_waits_for_the_wire() {
    let Some(dir) = fonts() else { return };
    let mut rp = Replay::new(load_faces(&dir));
    let stub = Stub::start();
    let (launch, tile, archive) = geometry(stub.port, &mut rp);

    let mut queue = Vec::new();
    tap_at(&mut queue, 400, launch);      // `#cblaunch`
    tap_at(&mut queue, 900, tile);        // the family-board tile
    tap_at(&mut queue, 2_500, archive);   // Archive on the fb_1001 row — the stub HOLDS this POST
    let mut host = FakeHost {
        t: 0, queue, presented: 0, held_presents: 0, after_release: 0, released: false,
        got: stub.got.clone(), release: stub.release.clone(),
    };
    let live = LiveScene::load((VP.0 as u32, VP.1 as u32), &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual")).expect("live scene");
    let mut src = Src { live };
    let payload = data();
    let loader: Loader = Arc::new(move || payload.clone());
    let opts = RunOpts { port: Some(stub.port), seconds: Some(14_000), scene: None, png: None, messages: None };
    let _sum = run(&mut host, &opts, &mut src, Some(loader));

    let reqs = stub.requests();
    let posts: Vec<&String> = reqs.iter().filter(|r| r.starts_with("POST /api/family-board/notes/archive")).collect();
    assert_eq!(posts.len(), 1, "one Archive POST: {:?}", reqs.iter().map(|r| r.lines().next().unwrap_or("")).collect::<Vec<_>>());
    let body = posts[0].split("\n\n").nth(1).unwrap_or("").trim();
    assert_eq!(body, "{\"id\":\"fb_1001\"}", "1.5.26's own body (`mutate`, `:100-112`)");

    // RED on the base: the press blocked the loop, so nothing reached the glass while the server
    // held the answer (`held_presents == 0`).
    assert!(host.held_presents > 0, "a frame was presented while the server HELD the write: {}/{}", host.held_presents, host.presented);
    assert!(host.after_release > 0, "the adoption repainted without another press: {}/{}", host.after_release, host.presented);
    assert!(dashgo_kiosk::kiosk::family_lane::adopted() > 0, "the board folded the lane's answer");
}
