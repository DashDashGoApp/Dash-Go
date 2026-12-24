//! FX51 gates — the MAINTENANCE, ROUTINES and CHORE WHEEL writes, driven through the REAL loop
//! (`kiosk::run` + a FakeHost feeding pointer events): no press may wait for the wire.
//!
//! Each app's 1.5.26 `mutate`/`saveChange` paints a pending line (`Saving…` / the write's own
//! label) and awaits the POST — the browser keeps painting while it is out. The port did the POST on
//! the frame thread, so a slow Go handler stopped input, the clock and the glass for up to
//! READ_TIMEOUT.
//!
//! The gate, per surface: the stub HOLDS the write's answer; the loop must keep PRESENTING (RED on
//! the base: the press blocks and no frame reaches the glass), the answer must be adopted with NO
//! further press, and the body on the wire must still be exactly the app's own.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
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
const T0: i64 = 1_781_050_400_000;

// ---- the loopback control stub (holds the write) ------------------------------------------------

type Seen = Arc<Mutex<Vec<String>>>;

struct Stub {
    port: u16,
    seen: Seen,
    got: Arc<AtomicBool>,
    release: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    hold: &'static str,
}

impl Stub {
    fn start(hold: &'static str) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").expect("loopback listener");
        let port = listener.local_addr().unwrap().port();
        let (seen, got, release, stop) = (Seen::default(), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        {
            let (seen, got, release, stop) = (seen.clone(), got.clone(), release.clone(), stop.clone());
            thread::spawn(move || {
                for conn in listener.incoming() {
                    if stop.load(Ordering::SeqCst) { break }
                    if let Ok(c) = conn { handle(c, &seen, &got, &release, hold) }
                }
            });
        }
        Stub { port, seen, got, release, stop, hold }
    }

    fn requests(&self) -> Vec<String> { self.seen.lock().unwrap().clone() }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::SeqCst); }
}

fn fixture(rel: &str) -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/payload").join(rel);
    serde_json::from_slice(&std::fs::read(p).expect(rel)).expect("json")
}

/// The maintenance payload the app's own gate uses (`tests/maint_app.rs`).
fn maint_payload() -> Value {
    json!({
        "state": {
            "tasks": [
                {"id":"mt_1","title":"Replace HVAC filter","note":"16x25x1","cadence":{"unit":"months","every":3},
                 "nextDueOn":"2026-07-01","lastCompletedOn":"2026-04-01","calendarEnabled":true,"state":"active",
                 "responsiblePersonId":"p1","responsiblePersonNameSnapshot":"Ari Voss"},
                {"id":"mt_2","title":"Descale kettle","note":"","cadence":{"unit":"weeks","every":2},
                 "nextDueOn":"2026-07-14","calendarEnabled":true,"state":"active","responsiblePersonId":"","responsiblePersonNameSnapshot":""}
            ],
            "history": [],
            "settings": {"dueSoonDays": 30, "defaultCalendarEnabled": true, "calendarOutputEnabled": true}
        },
        "summary": {"counts": {"overdue":1,"today":1,"soon":1,"later":1}, "today":"2026-07-14","dueSoonDays":30},
        "people": [{"id":"p1","name":"Ari Voss","state":"active"}]
    })
}

/// The routines payload the app's own gate uses (`tests/routines_app.rs`).
fn routines_payload() -> Value {
    json!({
        "state": {
            "routines": [
                {"id":"rt_morning","title":"Morning routine","note":"Two minutes","state":"active",
                 "steps":[{"text":"Open curtains"},{"text":"Water plants"}],
                 "assignments":[{"id":"as_ari","personId":"p1","calendarEnabled":true,
                                 "schedule":{"kind":"weekdays","every":1,"weekdays":["MO","TU","WE","TH","FR"],"startOn":"2026-07-01","endOn":"","time":"","allDay":true,"month":1,"day":1}}]}
            ],
            "people": [{"id":"p1","name":"Ari Voss","state":"active"}],
            "history": [],
            "settings": {"calendarOutputEnabled": true, "calendarHorizonDays": 56}
        },
        "summary": {"due": 1, "completed": 0},
        "today": "2026-07-14"
    })
}

