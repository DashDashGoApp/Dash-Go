//! F27d — the console's `every_open` KEEPALIVE against a LOOPBACK control server.
//!
//! The browser re-arms the `every_open` unlock window every 30 s
//! (`app/ui/js/control-lifecycle.js:5-20`); without it the server re-locks a Control session in
//! the middle of use. Every gate below drives `heartbeat::step` — the exact seam
//! `refresh::Pickup::apply` calls each frame — on a PINNED MONOTONIC clock (ms since start, the
//! clock the loop hands the seam), and reads the requests the stub actually received.
//!
//! 1.5.26 anchors: the arm gate (`:11`), the per-beat re-check (`:13`), the body `{}` (`:15`), the
//! merge with `unlocked:true` (`:16`), the empty `catch` (`:17`), and `setInterval(beat,30000)`
//! (`:19`).
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::app_route::{self, Session};
use dashgo_kiosk::kiosk::apps::control::Control;
use dashgo_kiosk::kiosk::heartbeat::{self, BEAT_MS};
use dashgo_kiosk::kiosk::pinpad::Key;
use dashgo_kiosk::render::{load_faces, Replay};
use serde_json::json;

const VP: (f64, f64) = (1920.0, 1080.0);
/// The pinned WALL clock the console opens against (its idle window is wall-clock based).
const NOW: i64 = 1_797_000_000_000;
/// A 16 ms frame cadence: every period boundary below is an exact multiple of it.
const FRAME: u64 = 16;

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
    token: String,
}

/// How the stub answers `POST /api/lock/heartbeat` (status, body).
type HbReply = (u16, String);

fn hb_ok() -> HbReply {
    (200, json!({"ok": true}).to_string())
}

struct Stub {
    port: u16,
    reqs: Arc<Mutex<Vec<Req>>>,
    hb: Arc<Mutex<HbReply>>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    fn start(hb: HbReply) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let reqs = Arc::new(Mutex::new(Vec::new()));
        let hb = Arc::new(Mutex::new(hb));
        let stop = Arc::new(AtomicBool::new(false));
        {
            let (reqs, hb, stop) = (reqs.clone(), hb.clone(), stop.clone());
            thread::spawn(move || {
                for conn in listener.incoming() {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    if let Ok(c) = conn {
                        handle(c, &reqs, &hb);
                    }
                }
            });
        }
        Stub { port, reqs, hb, stop }
    }

    fn reqs(&self) -> Vec<Req> {
        self.reqs.lock().unwrap().clone()
    }

    /// The keepalive requests the console actually sent.
    fn beats(&self) -> Vec<Req> {
        self.reqs().into_iter().filter(|r| r.path == heartbeat::HEARTBEAT_PATH).collect()
    }

    fn set_heartbeat(&self, r: HbReply) {
        *self.hb.lock().unwrap() = r;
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
            return None;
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
            let token = head
                .lines()
                .find_map(|l| l.strip_prefix("X-Dashboard-Token:").map(|v| v.trim().to_string()))
                .unwrap_or_default();
            return Some(Req { method, path, body, token });
        }
    }
}

fn handle(mut c: TcpStream, reqs: &Arc<Mutex<Vec<Req>>>, hb: &Arc<Mutex<HbReply>>) {
    let Some(req) = read_request(&mut c) else { return };
    let (status, body) = route(&req, hb);
    reqs.lock().unwrap().push(req);
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    let _ = c.write_all(head.as_bytes()).and_then(|()| c.write_all(body.as_bytes()));
}

/// A control server whose unlock window is `every_open` — the only state in which 1.5.26 arms the
/// keepalive at all.
fn route(req: &Req, hb: &Arc<Mutex<HbReply>>) -> (u16, String) {
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/api/lock/status") => (200, json!({
            "enabled": true, "available": true, "timeout": heartbeat::EVERY_OPEN,
            "timeoutLabel": "Until the console closes", "lockoutRemaining": 0,
            "options": [{"value": "every_open", "label": "Until the console closes", "seconds": null}],
        }).to_string()),
        ("POST", "/api/lock/unlock") => (200, json!({
            "ok": true, "token": "tok-sample", "timeout": heartbeat::EVERY_OPEN,
            "timeoutLabel": "Until the console closes", "ttl": 0,
        }).to_string()),
        ("GET", "/api/status") => (200, json!({"wifi": {"ssid": "SampleNet"}, "profile": "balanced"}).to_string()),
        ("POST", "/api/lock/revoke") => (200, json!({"ok": true}).to_string()),
        ("POST", "/api/lock/heartbeat") => hb.lock().unwrap().clone(),
        _ => (404, json!({"error": "unknown control endpoint"}).to_string()),
    }
}

// ---- helpers ---------------------------------------------------------------------------------

