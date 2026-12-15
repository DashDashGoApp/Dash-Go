// K1 spec gate (audit chunk A-1/A-4/A-3): the WebKit port exercised end-to-end through the
// public Scroller API. The module-level line-by-line unit tests live inside
// `src/input/kinetic.rs` / `unit_bezier.rs`; this file pins the OBSERVABLE behaviour the
// spec calls for: integer landing, both-end clamp with zero overshoot, the re-flick boost,
// and the smooth scroll-to duration at 100 / 400(cap-200) / 5000 px.
use dashgo_kiosk::input::scroll_tuning as tune;
use dashgo_kiosk::input::scroller::Scroller;

/// Advance 4 ms quanta until motion stops (bounded), returning the final top.
fn run_until_still(sc: &mut Scroller, from: u64) -> f64 {
    let mut t = from;
    for _ in 0..20_000 {
        t += tune::TICK_MS;
        sc.step(t);
        if !sc.is_moving() { return sc.top(); }
    }
    panic!("never stopped");
}

/// One standard fast flick: 40 px / 16 ms ×3, release at +64 ⇒ the 150 ms window holds all
/// three samples: v = 120 px / 32 ms = 3750 px/s (WebKit `computeVelocity`, `:135-154`).
fn fast_flick(sc: &mut Scroller, t0: u64, y0: f64) {
    sc.on_down(t0, y0);
    sc.on_move(t0 + 16, y0 - 40.0);
    sc.on_move(t0 + 32, y0 - 80.0);
    sc.on_move(t0 + 48, y0 - 120.0);
    sc.on_up(t0 + 64, y0 - 120.0);
}

#[test]
fn fling_lands_on_an_integer_pixel() {
    // Several v0 (via drag speed) — every fling must end with an integral offset (round() at
    // ScrollAnimationKinetic.cpp:107) inside a bounded frame count.
    for dy in [8.0f64, 40.0, 200.0] {
        let mut sc = Scroller::new(5000.0, 500.0);
        sc.on_down(0, 1000.0);
        for i in 1..=3 { sc.on_move(i * 16, 1000.0 - dy * i as f64); }
        sc.on_up(64, 1000.0 - dy * 3.0);
        if dy == 8.0 { assert!(sc.flinging(), "v=750 px/s must fling (no min threshold)"); }
        let stop = run_until_still(&mut sc, 64);
        assert_eq!(stop, stop.round(), "landing not an integer px for dy={dy}");
        assert!(!sc.flinging());
    }
}

#[test]
fn fling_clamps_at_both_ends_with_zero_overshoot() {
    // Down end: a fling launched right AT max (WebKit has no bounce: the closed form is
    // clamped by :98-104 every frame, so no observed top ever leaves [0, max]).
    let mut sc = Scroller::new(900.0, 400.0); // max = 500
    sc.scroll_to(500.0, false);
    fast_flick(&mut sc, 0, 1000.0);
    assert!(sc.flinging(), "velocity is non-zero at the bound: WebKit still starts the animation");
    let mut t = 64;
    for _ in 0..20_000 {
        t += tune::TICK_MS;
        let v = sc.step(t);
        assert!((0.0..=500.0).contains(&v), "overshot the bottom bound: {v}");
        if !sc.is_moving() { break; }
    }
    assert_eq!(sc.top(), 500.0, "must sit exactly on the bound");

    // Top end: fling downward from 0 — same clamping, no bounce-back.
    let mut sc = Scroller::new(900.0, 400.0);
    sc.on_down(0, 100.0);
    for i in 1..=3 { sc.on_move(i * 16, 100.0 + 40.0 * i as f64); } // finger down ⇒ offset wants < 0
    sc.on_up(64, 220.0);
    let mut t = 64;
    for _ in 0..20_000 {
        t += tune::TICK_MS;
        let v = sc.step(t);
        assert!((0.0..=500.0).contains(&v), "overshot the top bound: {v}");
        if !sc.is_moving() { break; }
    }
    assert_eq!(sc.top(), 0.0);
}

