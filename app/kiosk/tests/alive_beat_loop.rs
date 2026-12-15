#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! R1b / Gate T7 — the native kiosk's HANG beacon, exercised through the REAL frame loop.
//!
//! The launcher (`kiosk.sh`) kills a native child whose beacon has not been touched for
//! `DASH_KIOSK_HANG_SECONDS`. That watchdog is only sound if the loop writes the beacon on a
//! cadence that no other subsystem can stretch:
//!
//! * **seconds hidden, nothing else due** — an idle kiosk's only deadline would be the next whole
//!   minute (`next_tick`), so a 5 s cadence proves the beacon is a real `frame_step::Wake` source
//!   and not an accident of the clock tick;
//! * **display asleep** — the display-sleep machine suspends the lifecycle at the 60 s check
//!   (`settings-display-sleep.js:106-138`, `dsleep_wire`). The idle lanes stop, but the beacon
//!   must NOT: a sleeping screen is not a hung kiosk;
//! * **the loop stops** — the beat comes from the loop itself, so nothing writes after `run`
//!   returns (a helper thread would keep the file warm and defeat the whole watchdog).
//!
//! The beacon's own cadence ⇒ beats at t = 0, 5, 10, … simulated ms; the file's second field is
//! the monotonic `seq`, so the count after a run is the number of loop wakes that reached it.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::Settings;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::alive::BEAT_MS;
use dashgo_kiosk::kiosk::frame_step::{deadline, Wake};
use dashgo_kiosk::kiosk::{Host, Loader, RunOpts, StaticScene, Summary, run};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{Value, json};
use tiny_skia::Pixmap;

/// `DASHGO_KIOSK_ALIVE_FILE` / `DASHGO_KIOSK_STATE_DIR` are process-global: one run at a time.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------- loopback control stub

/// Answers every request `200 {"ok":true}` — enough for the display-off POST, and for the
/// dashboard fetch the loop starts on its first wake.
struct Stub {
    port: u16,
}

impl Stub {
    fn start() -> Stub {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind loopback stub");
        let port = l.local_addr().unwrap().port();
        thread::spawn(move || {
            for s in l.incoming() {
                if let Ok(s) = s {
                    thread::spawn(move || serve(s));
                }
            }
        });
        Stub { port }
    }
}

fn serve(mut sock: TcpStream) {
    let mut raw: Vec<u8> = Vec::new();
    let mut buf = [0u8; 4096];
    while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
        match sock.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => raw.extend_from_slice(&buf[..n]),
        }
    }
    let body = "{\"ok\":true}";
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = sock.write_all(resp.as_bytes());
    let _ = sock.flush();
}

// ---------------------------------------------------------------- virtual host

struct FakeHost {
    t: u64,
    base_epoch: i64,
    presented: usize,
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { self.base_epoch + self.t as i64 }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        // Let the fetch/POST threads run: virtual time advances instantly.
        thread::sleep(Duration::from_micros(300));
        if limit != u64::MAX {
            self.t = limit;
        }
        Vec::new()
    }

    fn present(&mut self, _pm: &Pixmap, _rects: &[[i32; 4]]) {
        self.presented += 1;
    }
}

/// A usable payload (non-empty `settings.raw` ⇒ `host::usable`) carrying these settings.
fn loader(raw: Value) -> Loader {
    Arc::new(move || {
        let mut d = DashboardData::default();
        d.settings = Settings::from_value(&raw);
        d
    })
}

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

/// Display sleep ON, with a window that starts now and reopens `ahead` minutes later.
fn sleep_window(ahead: i64, base: i64) -> Value {
    let t = Zone::load_default().local(base);
    let m = t.hour as i64 * 60 + t.min as i64;
    json!({
        "profile": "balanced",
        "showSeconds": false,
        "displaySleepEnabled": true,
        "displaySleepOff": hhmm(m),
        "displaySleepOn": hhmm(m + ahead),
    })
}

