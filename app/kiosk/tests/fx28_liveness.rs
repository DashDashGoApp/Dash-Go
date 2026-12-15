#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX28: the kiosk must survive its own worst day. These are the LOOP gates for panic containment:
//!
//! * a panic in the scene-build/paint/present step is logged ONCE (payload + location) and the loop
//!   runs on with the last good frame;
//! * a panic storm (4 inside 60 s) is a broken binary, not a bad frame — the loop leaves and the run
//!   reports `panic_limit`, which `main` turns into a non-zero exit (a `crash` strike in `kiosk.sh`);
//! * a display connection that dies at PRESENT (the FX28 x11 path) ends the run cleanly, exactly
//!   like FX7's dead-input-pump path: one frame on the glass, no panic, status 0.
//!
//! The guard writes each line to stdout (the runtime log channel, like `SCENE`/`MSG`/`STATS`) AND
//! keeps it, so `Summary::panic_lines` carries the exact text the session log got — asserted here.
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, Loader, RunOpts, SceneSource, StaticScene, run};
use dashgo_kiosk::render::Scene;
use serde_json::json;
use tiny_skia::Pixmap;

/// A PINNED wall clock (midday), so night dim / minute passes cannot change what these runs paint.
const T0_EPOCH_MS: i64 = 1_781_050_400_000;

struct FakeHost {
    t: u64,
    /// every present the loop made, including the boot frame
    presents: usize,
    /// present panics: the first `panic_after` calls succeed, then each one panics
    panic_after: usize,
    /// the display dies on the first present (the x11 teardown case)
    die_at_present: bool,
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { T0_EPOCH_MS + self.t as i64 }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        std::thread::sleep(Duration::from_micros(300));
        if let Some(ms) = timeout_ms {
            if ms != u64::MAX { self.t = self.t.saturating_add(ms); }
        }
        Vec::new()
    }
    fn present(&mut self, _pm: &Pixmap, _rects: &[[i32; 4]]) {
        self.presents += 1;
        if self.panic_after > 0 && self.presents > self.panic_after {
            panic!("FX28 injected present panic #{}", self.presents);
        }
    }
    /// FX7-T3's rule, extended to the present path (FX28): a dead connection is a normal end.
    fn alive(&self) -> bool { !(self.die_at_present && self.presents > 0) }
}

fn host(panic_after: usize, die_at_present: bool) -> FakeHost {
    FakeHost { t: 0, presents: 0, panic_after, die_at_present }
}

/// The captured display list: a real clock rect, so the loop wakes and presents once a second.
fn capture() -> StaticScene {
    StaticScene::load(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/visual/scenes/dash_1920x1080.json"))
        .expect("captured scene fixture")
}

/// `usable()` data, so the first fetch rebuilds the scene (the build then runs INSIDE the loop).
fn loader() -> Loader {
    Arc::new(|| {
        let mut d = DashboardData::default();
        d.settings.raw = json!({ "timezone": "America/Chicago", "clock24": true });
        d
    })
}

/// A scene source whose `build` panics on the `nth` call (the injected fault), and works otherwise.
struct PanicBuild {
    inner: StaticScene,
    calls: Arc<AtomicUsize>,
    nth: usize,
}

impl SceneSource for PanicBuild {
    fn build(&mut self, data: &DashboardData, epoch_ms: i64) -> (Scene, f64) {
        let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        if n == self.nth { panic!("FX28 injected build panic"); }
        self.inner.build(data, epoch_ms)
    }
}

/// TASK 1: one panic in the build step is LOGGED with its payload + location, and the loop runs on.
#[test]
fn a_panic_in_the_build_step_is_logged_and_the_loop_runs_on() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut src = PanicBuild { inner: capture(), calls: Arc::clone(&calls), nth: 2 };
    let mut h = host(0, false);
    let opts = RunOpts { port: None, seconds: Some(3_500), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut src, Some(loader()));

    assert_eq!(calls.load(Ordering::SeqCst), 2, "the startup build + the injected one");
    assert_eq!(sum.panics, 1, "one panic contained: {}", sum.panics);
    assert!(!sum.panic_limit, "one panic is a bad frame, not a storm");
    let line = sum.panic_lines.iter().find(|l| l.starts_with("PANIC step=paint"))
        .unwrap_or_else(|| panic!("no PANIC line for the frame: {:?}", sum.panic_lines));
    assert!(line.contains("payload=FX28 injected build panic"), "{line}");
    assert!(line.contains(" at tests/fx28_liveness.rs:"), "payload + location: {line}");
    assert_eq!(sum.panic_lines.len(), 1, "logged exactly once: {:?}", sum.panic_lines);
    // the loop ran ON: clock ticks kept presenting after the panic
    assert!(sum.frames >= 2, "frames after the panic: {}", sum.frames);
    assert!(sum.elapsed_ms >= 3_000, "the run went the whole way: {}ms", sum.elapsed_ms);
}

