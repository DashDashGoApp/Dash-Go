// K1 gate: the T4 scroll physics core (src/input/scroller.rs + kinetic.rs + scroll_tuning.rs)
// as a deterministic state machine on WebKit's actual physics. Two views:
//  (1) rule tests — drag 1:1, WebKit velocity at release, monotone closed-form decay,
//      hard clamp at both ends (A-2: NO rubber band on any region), short content,
//      animated/instant scroll-to, catch-on-touch, scrolled-since-down, layout shrink,
//      resume-across-rebuild, D4 event glue;
//  (2) a fixed-timestep REPLAY HARNESS (`replay`) that runs one scripted event stream with
//      one step cadence twice and requires bit-identical `top` values at every action —
//      the determinism contract D5's frame loop and the trace gate (A-1) depend on.
// The fling spec numbers (golden offsets, durations, accumulation) are pinned in
// tests/input_kinetic.rs, not duplicated here.
use dashgo_kiosk::input::scroller::Scroller;
use dashgo_kiosk::input::scroll_tuning as tune;
use dashgo_kiosk::input::xevents::InputEvent;

fn sc(content_h: f64, viewport_h: f64) -> Scroller { Scroller::new(content_h, viewport_h) }

/// Advance in 4 ms quanta from `from` to `to`, returning every intermediate top.
fn run(s: &mut Scroller, from: u64, to: u64) -> Vec<f64> {
    let mut out = Vec::new();
    let mut t = from;
    while t < to { t += tune::TICK_MS; out.push(s.step(t)); }
    out
}

/// Drive a fast upward drag (finger rising) and release at t0+64: three 40 px/16 ms samples
/// in the window ⇒ WebKit velocity = 120 px / 0.032 s = 3750 px/s.
fn fast_flick(s: &mut Scroller, t0: u64, y0: f64) {
    s.on_down(t0, y0);
    s.on_move(t0 + 16, y0 - 40.0);
    s.on_move(t0 + 32, y0 - 80.0);
    s.on_move(t0 + 48, y0 - 120.0);
    s.on_up(t0 + 64, y0 - 120.0);
}

#[test]
fn drag_follows_finger_one_to_one() {
    let mut s = sc(2000.0, 500.0);
    s.on_down(0, 300.0);
    s.on_move(10, 250.0); // finger up 50 ⇒ content up 50
    assert_eq!(s.top(), 50.0);
    s.on_move(20, 200.0);
    assert_eq!(s.top(), 100.0);
    s.on_move(30, 240.0); // finger back down 40 ⇒ top 60, exactly 1:1 both ways
    assert_eq!(s.top(), 60.0);
    assert!(s.is_moving());
}

#[test]
fn still_finger_lifts_without_a_fling() {
    let mut s = sc(2000.0, 500.0);
    s.on_down(0, 300.0);
    s.on_move(100, 250.0);
    s.on_move(200, 200.0);
    s.on_move(499, 200.0); // a real still finger still emits motion events (dy = 0)
    s.step(200);
    s.on_up(500, 200.0); // the 150 ms window then holds only the still sample ⇒ v = 0
    assert!(!s.flinging());
    assert!(!s.is_moving());
    assert_eq!(s.top(), 100.0);
    for t in (504..1500).step_by(4) {
        assert_eq!(s.step(t), 100.0);
    }
}

#[test]
fn velocity_window_is_append_pruned_so_a_silent_pause_still_flings() {
    // WebKit prunes only when appending (`ScrollAnimationKinetic.cpp:123-125`) and divides by
    // the ACTUAL first→last span (`:153`): lift after a 300 ms silent pause still flings.
    // Whether the dev device's GTK emits motion events while still is exactly what the A-1 trace
    // gate must confirm — this test pins the port, not the platform.
    let mut s = sc(2000.0, 500.0);
    s.on_down(0, 300.0);
    s.on_move(100, 250.0);
    s.on_move(200, 200.0);
    s.step(200);
    s.on_up(500, 200.0);
    assert!(s.flinging(), "port parity: history untouched since 200 ms ⇒ mean velocity stands");
    let mut t = 504;
    for _ in 0..5000 {
        t += tune::TICK_MS;
        s.step(t);
        assert!(s.top() >= 100.0 && s.top() <= 400.0, "fling out of range: {}", s.top());
        if !s.is_moving() { break; }
    }
    assert!(!s.is_moving());
    let travel = s.top() - 100.0;
    // v0 = 100/0.1 s = 1000 px/s. WebKit's stop rule ends the series when the per-frame delta
    // drops below 1 px: frame k = 42 (Δ(k) = 250·(1−e^−4F)·e^(−4(k−1)F) < 1), so the travelled
    // distance is v0/4·(1−e^−4·42F) = 235.06 px, NOT the asymptotic v0/4 = 250.
    assert!((travel - 235.06).abs() < 1.0, "closed-form travel with the stop rule: {travel}");
    assert_eq!(s.top(), s.top().round(), "integer landing");
}