fn run_case(dir: &std::path::Path, port: Option<u16>, raw: Value, base: i64, seconds: u64) -> (Summary, u64, std::path::PathBuf) {
    let file = dir.join("dashgo-kiosk.alive");
    unsafe {
        std::env::set_var("DASHGO_KIOSK_ALIVE_FILE", &file);
        std::env::set_var("DASHGO_KIOSK_STATE_DIR", dir.join("state"));
    }
    std::fs::create_dir_all(dir.join("state")).expect("state dir");
    let mut src = StaticScene::load(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/visual/scenes/dash_1920x1080.json"))
        .expect("captured scene");
    let mut h = FakeHost { t: 0, base_epoch: base, presented: 0 };
    let opts = RunOpts { port, seconds: Some(seconds), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut src, Some(loader(raw)));
    (sum, h.t, file)
}

/// Beats recorded in the file: `"<pid> <seq>\n"` — the launcher reads the mtime, this test reads
/// the count, which is the same cadence seen from inside.
fn beats(file: &std::path::Path) -> u64 {
    let text = std::fs::read_to_string(file).expect("beacon file");
    text.split_whitespace().nth(1).and_then(|s| s.parse().ok()).expect("seq field")
}

#[test]
fn an_idle_loop_with_hidden_seconds_beats_every_cadence() {
    let _g = serial();
    let dir = temp_dir("hidden");
    // 30 s of loop time. The next whole minute is up to 60 s away and nothing else is due, so a
    // count of ~6 can only come from the beacon's own 5 s deadline.
    let (sum, t_end, file) = run_case(&dir, None, json!({"profile": "balanced", "showSeconds": false}), epoch_at_local(13, 7, 5), 30_000);
    assert_eq!(t_end, 30_000, "the virtual clock advanced the full run");
    assert!(sum.frames >= 1);
    let n = beats(&file);
    assert!(n >= 6, "expected a beat every {BEAT_MS} ms over 30 s, saw {n} (beacon seq)");
    assert!(n <= 7, "the beacon must not beat faster than its cadence, saw {n}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_screen_asleep_loop_keeps_beating() {
    let _g = serial();
    let dir = temp_dir("asleep");
    let base = epoch_at_local(22, 0, 30); // inside the sleep window
    let stub = Stub::start();
    let (sum, _t, file) = run_case(&dir, Some(stub.port), sleep_window(180, base), base, 70_000);
    assert_eq!(sum.ds_suspends, 1, "the display went off at the 60 s check (boot.js:125)");
    // 70 s of loop time ⇒ beats at 0, 5, …, 65 (the run breaks before beating at 70).
    let n = beats(&file);
    assert!(n >= 13, "a sleeping display must NOT stop the beacon: saw {n} beats over 70 s");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_stopped_loop_stops_beating() {
    let _g = serial();
    let dir = temp_dir("stopped");
    let (_sum, _t, file) = run_case(&dir, None, json!({"showSeconds": false}), epoch_at_local(13, 7, 5), 12_000);
    let after_run = beats(&file);
    thread::sleep(Duration::from_millis(150));
    assert_eq!(beats(&file), after_run, "the beacon is written by the loop, never by a thread of its own");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_wake_deadline_honours_the_beacon_even_suspended_and_hidden() {
    let now = 1_000_000u64;
    let w = Wake {
        now,
        next_clock: now + 58_000, // seconds hidden, next whole minute
        moving: None,
        fetching: None,
        msg_due: 0,
        alerts: None,
        anim: None,
        end: None,
        suspended: true, // display asleep: the idle lane's deadline is dropped
        idle: None,
        ds: Some(now + 59_000),
        app: None,
        map: None,
        mapfetch: None,
        surf: None,
        alive: now + BEAT_MS,
    };
    assert_eq!(deadline(w), now + BEAT_MS, "the beacon is the only source that must survive a suspend");
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("dashgo-alive-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&d).expect("temp dir");
    d
}