fn open_console(stub: &Stub, rp: &mut Replay) -> Session {
    app_route::Session::open_control_at("dashboard-control", Some(stub.port), VP, "balanced", Fresh::default(), NOW, rp)
        .expect("the console mounts")
}

/// Unlock through the console's own pad path (`submit()`), so the token arrives exactly as it does
/// on the device.
fn unlock(s: &mut Session) {
    let c = ctl(s);
    for d in [2u8, 4, 6, 8] {
        c.press_key(Key::Digit(d), NOW);
    }
    c.press_key(Key::Ok, NOW);
    c.settle(2_000); // FX50: the unlock answers on the console's request lane
    assert!(!c.locked, "the pad unlocked the console");
    assert!(c.token().is_some(), "the unlock kept a token");
}

fn open_unlocked(stub: &Stub, rp: &mut Replay) -> Session {
    let mut s = open_console(stub, rp);
    unlock(&mut s);
    s
}

fn ctl(s: &mut Session) -> &mut Control {
    s.control.as_mut().expect("the console is mounted")
}

/// One frame of the seam under test, at `t` on the MONOTONIC clock.
///
/// FX50: the beat's `POST /api/lock/heartbeat {}` leaves on the console's request lane, and its
/// answer is folded in where the frame step would (`merge_lock` + the `unlocked` latch). Each frame
/// therefore settles ONCE, bounded, so the count/state assertions below read exactly what the live
/// loop has on the wire and in hand after that frame — never a lowered expectation.
fn step(s: &mut Session, t: u64) -> bool {
    let moved = heartbeat::step(ctl(s), t);
    ctl(s).settle(2_000);
    moved
}

/// Drive the seam at the frame cadence over `[from, to)`, then land exactly on `to`.
fn run(s: &mut Session, from: u64, to: u64) {
    let mut t = from;
    while t < to {
        step(s, t);
        t += FRAME;
    }
    step(s, to);
}

// ---- the gates -------------------------------------------------------------------------------

/// The console is OPEN, but `CTRL_OPEN` is false: the arm gate refuses and no timer exists (`:11`).
#[test]
fn no_beat_while_the_console_is_closed() {
    let stub = Stub::start(hb_ok());
    let mut rp = replay();
    let mut s = open_unlocked(&stub, &mut rp);
    // `closed` alone: the token is deliberately KEPT, so only the open test can stop the beat.
    ctl(&mut s).closed = true;
    run(&mut s, 0, 120_000);
    assert!(stub.beats().is_empty(), "a closed console sends no keepalive: {:?}", stub.beats());
    assert!(!ctl(&mut s).beat.armed(), "no timer is armed while the console is closed");
}

/// No `CTRL_TOKEN` (the pad is still up): no timer (`:11`).
#[test]
fn no_beat_without_a_token() {
    let stub = Stub::start(hb_ok());
    let mut rp = replay();
    let mut s = open_console(&stub, &mut rp);
    assert!(ctl(&mut s).locked, "the console opened on the pad");
    run(&mut s, 0, 120_000);
    assert!(stub.beats().is_empty(), "no token, no beat: {:?}", stub.beats());
    assert!(!ctl(&mut s).beat.armed(), "no token means no timer at all (`:11`)");
}

/// `CTRL_LOCK_STATUS.enabled === false`: the arm gate refuses even with a token (`:11`).
#[test]
fn no_beat_when_the_lock_is_disabled() {
    let stub = Stub::start(hb_ok());
    let mut rp = replay();
    let mut s = open_unlocked(&stub, &mut rp);
    ctl(&mut s).lock.enabled = false;
    run(&mut s, 0, 120_000);
    assert!(stub.beats().is_empty(), "a disabled lock arms nothing: {:?}", stub.beats());
    assert!(!ctl(&mut s).beat.armed(), "`enabled === false` refuses to arm (`:11`)");
}

/// Any timeout other than exactly `every_open` refuses to arm (`:11`) — tested one by one.
#[test]
fn no_beat_for_any_other_timeout() {
    let stub = Stub::start(hb_ok());
    let mut rp = replay();
    let mut s = open_unlocked(&stub, &mut rp);
    let mut t = 0;
    for other in ["session", "until_reboot", "every_open ", "EVERY_OPEN", ""] {
        ctl(&mut s).lock.timeout = other.to_string();
        step(&mut s, t); // the arm attempt itself must be refused
        assert!(!ctl(&mut s).beat.armed(), "timeout {other:?} must not even arm the timer");
        run(&mut s, t, t + 90_000);
        assert!(stub.beats().is_empty(), "timeout {other:?} must not arm a beat: {:?}", stub.beats());
        t += 90_000;
    }
    // …and the very same console DOES beat once the cached timeout is back.
    ctl(&mut s).lock.timeout = heartbeat::EVERY_OPEN.to_string();
    run(&mut s, t, t + 30_000);
    assert_eq!(stub.beats().len(), 1, "re-armed once the timeout is every_open again");
}

