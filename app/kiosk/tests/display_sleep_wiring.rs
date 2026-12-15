#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! T6-wire — the display-sleep client and the lifecycle wired into the LIVE frame loop,
//! end to end: the real `kiosk::run` over a virtual host, a captured scene and a loopback
//! control server that counts every POST.
//!
//! What each case holds the loop to (JS cites are tag v1.5.26):
//! * the 60 s `setInterval` (`boot.js:125`) → `checkDisplaySleep()` (`settings-display-sleep.js:106`)
//!   posts exactly one `/api/display/off` when the clock enters the scheduled window, and no more;
//! * a touch on a fully sleeping screen posts NOTHING — `noteDisplayWakeInteraction()` only sets
//!   the machine awake (`:88-96`) — and the touch is NOT swallowed, because the listener is
//!   `{capture:true,passive:true}` (`:99-101`, no `preventDefault`): it reaches the dashboard;
//! * a touch that races an in-flight `off` posts exactly one corrective `/api/display/on`
//!   (`:90-95`);
//! * no POST at all without a control port, or with display sleep disabled;
//! * the idle auto-return is re-based across a scheduled wake (`settings-idle-scroll.js:186-196`):
//!   it must not fire on the first post-resume pump, and must still fire one delay later;
//! * the cadence stays 60 s: one hour of loop time is 60 checks and one POST, never a storm.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::Settings;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::displaysleep::{OFF_PATH, ON_PATH, in_flight};
use dashgo_kiosk::kiosk::{Host, Loader, RunOpts, StaticScene, Summary, run};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{Value, json};
use tiny_skia::Pixmap;

// ---------------------------------------------------------------- loopback stub

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Ok,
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
    /// FX52: every request this stub has READ (pushed to `log`), so a case that intentionally
    /// leaves one on the wire can still wait for the others to go out.
    seen: Arc<(Mutex<usize>, Condvar)>,
}

impl Stub {
    fn start() -> Stub {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind loopback stub");
        let port = l.local_addr().unwrap().port();
        let log: Arc<Mutex<Vec<Rec>>> = Arc::new(Mutex::new(Vec::new()));
        let mode = Arc::new(Mutex::new(Mode::Ok));
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let seen: Arc<(Mutex<usize>, Condvar)> = Arc::new((Mutex::new(0), Condvar::new()));
        let (l_log, l_mode, l_gate, l_seen) = (log.clone(), mode.clone(), gate.clone(), seen.clone());
        thread::spawn(move || {
            for s in l.incoming() {
                let Ok(s) = s else { continue };
                let (log, mode, gate, seen) = (l_log.clone(), l_mode.clone(), l_gate.clone(), l_seen.clone());
                thread::spawn(move || serve(s, log, mode, gate, seen));
            }
        });
        Stub { port, log, mode, gate, seen }
    }

    fn set(&self, mode: Mode) {
        *self.mode.lock().unwrap() = mode;
    }

    fn release(&self) {
        let (open, cv) = &*self.gate;
        *open.lock().unwrap() = true;
        cv.notify_all();
    }

    fn posts(&self) -> Vec<Rec> {
        self.log.lock().unwrap().clone()
    }

    /// FX52: block until `n` requests have been read (bounded, so a missing request fails the
    /// case instead of hanging it). Used where a request is deliberately HELD on the wire, so
    /// the in-flight settle cannot apply.
    fn wait_seen(&self, n: usize) {
        let (count, cv) = &*self.seen;
        let mut c = count.lock().unwrap();
        while *c < n {
            let (c2, t) = cv.wait_timeout(c, Duration::from_secs(20)).unwrap();
            c = c2;
            assert!(!t.timed_out(), "only {} of {n} display-sleep requests reached the stub", *c);
        }
    }

    fn count(&self, path: &str) -> usize {
        self.posts().iter().filter(|r| r.path == path).count()
    }
}

fn serve(mut sock: TcpStream, log: Arc<Mutex<Vec<Rec>>>, mode: Arc<Mutex<Mode>>, gate: Arc<(Mutex<bool>, Condvar)>, seen: Arc<(Mutex<usize>, Condvar)>) {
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
    {
        let (count, cv) = &*seen;
        *count.lock().unwrap() += 1;
        cv.notify_all();
    }

    if *mode.lock().unwrap() == Mode::DeferOff && path == OFF_PATH {
        let (open, cv) = &*gate;
        let mut held = open.lock().unwrap();
        while !*held {
            held = cv.wait(held).unwrap();
        }
    }
    let body = "{\"ok\":true}";
    let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
    let _ = sock.write_all(resp.as_bytes());
    let _ = sock.flush();
}

// ---------------------------------------------------------------- virtual host

