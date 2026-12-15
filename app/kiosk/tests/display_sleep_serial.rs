//! Gate T6-C6 — the native display-sleep client against a loopback stub that counts POSTs and
//! their bodies. Replays the 9 cases of `app/tests/display-sleep-state-machine-smoke.mjs`
//! (tag v1.5.26; line cites below are that file) plus both reject paths and the Gate T6
//! DPMS-cycle test: off -> touch during flight -> exactly one corrective `on`, serials strictly
//! monotonic, nothing left pending.
//!
//! Harness shape borrowed from `tests/data_http.rs` (bind 127.0.0.1:0, spawn a thread, no
//! fixtures) and `tests/sse_reconnect.rs`. The stub is per-connection threaded so an `off`
//! response can be held open while a touch wakes the screen — the deferred-off race cannot be
//! expressed against a serial server.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use dashgo_kiosk::kiosk::displaysleep::{
    Clock, DisplaySleep, OFF_PATH, ON_PATH, Pending, Schedule, in_clock_range, parse_clock_minutes,
    post_and_complete, run_interaction, run_tick, spawn_interaction, spawn_tick,
};

// ---------------------------------------------------------------- loopback stub

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Ok,
    RejectOff,
    RejectOn,
    /// Hold the `/api/display/off` response until `release()` — the in-flight window.
    DeferOff,
}

#[derive(Clone, Debug)]
struct Rec {
    path: String,
    body: String,
}

struct Stub {
    port: u16,
    log: Arc<Mutex<Vec<Rec>>>,
    mode: Arc<Mutex<Mode>>,
    gate: Arc<(Mutex<bool>, Condvar)>,
}

impl Stub {
    fn start() -> Stub {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind loopback stub");
        let port = l.local_addr().unwrap().port();
        let log: Arc<Mutex<Vec<Rec>>> = Arc::new(Mutex::new(Vec::new()));
        let mode = Arc::new(Mutex::new(Mode::Ok));
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let (l_log, l_mode, l_gate) = (log.clone(), mode.clone(), gate.clone());
        thread::spawn(move || {
            for s in l.incoming() {
                let Ok(s) = s else { continue };
                let (log, mode, gate) = (l_log.clone(), l_mode.clone(), l_gate.clone());
                thread::spawn(move || serve(s, log, mode, gate));
            }
        });
        Stub { port, log, mode, gate }
    }

    fn set(&self, mode: Mode) {
        *self.mode.lock().unwrap() = mode;
    }

    /// Let a deferred `/api/display/off` response through.
    fn release(&self) {
        let (open, cv) = &*self.gate;
        *open.lock().unwrap() = true;
        cv.notify_all();
    }

    fn posts(&self) -> Vec<Rec> {
        self.log.lock().unwrap().clone()
    }

    fn count(&self, path: &str) -> usize {
        self.posts().iter().filter(|r| r.path == path).count()
    }

    fn last_path(&self) -> String {
        self.posts().last().map(|r| r.path.clone()).unwrap_or_default()
    }

    /// Wait (bounded, polled) until the stub has logged `n` requests — the test-only stand-in for
    /// "the POST is now on the wire". Returns false on timeout instead of hanging the suite.
    fn wait_posts(&self, n: usize) -> bool {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if self.posts().len() >= n {
                return true;
            }
            thread::sleep(Duration::from_millis(2));
        }
        false
    }
}

fn serve(mut sock: TcpStream, log: Arc<Mutex<Vec<Rec>>>, mode: Arc<Mutex<Mode>>, gate: Arc<(Mutex<bool>, Condvar)>) {
    let mut raw: Vec<u8> = Vec::new();
    let mut buf = [0u8; 4096];
    let head_end = loop {
        if let Some(p) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break p;
        }
        match sock.read(&mut buf) {
            Ok(0) => return,
            Ok(n) => raw.extend_from_slice(&buf[..n]),
            Err(_) => return,
        }
    };
    let head = String::from_utf8_lossy(&raw[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or_default().to_string();
    let path = request_line.split(' ').nth(1).unwrap_or_default().to_string();
    let mut len = 0usize;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                len = value.trim().parse().unwrap_or(0);
            }
        }
    }
    let mut body = raw[head_end + 4..].to_vec();
    while body.len() < len {
        match sock.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => body.extend_from_slice(&buf[..n]),
            Err(_) => break,
        }
    }
    body.truncate(len);
    log.lock().unwrap().push(Rec { path: path.clone(), body: String::from_utf8_lossy(&body).into_owned() });

    let mode = *mode.lock().unwrap();
    if mode == Mode::DeferOff && path == OFF_PATH {
        let (open, cv) = &*gate;
        let mut held = open.lock().unwrap();
        while !*held {
            held = cv.wait(held).unwrap();
        }
    }
    let reject = (mode == Mode::RejectOff && path == OFF_PATH) || (mode == Mode::RejectOn && path == ON_PATH);
    let resp = if reject {
        let body = "{\"error\":\"xset failed\"}";
        format!("HTTP/1.1 500 Internal Server Error\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body)
    } else {
        let body = "{\"ok\":true}";
        format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body)
    };
    let _ = sock.write_all(resp.as_bytes());
    let _ = sock.flush();
}