/// `setInterval(beat,30000)`: exactly one beat per period, none early, none late, over four
/// periods on a pinned clock. The bytes on the wire are the 1.5.26 contract too.
#[test]
fn exactly_one_beat_per_period_on_a_pinned_clock() {
    let stub = Stub::start(hb_ok());
    let mut rp = replay();
    let mut s = open_unlocked(&stub, &mut rp);

    run(&mut s, 0, BEAT_MS - FRAME);
    assert!(stub.beats().is_empty(), "the first beat is a FULL period after arming: {:?}", stub.beats());
    step(&mut s, BEAT_MS);
    assert_eq!(stub.beats().len(), 1, "one beat at {BEAT_MS} ms");
    run(&mut s, BEAT_MS + FRAME, 2 * BEAT_MS - FRAME);
    assert_eq!(stub.beats().len(), 1, "no second beat inside the same period");
    step(&mut s, 2 * BEAT_MS);
    assert_eq!(stub.beats().len(), 2, "the second period fires on its boundary, not early");
    run(&mut s, 2 * BEAT_MS + FRAME, 4 * BEAT_MS);
    assert_eq!(stub.beats().len(), 4, "four periods, four beats: {:?}", stub.beats());

    // `api("/api/lock/heartbeat","POST",{})` with the console's own token (`:15`).
    let beats = stub.beats();
    let beat = beats.last().expect("a beat");
    assert_eq!(beat.method, "POST");
    assert_eq!(beat.body, "{}", "the empty JSON object body");
    assert_eq!(beat.token, "tok-sample", "`X-Dashboard-Token` rides every beat");
}

/// Closing STOPS the timer, and re-opening re-arms it from scratch — never two timers (`:10`).
#[test]
fn the_timer_stops_on_close_and_never_double_arms() {
    let stub = Stub::start(hb_ok());
    let mut rp = replay();
    let mut s = open_unlocked(&stub, &mut rp);
    run(&mut s, 0, 2 * BEAT_MS);
    assert_eq!(stub.beats().len(), 2, "two beats while open");

    ctl(&mut s).closed = true;
    run(&mut s, 2 * BEAT_MS + FRAME, 6 * BEAT_MS);
    assert_eq!(stub.beats().len(), 2, "closed: the timer is stopped, no catch-up burst: {:?}", stub.beats());

    ctl(&mut s).closed = false;
    step(&mut s, 6 * BEAT_MS); // re-arm: one full period out
    run(&mut s, 6 * BEAT_MS + FRAME, 7 * BEAT_MS - FRAME);
    assert_eq!(stub.beats().len(), 2, "a re-armed timer never fires immediately");
    step(&mut s, 7 * BEAT_MS);
    assert_eq!(stub.beats().len(), 3, "exactly one beat after the re-arm");
    run(&mut s, 7 * BEAT_MS + FRAME, 9 * BEAT_MS);
    assert_eq!(stub.beats().len(), 5, "and one per period again — never two per period: {:?}", stub.beats());
}

/// `CTRL_LOCK_STATUS={...CTRL_LOCK_STATUS,...r,unlocked:true}` (`:16`): the answer merges into the
/// cached status, leaving the fields it does not carry alone, and marks the session unlocked.
#[test]
fn a_beats_answer_merges_into_the_cached_status_and_marks_unlocked() {
    let stub = Stub::start(hb_ok());
    let mut rp = replay();
    let mut s = open_unlocked(&stub, &mut rp);
    assert!(!ctl(&mut s).beat.unlocked(), "nothing is unlocked before the first beat");
    stub.set_heartbeat((200, json!({
        "enabled": true, "timeout": heartbeat::EVERY_OPEN,
        "timeoutLabel": "Until idle", "lockoutRemaining": 7,
    }).to_string()));
    step(&mut s, 0);
    step(&mut s, BEAT_MS);
    assert_eq!(stub.beats().len(), 1);

    let c = ctl(&mut s);
    assert_eq!(c.lock.timeout_label, "Until idle", "the answer's field replaced the cached one");
    assert_eq!(c.lock.lockout_remaining, 7, "lockoutRemaining merged");
    assert_eq!(c.lock.timeout, heartbeat::EVERY_OPEN, "a timeout the answer omits is KEPT");
    assert_eq!(c.lock.options.len(), 1, "options the answer omits are kept");
    assert!(c.lock.available, "available the answer omits is kept");
    assert!(c.beat.unlocked(), "`unlocked:true` after the merge");
}

