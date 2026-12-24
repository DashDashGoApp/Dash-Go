#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX16 (1) — the CALENDARS PAGE FREEZE.
//!
//! The device's report: opening Dashboard Control → Calendars "completely froze the device" — the
//! kiosk main thread sat at 100 % CPU for more than 4.5 minutes with no presents. Five symbolized
//! backtraces all sat in the same place: `wrap_text`'s swash shaper, reached from
//! `control_calmanager::shell_body` → `control_calpartners::act` during a REBUILD, and the samples
//! came in through `dragscroll.rs`'s `scroll_by` (a finger drag) as well as the tap path.
//!
//! Root cause, both halves:
//! * one rebuild of the page with the device's 14-row payload cost 158 ms on the rig RELEASE build
//!   (~1.2 s on the Pi Zero 2 W): `wrap_text` re-shaped the whole growing candidate line per word
//!   through the UNCACHED `measure`, and the measure-then-paint structure wrapped every description
//!   4-8 times;
//! * a finger drag rebuilds the whole console on EVERY motion event (`Session::scroll_by` →
//!   `rebuild_control`), so one flick queued dozens of those builds back to back: minutes of solid
//!   CPU and no frame in between.
//!
//! These gates measure the fixed build on the SAME payload shape and assert the loop stays idle.
mod common;

use std::time::Instant;

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::{Host, RunOpts, StaticScene, run};
use dashgo_kiosk::render::{load_faces, Replay};
use tiny_skia::Pixmap;

const NOW: i64 = 1_797_000_000_000;
/// The brief's acceptance: < 25 ms per rebuild on the rig release build (~200 ms on the device).
const BUILD_MS: f64 = 25.0;
/// A drag rebuilds the console once per motion event, so one event must cost about one frame
/// (16 ms) and NOT a visibly-queued 20 ms+ that never lets the input queue drain.
const DRAG_MS: f64 = 5.0;

fn rp() -> Replay {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    Replay::new(load_faces(&dir))
}

fn console(port: u16, rp: &mut Replay) -> Session {
    Session::open_control_at("dashboard-control", Some(port), (1920.0, 1080.0), "full", Fresh::default(), NOW, rp)
        .expect("the console mounts")
}

/// The painted hit box of `tag`, read from the console's own hit table (never a hard-coded pixel).
fn hit(s: &Session, tag: &str) -> [f64; 4] {
    s.control_build
        .as_ref()
        .expect("painted")
        .hits
        .iter()
        .find(|h| h.tag == tag)
        .unwrap_or_else(|| panic!("the console paints no `{tag}` hit box"))
        .rect
}

fn press_tag(s: &mut Session, tag: &str, rp: &mut Replay) {
    let r = hit(s, tag);
    s.tap_control(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, NOW, rp);
}

/// Is `tag` painted AND inside the page port (a hit box only exists there)?
fn onscreen(s: &Session, tag: &str) -> bool {
    s.control_build.as_ref().is_some_and(|b| b.hits.iter().any(|h| h.tag == tag))
}

/// Wheel down until `tag` is inside the port, then press it. The Calendars page is 3400 px tall, so
/// a card below the fold has no hit box until it is scrolled in — exactly what a household finger
/// does.
fn press_card(s: &mut Session, tag: &str, rp: &mut Replay) -> bool {
    for _ in 0..40 {
        if onscreen(s, tag) {
            press_tag(s, tag, rp);
            return true;
        }
        if !s.wheel_control(false, rp) {
            break;
        }
    }
    false
}

/// Wheel to the very bottom of the page; returns the number of steps that moved it.
fn to_bottom(s: &mut Session, rp: &mut Replay) -> usize {
    let mut n = 0;
    for _ in 0..60 {
        if !s.wheel_control(false, rp) {
            break;
        }
        n += 1;
    }
    n
}


// ---- the loop itself: no rebuild per frame ------------------------------------------------

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    presented: Vec<u64>,
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 {
        self.t
    }
    fn epoch_ms(&self) -> i64 {
        NOW + self.t as i64
    }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        match self.queue.first().map(|(t, _)| *t) {
            Some(at) if at <= limit => self.t = self.t.max(at),
            _ => {
                std::thread::sleep(std::time::Duration::from_micros(200));
                if limit != u64::MAX {
                    self.t = limit;
                }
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
        self.presented.push(self.t);
    }
}

fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, InputEvent::PointerDown { button: 1, x, y, t_ms: t }));
    q.push((t + 60, InputEvent::PointerUp { button: 1, x, y, t_ms: t + 60 }));
}

/// Through the REAL frame loop: open the console, switch to Calendars, then sit idle for 3 s. The
/// loop must present only the clock ticks (≤ 4) and must not re-read the manager document — the
/// device's symptom was the opposite: a rebuild on every frame deadline.
#[test]
fn the_open_calendars_page_does_not_rebuild_per_frame() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let stub = common::device_stub();
    let (tx, ty) = {
        let mut r = rp();
        let s = console(stub.port, &mut r);
        let h = hit(&s, "tab:calendars");
        (h[0] + h[2] / 2.0, h[1] + h[3] / 2.0)
    };
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    // The dashboard's own moon button is the console's launcher (triple tap).
    for i in 0..3u64 {
        press(&mut q, 100 + i * 180, 92.0, 1018.5);
    }
    press(&mut q, 900, tx, ty);
    q.sort_by_key(|(t, _)| *t);
    let mut h = FakeHost { t: 0, queue: q, presented: Vec::new() };
    let scene = format!("{}/fixtures/visual/scenes/dash_1920x1080.json", env!("CARGO_MANIFEST_DIR"));
    let mut src = StaticScene::load(&scene).expect("captured dashboard scene");
    let opts = RunOpts { port: Some(stub.port), seconds: Some(5_000), scene: None, png: None, messages: None };
    let _ = run(&mut h, &opts, &mut src, None);

    // The console is up on the Calendars page: the manager document was read exactly ONCE.
    let reqs = stub.requests();
    let reads = reqs.iter().filter(|r| *r == "GET /api/calendars/manage").count();
    assert_eq!(reads, 1, "the lazy card reads the manager document once, not per frame: {reqs:?}");
    // Idle window: nothing after the tab press (t=900) may present more than the clock's 1 Hz ticks.
    let idle: Vec<u64> = h.presented.iter().copied().filter(|t| *t > 1_200 && *t < 4_400).collect();
    assert!(
        idle.len() <= 4,
        "an idle console presents only its clock ticks, got {} frames at {:?}",
        idle.len(),
        idle
    );
    assert_eq!(reqs.iter().filter(|r| r.starts_with("POST")).count(), 0, "no write was made: {reqs:?}");
}
