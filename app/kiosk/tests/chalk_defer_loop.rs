//! F27b-3 — the CHALKBOARD-ONLY deferral of dashboard work, through the REAL loop.
//!
//! 1.5.26 parks dashboard work while the chalkboard is up and catches up when it closes:
//! * `chalkboardFocusActive()` = `CONFIG.pauseWhileOpen!==false && chalkboardIsOpen()`
//!   (`map-interactive.js:21-23`). It is the ONLY surface that defers: `deferDashboardWork(key,fn)`
//!   (`:24-28`) returns false — i.e. the caller runs the work at once — for the launcher, a popup,
//!   an app or the map.
//! * `deferDashboardWork` parks `fn` in `DASH_DEFERRED_WORK`, a `Map`: ONE entry per key, so a
//!   later deferral of the same key REPLACES the earlier one — however many minutes are missed,
//!   the catch-up runs once.
//! * `flushDeferredDashboardWork` (`:33-40`) runs each parked task ONCE, staggered `i*80` ms, and
//!   `resumeUiAfterOverlay` (`:49-54`) calls it after `clockResyncTimer()`, i.e. on the closing
//!   frame.
//! * the callers this chunk maps: `minute-visuals` (`boot.js:124` — the day rollover's
//!   `renderCalendar(); renderAgenda();` plus `applyNightDim(); updateStale(); applyPixelShift();
//!   checkTheme();`, `:110-123`), `weather-day-rollover` (`boot.js:120` — `loadWeather`),
//!   `calendar-refresh` (`boot.js:14`), `weather-refresh` (`boot.js:15`), `alerts-refresh`
//!   (`boot.js:17`).
//! * `checkDisplaySleep()` (`boot.js:125`) is OUTSIDE the deferral: the display-sleep check keeps
//!   running under the chalkboard.
//!
//! Natively the three data keys collapse into ONE: the kiosk loader is a single combined snapshot
//! (`data::DashboardData` — calendar, weather and alerts arrive together), so one parked DATA
//! request satisfies all three and the `i*80` ms stagger has nothing to stagger. That is stated in
//! [`dashgo_kiosk::kiosk::chalk_defer`] and asserted here as "exactly one extra fetch".
//!
//! Harness: the real `kiosk::run` over a `LiveScene` build with a fake host whose wall clock
//! follows the virtual one; the chalkboard is opened the way the operator opens it (launcher button
//! -> the chalkboard tile) and closed the way 1.5.26 closes it (`Escape`, `chalkboard.js:169`).
//! All payloads are synthetic (privacy); the control server is a loopback stub on port 0.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{Messages, Settings};
use dashgo_kiosk::input::keys::KeyEvent;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions::{Action, Date};
use dashgo_kiosk::kiosk::apps;
use dashgo_kiosk::kiosk::overlay::OverlaySlot;
use dashgo_kiosk::kiosk::regions;
use dashgo_kiosk::kiosk::surfaces;
use dashgo_kiosk::kiosk::{Host, LiveScene, Loader, RunOpts, SceneSource, run};
use dashgo_kiosk::render::{Replay, Scene, load_faces};
use dashgo_kiosk::time::tz::Zone;
use serde_json::json;
use tiny_skia::Pixmap;

/// 2026-06-10T00:13:20Z — the pinned wall clock: mid-morning in the device zone (no night dim
/// either way) and the loop's first whole-minute tick is at 60 000 ms of monotonic time.
const T0: i64 = 1_781_050_400_000;
const VP: [i32; 2] = [1920, 1080];

/// The first epoch on a whole minute (>= `from`) at which the LOCAL DAY has changed — i.e. some
/// instant within one minute after the next local midnight, derived from the loop's own zone.
fn next_day_start(z: &Zone, from: i64) -> i64 {
    let day = |t: i64| { let l = z.local(t); (l.year, l.month, l.day) };
    let d0 = day(from);
    let mut t = from;
    loop {
        t += 60_000;
        if day(t) != d0 { return t; }
    }
}