#[test]
fn fast_flick_decays_monotonically_and_stops() {
    let mut s = sc(5000.0, 500.0);
    fast_flick(&mut s, 0, 900.0);
    assert_eq!(s.top(), 120.0);
    assert!(s.flinging(), "a 3750 px/s release must coast");
    // Dedupe by display frame: offsets only move on FRAME_MS services.
    let mut frames: Vec<f64> = vec![s.top()];
    let mut t = 64;
    while s.is_moving() {
        t += tune::TICK_MS;
        let now = s.step(t);
        if now != *frames.last().unwrap() { frames.push(now); }
        assert!(t < 20_000, "a fling that never stops is a bug");
    }
    assert!(!s.flinging());
    assert!(frames.len() > 10, "the fling must actually travel: {} frames", frames.len());
    let deltas: Vec<f64> = frames.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(deltas.iter().all(|d| *d > 0.0), "no reversal during a coast");
    for w in deltas.windows(2) {
        assert!(w[0] > w[1], "closed-form decay must shrink per frame: {} then {}", w[0], w[1]);
    }
    let stopped_at = s.top();
    assert_eq!(stopped_at, stopped_at.round(), "integer landing");
    assert!(stopped_at > 1000.0 && stopped_at <= 5000.0 - 500.0 + 1.0);
    for extra in (t..t + 400).step_by(4) {
        assert_eq!(s.step(extra), stopped_at);
    }
}

#[test]
fn hard_clamp_never_leaves_the_bounds() {
    // A-2: one clamp mode for the whole app — WebKitGTK 2.52.6 has no bounce anywhere.
    let mut s = sc(600.0, 400.0); // max = 200
    s.on_down(0, 300.0);
    s.on_move(100, 100.0); // 200 px up ⇒ exactly the end
    assert_eq!(s.top(), 200.0);
    s.on_move(200, -200.0); // keep dragging up: hard clamp, no band, never past max
    assert_eq!(s.top(), 200.0);
    s.step(200);
    s.on_up(500, -200.0);
    assert_eq!(s.top(), 200.0);
    // At the bound a non-zero window velocity still starts WebKit's animation — which then
    // clamps away every frame and dies by the stop rule, never leaving the bound (kinetic.rs
    // :98-104). No overshoot, no bounce.
    s.on_down(600, 300.0);
    s.on_move(616, 260.0);
    s.on_move(632, 220.0);
    s.on_up(648, 220.0);
    assert!(s.flinging());
    for v in run(&mut s, 648, 1500) {
        assert!((0.0..=200.0).contains(&v), "left the bounds: {v}");
    }
    assert_eq!(s.top(), 200.0);
    // Drag down past the top: clamps at 0 and every step stays inside [0, max].
    s.on_down(2000, 100.0);
    s.on_move(2100, 900.0);
    assert_eq!(s.top(), 0.0);
    s.step(2100);
    s.on_up(2400, 900.0); // window = still sample only ⇒ v = 0
    for v in run(&mut s, 2400, 2800) {
        assert!((0.0..=200.0).contains(&v), "left the bounds: {v}");
    }
    // A long fling into the far end lands exactly on the bound.
    fast_flick(&mut s, 3000, 300.0);
    let trail = run(&mut s, 3064, 6000);
    assert!(trail.iter().all(|v| (0.0..=200.0).contains(v)));
    assert_eq!(s.top(), 200.0);
}

#[test]
fn short_content_never_scrolls() {
    let mut s = sc(300.0, 400.0);
    assert_eq!(s.max(), 0.0);
    s.on_down(0, 500.0);
    s.on_move(50, 100.0);
    s.on_move(100, -400.0);
    s.step(100);
    assert_eq!(s.top(), 0.0);
    s.on_up(120, -400.0); // non-zero velocity, but zero extents: nothing to animate
    assert!(!s.is_moving());
    for v in run(&mut s, 120, 1200) {
        assert_eq!(v, 0.0);
    }
    s.scroll_to(250.0, false);
    assert_eq!(s.top(), 0.0);
    s.scroll_to(250.0, true);
    for v in run(&mut s, 1200, 2000) {
        assert_eq!(v, 0.0);
    }
    assert!(!s.is_moving());
}

