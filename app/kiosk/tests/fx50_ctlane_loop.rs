#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX50 gate — the Dashboard Control console's reads leave the frame thread, driven through the REAL
//! loop (`kiosk::run` + a FakeHost feeding pointer events) against a stub that HOLDS its answer.
//!
//! The console used to read `/api/lock/status` and `/api/status` inside `openCtrl`, and each card's
//! document inside its own press handler, all on the frame thread: the moon triple tap froze the
//! whole kiosk for the round trip (tens to hundreds of ms on the device, worst 3 s) and presented
//! NOTHING while it waited.
//!
//! The discriminator is the stub's own `answered` flag, not the clock (FX49's lesson: a FakeHost's
//! virtual time outruns the worker threads, so elapsed time proves nothing). `early` counts the
//! frames the loop PRESENTED after the press while the request was still unanswered on the wire —
//! exactly the property the household feels. On the base it is 0 (the tap handler is the one waiting
//! on the socket); with the console lane it is > 0, and the fill-in frame then arrives with no
//! further press.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, RunOpts, StaticScene, run};
use tiny_skia::Pixmap;

const VP_W: usize = 1920;
/// A PINNED wall clock (midday), so night dim cannot move what these frames read.
const T0_EPOCH_MS: i64 = 1_781_050_400_000;
/// The captured dashboard's moon tile (the console's own launcher gesture).
const MOON: (f64, f64) = (92.0, 1018.5);
/// How long the stub refuses to answer before it gives up (a frame always releases it first).
const HOLD_MS: u64 = 3_000;

// ---- the stub -----------------------------------------------------------------------------------

type Seen = Arc<Mutex<Vec<String>>>;

/// A control server whose answer to `held` is withheld until `release` (set by the host once it has
/// driven the glass with the request outstanding), and that records every request line.
struct Stub {
    port: u16,
    seen: Seen,
    /// The held request has reached the wire (the stub is now refusing to answer).
    got: Arc<AtomicBool>,
    /// The held path's answer has been WRITTEN — the request is no longer outstanding.
    answered: Arc<AtomicBool>,
    /// Let the held answer go.
    release: Arc<AtomicBool>,
    /// Start holding (the probe's own reads must not be held).
    arm: Arc<AtomicBool>,
}

impl Stub {
    fn start(held: &'static str) -> Stub {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind the console's control port");
        let port = l.local_addr().unwrap().port();
        let seen: Seen = Arc::new(Mutex::new(Vec::new()));
        let got = Arc::new(AtomicBool::new(false));
        let answered = Arc::new(AtomicBool::new(false));
        let release = Arc::new(AtomicBool::new(false));
        let arm = Arc::new(AtomicBool::new(false));
        {
            let (got, answered, release, arm) = (got.clone(), answered.clone(), release.clone(), arm.clone());
            let seen = seen.clone();
            thread::spawn(move || {
                for c in l.incoming() {
                    let Ok(mut c) = c else { continue };
                    let mut buf = [0u8; 8192];
                    let n = c.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        continue;
                    }
                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                    let mut it = text.lines().next().unwrap_or("").split(' ');
                    let method = it.next().unwrap_or("").to_string();
                    let path = it.next().unwrap_or("").split('?').next().unwrap_or("").to_string();
                    seen.lock().unwrap().push(format!("{method} {path}"));
                    if arm.load(Ordering::SeqCst) && path == held {
                        got.store(true, Ordering::SeqCst);
                        let until = Instant::now() + Duration::from_millis(HOLD_MS);
                        while !release.load(Ordering::SeqCst) && Instant::now() < until {
                            thread::sleep(Duration::from_millis(1));
                        }
                        answered.store(true, Ordering::SeqCst);
                    }
                    let body = serve(&path);
                    let r = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
                    let _ = c.write_all(r.as_bytes());
                }
            });
        }
        Stub { port, seen, got, answered, release, arm }
    }

    fn requests(&self) -> Vec<String> { self.seen.lock().unwrap().clone() }

    fn clear(&self) { self.seen.lock().unwrap().clear(); }
}

/// The console's own answers: a PIN-less gate, a Device-status card with real rows, and a Calendar
/// Manager document whose `cals` card paints rows once it lands.
fn serve(path: &str) -> String {
    match path {
        "/api/lock/status" => r#"{"enabled":false,"available":true,"timeout":"session","options":[]}"#.to_string(),
        "/api/status" => r#"{"wifi":{"ssid":"Testnet","signal":71,"ip":"127.0.0.1"},"profile":"balanced","profileLabel":"Balanced","temp_c":41.5,"mem_avail_mb":311,"disk_free_mb":4096,"uptime":"1h"}"#.to_string(),
        "/api/calendars/manage" => r##"{"calendars":[{"name":"Synthetic feed","url":"calendars/synthetic.ics","color":"#7fc4c4","kind":"local","enabled":true,"outputEnabled":true,"sourceLabel":"Synthetic feed - local"}],"privateCalendars":{"available":false,"candidates":[],"selected":[]},"writeback":{"enabled":false,"requirePin":false,"calendars":[]},"trash":[],"retentionDays":30}"##.to_string(),
        _ => "{}".to_string(),
    }
}