/// `DASHGO_KIOSK_STATE_DIR` and the message-options global are process-wide: one run at a time.
static SERIAL: Mutex<()> = Mutex::new(());
fn serial() -> MutexGuard<'static, ()> { SERIAL.lock().unwrap_or_else(|e| e.into_inner()) }

fn fonts() -> Option<String> {
    match std::env::var("DASHGO_KIOSK_FONTS") {
        Ok(f) => Some(f),
        Err(_) => { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)"); None }
    }
}

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "dgrun-f27b3-{tag}-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()));
    std::fs::create_dir_all(&d).expect("tmp dir");
    d
}

/// Synthetic dashboard. `cal_min` is `refreshCalMinutes`: the loop arms `next_cal` from the
/// ACCEPTED payload (`refresh::Pickup`), so `1` puts the next data fetch 60 s out.
fn data(texts: &[&str], cal_min: u64, pause: bool) -> DashboardData {
    let mut d = DashboardData::default();
    let mut m = Messages::compliments_from_value(&json!({
        "total": texts.len(),
        "messages": texts.iter().map(|t| json!({ "text": t, "origin": "custom" })).collect::<Vec<_>>(),
    }));
    m.raw_message_cache = json!({ "items": [] });
    d.messages = m;
    d.settings = Settings::from_value(&json!({
        "complimentSeconds": 600,
        "complimentMaxSeconds": 600,
        "complimentFadeMs": 0,
        "complimentProfile": "balanced",
        "showSeconds": false,
        "clock24": true,
        "refreshCalMinutes": cal_min,
        "refreshWxMinutes": cal_min,
    }));
    d.events.raw = json!({ "events": [] });
    d.pause_while_open = pause;
    d
}

// ───────────────────────────────────── the loopback control stub ──────────────────────────────

/// The control server the loop dials when it has a port. One thread per connection, so the
/// todo-stream long poll never blocks the chalkboard's `GET /api/chalkboard`.
struct Stub { port: u16, stop: Arc<AtomicBool> }

impl Stub {
    fn start() -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let s2 = stop.clone();
        thread::spawn(move || {
            for conn in listener.incoming() {
                if s2.load(Ordering::Relaxed) { break }
                let Ok(mut c) = conn else { continue };
                thread::spawn(move || {
                    let mut buf = vec![0u8; 65536];
                    let n = c.read(&mut buf).unwrap_or(0);
                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                    let mut it = text.lines().next().unwrap_or("").split(' ');
                    let method = it.next().unwrap_or("").to_string();
                    let path = it.next().unwrap_or("").to_string();
                    if path.starts_with("/api/oauth-display") {
                        let _ = c.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                        return;
                    }
                    let out = if path == "/api/chalkboard" && method == "GET" {
                        serde_json::json!({ "board": "dark", "strokes": [] })
                    } else {
                        serde_json::json!({})
                    };
                    let b = serde_json::to_vec(&out).unwrap();
                    let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len()).as_bytes());
                    let _ = c.write_all(&b);
                });
            }
        });
        Stub { port, stop }
    }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); }
}

// ───────────────────────────────────────────── the fake host ──────────────────────────────────

/// One presented frame: when, what rects, whether it was the whole page.
struct Pres { t: u64, rects: Vec<[i32; 4]>, full: bool }

type Q = Vec<(u64, InputEvent)>;

struct FakeHost {
    t: u64,
    base_epoch: i64,
    q: Q,
    pres: Vec<Pres>,
    /// the next time the operator wants a look-in (it can be far past the loop's own deadline)
    att: Option<u64>,
    hook: Option<Box<dyn FnMut(u64, &mut Q) -> Option<u64>>>,
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { self.base_epoch + self.t as i64 }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let mut limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        if let Some(a) = self.att { limit = limit.min(a.max(self.t + 1)); }
        let mut out = Vec::new();
        loop {
            if let Some(h) = self.hook.as_mut() {
                self.att = h(self.t, &mut self.q);
                if let Some(a) = self.att { limit = limit.min(a.max(self.t + 1)); }
            }
            while self.q.first().is_some_and(|(t, _)| *t <= self.t) {
                out.push(self.q.remove(0).1);
            }
            match self.q.first().map(|(t, _)| *t) {
                Some(at) if at <= limit => { self.t = at; }
                _ => break,
            }
        }
        if out.is_empty() {
            std::thread::sleep(std::time::Duration::from_micros(200)); // let the fetch thread run
            if limit != u64::MAX { self.t = limit; }
        }
        out
    }
    fn present(&mut self, _pm: &Pixmap, rects: &[[i32; 4]]) {
        let full = rects.iter().any(|r| r[2] - r[0] >= 1900 && r[3] - r[1] >= 1060);
        self.pres.push(Pres { t: self.t, rects: rects.to_vec(), full });
    }
}