struct FakeHost {
    t: u64,
    /// Wall-clock epoch at `t == 0`; `epoch_ms()` is this plus the virtual time.
    base_epoch: i64,
    /// (deliver-at ms, event); sorted by time.
    queue: Vec<(u64, InputEvent)>,
    presented: usize,
    /// FX52: the port whose display-sleep effects this host settles before moving the clock
    /// (`None` = a case that deliberately leaves a POST on the wire).
    hold: Option<u16>,
    /// FX52: set once the loader has answered, so the clock cannot pass the 60 s check before the
    /// settings that arm the schedule exist (the check reads the synced prefs, not the payload).
    data: Arc<Gate>,
}

/// FX52 — the loader's answer is not ordered against this fake clock either: a settings payload
/// that lands after 60 s leaves the schedule DISABLED, so the first check posts nothing at all.
#[derive(Default)]
struct Gate {
    answered: std::sync::atomic::AtomicBool,
}

impl Gate {
    fn answered(&self) -> bool {
        self.answered.load(std::sync::atomic::Ordering::Acquire)
    }
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { self.base_epoch + self.t as i64 }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        // FX52: neither the loader's answer nor the 60 s check's POST is ordered against this
        // clock, which advances a whole deadline per 200 us of real time. A settings payload
        // that lands after 60 s leaves the schedule DISABLED (no check, no POST at all), and an
        // `off`/`on` still on the wire when virtual time passes has no suspend/resume to adopt.
        // So: no virtual time passes while either is outstanding. Bounded, so a broken worker
        // fails the case instead of hanging it.
        if limit > self.t {
            let wall = std::time::Instant::now();
            let mut hold = |done: &dyn Fn() -> bool, what: &str| {
                while !done() {
                    assert!(wall.elapsed() < Duration::from_secs(20), "{what} never completed");
                    std::thread::sleep(Duration::from_micros(200));
                }
            };
            hold(&|| self.data.answered(), "the data fetch");
            if let Some(port) = self.hold {
                hold(&|| in_flight(port) == 0, "the display-sleep POST");
            }
        }
        match self.queue.first().map(|(t, _)| *t) {
            Some(at) if at <= limit => self.t = self.t.max(at),
            _ => {
                std::thread::sleep(Duration::from_micros(200)); // let the POST/fetch threads run
                if limit != u64::MAX { self.t = limit; }
                return Vec::new();
            }
        }
        let mut out = Vec::new();
        while self.queue.first().is_some_and(|(t, _)| *t <= self.t) {
            out.push(self.queue.remove(0).1);
        }
        out
    }

    fn present(&mut self, _pm: &Pixmap, _rects: &[[i32; 4]]) {
        self.presented += 1;
    }
}

fn ptr(kind: &str, x: f64, y: f64, t: u64) -> InputEvent {
    match kind {
        "down" => InputEvent::PointerDown { button: 1, x, y, t_ms: t },
        "move" => InputEvent::PointerMove { button: 1, x, y, t_ms: t },
        _ => InputEvent::PointerUp { button: 1, x, y, t_ms: t },
    }
}

/// The loop's wall clock runs from local `hour:min:sec` (derived from a fixed instant, so the
/// test never depends on the day it runs).
fn epoch_at_local(hour: u32, min: u32, sec: u32) -> i64 {
    let z = Zone::load_default();
    let at = 1_800_000_000_000i64;
    let t = z.local(at);
    let midnight = at - (t.hour as i64 * 3600 + t.min as i64 * 60 + t.sec as i64) * 1000;
    midnight + (hour as i64 * 3600 + min as i64 * 60 + sec as i64) * 1000
}

fn hhmm(mins: i64) -> String {
    let m = mins.rem_euclid(24 * 60);
    format!("{:02}:{:02}", m / 60, m % 60)
}

/// A usable payload (non-empty `settings.raw` ⇒ `host::usable`) carrying these settings.
fn loader(raw: Value, gate: Arc<Gate>) -> Loader {
    Arc::new(move || {
        let mut d = DashboardData::default();
        d.settings = Settings::from_value(&raw);
        gate.answered.store(true, std::sync::atomic::Ordering::Release);
        d
    })
}

fn run_case(port: Option<u16>, raw: Value, base: i64, seconds: u64, queue: Vec<(u64, InputEvent)>) -> (Summary, FakeHost) {
    run_case_hold(port, raw, base, seconds, queue, port)
}

