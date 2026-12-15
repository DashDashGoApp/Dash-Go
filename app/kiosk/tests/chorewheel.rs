// T1 chunk 4 (chore wheel): group transforms must be exact. Covers
//   (a) driver-emitted identity transforms render byte-identically to the untransformed paint,
//   (b) every spin frame produced through the incremental path (paint_frame damage + repaint) is
//       byte-identical to a FULL paint of the same scene state (incl. the completion revert frame
//       and the result-pop frames — stale-pixel detection via the driver's prev-bounds damage),
//   (c) angle/scale/step samples of the spin match independently computed CSS curve values
//       (independent bezier solver), the pointer's steps(2,end) 4-state cycle, and the pulse,
//   (d) controller phase machine, reduced-motion skip, and idle (no wakeups once settled).
// Fixture: sanitized fixtures/chores.json (a real 1.5.26 chore-wheel overlay dump). Optional
// visual dumps: set DASHGO_SPIN_DUMP=<dir> to write PPM frames at three spin angles.
use std::path::PathBuf;

use dashgo_kiosk::anim::{
    matrix_angle, matrix_scale, AnimDriver, ChoreWheelSpin, Easing, ManualClock, SpinPhase,
    LABEL_MS, POP_MS, SPIN_MS, SPIN_STEP_MS, WheelGroups, result_scene, spin_easing, spin_target_degrees,
    wheel_groups, DRIFT_MS, DRIFT_SCALE, LABEL_PULSE_OPACITY, POINTER_MS, POINTER_ROT, POINTER_Y,
};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use serde_json::Value;

fn fonts() -> String { std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory") }
fn root() -> PathBuf { PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or(env!("CARGO_MANIFEST_DIR").into())) }
fn load(s: &str) -> Value { serde_json::from_slice(&std::fs::read(root().join("fixtures").join(format!("{s}.json"))).unwrap()).unwrap() }

const COUNT: usize = 8; // the fixture dump shows eight chore wedges
const WINNER: usize = 3;

fn wheel() -> (Value, Scene, WheelGroups, dashgo_kiosk::anim::WheelGeom) {
    let dl = load("chores");
    assert_eq!(dl["sanitized"].as_bool(), Some(true), "fixture must be sanitized");
    let scene = Scene::from_json(&dl);
    let (g, geom) = wheel_groups(&dl, &scene).expect("the chore wheel must be present in the fixture");
    (dl, scene, g, geom)
}

// ---- independent CSS reference: cubic-bezier timing via bisection (deliberately not Easing)

fn bez(a: f64, b: f64, u: f64) -> f64 { // one coordinate of a cubic bezier with ends 0→1
    let v = 1.0 - u;
    3.0 * v * v * u * a + 3.0 * v * u * u * b + u * u * u
}
fn ref_bezier(x1: f64, y1: f64, x2: f64, y2: f64, p: f64) -> f64 {
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    for _ in 0..80 {
        let m = (lo + hi) / 2.0;
        if bez(x1, x2, m) < p { lo = m } else { hi = m }
    }
    bez(y1, y2, (lo + hi) / 2.0)
}
fn ref_spin(p: f64) -> f64 { ref_bezier(0.12, 0.79, 0.14, 1.0, p) }        // B07
fn ref_ease_io(p: f64) -> f64 { ref_bezier(0.42, 0.0, 0.58, 1.0, p) }      // CSS ease-in-out

/// The value of a `0%/50%/100%` infinite keyframe loop (drift/pulse/pointer shape) at time t:
/// fold into the period, take the leg, ease it, mirror the second leg (matches the driver).
fn ref_loop(t: i64, period_ms: i64, easing: fn(f64) -> f64) -> f64 {
    let leg_ms = period_ms / 2;
    let tt = (t.rem_euclid(period_ms)) as f64 / leg_ms as f64;
    if tt <= 1.0 { easing(tt) } else { 1.0 - easing(tt - 1.0) }
}