// ───────────────────────────────────────────── the presses ────────────────────────────────────

fn press(q: &mut Q, t: u64, x: f64, y: f64) {
    q.push((t, InputEvent::PointerDown { button: 1, x, y, t_ms: t }));
    q.push((t + 30, InputEvent::PointerUp { button: 1, x, y, t_ms: t + 30 }));
}

fn escape(q: &mut Q, t: u64) {
    q.push((t, InputEvent::Key { key: KeyEvent::synthetic("Escape"), down: true }));
    q.push((t + 20, InputEvent::Key { key: KeyEvent::synthetic("Escape"), down: false }));
}

/// The dashboard geometry the operator presses, read off the painted boxes (never a constant).
struct Geom { launch: [f32; 4], tile: (f64, f64) }

fn centre(r: [f32; 4]) -> (f64, f64) { ((r[0] + r[2]) as f64 / 2.0, (r[1] + r[3]) as f64 / 2.0) }

/// The centre of the launcher's CHALKBOARD tile: the launcher is opened through the production
/// seam (`surfaces::dispatch` on `Action::AppLauncher`, exactly as the frame loop does) and the
/// tile box is read off `button.app-launcher-tile[<registry index>]`.
fn chalk_tile(d: &DashboardData, sc: &Scene, fdir: &str) -> (f64, f64) {
    let z = Zone::load_default();
    let l = z.local(T0);
    let today = Date::new(l.year as i32, l.month as u8, l.day as u8);
    let mut slot = OverlaySlot::new();
    let mut regs = regions::detect_scene(sc, &[]);
    let mut rp = Replay::new(load_faces(fdir));
    let line = surfaces::dispatch(&Action::AppLauncher, &mut slot, d, &z, today, None, sc, sc,
        (VP[0] as f64, VP[1] as f64), &mut regs, &mut rp);
    assert!(line.is_empty(), "the launcher opened: {line:?}");
    let idx = apps::all().iter().position(|a| a.id == "chalkboard").expect("the chalkboard is registered");
    let want = format!(">button.app-launcher-tile[{idx}]");
    let r = slot.active().expect("the launcher is open").items().iter()
        .find(|i| i.owner.as_deref().is_some_and(|k| k.ends_with(&want)))
        .and_then(|i| i.box_geom().map(|g| g.0))
        .unwrap_or_else(|| panic!("no painted tile for the chalkboard (looking for {want})"));
    // `box_geom` is `[left, top, width, height]`; the press goes to its CENTRE.
    let p = (r[0] as f64 + r[2] as f64 / 2.0, r[1] as f64 + r[3] as f64 / 2.0);
    // Non-vacuity: that point really resolves to the chalkboard tile through the loop's own hit
    // test (`surfaces::launcher_tile` -> `apps::tile_at`).
    assert_eq!(apps::tile_at(slot.active().expect("the launcher is open").items(), p.0, p.1),
        Some("chalkboard"), "the computed press must land on the chalkboard tile: {p:?}");
    p
}

fn geometry(d: &DashboardData, fdir: &str) -> Geom {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual");
    let mut src = LiveScene::load((VP[0] as u32, VP[1] as u32), &fixtures).expect("live scene source");
    let (sc, _) = src.build(d, T0);
    let launch = sc.items.iter()
        .find(|i| i.owner.as_deref().is_some_and(|o| o.contains("button.cb-launch#cblaunch")))
        .map(|i| i.bbox).expect("the lane paints #cblaunch");
    Geom { launch, tile: chalk_tile(d, &sc, fdir) }
}

// ───────────────────────────────────────────── the run ────────────────────────────────────────