/// `hold` = the port whose display-sleep POSTs the host settles before moving the clock; `None`
/// leaves them on the wire (the in-flight-race case).
fn run_case_hold(port: Option<u16>, raw: Value, base: i64, seconds: u64, queue: Vec<(u64, InputEvent)>, hold: Option<u16>) -> (Summary, FakeHost) {
    let mut src = StaticScene::load(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/visual/scenes/dash_1920x1080.json"))
        .expect("captured scene");
    let data = Arc::new(Gate::default());
    let mut h = FakeHost { t: 0, base_epoch: base, queue, presented: 0, hold, data: Arc::clone(&data) };
    let opts = RunOpts { port, seconds: Some(seconds), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut src, Some(loader(raw, data)));
    (sum, h)
}

/// A window that starts `back` minutes ago and reopens `ahead` minutes from the base instant.
fn window(back: i64, ahead: i64, base: &i64) -> Value {
    let z = Zone::load_default();
    let t = z.local(*base);
    let m = t.hour as i64 * 60 + t.min as i64;
    json!({
        "displaySleepEnabled": true,
        "displaySleepOff": hhmm(m - back),
        "displaySleepOn": hhmm(m + ahead),
        "snapBackSeconds": 60,
    })
}

fn off_count(s: &Stub) -> usize { s.count(OFF_PATH) }
fn on_count(s: &Stub) -> usize { s.count(ON_PATH) }

// ---------------------------------------------------------------- cases

#[test]
fn schedule_window_posts_one_off_and_suspends_the_lifecycle() {
    let stub = Stub::start();
    let base = epoch_at_local(22, 0, 30);
    let raw = window(0, 180, &base);
    let (sum, _h) = run_case(Some(stub.port), raw, base, 70_000, vec![]);

    assert_eq!(sum.ds_ticks, 1, "one 60 s check in 70 s of loop time (boot.js:125)");
    assert_eq!(off_count(&stub), 1, "exactly one /api/display/off: {:?}", stub.posts());
    assert_eq!(on_count(&stub), 0, "the window is still open: no wake");
    assert_eq!(sum.ds_suspends, 1, "the lifecycle suspended when the display went off");
    assert_eq!(sum.ds_resumes, 0);
    let off = stub.posts().into_iter().find(|r| r.path == OFF_PATH).unwrap();
    assert!(off.body.contains("\"automatic\":true"), "the PIN-gate bypass body (http_routes_post.go:29): {}", off.body);
}

#[test]
fn touch_while_asleep_resumes_posts_nothing_and_still_reaches_the_dashboard() {
    let stub = Stub::start();
    let base = epoch_at_local(22, 0, 30);
    let raw = window(0, 180, &base);
    // a tap on an agenda title: if the wake swallowed it, no TAP would be logged
    let queue = vec![(70_000, ptr("down", 1700.0, 285.0, 70_000)), (70_150, ptr("up", 1700.0, 285.0, 70_150))];
    let (sum, _h) = run_case(Some(stub.port), raw, base, 80_000, queue);

    assert_eq!(off_count(&stub), 1);
    // settings-display-sleep.js:89-96 — `noteDisplayWakeInteraction` on a screen that is ALREADY
    // off only sets the machine awake; no `/api/display/on` is posted.
    assert_eq!(on_count(&stub), 0, "a touch on a sleeping screen posts nothing: {:?}", stub.posts());
    assert_eq!(sum.ds_suspends, 1);
    assert_eq!(sum.ds_resumes, 1, "the touch woke the machine -> lifecycle resume");
    assert_eq!(sum.taps.len(), 1, "passive listeners: the wake touch is a click too (JS :99-101)");
    let owner = sum.taps[0].owner.clone().unwrap_or_default();
    assert!(owner.contains("agtitle"), "the tap reached the dashboard, got {owner:?}");
}

#[test]
fn touch_racing_an_in_flight_off_posts_one_corrective_on() {
    let stub = Stub::start();
    stub.set(Mode::DeferOff);
    let base = epoch_at_local(22, 0, 30);
    let raw = window(0, 180, &base);
    let queue = vec![(65_000, ptr("down", 1700.0, 285.0, 65_000)), (65_150, ptr("up", 1700.0, 285.0, 65_150))];
    // FX52: this case NEEDS the off in flight across the whole run, so the host cannot settle on
    // it; wait instead for both requests to have reached the stub before asserting.
    let (sum, _h) = run_case_hold(Some(stub.port), raw, base, 75_000, queue, None);
    stub.wait_seen(2);
    stub.release();

    assert_eq!(off_count(&stub), 1, "the 60 s check's off is on the wire: {:?}", stub.posts());
    assert_eq!(on_count(&stub), 1, "one corrective on for the raced touch (JS :90-95)");
    let on = stub.posts().into_iter().find(|r| r.path == ON_PATH).unwrap();
    assert!(on.body.contains("\"automatic\":true"), "automatic wake body: {}", on.body);
    assert_eq!(sum.ds_suspends, 0, "the off never completed, so nothing suspended");
    assert_eq!(sum.ds_resumes, 0);
}

#[test]
fn no_port_and_disabled_post_nothing() {
    // (a) no control port: there is no server to put the screen to sleep.
    let base = epoch_at_local(22, 0, 30);
    let raw = window(0, 180, &base);
    let (sum, _h) = run_case(None, raw.clone(), base, 70_000, vec![]);
    assert_eq!(sum.ds_ticks, 0, "no port, no 60 s checks");
    assert_eq!(sum.ds_suspends, 0);

    // (b) a port, but display sleep disabled (the shipped default, settings-runtime.js:12).
    let stub = Stub::start();
    let mut off = raw;
    off["displaySleepEnabled"] = json!(false);
    let (sum, _h) = run_case(Some(stub.port), off, base, 70_000, vec![]);
    assert_eq!(sum.ds_ticks, 1, "the check still runs");
    assert_eq!((off_count(&stub), on_count(&stub)), (0, 0), "a disabled schedule posts nothing: {:?}", stub.posts());
    assert_eq!((sum.ds_suspends, sum.ds_resumes), (0, 0));

    // (c) no settings at all (a pre-DATA loop) behaves like the disabled default.
    let stub2 = Stub::start();
    let (sum, _h) = run_case(Some(stub2.port), json!({}), base, 70_000, vec![]);
    assert_eq!(sum.ds_ticks, 1);
    assert_eq!((off_count(&stub2), on_count(&stub2)), (0, 0), "empty settings = disabled: {:?}", stub2.posts());
}

#[test]
fn idle_return_is_rebased_across_a_scheduled_wake() {
    // Window 22:00-22:03 from 22:00:30: asleep at the 60 s check, woken by the 180 s one.
    // A drag up the AGENDA list at 10 s moves it off its home top (0) and arms the 60 s idle
    // return for ~70 s — INSIDE the sleep window; the return's only visible effect is that top
    // going back to 0, so an agenda drag is the observable the rebase test needs.
    let base = epoch_at_local(22, 0, 30);
    let raw = window(0, 3, &base);
    let drag = || {
        vec![
            (10_000, ptr("down", 1700.0, 500.0, 10_000)),
            (10_050, ptr("move", 1700.0, 400.0, 10_050)),
            (10_100, ptr("move", 1700.0, 300.0, 10_100)),
            (10_150, ptr("up", 1700.0, 300.0, 10_150)),
        ]
    };

    // (a) 5 s after the scheduled wake the region is still where the user left it: the overdue
    // return did NOT fire on the first post-resume pump.
    let stub = Stub::start();
    let (sum, _h) = run_case(Some(stub.port), raw.clone(), base, 185_000, drag());
    assert_eq!(off_count(&stub), 1, "asleep inside the window");
    assert_eq!(on_count(&stub), 1, "the schedule's `on` time woke it: {:?}", stub.posts());
    assert_eq!(sum.ds_resumes, 1);
    let ag = sum.scrolls.iter().find(|(n, _, _)| *n == "agenda").expect("agenda region");
    eprintln!("(a) agenda top={} max={} ticks={} resumes={}", ag.1, ag.2, sum.ds_ticks, sum.ds_resumes);
    assert!(ag.1 > 50.0, "no idle return right after resume: agenda top {} (max {})", ag.1, ag.2);

    // (b) one full delay after the resume the re-armed return DOES fire (the rebase re-arms, it
    // does not disable the feature).
    let stub = Stub::start();
    let (sum, _h) = run_case(Some(stub.port), raw, base, 250_000, drag());
    assert_eq!(on_count(&stub), 1);
    let ag = sum.scrolls.iter().find(|(n, _, _)| *n == "agenda").expect("agenda region");
    eprintln!("(b) agenda top={} max={} ticks={} resumes={}", ag.1, ag.2, sum.ds_ticks, sum.ds_resumes);
    assert!(ag.1 < 10.0, "the return fired ~60 s after resume: agenda top {} (max {})", ag.1, ag.2);
}

#[test]
fn sixty_second_cadence_posts_once_over_an_hour() {
    let stub = Stub::start();
    let base = epoch_at_local(22, 30, 0);
    let raw = json!({ "displaySleepEnabled": true, "displaySleepOff": "22:00", "displaySleepOn": "06:00" });
    let (sum, _h) = run_case(Some(stub.port), raw, base, 3_600_000, vec![]);

    assert_eq!(sum.ds_ticks, 60, "one check per 60 s of loop time (boot.js:125)");
    assert_eq!(off_count(&stub), 1, "one hour asleep is ONE off, not a storm: {:?}", stub.posts());
    assert_eq!(on_count(&stub), 0);
    assert_eq!(sum.ds_suspends, 1, "one suspend for one screen-off");
}