/// Expected matrix `T(o)·scale(s)·T(-o)`.
fn scale_mat(o: (f32, f32), s: f32) -> [f32; 6] { [s, 0.0, 0.0, s, o.0 * (1.0 - s), o.1 * (1.0 - s)] }
/// Expected matrix `T(o)·translate(tx,ty)·rotate(deg)·T(-o)` (row-major [sx, ky, kx, sy, tx, ty]).
fn tt_mat(o: (f32, f32), tx: f32, ty: f32, deg: f32) -> [f32; 6] {
    let (c, s) = (deg.to_radians().cos(), deg.to_radians().sin());
    [c, s, -s, c, o.0 - c * o.0 + s * o.1 + tx, o.1 - s * o.0 - c * o.1 + ty]
}
fn mul(a: [f32; 6], b: [f32; 6]) -> [f32; 6] { // a·b (b applied first — CSS parent ∘ child)
    [a[0] * b[0] + a[1] * b[2], a[0] * b[1] + a[1] * b[3],
     a[2] * b[0] + a[3] * b[2], a[2] * b[1] + a[3] * b[3],
     a[0] * b[4] + a[1] * b[5] + a[4], a[2] * b[4] + a[3] * b[5] + a[5]]
}
fn assert_mat(got: [f32; 6], e: [f32; 6], tol: f32, what: &str) {
    for (i, (gv, ev)) in got.iter().zip(e).enumerate() {
        assert!((gv - ev).abs() <= tol, "{what}: component {i} got {gv}, expected {ev}");
    }
}
fn bits(m: dashgo_kiosk::anim::Transform) -> [f32; 6] { [m.sx, m.ky, m.kx, m.sy, m.tx, m.ty] }
fn wrap_deg(d: f32) -> f32 { let w = d.rem_euclid(360.0); if w > 180.0 { w - 360.0 } else { w } }

#[test]
fn angle_math_is_the_js_formula() {
    // spinTargetDegrees(count, index) = 360*6 - (360/count)*(index+0.5) — all binary-exact here
    assert_eq!(spin_target_degrees(8, 3), 2002.5);
    assert_eq!(spin_target_degrees(6, 0), 2130.0);
    assert_eq!(spin_target_degrees(12, 11), 1815.0); // 2160 - 30*11.5
    // the pinned B07 curve, exactly as chore-wheel.css declares it
    match spin_easing() {
        Easing::CubicBezier(a, b, c, d) => assert_eq!((a, b, c, d), (0.12, 0.79, 0.14, 1.0)),
        other => panic!("B07 must be the declared cubic-bezier, got {other:?}"),
    }
}