// ---- the fake host ------------------------------------------------------------------------------

struct Snap {
    t: u64,
    /// Digest of the console's page body (a paged sample, so a fill-in cannot slip between samples).
    body: u64,
}

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    snaps: Vec<Snap>,
    /// The virtual instant the gate's press was delivered: only frames at/after it can prove that the
    /// PRESS returned instead of waiting (the boot frames prove nothing).
    press_t: u64,
    /// Frames presented after the press while the held request was still UNANSWERED — the whole gate.
    early: usize,
    /// Frames presented at/after the press, answered or not (how the host knows the PRESS returned).
    seen_after_press: usize,
    released: bool,
    got: Arc<AtomicBool>,
    answered: Arc<AtomicBool>,
    release: Arc<AtomicBool>,
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { T0_EPOCH_MS + self.t as i64 }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let deadline = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        // A real input source would have delivered a queued event instead of sleeping past it.
        let next = self.queue.first().map_or(u64::MAX, |(t, _)| *t);
        if next > deadline {
            thread::sleep(Duration::from_micros(200));
            // The virtual clock must always MOVE, or a loop asking for a 0 ms wait spins here for
            // ever presenting frames at one instant.
            if timeout_ms.is_some() {
                self.t = deadline.max(self.t + 1);
            }
            self.maybe_release();
            return Vec::new();
        }
        self.t = self.t.max(next);
        self.maybe_release();
        let mut out = Vec::new();
        while self.queue.first().is_some_and(|(t, _)| *t <= self.t) {
            out.push(self.queue.remove(0).1);
        }
        out
    }

    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        let _ = rects;
        let d = pm.data();
        let mut body: u64 = 0xcbf2_9ce4_8422_2325;
        for y in (140..1000).step_by(8) {
            for x in (60..1860).step_by(8) {
                let o = (y * VP_W + x) * 4;
                for c in 0..3 {
                    body ^= d[o + c] as u64;
                    body = body.wrapping_mul(0x0000_0100_0000_01b3);
                }
            }
        }
        self.snaps.push(Snap { t: self.t, body });
        if self.t >= self.press_t {
            self.seen_after_press += 1;
            // The proof: a frame reached the glass after the press while the server was still holding.
            if !self.released && !self.answered.load(Ordering::SeqCst) {
                self.early += 1;
            }
        }
    }
}

impl FakeHost {
    /// Once the press has returned (a frame was presented after it) AND the server is holding the
    /// answer, let the answer go: the glass was driven with the request outstanding, which is the
    /// property under test. Waiting for a SECOND present would deadlock — a loop with nothing to
    /// repaint never presents, and the answer is what it is waiting for.
    fn maybe_release(&mut self) {
        if !self.released && self.seen_after_press > 0 && self.got.load(Ordering::SeqCst) {
            self.released = true;
            self.release.store(true, Ordering::SeqCst);
        }
    }
}

// ---- helpers ------------------------------------------------------------------------------------

fn ptr(up: bool, x: f64, y: f64, t: u64) -> InputEvent {
    if up { InputEvent::PointerUp { button: 1, x, y, t_ms: t } } else { InputEvent::PointerDown { button: 1, x, y, t_ms: t } }
}

/// A press at `(x, y)` as down+up 60 ms apart (1.5.26 commits the tap on RELEASE, `tap.js:251`).
fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, ptr(false, x, y, t)));
    q.push((t + 60, ptr(true, x, y, t + 60)));
}

/// `attachTaps(moonButton, openCtrl, 650)` (`boot.js:79`): the third release lands at 520 ms.
fn moon_taps(q: &mut Vec<(u64, InputEvent)>) {
    for i in 0..3u64 {
        press(q, 100 + i * 180, MOON.0, MOON.1);
    }
}

fn no_fonts() -> bool { std::env::var("DASHGO_KIOSK_FONTS").is_err() }

