#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX39 item 3 — the whole frame body is inside a panic guard, not just input/clock/paint.
//!
//! FX28 wrapped three blocks of `frame::run` (per event, the clock tick, and build+paint+present).
//! Everything else between them ran UNGUARDED — `ds.step`, `frame_pause::hold`, `frame_msg::rotate`,
//! `frame_step::step`, `refresh::Pickup::apply`, `alerts.pulse`, `frame_events::adopt_listsync` —
//! and those are the steps that run on EVERY frame, so the exposed surface was larger than the
//! guarded one. A panic there still unwound out of the loop and killed the process: a `crash`
//! strike, and three in 24 h hands the device to the web runtime for good.
//!
//! Two gates: a real `kiosk::run` loop through a `FakeHost` whose wall clock panics once while the
//! post-input block is running (the loop must keep presenting), and a call-site witness for the
//! steps no host seam can reach (the same shape FX28 uses for the clock tick).
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, Loader, RunOpts, StaticScene, run};
use serde_json::json;
use tiny_skia::Pixmap;

/// A PINNED wall clock (midday), so night dim / minute passes cannot change what these runs paint.
const T0_EPOCH_MS: i64 = 1_781_050_400_000;

/// Which `epoch_ms()` call after the FIRST WAKE panics (the pre-loop calls do not count). The
/// per-iteration order is fixed and single-threaded: the wake deadline, `life.wake` and
/// `oauthqr::step` (all unguarded, top of the loop), then the post-input block — `release_app`,
/// then `ds.step` — which is the first guarded pair of reads.
const PANIC_AT_EPOCH_AFTER_BOOT: usize = 3;

struct FakeHost {
    t: u64,
    presents: usize,
    /// `wait_input` calls so far: the startup phase is over once the loop has blocked once.
    wakes: Arc<AtomicUsize>,
    epoch_calls: Arc<AtomicUsize>,
    fired: Arc<AtomicBool>,
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 {
        // Only reads taken INSIDE the loop's frame body are counted: the startup phase reads the
        // clock a dozen times (and once more for `d0`) and none of that is a frame step.
        if self.wakes.load(Ordering::SeqCst) >= 1 {
            let n = self.epoch_calls.fetch_add(1, Ordering::SeqCst) + 1;
            if n >= PANIC_AT_EPOCH_AFTER_BOOT && !self.fired.swap(true, Ordering::SeqCst) {
                panic!("FX39 injected post-input panic");
            }
        }
        T0_EPOCH_MS + self.t as i64
    }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        self.wakes.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(Duration::from_micros(300));
        if let Some(ms) = timeout_ms {
            if ms != u64::MAX { self.t = self.t.saturating_add(ms); }
        }
        Vec::new()
    }
    fn present(&mut self, _pm: &Pixmap, _rects: &[[i32; 4]]) { self.presents += 1; }
}

fn host() -> (FakeHost, Arc<AtomicBool>) {
    let fired = Arc::new(AtomicBool::new(false));
    let h = FakeHost { t: 0, presents: 0, wakes: Arc::new(AtomicUsize::new(0)), epoch_calls: Arc::new(AtomicUsize::new(0)), fired: Arc::clone(&fired) };
    (h, fired)
}

fn capture() -> StaticScene {
    StaticScene::load(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/visual/scenes/dash_1920x1080.json"))
        .expect("captured scene fixture")
}

/// `usable()` data, so the loop rebuilds and keeps running its per-frame steps.
fn loader() -> Loader {
    Arc::new(|| {
        let mut d = DashboardData::default();
        d.settings.raw = json!({ "timezone": "America/Chicago", "clock24": true });
        d
    })
}

#[test]
fn a_panic_in_the_post_input_block_is_contained_and_the_loop_keeps_presenting() {
    let (mut h, fired) = host();
    let mut src = capture();
    let opts = RunOpts { port: None, seconds: Some(3_500), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut src, Some(loader()));

    assert!(fired.load(Ordering::SeqCst), "the injected panic must fire");
    assert_eq!(sum.panics, 1, "the frame body's guard contained it: {:?}", sum.panic_lines);
    assert!(!sum.panic_limit, "one panic is a bad frame, not a storm");
    let line = sum.panic_lines.iter().find(|l| l.starts_with("PANIC step=frame"))
        .unwrap_or_else(|| panic!("no PANIC step=frame line: {:?}", sum.panic_lines));
    assert!(line.contains("payload=FX39 injected post-input panic"), "{line}");
    assert!(line.contains(" at tests/fx39_frame_guard.rs:"), "payload + the panicking frame: {line}");
    // the loop ran ON: the boot frame plus at least one frame after the panic went to the glass
    assert!(h.presents >= 2, "the loop kept presenting after the panic ({} presents)", h.presents);
    assert!(sum.frames >= 2, "frames counted after the panic: {}", sum.frames);
    assert!(sum.elapsed_ms >= 3_000, "the run went the whole way instead of dying: {}ms", sum.elapsed_ms);
}

/// The call-site witness: every step the audit listed sits between a `panics.step("frame"` opener
/// and its closer. No host seam runs only inside those blocks (`ds.step`'s clock read is an
/// argument, and the rest are plain state), so the shape is pinned at the source — if a wrap is
/// dropped, this fails.
#[test]
fn every_post_input_step_sits_inside_a_frame_guard() {
    let src = include_str!("../src/kiosk/frame.rs");
    let (open_a, close_a) = ("panics.step(\"frame\", now, || {", "}).unwrap_or(false); // a panic in the block above");
    let i0 = src.find(open_a).unwrap_or_else(|| panic!("the post-input block lost its `panics.step(\"frame\"` opener"));
    let i1 = src[i0..].find(close_a).map(|i| i0 + i).unwrap_or_else(|| panic!("the first frame block lost its closer"));
    let block_a = &src[i0..i1];
    let rest = &src[i1..];
    let j0 = rest.find(open_a).unwrap_or_else(|| panic!("the post-clock block lost its `panics.step(\"frame\"` opener"));
    let j1 = rest[j0..].find("        });\n        cal_top0").map(|i| j0 + i).unwrap_or_else(|| panic!("the second frame block lost its closer"));
    let block_b = &rest[j0..j1];
    for (site, name, block) in [
        ("ds.step(", "ds.step", block_a),
        ("frame_pause::hold(", "frame_pause::hold", block_a),
        ("frame_msg::rotate(", "frame_msg::rotate", block_b),
        ("frame_step::step(", "frame_step::step", block_b),
        ("refresh::Pickup {", "refresh::Pickup::apply", block_b),
        ("alerts.pulse(", "alerts.pulse", block_b),
        // FX44: the per-frame adopt (listsync + the dock write lane) is `frame_events::adopt_frame`
        ("frame_events::adopt_frame(", "adopt_frame (adopt_listsync + dock::adopt)", block_b),
    ] {
        assert!(block.contains(site), "{name} is no longer inside a `panics.step(\"frame\")` block — a panic there kills the kiosk (FX39/F15)");
    }
}