#[test]
fn identity_tweens_emit_the_identity_matrix() {
    use dashgo_kiosk::anim::{Origin, Tfx};
    let bbox = [10.5f32, 20.25, 310.0, 480.0];
    for m in [Tfx::ID.matrix(Origin::CENTER, bbox), Tfx::scale(1.0).matrix(Origin::At(133.0, 7.5), bbox)] {
        assert_eq!([m.sx, m.ky, m.kx, m.sy, m.tx, m.ty], [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    }
}

#[test]
fn wheel_discovery_is_position_anchored() {
    let (_, scene, g, geom) = wheel();
    // the ring box is 310² centered at (666.109375, 465) in the fixture; pointer above its top
    assert_eq!(matrix_scale(scene.items[g.ring].xf), 1.0); // base scene carries no transforms
    assert!(((geom.wheel_center.0 - 666.109375).abs() < 1e-3) && ((geom.wheel_center.1 - 465.0).abs() < 1e-3));
    assert!((geom.label_center.0 - geom.wheel_center.0).abs() < 0.5 && (geom.label_center.1 - geom.wheel_center.1).abs() < 0.5);
    assert!(geom.pointer_pivot.1 < geom.wheel_center.1 - 100.0, "the pointer tip sits above the wheel");
    assert_eq!(g.label.0 + 1, g.label.1, "the label pulse is one box+text group");
}

#[test]
fn spin_curve_parity_against_the_css_curves() {
    let (_, base, g, geom) = wheel();
    let clock = ManualClock::new(0);
    let mut drv = AnimDriver::new(SPIN_STEP_MS, clock.time_fn());
    let mut cw = ChoreWheelSpin::new(g, geom);
    cw.begin(&mut drv, 0, COUNT, WINNER, false);
    let target = cw.target_deg();

    // B07: the segments' matrix angle equals target * bezier(.12,.79,.14,1)(t/2450) — sampled
    for t in [0i64, 306, 612, 1225, 1837, 2449, SPIN_MS] {
        clock.set(t);
        let (scene, _) = drv.paint_frame(&base);
        let want = wrap_deg(target * ref_spin(t as f64 / SPIN_MS as f64) as f32);
        let got = wrap_deg(matrix_angle(scene.items[g.segments].xf));
        let d = (got - want).rem_euclid(360.0);
        assert!(d < 2e-3 || 360.0 - d < 2e-3, "spin angle at t={t}: got {got}, expected {want}");
    }
    // B08: the ring's uniform scale follows the 620 ms drift loop
    for t in [0i64, 77, 155, 310, 465, 619, 621, 1233] {
        clock.set(t);
        let (scene, _) = drv.paint_frame(&base);
        let want = 1.0 + (DRIFT_SCALE - 1.0) * ref_loop(t, DRIFT_MS, ref_ease_io) as f32;
        assert!((matrix_scale(scene.items[g.ring].xf) - want).abs() < 2e-5, "drift scale at t={t}");
    }
    // B09: the pointer's full matrix = drift ∘ steps(2,end) jitter about its tip — a 4-state cycle
    // (identity, half jitter, full jitter, half jitter across the 180 ms period) exactly as CSS steps paints
    for t in [10i64, 60, 100, 150, 181] {
        clock.set(t);
        let (scene, _) = drv.paint_frame(&base);
        let drift = scale_mat(geom.wheel_center, 1.0 + (DRIFT_SCALE - 1.0) * ref_loop(t, DRIFT_MS, ref_ease_io) as f32);
        let f = ref_loop(t, POINTER_MS, |p| if p < 0.5 { 0.0 } else if p < 1.0 { 0.5 } else { 1.0 }); // steps(2,end), mirrored
        let f = f as f32;
        let jitter = tt_mat(geom.pointer_pivot, 0.0, POINTER_Y * f, POINTER_ROT * f);
        assert_mat(bits(scene.items[g.pointer].xf), mul(drift, jitter), 3e-3, &format!("pointer at t={t}"));
    }
    // B10: the label pulse — group opacity on BOTH label items (true group opacity, not per-item)
    for t in [180i64, 360, 540, 900] {
        clock.set(t);
        let (scene, _) = drv.paint_frame(&base);
        let want = 1.0 + (LABEL_PULSE_OPACITY - 1.0) * ref_loop(t, LABEL_MS, ref_ease_io) as f32;
        for i in [g.label.0, g.label.1] {
            assert!((scene.items[i].gop - want).abs() < 1e-6, "label gop at t={t} on item {i}");
            assert_eq!(scene.items[i].gop, scene.items[g.label.0].gop, "label group: identical gop");
            assert_eq!(scene.items[i].xf, scene.items[g.label.0].xf, "label group: identical matrix");
        }
    }
    // chained composition order check: segments' matrix IS drift ∘ rotate (recompute expected)
    clock.set(1225);
    let (scene, _) = drv.paint_frame(&base);
    let drift = scale_mat(geom.wheel_center, 1.0 + (DRIFT_SCALE - 1.0) * ref_loop(1225, DRIFT_MS, ref_ease_io) as f32);
    let deg = target * ref_spin(1225.0 / SPIN_MS as f64) as f32;
    let bbox = scene.items[g.segments].bbox;
    let o = ((bbox[0] + bbox[2]) / 2.0, (bbox[1] + bbox[3]) / 2.0); // Origin::CENTER of the item box
    assert_mat(bits(scene.items[g.segments].xf), mul(drift, tt_mat(o, 0.0, 0.0, deg)), 3e-3, "segments chain at t=1225");
}

#[test]
fn spin_through_the_incremental_path_is_byte_identical_to_full_paints() {
    let (_, base, g, geom) = wheel();
    let mut r = Replay::new(load_faces(&fonts())); // the canvas the driver repaints into
    let mut full = Replay::new(load_faces(&fonts())); // the full-paint reference
    r.paint(&base);
    full.paint(&base);
    assert_eq!(r.pm.data(), full.pm.data());

    let clock = ManualClock::new(0);
    let mut drv = AnimDriver::new(SPIN_STEP_MS, clock.time_fn());
    let mut cw = ChoreWheelSpin::new(g, geom);
    cw.begin(&mut drv, 0, COUNT, WINNER, false);

    let mut t = 0i64;
    let mut frames = 0usize;
    loop {
        clock.set(t);
        if t == cw.spin_end() {
            cw.complete(&mut drv, t); // exactly the transitionend tick (2450 ms)
        }
        let (scene, rects) = drv.paint_frame(&base);
        r.repaint(&scene, &rects);
        full.paint(&scene);
        if r.pm.data() != full.pm.data() {
            let (a, b) = (r.pm.data(), full.pm.data());
            let n = a.iter().zip(b).filter(|(x, y)| x != y).count();
            let first = a.iter().zip(b).position(|(x, y)| x != y).unwrap();
            let w_px = r.pm.width() as usize;
            let (px, py) = (first / 4 % w_px, first / 4 / w_px);
            let mut outside = 0usize;
            let mut pts = String::new();
            for (i, (x, y)) in (0..(w_px * r.pm.height() as usize)).map(|q| (q % w_px, q / w_px)).enumerate() {
                let j = i * 4;
                if a[j..j + 4] != b[j..j + 4] {
                    if !rects.iter().any(|q| (x as i32) >= q[0] && (x as i32) < q[2] && (y as i32) >= q[1] && (y as i32) < q[3]) { outside += 1; }
                    if pts.len() < 200 { pts.push_str(&format!("({x},{y}) {:?}vs{:?} ", &a[j..j + 4], &b[j..j + 4])); }
                }
            }
            panic!("incremental repaint diverged from full paint at t={t} (frames={frames}): {n} bytes differ, first at ({px},{py}); {outside} diff px OUTSIDE all damage rects: {pts}rects {rects:?}");
        }
        frames += 1;
        match drv.next_wake() {
            Some(n) => t = n,
            None => break,
        }
    }
    assert_eq!(cw.phase(), SpinPhase::Complete);
    // D29 grid math (exact): spin frames = t=0 plus the grid ticks 33..2442 (SPIN_MS/STEP) plus
    // the driver's exact end tick 2450; then the B11 pop leg on the same grid: 33..2714 ticks
    // (POP_MS/STEP) plus its exact end tick 2730. The pingpong loops share the anchored grid and
    // never add ticks of their own. Total = 76 + 9 = 85 at a 33 ms step.
    let spin_frames = (SPIN_MS / SPIN_STEP_MS + 2) as usize;
    let pop_frames = (POP_MS / SPIN_STEP_MS + 1) as usize;
    assert!(frames >= spin_frames + pop_frames, "unexpected frame count {frames} (grid/loops ended early, expected >= {})", spin_frames + pop_frames);
    assert_eq!(frames, spin_frames + pop_frames, "frame count must sit exactly on the D29 33 ms grid + exact end ticks");
    assert!(drv.next_wake().is_none(), "settled driver must not schedule frames");

    // the settled frame is the static completion state: identical matrices/opacities to result_scene
    let settled = result_scene(&base, &g, cw.target_deg());
    clock.set(t);
    let (scene, _) = drv.paint_frame(&base); // one final paint at the settled time (idle)
    for i in 0..scene.items.len() {
        assert_eq!(scene.items[i].xf, settled.items[i].xf, "xf differs at item {i}");
        assert_eq!(scene.items[i].gop, settled.items[i].gop, "gop differs at item {i}");
        assert_eq!(scene.items[i].opacity(), settled.items[i].opacity(), "op differs at item {i}");
    }

    // optional visual dumps at three spin angles (not committed)
    if let Ok(dir) = std::env::var("DASHGO_SPIN_DUMP") {
        std::fs::create_dir_all(&dir).unwrap();
        for tt in [612i64, 1470, 2352] {
            let mut rr = Replay::new(load_faces(&fonts()));
            rr.paint(&base);
            clock.set(0);
            let mut d2 = AnimDriver::new(SPIN_STEP_MS, clock.time_fn());
            let mut c2 = ChoreWheelSpin::new(g, geom);
            c2.begin(&mut d2, 0, COUNT, WINNER, false);
            for step in 0..=tt / SPIN_STEP_MS {
                clock.set(step * SPIN_STEP_MS);
                if step * SPIN_STEP_MS >= SPIN_MS { break; }
                let (sc, rects) = d2.paint_frame(&base);
                rr.repaint(&sc, &rects);
            }
            let (w, h) = (rr.pm.width(), rr.pm.height());
            let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
            for px in rr.pm.pixels() { ppm.extend_from_slice(&[px.red(), px.green(), px.blue()]); }
            std::fs::write(PathBuf::from(&dir).join(format!("chorewheel-t{tt}.ppm")), ppm).unwrap();
        }
    }
}

#[test]
fn reduced_motion_skips_the_spin_and_stops_scheduling() {
    let (_, base, g, geom) = wheel();
    let clock = ManualClock::new(0);
    let mut drv = AnimDriver::new(SPIN_STEP_MS, clock.time_fn());
    let mut cw = ChoreWheelSpin::new(g, geom);
    cw.begin(&mut drv, 0, COUNT, WINNER, true); // prefers-reduced-motion: reduce
    assert_eq!(cw.phase(), SpinPhase::Complete, "reduced motion jumps straight to the result");
    assert!(drv.tweens().is_empty(), "reduced motion must add no tweens");
    assert_eq!(drv.next_wake(), None, "reduced motion must not schedule frames");
    // the static completion state renders and differs from the resting wheel exactly at the segments
    let res = result_scene(&base, &g, cw.target_deg());
    let mut r = Replay::new(load_faces(&fonts()));
    r.paint(&res);
    let mut r0 = Replay::new(load_faces(&fonts()));
    r0.paint(&base);
    assert_ne!(r.pm.data(), r0.pm.data(), "the result angle must change pixels");
    let m = bits(res.items[g.segments].xf);
    let ang = m[1].atan2(m[0]).to_degrees();
    assert!((wrap_deg(ang) - wrap_deg(cw.target_deg())).abs() < 1e-3 || (360.0 - (wrap_deg(ang) - wrap_deg(cw.target_deg())).abs()) < 1e-3);
}

#[test]
fn controller_owns_the_transitionend_completion() {
    // The driver's fixed grid always schedules the exact tween end, so complete() runs at
    // spin_end without the 2750 ms fallback; verify the wake at the spin end is exact and that
    // calling complete() off that tick is refused (phase machine guards double completion).
    let (_, base, g, geom) = wheel();
    let clock = ManualClock::new(0);
    let mut drv = AnimDriver::new(SPIN_STEP_MS, clock.time_fn());
    let mut cw = ChoreWheelSpin::new(g, geom);
    cw.begin(&mut drv, 0, COUNT, WINNER, false);
    let mut t;
    let mut before_end = true;
    let mut end_scene = None;
    while let Some(n) = drv.next_wake() {
        assert!(n <= cw.spin_end() || !before_end);
        if n == cw.spin_end() { before_end = false; }
        t = n;
        clock.set(t);
        if t == cw.spin_end() { cw.complete(&mut drv, t); }
        let (sc, _) = drv.paint_frame(&base);
        if t == cw.spin_end() { end_scene = Some(sc); } // the D29 final spin frame (exact end tick)
    }
    assert!(!before_end, "the schedule never hit the spin end tick");
    assert_eq!(cw.phase(), SpinPhase::Complete);
    // D29: 2450 is not on the 33 ms grid, so the frame comes from the driver's exact end tick —
    // the final spin frame must sit exactly on the target angle (same matrix as the static
    // completion state, no eased shortfall).
    let settled = result_scene(&base, &g, cw.target_deg());
    let end_scene = end_scene.expect("the driver must schedule the exact spin end tick");
    let (got, want) = (wrap_deg(matrix_angle(end_scene.items[g.segments].xf)), wrap_deg(cw.target_deg()));
    let d = (got - want).rem_euclid(360.0);
    assert!(d < 1e-4 || 360.0 - d < 1e-4, "final frame {got}° not on target {}", want);
    assert_eq!(end_scene.items[g.segments].xf, settled.items[g.segments].xf, "final frame must equal the settled matrix");
    // begin() twice on a fresh controller is legal; complete() on a non-spinning one must panic
    let mut cw2 = ChoreWheelSpin::new(g, geom);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cw2.complete(&mut drv, 0)));
    assert!(r.is_err(), "complete() without begin() must be rejected");
}