/// Same fast flick performed twice, 88 ms apart vs 5 s apart (well past the decay): the
/// close pair's SECOND fling travels farther — the boost from `accumulateVelocity`
/// (`ScrollAnimationKinetic.cpp:171-181`) + `accumulateVelocityFromPreviousGesture`
/// (`:237-254`) applied to the previous gesture's still-decaying velocity.
fn second_flick_travel(gap_ms: u64) -> f64 {
    let mut sc = Scroller::new(100_000.0, 500.0);
    fast_flick(&mut sc, 0, 1000.0);
    let t2 = 64 + gap_ms;
    run_to(&mut sc, 64, t2);
    sc.on_down(t2, 400.0);
    for i in 1..=3 { sc.on_move(t2 + i * 16, 400.0 - 40.0 * i as f64); }
    let top2 = sc.top(); // drag-end (drag deltas are identical in both runs)
    sc.on_up(t2 + 64, 280.0);
    run_until_still(&mut sc, t2 + 64) - top2
}

fn run_to(sc: &mut Scroller, from: u64, to: u64) {
    let mut t = from;
    while t < to { t += tune::TICK_MS; sc.step(t); }
}

/// WebKit's stop rule (`ScrollAnimationKinetic.cpp:106`) cuts the exponential series off
/// before its asymptote, so the total travel of a fling with initial velocity `v0` on our
/// 60 Hz frame clock is v0/4·(1−e^(−4·k·F)) at the first frame k where |v| < 1 px/s or the
/// frame delta dropped below 1 px. Independent re-derivation of the port, not a copy.
fn closed_form_travel(v0: f64) -> f64 {
    let f = tune::FRAME_MS / 1000.0;
    let mut k = 0u32;
    loop {
        k += 1;
        assert!(k < 100_000, "no stop");
        let ek = (-4.0 * f * k as f64).exp();
        let delta = (v0.abs() / 4.0) * (1.0 - (-4.0 * f).exp()) * (-4.0 * f * (k - 1) as f64).exp();
        if v0.abs() * ek < tune::STOP_VELOCITY || (k > 1 && delta < tune::STOP_OFFSET_PX) {
            return v0 / 4.0 * (1.0 - ek);
        }
    }
}

#[test]
fn reflick_boosts_a_close_same_direction_flick() {
    let close = second_flick_travel(88);
    let far = second_flick_travel(5_000);
    assert!((far - closed_form_travel(3750.0)).abs() < 1.5,
        "an isolated flick is exactly the stop-rule cut series: {far}");
    assert!(close > far + 100.0, "the stacked flick must travel far more: close={close} far={far}");
    // Hard ceiling: never more than 6× the previous velocity worth of extra travel.
    assert!(close < far + 6.0 * (3750.0 / 4.0), "accumulation exceeded the 6x cap");
}

#[test]
fn opposite_direction_reflick_gets_no_boost() {
    // Mid-scroll: an upward fling, then 88 ms later a same-magnitude DOWNWARD flick. The
    // sign check at `:172` fails → the previous momentum is ignored entirely: the second
    // fling travels exactly closed_form_travel(3750), not the boosted distance.
    let mut sc = Scroller::new(100_000.0, 500.0);
    sc.scroll_to(6000.0, false);
    fast_flick(&mut sc, 0, 1000.0); // +3750 px/s upward
    run_to(&mut sc, 64, 152);
    let pre2 = sc.top();
    assert!(pre2 > 6300.0, "first fling must have moved up: {pre2}");
    sc.on_down(152, 200.0);
    for i in 1..=3 { sc.on_move(152 + i * 16, 200.0 + 40.0 * i as f64); } // finger down
    let top2 = sc.top();
    sc.on_up(216, 320.0); // raw v = −3750 px/s, previous +2041 ⇒ untouched
    let end = run_until_still(&mut sc, 216);
    let travel = top2 - end;
    assert!((travel - closed_form_travel(-3750.0).abs()).abs() < 1.5,
        "opposite-dir fling must be unboosted: {travel}");
    assert!(end > 5200.0, "a boosted (−5800) fling would have ended below 5000: {end}");
}

#[test]
fn slow_reflick_below_the_floor_still_starts_but_unboosted() {
    // Second flick 88 ms after the first at 437.5 px/s: the decayed previous (~2231) has
    // floor 0.33×2231 ≈ 736 > 437.5, so no boost: travel == exactly v0/4 (closed form).
    let mut sc = Scroller::new(100_000.0, 500.0);
    fast_flick(&mut sc, 0, 1000.0);
    run_to(&mut sc, 64, 152);
    sc.on_down(152, 400.0);
    for i in 1..=3 { sc.on_move(152 + i * 16, 400.0 - 7.0 * i as f64); }
    let top2 = sc.top();
    sc.on_up(216, 379.0); // 21 px over 32 ms = 656.25 px/s raw…
    // …window velocity 656.25 < floor(0.33 × decayed(3750 @ 152 ms)) = 673.8 ⇒ unboosted:
    // the travel is the plain stop-rule series for v0 = 656.25 (frame 37), nothing added.
    let travel = run_until_still(&mut sc, 216) - top2;
    assert!((travel - closed_form_travel(656.25)).abs() < 1.5,
        "sub-floor re-flick must be exactly v0's own series: {travel}");
}