#[test]
fn animated_scroll_to_reaches_the_target_exactly() {
    let mut s = sc(1600.0, 400.0); // max = 1200
    s.scroll_to(400.0, true); // 400 px ⇒ the 200 ms cap
    assert!(s.is_moving());
    let mut prev = 0.0;
    let mut t = 0;
    let mut seen_mid = false;
    while s.is_moving() {
        t += tune::TICK_MS;
        let v = s.step(t);
        assert!(v >= prev, "animated scroll must not go backwards");
        if v > 0.0 && v < 400.0 { seen_mid = true; }
        prev = v;
        assert!(t < 2000, "tween never finished");
    }
    assert!(seen_mid, "the tween must actually interpolate, not jump");
    assert_eq!(s.top(), 400.0);
    // min(400/1000 s, 200 ms) = 200 ms, serviced on the 60 Hz clock.
    assert!(t >= 200 && t <= 200 + 2 * tune::TICK_MS, "ended at {t}");
    // Instant form + range clamps.
    s.scroll_to(9999.0, false);
    assert_eq!(s.top(), 1200.0);
    s.scroll_to(-50.0, false);
    assert_eq!(s.top(), 0.0);
    // Already at the target: instant, never "moving" (`ScrollAnimationSmooth.cpp:61-63`).
    s.scroll_to(0.0, true);
    assert!(!s.is_moving());
    assert_eq!(s.top(), 0.0);
}

#[test]
fn new_touch_during_fling_catches_it() {
    let mut s = sc(5000.0, 500.0);
    fast_flick(&mut s, 0, 900.0);
    run(&mut s, 64, 200);
    assert!(s.flinging());
    let caught_at = s.top();
    assert!(caught_at > 120.0, "the fling must have travelled before the catch");
    s.on_down(200, 100.0);
    assert!(!s.flinging(), "a new touch stops the coast");
    for t in (204..1000).step_by(4) {
        assert_eq!(s.step(t), caught_at, "a caught fling must not creep");
    }
    s.on_up(1000, 100.0); // held still 800 ms with no events ⇒ empty window ⇒ no fling
    assert!(!s.is_moving());
    assert_eq!(s.top(), caught_at);
}

#[test]
fn scrolled_since_down_flips_past_the_tap_epsilon() {
    let mut s = sc(2000.0, 400.0);
    s.on_down(0, 500.0);
    assert!(!s.scrolled_since_down());
    s.on_move(10, 499.0); // 1 px < SCROLL_EPS_PX (2 px, tap.js:95)
    assert!(!s.scrolled_since_down());
    s.on_move(20, 496.0); // 4 px total ⇒ scrolled
    assert!(s.scrolled_since_down());
    s.on_down(30, 500.0);
    assert!(!s.scrolled_since_down(), "the next press re-bases the reference");
}

#[test]
fn pointer_events_drive_the_scroller_and_hover_moves_are_inert() {
    let mut s = sc(2000.0, 500.0);
    s.handle(&InputEvent::PointerMove { button: 0, x: 10.0, y: 10.0, t_ms: 0 });
    assert_eq!(s.top(), 0.0, "hover motion must not scroll");
    s.handle(&InputEvent::PointerDown { button: 1, x: 10.0, y: 300.0, t_ms: 10 });
    s.handle(&InputEvent::PointerMove { button: 1, x: 10.0, y: 250.0, t_ms: 60 });
    assert_eq!(s.top(), 50.0);
    s.handle(&InputEvent::PointerMove { button: 0, x: 10.0, y: 0.0, t_ms: 70 });
    assert_eq!(s.top(), 50.0, "buttonless motion mid-drag is not a drag sample");
    s.handle(&InputEvent::PointerUp { button: 1, x: 10.0, y: 250.0, t_ms: 400 });
    assert!(!s.is_moving());
    assert_eq!(s.top(), 50.0);
    // Touch: the first finger owns the scroll; a second finger is ignored.
    s.handle(&InputEvent::TouchBegin { id: 1, x: 0.0, y: 300.0, t_ms: 500 });
    s.handle(&InputEvent::TouchBegin { id: 2, x: 0.0, y: 100.0, t_ms: 505 });
    s.handle(&InputEvent::TouchUpdate { id: 2, x: 0.0, y: 0.0, t_ms: 510 });
    assert_eq!(s.top(), 50.0);
    s.handle(&InputEvent::TouchUpdate { id: 1, x: 0.0, y: 280.0, t_ms: 520 });
    assert_eq!(s.top(), 70.0);
    s.handle(&InputEvent::TouchEnd { id: 1, x: 0.0, y: 276.0, t_ms: 536 }); // keeps rising 4 px
    assert!(s.flinging(), "window [520,536]: 24 px / 0.016 s = 1500 px/s ⇒ non-zero ⇒ fling (WebKit has no min threshold)");
    s.on_down(600, 100.0); // catch so the rest of the test runs on still content
    s.on_up(700, 100.0);
}