// ---------------------------------------------------------------- helpers

fn state() -> Arc<Mutex<DisplaySleep>> {
    Arc::new(Mutex::new(DisplaySleep::new()))
}

/// The mjs SETTINGS (:16): enabled, off 22:30, on 06:00 — a midnight-crossing window.
fn sched() -> Schedule {
    Schedule::new(true, "22:30", "06:00")
}

fn machine(s: &Arc<Mutex<DisplaySleep>>) -> DisplaySleep {
    s.lock().unwrap().clone()
}

const AT23: Clock = Clock { hour: 23, minute: 0 };
const AT07: Clock = Clock { hour: 7, minute: 0 };

// ---------------------------------------------------------------- case 1-9 (mjs order)

/// mjs:33-34 — `apiMode="reject-off"`: a failed screen-off leaves state exactly awake/clean, and
/// the tick that swallowed it does not reconcile (nothing was sleeping).
#[test]
fn js_case1_reject_off_leaves_clean_state() {
    let stub = Stub::start();
    stub.set(Mode::RejectOff);
    let s = state();
    let out = run_tick(&s, &sched(), AT23, false, stub.port);
    assert!(matches!(out.result.as_ref(), Some(Err(_))), "off must fail");
    assert!(!out.reconciled, "a failed off is not a wake");
    let m = machine(&s);
    assert!(!m.sleeping);
    assert_eq!(m.pending, Pending::None);
    assert!(!m.wake_override);
    assert!(!m.reconcile_pending);
    assert_eq!(stub.posts().len(), 1);
    assert_eq!(stub.posts()[0].path, OFF_PATH);
    // The body is the PIN-gate bypass (http_routes_post.go:29); nothing else is sent.
    assert_eq!(stub.posts()[0].body, r#"{"automatic":true}"#);
}

/// mjs:35 — `CTRL_OPEN=true`: the schedule is in range, but Control being open suppresses the
/// request entirely (JS :134).
#[test]
fn js_case2_ctrl_open_suppresses_off() {
    let stub = Stub::start();
    let s = state();
    let out = run_tick(&s, &sched(), AT23, true, stub.port);
    assert!(out.request.is_none(), "no request while Control is open");
    assert!(stub.posts().is_empty(), "nothing reached the server");
    assert!(!machine(&s).sleeping);
}

/// mjs:36 — the in-range tick with Control closed actually sleeps: one off POST who succeeded.
#[test]
fn js_case3_scheduled_off_posts_off() {
    let stub = Stub::start();
    let s = state();
    let out = run_tick(&s, &sched(), AT23, false, stub.port);
    assert!(matches!(out.result.as_ref(), Some(Ok(true))), "off succeeded");
    let m = machine(&s);
    assert!(m.sleeping);
    assert_eq!(m.pending, Pending::None);
    assert_eq!(stub.count(OFF_PATH), 1);
    assert_eq!(stub.last_path(), OFF_PATH);
    assert_eq!(m.request_serial, 1);
}

/// mjs:37 — `requestDisplayWake({override:true})`: wakes, raises the override (we are inside the
/// off-range), consumes one reconcile. Manual wake is not `automatic`, so the body is `{}`.
#[test]
fn js_case4_manual_wake_sets_override_and_reconciles() {
    let stub = Stub::start();
    let s = state();
    run_tick(&s, &sched(), AT23, false, stub.port);
    let req = s.lock().unwrap().begin_wake(false, true, AT23, &sched());
    assert_eq!(req.path(), ON_PATH);
    assert_eq!(req.body(), &b"{}"[..]);
    assert!(post_and_complete(&s, stub.port, req).unwrap());
    let m = machine(&s);
    assert!(!m.sleeping);
    assert!(m.wake_override, "manual wake inside the off-range holds the screen on");
    assert!(m.reconciles >= 1, "reconcileDisplayWake ran (JS counts.calendar/weather > 0)");
    assert!(!m.reconcile_pending, "the flag is one-shot");
    assert_eq!(stub.last_path(), ON_PATH);
}

/// mjs:38 — editing the schedule changes the signature, which drops the override and lets the
/// very next tick sleep again (:108-111 then :135-137).
#[test]
fn js_case5_schedule_signature_reset_resleeps() {
    let stub = Stub::start();
    let s = state();
    run_tick(&s, &sched(), AT23, false, stub.port);
    let req = s.lock().unwrap().begin_wake(false, true, AT23, &sched());
    post_and_complete(&s, stub.port, req).unwrap();
    assert!(machine(&s).wake_override);

    let edited = Schedule::new(true, "22:31", "06:00");
    let out = run_tick(&s, &edited, AT23, false, stub.port);
    assert!(matches!(out.result.as_ref(), Some(Ok(true))), "reslept after the schedule edit");
    let m = machine(&s);
    assert!(m.sleeping);
    assert!(!m.wake_override, "a new signature clears the override");
    assert_eq!(stub.count(OFF_PATH), 2);
    assert_eq!(m.request_serial, 3, "1=off 2=on 3=off");
}

/// mjs:39-40 — a physical `touchstart` while asleep wakes the screen and holds it: the following
/// scheduled tick sends nothing (:134). No corrective on is needed (no off was in flight).
#[test]
fn js_case6_touch_wake_override_holds() {
    let stub = Stub::start();
    let s = state();
    run_tick(&s, &sched(), AT23, false, stub.port);
    assert!(machine(&s).sleeping);
    let calls = stub.posts().len();
    let corrective = run_interaction(&s, &sched(), AT23, stub.port);
    assert!(corrective.is_none(), "no off in flight => no corrective on");
    let m = machine(&s);
    assert!(!m.sleeping);
    assert!(m.wake_override);
    assert_eq!(stub.count(ON_PATH), 0, "a clean wake posts nothing");
    let out = run_tick(&s, &sched(), AT23, false, stub.port);
    assert!(out.request.is_none());
    assert_eq!(stub.posts().len(), calls, "override suppresses the off");
}

/// mjs:41-42 — the off-range ends at 06:00 (midnight crossing): at 07:00 the override is cleared
/// and nothing is sent; a later edit + 23:00 tick sleeps again.
#[test]
fn js_case7_out_of_window_clears_override_then_resleeps() {
    let stub = Stub::start();
    let s = state();
    run_tick(&s, &sched(), AT23, false, stub.port);
    let req = s.lock().unwrap().begin_wake(false, true, AT23, &sched());
    post_and_complete(&s, stub.port, req).unwrap();
    let calls = stub.posts().len();

    run_tick(&s, &sched(), AT07, false, stub.port);
    assert!(!machine(&s).wake_override, "outside 22:30-06:00 the override is meaningless");
    assert_eq!(stub.posts().len(), calls, "already awake, nothing to do");

    let edited = Schedule::new(true, "22:32", "06:00");
    let out = run_tick(&s, &edited, AT23, false, stub.port);
    assert!(matches!(out.result.as_ref(), Some(Ok(true))));
    assert!(machine(&s).sleeping);
}

/// mjs:43 — the scheduled range starts (23:00 is in range, 07:00 is not): waking from the
/// scheduled end posts `on` automatically.
#[test]
fn js_case8_scheduled_wake_posts_on() {
    let stub = Stub::start();
    let s = state();
    run_tick(&s, &sched(), AT23, false, stub.port);
    assert!(machine(&s).sleeping);
    let out = run_tick(&s, &sched(), AT07, false, stub.port);
    assert!(matches!(out.result.as_ref(), Some(Ok(true))));
    assert!(!machine(&s).sleeping);
    assert_eq!(stub.last_path(), ON_PATH);
    assert_eq!(stub.posts().last().unwrap().body, r#"{"automatic":true}"#);
    assert!(machine(&s).reconciles >= 1, "sleeping -> awake reconciles");
}

/// mjs:44-45 — disabling the feature while asleep recovers: one automatic `on`, state awake.
#[test]
fn js_case9_disable_while_sleeping_wakes() {
    let stub = Stub::start();
    let s = state();
    run_tick(&s, &sched(), AT23, false, stub.port);
    let disabled = Schedule::new(false, "22:33", "06:00");
    let out = run_tick(&s, &disabled, AT23, false, stub.port);
    assert!(matches!(out.result.as_ref(), Some(Ok(true))));
    assert!(!machine(&s).sleeping);
    assert_eq!(stub.last_path(), ON_PATH);
}

// ---------------------------------------------------------------- extra contract cases

/// mjs:46-49 — the **deferred-off race**. An `off` is still on the wire when a `pointerdown`
/// arrives: the touch bumps the serial, drops the pending off, raises the override, and posts
/// exactly one corrective `on`. When the original off finally answers 200 it is stale and must
/// not mark the screen asleep.
#[test]
fn deferred_off_race_yields_one_corrective_on() {
    let stub = Stub::start();
    stub.set(Mode::DeferOff);
    let s = state();
    let sc = sched();

    let off = s.lock().unwrap().begin_sleep(true).expect("first sleep request");
    assert_eq!(machine(&s).pending, Pending::Off, "off is pending while in flight");
    let poster = {
        let s = s.clone();
        let port = stub.port;
        thread::spawn(move || post_and_complete(&s, port, off))
    };
    assert!(stub.wait_posts(1), "the off request never reached the stub");

    // `listeners.get("pointerdown")({})` — mjs:48.
    let corrective = run_interaction(&s, &sc, AT23, stub.port);
    let correct = corrective.expect("an off in flight forces a corrective on");
    assert!(correct.unwrap(), "the corrective on succeeded");
    {
        let m = machine(&s);
        assert!(!m.sleeping);
        assert!(m.wake_override);
        assert_eq!(m.pending, Pending::None, "the corrective on completed");
    }

    stub.release();
    assert!(!poster.join().unwrap().unwrap(), "the stale off result is discarded");
    let m = machine(&s);
    assert!(!m.sleeping, "a stale off must never put the screen to sleep");
    assert_eq!(m.pending, Pending::None);
    assert!(!m.reconcile_pending);
    assert_eq!(stub.count(OFF_PATH), 1);
    assert_eq!(stub.count(ON_PATH), 1, "exactly one corrective on");
    assert_eq!(m.request_serial, 3, "1=off, 2=serial bump, 3=corrective on");
}

/// Spec "both reject paths": a fresh `on` failure rolls the pending state back to *sleeping*
/// (JS :81-85) instead of leaving the screen believed awake.
#[test]
fn reject_on_rolls_back_to_sleeping() {
    let stub = Stub::start();
    let s = state();
    run_tick(&s, &sched(), AT23, false, stub.port);
    assert!(machine(&s).sleeping);
    stub.set(Mode::RejectOn);
    let out = run_tick(&s, &sched(), AT07, false, stub.port);
    assert!(matches!(out.result.as_ref(), Some(Err(_))));
    let m = machine(&s);
    assert!(m.sleeping, "wake failed, so the screen is still asleep");
    assert_eq!(m.pending, Pending::None);
}

/// A stale `on` result is discarded too: bump the serial between begin and complete.
#[test]
fn stale_on_completion_is_discarded() {
    let stub = Stub::start();
    let s = state();
    let req = s.lock().unwrap().begin_wake(true, false, AT23, &sched());
    assert_eq!(req.serial(), 1);
    {
        // A newer request (e.g. the settings UI forcing a wake) supersedes this one.
        let _ = s.lock().unwrap().begin_wake(true, false, AT23, &sched());
    }
    assert!(!post_and_complete(&s, stub.port, req).unwrap(), "serial 1 is stale");
}

/// Gate T6 (DPMS cycle): off -> touch during flight -> exactly one corrective `on`, serials
/// strictly monotonic across the whole cycle, nothing left pending, and the machine still works
/// afterwards (a later scheduled tick sleeps again with a higher serial).
#[test]
fn dpms_cycle_gate_off_touch_one_on() {
    let stub = Stub::start();
    stub.set(Mode::DeferOff);
    let s = state();
    let sc = sched();
    let mut serials: Vec<u64> = Vec::new();

    let off = s.lock().unwrap().begin_sleep(true).expect("off request");
    serials.push(off.serial());
    let poster = {
        let s = s.clone();
        let port = stub.port;
        thread::spawn(move || post_and_complete(&s, port, off))
    };
    assert!(stub.wait_posts(1));

    // Touch during the flight (two in a row: the second must be a no-op).
    let first = run_interaction(&s, &sc, AT23, stub.port).expect("corrective on");
    assert!(first.unwrap());
    serials.push(machine(&s).request_serial); // the corrective on's serial
    assert!(run_interaction(&s, &sc, AT23, stub.port).is_none(), "not sleeping and no off in flight");
    assert_eq!(machine(&s).request_serial, 3);

    stub.release();
    assert!(!poster.join().unwrap().unwrap());
    {
        let m = machine(&s);
        assert!(!m.sleeping);
        assert_eq!(m.pending, Pending::None, "nothing left pending");
        assert!(!m.reconcile_pending);
    }
    assert_eq!(stub.count(OFF_PATH), 1);
    assert_eq!(stub.count(ON_PATH), 1, "exactly one corrective on");
    assert!(serials.windows(2).all(|w| w[1] > w[0]), "serials strictly monotonic: {serials:?}");

    // And the cycle can start again: 07:00 clears the override, 23:00 sleeps afresh.
    run_tick(&s, &sc, AT07, false, stub.port);
    let out = run_tick(&s, &sc, AT23, false, stub.port);
    assert!(matches!(out.result.as_ref(), Some(Ok(true))));
    let m = machine(&s);
    assert!(m.sleeping);
    assert!(m.request_serial > 3, "serials never repeat: {}", m.request_serial);
    assert_eq!(stub.count(OFF_PATH), 2);
    assert_eq!(stub.count(ON_PATH), 1);
}

/// The loop-facing wrappers (what the parent wires into `frame::run`) must return immediately
/// and still fold the result back into the machine.
#[test]
fn spawn_helpers_post_off_the_caller_thread() {
    let stub = Stub::start();
    let s = state();
    assert!(spawn_tick(&s, &sched(), AT23, false, stub.port), "a sleep request was started");
    assert!(stub.wait_posts(1), "the off POST reached the stub");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !machine(&s).sleeping && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(2));
    }
    assert!(machine(&s).sleeping, "the spawned completion landed");
    assert!(!spawn_tick(&s, &sched(), AT23, false, stub.port), "already asleep");
    assert!(!spawn_interaction(&s, &sched(), AT23, stub.port), "awake again, nothing corrective");
    assert!(!machine(&s).sleeping);
}