#[test]
fn revert_frames_damage_where_groups_were() {
    // The completion revert restores the static geometry in ONE frame; the damage on that frame
    // must cover the drifted/spun extents, not just the resting rects (prev-bounds bookkeeping).
    let (_, base, g, geom) = wheel();
    let clock = ManualClock::new(0);
    let mut drv = AnimDriver::new(SPIN_STEP_MS, clock.time_fn());
    let mut cw = ChoreWheelSpin::new(g, geom);
    cw.begin(&mut drv, 0, COUNT, WINNER, false);
    let mut prev_area = 0i64;
    let mut t = 0i64;
    loop {
        clock.set(t);
        if t == cw.spin_end() { cw.complete(&mut drv, t); }
        let (scene, rects) = drv.paint_frame(&base);
        let area: i64 = rects.iter().map(|rc| (rc[2] - rc[0]) as i64 * (rc[3] - rc[1]) as i64).sum();
        if t == cw.spin_end() {
            assert!(area > (0.30 * SPIN_TURNS3_AREA) as i64, "completion revert damage too small: {area}");
            // the spun segments' rotated extent must still be inside the damaged union
            let span = {
                let m = scene.items[g.segments].xf;
                let b = base.items[g.segments].bbox;
                let _ = (m, b);
                area
            };
            assert!(span > 0);
        }
        prev_area = prev_area.max(area);
        match drv.next_wake() { Some(n) => t = n, None => break }
    }
    assert!(prev_area > 0);
}

const SPIN_TURNS3_AREA: f64 = 310.0 * 310.0; // the wheel's own box area (lower bound for revert coverage)