/// Scene source that never refreshes sectionwise (a rollover takes the FULL rebuild path) and
/// records the wall clock of every build.
struct Counting { inner: LiveScene, epochs: Arc<Mutex<Vec<i64>>> }

impl SceneSource for Counting {
    fn build(&mut self, d: &DashboardData, epoch: i64) -> (Scene, f64) {
        self.epochs.lock().unwrap().push(epoch);
        self.inner.build(d, epoch)
    }
    fn refresh(&mut self, _d: &DashboardData, _e: i64) -> Option<dashgo_kiosk::kiosk::host::Refresh> { None }
    fn styles(&self) -> Option<&dashgo_kiosk::visual::styles::StyleTable> { self.inner.styles() }
}

struct Ran {
    host: FakeHost,
    sum: dashgo_kiosk::kiosk::summary::Summary,
    epochs: Arc<Mutex<Vec<i64>>>,
    /// how many times the loader ran (one per `spawn_fetch`, `host::spawn_fetch`)
    calls: Arc<AtomicUsize>,
}

fn drive(tag: &str, d: &DashboardData, t0: i64, run_ms: u64,
         hook: Box<dyn FnMut(u64, &mut Q) -> Option<u64>>, calls: Arc<AtomicUsize>) -> Ran {
    let dir = tmpdir(tag);
    unsafe { std::env::set_var("DASHGO_KIOSK_STATE_DIR", &dir) };
    dashgo_kiosk::kiosk::msgopts::forget(); // the options global outlives one run
    let stub = Stub::start();
    let mut h = FakeHost { t: 0, base_epoch: t0, q: Vec::new(), pres: Vec::new(), att: None, hook: Some(hook) };
    let epochs = Arc::new(Mutex::new(Vec::new()));
    let mut src = Counting {
        inner: LiveScene::load((VP[0] as u32, VP[1] as u32), &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual"))
            .expect("live scene source"),
        epochs: epochs.clone(),
    };
    let dd = d.clone();
    let c2 = calls.clone();
    let loader: Loader = Arc::new(move || { c2.fetch_add(1, Ordering::SeqCst); dd.clone() });
    let opts = RunOpts { port: Some(stub.port), seconds: Some(run_ms), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut src, Some(loader));
    drop(stub);
    Ran { host: h, sum, epochs, calls }
}

fn times(h: &FakeHost) -> Vec<(u64, bool)> { h.pres.iter().map(|p| (p.t, p.full)).collect() }

fn fulls(h: &FakeHost, from: u64, to: u64) -> Vec<u64> {
    h.pres.iter().filter(|p| p.full && p.t >= from && p.t < to).map(|p| p.t).collect()
}

/// The operator: `open` and `close` are the two moments the test owns; the chalkboard is opened
/// through the dashboard's own launcher (press `#cblaunch`, then the chalkboard tile) and closed
/// with `Escape` (`closeChalkboard`, `chalkboard.js:169`).
fn operator(g: Geom, open: u64, close: u64) -> Box<dyn FnMut(u64, &mut Q) -> Option<u64>> {
    let mut phase = 0u8;
    Box::new(move |now: u64, q: &mut Q| -> Option<u64> {
        match phase {
            0 if now >= open => {
                let (x, y) = centre(g.launch);
                press(q, now + 40, x, y);
                phase = 1;
                Some(now + 300) // a frame in between: the launcher is up before the tile press
            }
            1 if now >= open + 300 => {
                press(q, now + 40, g.tile.0, g.tile.1);
                phase = 2;
                Some(now + 400)
            }
            2 if now >= close => {
                escape(q, now + 40);
                phase = 3;
                Some(now + 100)
            }
            0 => Some(open),
            1 => Some(open + 300),
            _ if phase == 2 => Some(close),
            _ => None,
        }
    })
}

// ──────────────────────────────────────── (a) the minute pass ────────────────────────────────

/// `boot.js:124` — `deferDashboardWork("minute-visuals", visualMinute)` (`map-interactive.js:24-28`
/// with `chalkboardFocusActive()` `:21-23`): under the chalkboard the once-a-minute pass is
/// PARKED, and `flushDeferredDashboardWork` (`:33-40`) runs it ONCE on the closing frame — the Map
/// holds one task per key, so two missed minutes still catch up once.
#[test]
fn the_minute_pass_is_parked_under_the_chalkboard_and_runs_once_on_close() {
    let _g = serial();
    let Some(fdir) = fonts() else { return };
    let d = data(&["Message one", "Message two"], 600, true);
    let g = geometry(&d, &fdir);
    let calls = Arc::new(AtomicUsize::new(0));
    let r = drive("minute", &d, T0, 140_000, operator(g, 5_000, 130_000), calls);
    // premise: the chalkboard really opened (the launcher's full paint, then the app's)
    assert!(!fulls(&r.host, 5_040, 7_000).is_empty(), "the chalkboard never opened: {:?}", times(&r.host));
    // 1. nothing repaints the whole page while the chalkboard is up: the 60 s and 120 s passes are
    //    parked, not run (`visualMinute` never executes)
    let under = fulls(&r.host, 7_000, 130_000);
    assert!(under.is_empty(), "the minute pass ran under the chalkboard at {under:?}; frames {:?}", times(&r.host));
    // 2. the closing frame catches up ONCE — two missed minutes, one pass
    let after = fulls(&r.host, 130_000, 140_000);
    assert_eq!(after.len(), 1, "exactly ONE catch-up present on the close: {after:?} (all: {:?})", times(&r.host));
    assert!(after[0] <= 130_300, "the catch-up landed on the closing frame: {}", after[0]);
    // 3. the pass itself ran exactly once: a per-missed-minute flush would show 2 (M3)
    assert_eq!(r.sum.minute_passes, 1, "one once-a-minute pass under the whole chalkboard visit");
}

/// The same minute pass under a SURFACE THAT IS NOT THE CHALKBOARD (the launcher): 1.5.26 keeps
/// night dim and the burn-in shift running there (`boot.js:124` defers only for the chalkboard), so
/// the 60 s boundary still repaints the whole page. Regression guard for F27b-2's behaviour.
#[test]
fn the_launcher_still_gets_the_minute_pass() {
    let _g = serial();
    let Some(fdir) = fonts() else { return };
    let d = data(&["Message one", "Message two"], 1, true);
    let g = geometry(&d, &fdir);
    let calls = Arc::new(AtomicUsize::new(0));
    let (mut opened, mut closed) = (false, false);
    let hook = Box::new(move |now: u64, q: &mut Q| -> Option<u64> {
        if !opened {
            if now < 5_000 { return Some(5_000); }
            let (x, y) = centre(g.launch);
            press(q, now + 40, x, y);
            opened = true;
            return Some(6_000);
        }
        if !closed {
            if now < 130_000 { return Some(130_000); }
            press(q, now + 40, 4.0, 4.0); // a press outside the panel closes the launcher
            closed = true;
        }
        None
    });
    let r = drive("launcher", &d, T0, 140_000, hook, calls.clone());
    assert!(!fulls(&r.host, 5_040, 7_000).is_empty(), "the launcher never opened: {:?}", times(&r.host));
    // the 60 s pass runs UNDER the launcher (the chalkboard is not open)
    let at60 = fulls(&r.host, 59_900, 60_600);
    assert!(!at60.is_empty(), "the minute pass must still run under the launcher: {:?}", times(&r.host));
    assert!(r.sum.minute_passes >= 2, "two whole minutes ran under the launcher: {}", r.sum.minute_passes);
}

// ─────────────────────────────────────── (a') the day rollover ──────────────────────────────

/// `boot.js:110-121` — the day change is detected INSIDE `visualMinute` (`lastDay` is only written
/// there), so while the chalkboard is up a midnight is not rolled: no rebuild, no full paint. The
/// close catches it up with exactly ONE rebuild, on the closing frame.
#[test]
fn a_midnight_rollover_under_the_chalkboard_waits_for_the_close() {
    let _g = serial();
    let Some(fdir) = fonts() else { return };
    let d = data(&["Message one", "Message two"], 600, true);
    let g = geometry(&d, &fdir);
    let z = Zone::load_default();
    let mid = next_day_start(&z, T0);
    let base = mid - 120_000; // t = 120 s is a whole minute just past that midnight
    let calls = Arc::new(AtomicUsize::new(0));
    let r = drive("rollover", &d, base, 190_000, operator(g, 30_000, 180_000), calls);
    assert!(!fulls(&r.host, 30_040, 31_000).is_empty(), "the chalkboard never opened: {:?}", times(&r.host));
    let e = r.epochs.lock().unwrap().clone();
    // while the chalkboard was up: no build crossed the local midnight
    let up: Vec<i64> = e.iter().copied().filter(|x| *x < base + 180_000).collect();
    assert!(up.iter().all(|x| *x < mid), "a build crossed midnight while the chalkboard was up: {up:?} (midnight {mid})");
    assert!(fulls(&r.host, 31_000, 180_000).is_empty(), "the rollover rebuilt under the chalkboard; frames {:?}", times(&r.host));
    // on the close: ONE rebuild, on the closing frame, for the new day
    let after: Vec<i64> = e.iter().copied().filter(|x| *x >= mid).collect();
    assert_eq!(after.len(), 1, "exactly one catch-up build on the close: {e:?}");
    assert!(after[0] - base <= 180_200, "the catch-up build lands on the closing frame: {}", after[0] - base);
    assert_eq!(r.sum.rebuilds, e.len(), "every build is counted: {e:?}");
    let f = fulls(&r.host, 180_000, 190_000);
    assert_eq!(f.len(), 1, "one whole-page present on the close: {f:?}");
}

// ────────────────────────────────────────── (b) the data fetch ───────────────────────────────

/// `boot.js:14-17` — `runOrDeferDashboardWork("calendar-refresh"/"weather-refresh"/
/// "alerts-refresh", …)`: while the chalkboard is focus-active no fetch STARTS and a finished one
/// is not adopted (`weather.js:63` defers the paint, `event-cache.js:163` the render). The
/// deadlines are left where they are, so the first frame after the close starts ONE fetch — the
/// native loader is a single combined snapshot, so one fetch is the whole catch-up.
#[test]
fn a_data_refresh_due_under_the_chalkboard_is_fetched_once_on_close() {
    let _g = serial();
    let Some(fdir) = fonts() else { return };
    let d = data(&["Message one", "Message two"], 1, true); // a fetch is due at ~60 s
    let g = geometry(&d, &fdir);
    let calls = Arc::new(AtomicUsize::new(0));
    let at_close = Arc::new(AtomicUsize::new(0));
    let (c, ac) = (calls.clone(), at_close.clone());
    let mut op = operator(g, 10_000, 130_000);
    let hook = Box::new(move |now: u64, q: &mut Q| -> Option<u64> {
        if now >= 130_000 && ac.load(Ordering::SeqCst) == 0 { ac.store(c.load(Ordering::SeqCst), Ordering::SeqCst); }
        op(now, q)
    });
    let r = drive("fetch", &d, T0, 145_000, hook, calls.clone());
    assert!(!fulls(&r.host, 10_040, 11_000).is_empty(), "the chalkboard never opened: {:?}", times(&r.host));
    let at_close = at_close.load(Ordering::SeqCst);
    assert_eq!(at_close, 1, "only the startup fetch ran; the 60 s and 120 s ones were parked (M1)");
    let total = r.calls.load(Ordering::SeqCst);
    assert_eq!(total, 2, "exactly ONE catch-up fetch after the close (one key, one combined loader)");
    assert_eq!(r.sum.data_loads, 2, "the catch-up was adopted once: {}", r.sum.data_loads);
}

// ────────────────────────────────────── (c) other surfaces: data ────────────────────────────

/// The data mirror of the launcher guard: under the launcher (not the chalkboard) the refresh
/// fetches on time — 1.5.26 defers only for the chalkboard.
#[test]
fn the_launcher_still_gets_the_data_refresh() {
    let _g = serial();
    let Some(fdir) = fonts() else { return };
    let d = data(&["Message one", "Message two"], 1, true);
    let g = geometry(&d, &fdir);
    let calls = Arc::new(AtomicUsize::new(0));
    let at_close = Arc::new(AtomicUsize::new(0));
    let (c, ac) = (calls.clone(), at_close.clone());
    let (mut opened, mut closed) = (false, false);
    let hook = Box::new(move |now: u64, q: &mut Q| -> Option<u64> {
        if !opened {
            if now < 5_000 { return Some(5_000); }
            let (x, y) = centre(g.launch);
            press(q, now + 40, x, y);
            opened = true;
            return Some(6_000);
        }
        if !closed {
            if now < 130_000 { return Some(130_000); }
            ac.store(c.load(Ordering::SeqCst), Ordering::SeqCst);
            press(q, now + 40, 4.0, 4.0);
            closed = true;
        }
        None
    });
    let r = drive("launcher-fetch", &d, T0, 145_000, hook, calls.clone());
    assert!(!fulls(&r.host, 5_040, 7_000).is_empty(), "the launcher never opened: {:?}", times(&r.host));
    let n = at_close.load(Ordering::SeqCst);
    assert!(n >= 2, "the refresh fetches on time under the launcher (saw {n}, M2)");
    assert!(r.sum.data_loads >= 2, "and the payloads were adopted: {}", r.sum.data_loads);
}

// ──────────────────────────────────── (d) pauseWhileOpen: false ─────────────────────────────

/// `chalkboardFocusActive()` is `CONFIG.pauseWhileOpen!==false && chalkboardIsOpen()`
/// (`map-interactive.js:21-23`): with the setting off NOTHING is deferred, even for the chalkboard.
#[test]
fn pause_while_open_false_defers_nothing_under_the_chalkboard() {
    let _g = serial();
    let Some(fdir) = fonts() else { return };
    let d = data(&["Message one", "Message two"], 1, false); // the setting OFF
    let g = geometry(&d, &fdir);
    let calls = Arc::new(AtomicUsize::new(0));
    let at_close = Arc::new(AtomicUsize::new(0));
    let (c, ac) = (calls.clone(), at_close.clone());
    let mut op = operator(g, 5_000, 130_000);
    let hook = Box::new(move |now: u64, q: &mut Q| -> Option<u64> {
        if now >= 130_000 && ac.load(Ordering::SeqCst) == 0 { ac.store(c.load(Ordering::SeqCst), Ordering::SeqCst); }
        op(now, q)
    });
    let r = drive("off", &d, T0, 145_000, hook, calls.clone());
    assert!(!fulls(&r.host, 5_040, 7_000).is_empty(), "the chalkboard never opened: {:?}", times(&r.host));
    let at60 = fulls(&r.host, 59_900, 60_600);
    assert!(!at60.is_empty(), "setting off: the minute pass runs under the chalkboard: {:?}", times(&r.host));
    let n = at_close.load(Ordering::SeqCst);
    assert!(n >= 2, "setting off: the data refresh runs under the chalkboard (saw {n}, M4)");
    assert!(r.sum.minute_passes >= 2, "two whole minutes ran: {}", r.sum.minute_passes);
}

// ─────────────────────────────────── (e) display sleep is NOT deferred ──────────────────────

/// `checkDisplaySleep()` is the last line of the SAME 60 s interval (`boot.js:125`) and it is NOT
/// inside `visualMinute`, so the deferral never touches it: the display-sleep evaluation keeps
/// running while the chalkboard is up.
#[test]
fn display_sleep_checks_are_not_deferred() {
    let _g = serial();
    let Some(fdir) = fonts() else { return };
    let d = data(&["Message one", "Message two"], 600, true);
    let g = geometry(&d, &fdir);
    let calls = Arc::new(AtomicUsize::new(0));
    let r = drive("dsleep", &d, T0, 140_000, operator(g, 5_000, 130_000), calls);
    assert!(!fulls(&r.host, 5_040, 7_000).is_empty(), "the chalkboard never opened: {:?}", times(&r.host));
    assert!(r.sum.ds_ticks >= 2, "the 60 s display-sleep check runs under the chalkboard: {}", r.sum.ds_ticks);
    assert_eq!(r.sum.minute_passes, 1, "premise: the minute pass really was parked");
}