fn handle(mut c: TcpStream, seen: &Seen, got: &Arc<AtomicBool>, release: &Arc<AtomicBool>, hold: &'static str) {
    let mut raw = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let Ok(n) = c.read(&mut buf) else { return };
        if n == 0 { return }
        raw.extend_from_slice(&buf[..n]);
        if let Some(p) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&raw[..p]).to_string();
            let len: usize = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0))).unwrap_or(0);
            while raw.len() < p + 4 + len {
                let Ok(m) = c.read(&mut buf) else { break };
                if m == 0 { break }
                raw.extend_from_slice(&buf[..m]);
            }
            let body = String::from_utf8_lossy(&raw[p + 4..]).to_string();
            let mut line = head.lines().next().unwrap_or("").split(' ');
            let (method, path) = (line.next().unwrap_or("").to_string(), line.next().unwrap_or("").to_string());
            seen.lock().unwrap().push(format!("{method} {path}\n{head}\n\n{body}\n"));
            if method == "POST" && path.starts_with(hold) {
                // HOLD the answer until a frame has been presented while it is out.
                got.store(true, Ordering::SeqCst);
                let until = Instant::now() + Duration::from_secs(10);
                while !release.load(Ordering::SeqCst) && Instant::now() < until {
                    thread::sleep(Duration::from_millis(1));
                }
            }
            let out = if method == "POST" && path == "/api/chore-wheel" {
                // The Go handler answers the normalized new state; the echo is that (`chore-wheel.js:210`).
                serde_json::from_str::<Value>(&body).unwrap_or(Value::Null)
            } else if path.starts_with("/api/maintenance") {
                maint_payload()
            } else if path.starts_with("/api/routines") {
                routines_payload()
            } else {
                fixture("chore.json")
            };
            let out = if path == "/api/chore-wheel" && method == "GET" { fixture("chore.json")["state"].clone() } else { out };
            let b = serde_json::to_vec(&out).unwrap();
            let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len()).as_bytes());
            let _ = c.write_all(&b);
            return;
        }
    }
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

// ---- geometry ------------------------------------------------------------------------------------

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

/// The launcher button and the app's own tile, read off the painted boxes.
fn launcher(port: u16, id: &str, rp: &mut Replay) -> ((f64, f64), (f64, f64)) {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual");
    let mut src = LiveScene::load((VP.0 as u32, VP.1 as u32), &fixtures).expect("live scene source");
    let d = data();
    let (sc, _) = src.build(&d, T0);
    let l = sc.items.iter().find(|i| i.owner.as_deref().is_some_and(|o| o.contains("button.cb-launch#cblaunch"))).map(|i| i.bbox).expect("#cblaunch paints");
    let z = Zone::load_default();
    let today = Date::new(2026, 11, 19);
    let mut slot = OverlaySlot::new();
    let mut regs = regions::detect_scene(&sc, &[]);
    let line = surfaces::dispatch(&dashgo_kiosk::kiosk::actions::Action::AppLauncher, &mut slot, &d, &z, today, None, &sc, &sc, VP, &mut regs, rp);
    assert!(line.is_empty(), "the launcher opened: {line:?}");
    let idx = apps::all().iter().position(|a| a.id == id).unwrap_or_else(|| panic!("{id} is registered"));
    let want = format!(">button.app-launcher-tile[{idx}]");
    let r = slot.active().expect("launcher open").items().iter()
        .find(|i| i.owner.as_deref().is_some_and(|k| k.ends_with(&want)))
        .and_then(|i| i.box_geom().map(|g| g.0))
        .unwrap_or_else(|| panic!("no painted tile for {id} ({want})"));
    let tile = ((r[0] + r[2] / 2.0) as f64, (r[1] + r[3] / 2.0) as f64);
    assert_eq!(apps::tile_at(slot.active().expect("launcher open").items(), tile.0, tile.1), Some(id));
    let _ = port;
    (((l[0] + l[2]) as f64 / 2.0, (l[1] + l[3]) as f64 / 2.0), tile)
}