#[test]
fn metrics_shrink_keeps_the_scroll_legal() {
    let mut s = sc(2000.0, 400.0);
    s.scroll_to(1000.0, false);
    assert_eq!(s.top(), 1000.0);
    s.set_metrics(500.0, 400.0);
    assert_eq!((s.max(), s.top()), (100.0, 100.0));
    s.set_metrics(200.0, 400.0);
    assert_eq!((s.max(), s.top()), (0.0, 0.0));
    s.set_metrics(f64::NAN, 400.0);
    assert_eq!(s.max(), 0.0);
    // A live tween re-pins its destination inside the new extents (F2a rebuild case).
    let mut s = sc(2000.0, 400.0);
    s.scroll_to(1000.0, true);
    s.set_metrics(1200.0, 400.0);
    let mut t = 0;
    while s.is_moving() { t += tune::TICK_MS; s.step(t); assert!(t < 1000); }
    assert_eq!(s.top(), 800.0);
}

#[test]
fn resume_carries_an_in_flight_fling_bit_identically() {
    // F2a: a scene rebuild replaces the Scroller mid-gesture; resume() must hand the whole
    // state over so the rebuild is INVISIBLE to the trace (same inputs ⇒ same offsets).
    let mut a = sc(5000.0, 500.0);
    fast_flick(&mut a, 0, 900.0);
    for t in (68..150).step_by(4) { a.step(t); }
    let mut b = sc(5000.0, 500.0); // fresh scroller, same extents
    b.resume(&a);
    let mut t = 152;
    for _ in 0..600 {
        let va = a.step(t);
        let vb = b.step(t);
        assert_eq!(va.to_bits(), vb.to_bits(), "diverged at t={t}");
        t += tune::TICK_MS;
        if !a.is_moving() && !b.is_moving() { break; }
    }
    assert!(!b.is_moving());
    assert_eq!(a.top(), b.top());
    assert_eq!(a.top(), a.top().round());
}

// ---- fixed-timestep replay harness -------------------------------------------------
#[derive(Clone, Copy, Debug)]
enum Act {
    Down(u64, f64),
    Move(u64, f64),
    Up(u64, f64),
    Step(u64),
    To(f64, bool),
}

/// Run `script` at a fixed 4 ms step cadence and capture the exact bit pattern of `top`
/// after every action — the determinism contract (same stream + same step times ⇒
/// bit-identical tops).
fn replay(script: &[Act]) -> Vec<u64> {
    let mut s = sc(1200.0, 300.0); // max 900, hard clamp (the only mode, A-2)
    let mut out = Vec::new();
    for act in script {
        match *act {
            Act::Down(t, y) => s.on_down(t, y),
            Act::Move(t, y) => s.on_move(t, y),
            Act::Up(t, y) => s.on_up(t, y),
            Act::Step(t) => { s.step(t); }
            Act::To(v, anim) => s.scroll_to(v, anim),
        }
        out.push(s.top().to_bits());
    }
    out
}

#[test]
fn replay_is_bit_identical_for_the_same_inputs_and_step_times() {
    let script = [
        Act::Down(0, 700.0),
        Act::Step(4),
        Act::Move(8, 690.0),
        Act::Move(16, 660.0),
        Act::Move(24, 620.0),
        Act::Step(48),
        Act::Up(32, 600.0), // 120 px / 16 ms window ⇒ 7500 px/s fling
        Act::Step(36), Act::Step(40), Act::Step(44), Act::Step(48),
        Act::Step(52), Act::Step(56),
        Act::Down(60, 300.0), // catch mid-coast
        Act::Step(64),
        Act::Move(72, 250.0),
        Act::Up(80, 250.0), // stacks onto the previous gesture (accumulateVelocity)
        Act::Step(84), Act::Step(88),
        Act::To(900.0, true), // cancels the coast, eases to the bound
        Act::Step(96), Act::Step(120), Act::Step(280), Act::Step(368),
        // Overshoot the far end (hard clamp), then scroll back.
        Act::Down(400, 900.0),
        Act::Move(500, 800.0),
        Act::Move(600, 600.0),
        Act::Up(620, 600.0),
        Act::Step(624), Act::Step(628), Act::Step(632),
        Act::Step(1000), Act::Step(1200), Act::Step(2000),
        Act::To(0.0, true),
        Act::Step(2004), Act::Step(2100), Act::Step(2300),
    ];
    let a = replay(&script);
    let b = replay(&script);
    assert_eq!(a, b, "same input stream + same step times must be bit-identical");
    assert_eq!(a.len(), script.len());
    assert!(a.iter().any(|bits| *bits != a[0]), "the replay must actually move");
    // A different step cadence is a different script (no hidden wall-clock dependence):
    // the recorded steps alone determine the trace, as asserted by run-to-run equality.
    let mut c = script;
    c[1] = Act::Step(8); // a longer first quantum still yields a deterministic trace
    let d = replay(&c);
    assert_eq!(d, replay(&c));
}