/// The empty `catch`: a 500 paints NO message and does not stop the following beats (`:17`).
#[test]
fn a_500_is_silent_and_the_beats_keep_coming() {
    let stub = Stub::start((500, json!({"error": "heartbeat exploded"}).to_string()));
    let mut rp = replay();
    let mut s = open_unlocked(&stub, &mut rp);
    run(&mut s, 0, 3 * BEAT_MS);
    assert_eq!(stub.beats().len(), 3, "a failed beat does not stop the timer: {:?}", stub.beats());
    let c = ctl(&mut s);
    assert!(c.msg.is_empty(), "no user-visible message from a failed beat: {:?}", c.msg);
    assert!(c.pin_notice.is_empty(), "no pad notice either: {:?}", c.pin_notice);
    assert!(!c.beat.unlocked(), "a failed beat merges nothing");
    assert_eq!(c.lock.timeout_label, "Until the console closes", "the cached status is untouched");
}

/// `beat`'s OWN re-check (`:39-40`): a beat armed a period earlier must NOT land if the console
/// closed or its timeout stopped being `every_open` in the meantime. This is the per-tick guard,
/// distinct from the arm gate — an armed timer is stopped, never sent.
#[test]
fn an_armed_beat_is_re_checked_before_it_lands() {
    let stub = Stub::start(hb_ok());
    let mut rp = replay();
    let mut s = open_unlocked(&stub, &mut rp);

    // (a) armed, then the console closes inside the period.
    step(&mut s, 0);
    assert!(ctl(&mut s).beat.armed(), "the console armed the timer");
    ctl(&mut s).closed = true;
    step(&mut s, BEAT_MS);
    assert!(stub.beats().is_empty(), "a re-checked beat after close sends nothing: {:?}", stub.beats());
    assert!(!ctl(&mut s).beat.armed(), "the failed re-check disarms the timer");

    // (b) armed, then the timeout is something else inside the period.
    ctl(&mut s).closed = false;
    step(&mut s, BEAT_MS);
    assert!(ctl(&mut s).beat.armed(), "re-opened: the timer is armed again");
    ctl(&mut s).lock.timeout = "session".into();
    step(&mut s, 2 * BEAT_MS);
    assert!(stub.beats().is_empty(), "a re-checked beat under another timeout sends nothing: {:?}", stub.beats());
    assert!(!ctl(&mut s).beat.armed(), "the failed re-check disarms the timer");
}

/// Changing the timeout away from `every_open` stops further beats; changing it back re-arms.
#[test]
fn changing_the_timeout_away_stops_and_back_rearms() {
    let stub = Stub::start(hb_ok());
    let mut rp = replay();
    let mut s = open_unlocked(&stub, &mut rp);
    run(&mut s, 0, BEAT_MS);
    assert_eq!(stub.beats().len(), 1, "one beat while every_open");

    ctl(&mut s).lock.timeout = "session".into();
    run(&mut s, BEAT_MS + FRAME, 4 * BEAT_MS);
    assert_eq!(stub.beats().len(), 1, "no beats under another timeout: {:?}", stub.beats());

    ctl(&mut s).lock.timeout = heartbeat::EVERY_OPEN.into();
    step(&mut s, 4 * BEAT_MS);
    run(&mut s, 4 * BEAT_MS + FRAME, 5 * BEAT_MS - FRAME);
    assert_eq!(stub.beats().len(), 1, "the re-arm waits a full period");
    step(&mut s, 5 * BEAT_MS);
    assert_eq!(stub.beats().len(), 2, "then beats again");
}

/// The loop must WAKE for a beat. With the seconds hidden its clock deadline is the next MINUTE,
/// so without this the 30 s `setInterval` (`control-lifecycle.js:19`) would fire up to 30 s late.
/// `wake_step_ms_at` is what `frame_step::deadline` reads (`frame.rs`, the `app:` field).
#[test]
fn the_frame_loop_wakes_for_the_next_beat() {
    let stub = Stub::start(hb_ok());
    let mut rp = replay();
    let mut s = open_unlocked(&stub, &mut rp);
    assert_eq!(s.wake_step_ms_at(0), None, "nothing armed yet: no wake request");
    step(&mut s, 0); // arms: the first beat is due one full period out
    assert_eq!(s.wake_step_ms_at(1_000), Some(BEAT_MS - 1_000), "wake at the armed deadline");
    step(&mut s, BEAT_MS); // the beat; the timer re-arms one period later
    assert_eq!(stub.beats().len(), 1);
    assert_eq!(s.wake_step_ms_at(BEAT_MS + 5), Some(BEAT_MS - 5), "the next period is a wake too");
    assert_eq!(s.wake_step_ms_at(3 * BEAT_MS), Some(0), "an overdue beat wakes at once, never underflows");
    ctl(&mut s).closed = true;
    step(&mut s, 2 * BEAT_MS); // the failed re-check disarms
    assert_eq!(s.wake_step_ms_at(2 * BEAT_MS), None, "a stopped timer asks for no wake");
}