fn tap_at(q: &mut Vec<(u64, InputEvent)>, t: u64, p: (f64, f64)) {
    q.push((t, InputEvent::PointerDown { button: 1, x: p.0, y: p.1, t_ms: t }));
    q.push((t + 60, InputEvent::PointerUp { button: 1, x: p.0, y: p.1, t_ms: t + 60 }));
}

/// What one gate observed.
struct Ran { host: FakeHost, stub: Stub }

#[allow(clippy::too_many_arguments)]
fn drive(stub_hold: &'static str, app: &str, taps: Vec<(u64, (f64, f64))>) -> Option<Ran> {
    let dir = fonts()?;
    let mut rp = Replay::new(load_faces(&dir));
    let stub = Stub::start(stub_hold);
    let (launch, tile) = launcher(stub.port, app, &mut rp);
    let mut queue = Vec::new();
    tap_at(&mut queue, 400, launch);
    tap_at(&mut queue, 900, tile);
    for (t, p) in taps {
        tap_at(&mut queue, t, p);
    }
    let mut host = FakeHost {
        t: 0, queue, presented: 0, held_presents: 0, after_release: 0, released: false,
        got: stub.got.clone(), release: stub.release.clone(),
    };
    let live = LiveScene::load((VP.0 as u32, VP.1 as u32), &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual")).expect("live scene");
    let mut src = Src { live };
    let payload = data();
    let loader: Loader = Arc::new(move || payload.clone());
    let opts = RunOpts { port: Some(stub.port), seconds: Some(16_000), scene: None, png: None, messages: None };
    let _sum = run(&mut host, &opts, &mut src, Some(loader));
    Some(Ran { host, stub })
}

fn body_of(req: &str) -> String {
    req.split("\n\n").nth(1).unwrap_or("").trim().to_string()
}

// ---- the gates -----------------------------------------------------------------------------------

#[test]
fn a_maintenance_save_never_waits_for_the_wire() {
    // `days:14` in the Settings view: `mutate("/api/maintenance/settings", {dueSoonDays,…})`.
    let mut rp0 = Replay::new(load_faces(&fonts().expect("fonts")));
    let stub0 = Stub::start("/api/maintenance/settings");
    let mut s = Session::open("maintenance", Some(stub0.port), VP, "lite", "basic", &mut rp0).expect("session");
    let tab = s.maint_body.as_ref().unwrap().hits.iter().find(|h| h.tag == "tab:settings").map(|h| h.rect).expect("settings tab");
    s.tap(tab[0] + 4.0, tab[1] + 4.0, 1_000, &mut rp0);
    let hit = s.maint_body.as_ref().unwrap().hits.iter().find(|h| h.tag == "days:14").map(|h| h.rect).expect("a 14 days button");
    drop(s);
    let Some(r) = drive("/api/maintenance/settings", "maintenance", vec![
        (1_800, (tab[0] + 4.0, tab[1] + 4.0)),
        (2_600, centre(hit)),
    ]) else { return };
    let reqs = r.stub.requests();
    let posts: Vec<&String> = reqs.iter().filter(|q| q.starts_with("POST /api/maintenance/settings")).collect();
    assert_eq!(posts.len(), 1, "one settings POST: {:?}", reqs.iter().map(|q| q.lines().next().unwrap_or("")).collect::<Vec<_>>());
    let sent: Value = serde_json::from_str(&body_of(posts[0])).expect("json body");
    assert_eq!(sent, json!({"dueSoonDays":14,"defaultCalendarEnabled":true}), "1.5.26's own payload (`maintenance.js:66`)");
    assert!(r.host.held_presents > 0, "a frame was presented while the server HELD the save: {}/{}", r.host.held_presents, r.host.presented);
    assert!(r.host.after_release > 0, "the adoption repainted with no further press");
    assert!(dashgo_kiosk::kiosk::maint_routines_lane::maint_adopted() > 0, "the tracker folded the lane's answer");
}

#[test]
fn a_routines_archive_never_waits_for_the_wire() {
    // `Archive` on the routines tab: `mutate("/api/routines/items", {op:"archive", id})`.
    let mut rp0 = Replay::new(load_faces(&fonts().expect("fonts")));
    let stub0 = Stub::start("/api/routines/items");
    let mut s = Session::open("routines", Some(stub0.port), VP, "lite", "basic", &mut rp0).expect("session");
    let tab = s.routines_body.as_ref().unwrap().hits.iter().find(|h| h.tag == "tab:routines").map(|h| h.rect).expect("routines tab");
    s.tap(tab[0] + 4.0, tab[1] + 4.0, 1_000, &mut rp0);
    let hit = s.routines_body.as_ref().unwrap().hits.iter().find(|h| h.tag.starts_with("archive:")).map(|h| h.rect).expect("an Archive button");
    drop(s);
    let Some(r) = drive("/api/routines/items", "routines", vec![
        (1_800, (tab[0] + 4.0, tab[1] + 4.0)),
        (2_600, centre(hit)),
    ]) else { return };
    let reqs = r.stub.requests();
    let posts: Vec<&String> = reqs.iter().filter(|q| q.starts_with("POST /api/routines/items")).collect();
    assert_eq!(posts.len(), 1, "one archive POST: {:?}", reqs.iter().map(|q| q.lines().next().unwrap_or("")).collect::<Vec<_>>());
    let sent: Value = serde_json::from_str(&body_of(posts[0])).expect("json body");
    assert_eq!(sent, json!({"op":"archive","id":"rt_morning"}), "1.5.26's own payload (`routines.js:63`)");
    assert!(r.host.held_presents > 0, "a frame was presented while the server HELD the save: {}/{}", r.host.held_presents, r.host.presented);
    assert!(r.host.after_release > 0, "the adoption repainted with no further press");
    assert!(dashgo_kiosk::kiosk::maint_routines_lane::routines_adopted() > 0, "the app folded the lane's answer");
}

#[test]
fn a_chore_spin_never_waits_for_the_wire() {
    // `Spin the wheel`: `saveChange`'s POST of the whole normalized state (`chore-wheel.js:208-213`).
    let mut rp0 = Replay::new(load_faces(&fonts().expect("fonts")));
    let stub0 = Stub::start("/api/chore-wheel");
    let s = Session::open("chore-wheel", Some(stub0.port), VP, "lite", "basic", &mut rp0).expect("session");
    let hit = s.wheel_body.as_ref().expect("body").primary.iter().find(|(n, _)| *n == "spin-next").map(|(_, r)| *r).expect("a spin control");
    drop(s);
    let Some(r) = drive("/api/chore-wheel", "chore-wheel", vec![(2_600, centre(hit))]) else { return };
    let reqs = r.stub.requests();
    let posts: Vec<&String> = reqs.iter().filter(|q| q.starts_with("POST /api/chore-wheel")).collect();
    assert_eq!(posts.len(), 1, "one spin POST: {:?}", reqs.iter().map(|q| q.lines().next().unwrap_or("")).collect::<Vec<_>>());
    let sent: Value = serde_json::from_str(&body_of(posts[0])).expect("json body");
    assert_eq!(sent["assignments"].as_array().map(|a| a.len()), Some(4), "the whole normalized state went up");
    assert_eq!(sent["assignments"].as_array().unwrap().last().unwrap()["source"].as_str(), Some("spin"));
    assert!(r.host.held_presents > 0, "a frame was presented while the server HELD the write: {}/{}", r.host.held_presents, r.host.presented);
    assert!(r.host.after_release > 0, "the adoption repainted with no further press");
    assert!(dashgo_kiosk::kiosk::wheel_lane::adopted() > 0, "the wheel folded the lane's answer");
}