fn drive(port: u16, stub: &Stub, q: Vec<(u64, InputEvent)>, press_t: u64, seconds: u64) -> FakeHost {
    let mut h = FakeHost {
        t: 0,
        queue: q,
        snaps: Vec::new(),
        press_t,
        early: 0,
        seen_after_press: 0,
        released: false,
        got: stub.got.clone(),
        answered: stub.answered.clone(),
        release: stub.release.clone(),
    };
    let mut src = StaticScene::load(&format!("{}/fixtures/visual/scenes/dash_1920x1080.json", env!("CARGO_MANIFEST_DIR")))
        .expect("captured dashboard scene");
    let opts = RunOpts { port: Some(port), seconds: Some(seconds), scene: None, png: None, messages: None };
    let _sum = run(&mut h, &opts, &mut src, None);
    h
}

/// A hit box the loop's console will paint, read from the SAME painter the loop paints with: the
/// captured dashboard is a LITE install, so the live console is `ctrl-lite` too
/// (`control-lifecycle.js:43`) and the probe must use that tier or its boxes are the wrong ones.
fn box_of(port: u16, tag: &str) -> [f64; 4] {
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::app_route::Session;
    use dashgo_kiosk::render::{load_faces, Replay};
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let s = Session::open_control_at("dashboard-control", Some(port), (1920.0, 1080.0), "lite", Fresh::default(), T0_EPOCH_MS, &mut rp)
        .expect("the console mounts");
    s.control_build.expect("painted").hits.into_iter()
        .find(|h| h.tag == tag).unwrap_or_else(|| panic!("the console paints no `{tag}` hit box")).rect
}

fn centre(r: [f64; 4]) -> (f64, f64) { (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0) }

// ---- the gates ----------------------------------------------------------------------------------

/// The moon triple tap, with `/api/lock/status` HELD on the wire: the console paints while the gate
/// is still out, and fills itself in when the answer lands — no second press.
#[test]
fn the_open_gate_never_waits_for_the_lock_answer() {
    if no_fonts() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set");
        return;
    }
    let stub = Stub::start("/api/lock/status");
    stub.arm.store(true, Ordering::SeqCst);
    let mut q = Vec::new();
    moon_taps(&mut q);
    let host = drive(stub.port, &stub, q, 520, 9_000);
    let seen = stub.requests();
    assert!(seen.iter().any(|r| r == "GET /api/lock/status"), "the gate was asked: {seen:?}");
    assert!(
        host.early > 0,
        "the loop presented {} frame(s) after the triple tap while the lock answer was HELD (presented at {:?}, released={}, got={}); on the base it presents none (the tap handler waits on the socket)",
        host.early, host.snaps.iter().map(|s| s.t).collect::<Vec<_>>(), host.released, host.got.load(Ordering::SeqCst)
    );
    assert!(seen.iter().any(|r| r == "GET /api/status"), "the Overview read follows the gate's answer: {seen:?}");
    assert!(
        seen.iter().position(|r| r == "GET /api/lock/status") < seen.iter().position(|r| r == "GET /api/status"),
        "`openCtrl` asks the gate BEFORE `renderCtrlAll` reads the Overview: {seen:?}"
    );
    // The fill-in: a frame at/after the press differs from the frame the press itself painted.
    let n = host.snaps.len();
    assert!(n >= 2, "the loop presented {n} frame(s)");
    let first = host.snaps.iter().position(|s| s.t >= 520).unwrap_or(0);
    assert_ne!(
        host.snaps[first].body, host.snaps[n - 1].body,
        "the console filled itself in with no further press (frames {}..{n}, presented at {:?})",
        first, host.snaps.iter().map(|s| s.t).collect::<Vec<_>>()
    );
}

/// The Calendars tab, whose `data-default-open` card reads `/api/calendars/manage`: HELD, so the tab
/// press must return at once and the card's rows must appear on a later frame with no second press.
#[test]
fn a_calendars_card_open_never_waits_for_its_read() {
    if no_fonts() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set");
        return;
    }
    let stub = Stub::start("/api/calendars/manage");
    let (tx, ty) = centre(box_of(stub.port, "tab:calendars"));
    stub.clear();
    stub.arm.store(true, Ordering::SeqCst);
    let mut q = Vec::new();
    moon_taps(&mut q);
    press(&mut q, 1_200, tx, ty);
    let host = drive(stub.port, &stub, q, 1_260, 9_000);
    let seen = stub.requests();
    assert!(seen.iter().any(|r| r == "GET /api/calendars/manage"), "the default-open card's read went out: {seen:?}");
    assert!(
        host.early > 0,
        "the loop presented {} frame(s) after the tab press while the manager read was HELD; on the base the press blocks for the whole hold",
        host.early
    );
    let n = host.snaps.len();
    let held = host.snaps.iter().rev().find(|s| s.t <= 1_200).map(|s| s.body).unwrap_or(0);
    assert_ne!(held, host.snaps[n - 1].body, "the card's rows landed on a later frame with no further press");
}