/// TASK 1 (policy): 4 panics inside 60 s trip the bounded exit — the run reports `panic_limit`.
#[test]
fn four_panics_close_together_trip_the_panic_limit() {
    let mut src = capture();
    let mut h = host(1, false); // the boot frame presents; every later one panics
    let opts = RunOpts { port: None, seconds: Some(60_000), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut src, None);

    assert_eq!(sum.panics, 4, "four panics contained before the storm policy: {}", sum.panics);
    assert!(sum.panic_limit, "the limit latched — `main` exits 3 so kiosk.sh counts a strike");
    assert!(sum.elapsed_ms < 10_000, "the loop left at the 4th panic, not at `--seconds` ({}ms)", sum.elapsed_ms);
    assert_eq!(h.presents, 5, "one boot present + four panicking ones: {}", h.presents);
    assert!(sum.panic_lines.iter().any(|l| l.contains("PANIC LIMIT 4 panics in 60s")),
        "the PANIC LIMIT line: {:?}", sum.panic_lines);
    assert_eq!(sum.panic_lines.iter().filter(|l| l.starts_with("PANIC step=paint")).count(), 4,
        "each contained panic logged exactly once: {:?}", sum.panic_lines);
    // still ONE limit line, whatever the count reached after the latch
    assert_eq!(sum.panic_lines.iter().filter(|l| l.contains("PANIC LIMIT")).count(), 1);
}

/// TASK 2: a display that dies between the pump and the present ends the run cleanly (status 0).
#[test]
fn a_dead_display_at_present_ends_the_loop_cleanly() {
    let mut src = capture();
    let mut h = host(0, true);
    let opts = RunOpts { port: None, seconds: Some(30_000), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut src, None);

    assert_eq!(h.presents, 1, "the boot frame went out, then the connection was gone");
    assert_eq!(sum.frames, 1, "no further frames were attempted");
    assert_eq!(sum.panics, 0, "a lost display is NOT a panic: {}", sum.panics);
    assert!(sum.elapsed_ms <= 1_100, "the loop left on its next wake ({}ms), not at `--seconds`", sum.elapsed_ms);
}

// FX28 review-gate (main agent): the CLOCK step's containment. No host seam runs *only* inside
// the clock closure (`frame.rs` also reads `host.epoch_ms()` outside the guard, in the deadline
// computation), so the closure shape is pinned at the call site instead of injected through it:
// if the guard around `frame_clock::tick` is removed, this witness fails. (The containment itself
// is proven by the paint-step case above; the storm policy by the panic-limit case; a real
// device session still owns the x11/present path — listed in the progress file, not claimed here.)
#[test]
fn the_clock_tick_runs_inside_the_panic_guard() {
    let src = include_str!("../src/kiosk/frame.rs");
    let opened = src.contains("panics.step(\"clock\", now, || frame_clock::tick(");
    let closed = src.contains("})).unwrap_or_default();");
    assert!(opened && closed,
        "frame.rs must keep the clock tick inside panics.step(\"clock\", …) — FX28");
}