/// The smooth scroll-to (ScrollAnimationSmooth.cpp): duration = min(|Δ|/1000 px/s, 200 ms)
/// (`:43-44, :103-107`) and the `EaseInOut` curve (`:68` + UnitBezier). The tween advances on
/// the 60 Hz service clock, so the whole table below is exact: 12 services for the 200 ms cap.
#[test]
fn scroll_to_duration_is_distance_over_speed_capped_at_200ms() {
    for (dist, dur) in [(100.0, 100.0f64), (500.0, 200.0), (5000.0, 200.0)] {
        let mut sc = Scroller::new(dist + 600.0, 400.0); // max = dist + 200
        sc.scroll_to(dist, true);
        assert!(sc.is_moving());
        let mut t = 0;
        let mut prev = sc.top();
        while sc.is_moving() {
            t += tune::TICK_MS;
            let v = sc.step(t);
            assert!(v >= prev - 1e-9 && v <= dist + 1e-9, "dist={dist}: monotone in bounds: {v}");
            prev = v;
            assert!(t < 1000, "tween ran away");
        }
        // Wall clock: services fire on FRAME_MS boundaries of the tick accumulator, so the
        // tween ends within two TICKs of its exact duration — never a frame early.
        let dur_ms = dur as u64;
        assert!(t >= dur_ms && t <= dur_ms + 2 * tune::TICK_MS,
            "dist={dist}: ended at {t}ms for a {dur}ms tween");
        assert_eq!(sc.top(), dist, "dist={dist} must land exactly on the target");
    }
}

/// Golden timeline of the capped 200 ms tween (Δ=400 px): the eased offset at every display
/// frame, computed independently from the UnitBezier definition (Newton path with the same
/// epsilon 1/(1000·0.2) = 5e-3 as `transformProgress`).
#[test]
fn scroll_to_200ms_tween_matches_the_ease_curve_frame_by_frame() {
    let mut sc = Scroller::new(1000.0, 400.0); // max = 600
    sc.scroll_to(400.0, true);
    let golden = [
        5.441900306667, 22.452327751679, 51.664772418915, 92.709911518873,
        143.530558371944, 200.000000000000, 256.469441628056, 307.290088481127,
        348.335227581085, 377.547672248321, 394.558099693333,
        400.0, // frame 12 (elapsed ≥ 200 ms): the destination commits exactly
    ];
    let mut seen: Vec<f64> = Vec::new();
    let mut t = 0;
    let mut prev = sc.top();
    while sc.is_moving() {
        t += tune::TICK_MS;
        let v = sc.step(t);
        if v != prev { seen.push(v); prev = v; }
        assert!(t < 600);
    }
    assert_eq!(seen.len(), golden.len(), "services: {seen:?}");
    for (a, b) in seen.iter().zip(golden) {
        assert!((a - b).abs() < 1e-6, "ease mismatch: {a} vs {b}");
    }
    assert_eq!(sc.top(), 400.0);
}

/// 100 px scroll-to = a 100 ms tween with the same curve (epsilon 1/(1000·0.1)).
#[test]
fn scroll_to_100ms_tween_matches_the_ease_curve() {
    let mut sc = Scroller::new(600.0, 400.0);
    sc.scroll_to(100.0, true);
    let golden = [5.613081937920, 23.177477879718, 50.0, 76.822522120282, 94.386918062080,
        100.0]; // frame 6: the 100 ms duration elapses, destination commits exactly
    let mut seen: Vec<f64> = Vec::new();
    let mut t = 0;
    let mut prev = sc.top();
    while sc.is_moving() {
        t += tune::TICK_MS;
        let v = sc.step(t);
        if v != prev { seen.push(v); prev = v; }
    }
    assert_eq!(seen.len(), golden.len(), "services: {seen:?}");
    for (a, b) in seen.iter().zip(golden) {
        assert!((a - b).abs() < 1e-6, "ease mismatch: {a} vs {b}");
    }
    assert_eq!(sc.top(), 100.0);
}