// ---------------------------------------------------------------- schedule arithmetic (JS :1-9)

/// `minutesOfDay` (:1-5) and `inClockRange` (:6-9) exactly, including the clamping and the
/// equal-endpoint-matches-nothing rule.
#[test]
fn schedule_clock_arithmetic_matches_js() {
    assert_eq!(parse_clock_minutes("22:30"), Some(22 * 60 + 30));
    assert_eq!(parse_clock_minutes("6:00"), Some(360));
    assert_eq!(parse_clock_minutes("99:99"), Some(1439), "clamped, like Math.min(1439, …)");
    assert_eq!(parse_clock_minutes("22:5"), None, "two-digit minutes only");
    assert_eq!(parse_clock_minutes(""), None);
    assert_eq!(parse_clock_minutes("aa:bb"), None);

    // 22:30 -> 06:00 wraps; the start is inclusive, the end exclusive.
    let (s, e) = (Some(1350), Some(360));
    assert!(in_clock_range(23 * 60, s, e));
    assert!(in_clock_range(5 * 60 + 59, s, e));
    assert!(!in_clock_range(6 * 60, s, e));
    assert!(!in_clock_range(12 * 60, s, e));
    assert!(!in_clock_range(100, Some(600), Some(600)), "start == end is never in range");
    assert!(!in_clock_range(100, None, Some(600)));
    assert!(in_clock_range(600, Some(600), Some(601)), "same-day start inclusive");
    assert_eq!(Schedule::new(true, "22:30", "06:00").signature(), "true|22:30|06:00");
    assert_eq!(Schedule::new(false, "22:30", "06:00").signature(), "false|22:30|06:00");
}

/// The wire contract itself: `post_json` writes a POST with Content-Length and the exact body,
/// no PIN/token header, and surfaces a non-200 as an error (the same shape `get()` uses).
#[test]
fn post_json_wire_shape() {
    use dashgo_kiosk::data::http::post_json;
    let stub = Stub::start();
    let body = post_json(stub.port, OFF_PATH, br#"{"automatic":true}"#, 4096).unwrap();
    assert_eq!(body, b"{\"ok\":true}");
    assert_eq!(stub.posts()[0].path, OFF_PATH);
    assert_eq!(stub.posts()[0].body, "{\"automatic\":true}");
    stub.set(Mode::RejectOff);
    let e = post_json(stub.port, OFF_PATH, r#"{}"#.as_bytes(), 4096).unwrap_err().to_string();
    assert!(e.contains("500"), "status surfaces to the caller: {e}");
}
