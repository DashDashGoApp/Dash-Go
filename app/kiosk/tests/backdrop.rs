// T1 chunk 4b (backdrop cache): spin frames through the incremental path with a backdrop armed
// must be byte-identical to full paints of the same animated scene state (the same bar as
// tests/chorewheel.rs), every frame must actually take the fast path, and a mid-spin change to an
// item UNDER the wheel (the cached prefix) must invalidate the cache and keep the frame exact.
use std::path::PathBuf;
use std::sync::Arc;

use dashgo_kiosk::anim::{
    spin_backdrop_from, spin_backdrop_rect, wheel_groups, AnimDriver, ChoreWheelSpin, ManualClock,
    POP_MS, SPIN_MS, SPIN_STEP_MS,
};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use serde_json::Value;

fn fonts() -> String { std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory") }
fn root() -> PathBuf { PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or(env!("CARGO_MANIFEST_DIR").into())) }
fn load(s: &str) -> Value { serde_json::from_slice(&std::fs::read(root().join("fixtures").join(format!("{s}.json"))).unwrap()).unwrap() }

const COUNT: usize = 8; // the fixture dump shows eight chore wedges
const WINNER: usize = 3;

fn wheel() -> (Scene, dashgo_kiosk::anim::WheelGroups, dashgo_kiosk::anim::WheelGeom) {
    let dl = load("chores");
    assert_eq!(dl["sanitized"].as_bool(), Some(true), "fixture must be sanitized");
    let scene = Scene::from_json(&dl);
    let (g, geom) = wheel_groups(&dl, &scene).expect("the chore wheel must be present in the fixture");
    (scene, g, geom)
}

fn stat(r: &Replay, k: &str) -> usize { *r.stats.get(k).unwrap_or(&0) }

#[test]
fn backdrop_spin_frames_are_byte_identical_to_full_paints() {
    let (base, g, geom) = wheel();
    let mut r = Replay::new(load_faces(&fonts())); // the canvas the driver repaints into (backdrop-armed)
    let mut full = Replay::new(load_faces(&fonts())); // the full-paint reference
    r.paint(&base);
    full.paint(&base);
    assert_eq!(r.pm.data(), full.pm.data());
    r.set_backdrop(&base, spin_backdrop_rect(&base, &g, &geom), spin_backdrop_from(&g));
    assert_eq!(stat(&r, "backdrop_build"), 1, "set_backdrop must build the prefix exactly once");

    let clock = ManualClock::new(0);
    let mut drv = AnimDriver::new(SPIN_STEP_MS, clock.time_fn()); // D29: 30 fps spin pacing
    let mut cw = ChoreWheelSpin::new(g, geom);
    cw.begin(&mut drv, 0, COUNT, WINNER, false);

    let mut t = 0i64;
    let mut frames = 0usize;
    loop {
        clock.set(t);
        if t == cw.spin_end() { cw.complete(&mut drv, t); }
        let (scene, rects) = drv.paint_frame(&base);
        r.repaint(&scene, &rects);
        full.paint(&scene);
        assert_eq!(r.pm.data(), full.pm.data(), "backdrop spin diverged from the full paint at t={t} (frame {frames})");
        frames += 1;
        match drv.next_wake() {
            Some(n) => t = n,
            None => break,
        }
    }
    // D29 33 ms grid: spin ticks incl. the exact end tick, then the pop leg + its end tick.
    let want = (SPIN_MS / SPIN_STEP_MS + 2 + POP_MS / SPIN_STEP_MS + 1) as usize;
    assert!(frames >= want, "unexpected frame count {frames} (expected >= {want} on the 33 ms grid)");
    // Every frame must ride the fast path, and the worst-case disc must cover the whole spin:
    // ≥ one copy-hit per frame and zero rebuilds (a rebuild = a frame that repainted the prefix).
    assert!(stat(&r, "backdrop_hit") >= frames, "the backdrop was not used on every frame");
    assert_eq!(stat(&r, "backdrop_rebuild"), 0, "the pre-sized backdrop region must cover the whole spin");
}

#[test]
fn mid_spin_prefix_change_rebuilds_the_backdrop_and_stays_exact() {
    let (base, g, geom) = wheel();
    let from = spin_backdrop_from(&g);
    assert!(from >= 1, "the wheel must stack above at least one static item (the prefix to change)");
    let mut r = Replay::new(load_faces(&fonts()));
    let mut full = Replay::new(load_faces(&fonts()));
    r.paint(&base);
    full.paint(&base);
    r.set_backdrop(&base, spin_backdrop_rect(&base, &g, &geom), from);

    let clock = ManualClock::new(0);
    let mut drv = AnimDriver::new(SPIN_STEP_MS, clock.time_fn()); // D29: 30 fps spin pacing
    let mut cw = ChoreWheelSpin::new(g, geom);
    cw.begin(&mut drv, 0, COUNT, WINNER, false);

    // Spin cleanly (fast path, byte-exact) until mid-spin.
    let mut t = 0i64;
    let mut frames = 0usize;
    loop {
        clock.set(t);
        let (scene, rects) = drv.paint_frame(&base);
        if t >= 660 { // 20 spin frames in on the 33 ms grid (D29)
            assert!(stat(&r, "backdrop_hit") > 0 && stat(&r, "backdrop_rebuild") == 0, "clean spin phase must ride the fast path");
            // Mid-spin change to a backdrop (prefix) item: dim the box painted just below the wheel.
            let bi = from - 1;
            let scene = scene.replace_item(bi, Arc::new(scene.items[bi].with_op(0.5)));
            r.repaint(&scene, &rects);
            full.paint(&scene);
            assert_eq!(stat(&r, "backdrop_rebuild"), 1, "a prefix-item change must invalidate and rebuild the backdrop");
            // The frame stays byte-exact everywhere the repaint owns: inside every damage rect.
            // (Scene changes outside the rects are outside any partial repaint's contract.)
            let (a, b) = (r.pm.data(), full.pm.data());
            let stride = r.pm.width() as usize * 4;
            for rc in &rects {
                let rc = [rc[0].max(0), rc[1].max(0), rc[2].min(1920), rc[3].min(1080)];
                for y in rc[1]..rc[3] {
                    let o = y as usize * stride + rc[0] as usize * 4;
                    let w = (rc[2] - rc[0]) as usize * 4;
                    assert_eq!(&a[o..o + w], &b[o..o + w], "prefix change diverged inside rect {rc:?} at y={y}");
                }
            }
            assert!(frames >= 20, "the clean fast-path phase was too short to mean anything ({frames} frames)");
            return;
        }
        r.repaint(&scene, &rects);
        full.paint(&scene);
        assert_eq!(r.pm.data(), full.pm.data(), "clean spin phase diverged at t={t}");
        frames += 1;
        match drv.next_wake() { Some(n) => t = n, None => panic!("the spin ended before t=400") }
    }
}

/// FX41 (R5): the backdrop's prefix identity is one hash per `repaint`, not one per rect. A single
/// `repaint` carrying many rects must ride the cached prefix for EVERY rect (one copy-hit each, no
/// rebuild) and still leave a full paint's pixels inside each rect.
#[test]
fn multi_rect_repaint_rides_the_cached_prefix_for_every_rect() {
    let (base, g, geom) = wheel();
    let from = spin_backdrop_from(&g);
    let reg = spin_backdrop_rect(&base, &g, &geom);
    let mut r = Replay::new(load_faces(&fonts()));
    let mut full = Replay::new(load_faces(&fonts()));
    r.paint(&base);
    full.paint(&base);
    r.set_backdrop(&base, reg, from);

    let clock = ManualClock::new(0);
    let mut drv = AnimDriver::new(SPIN_STEP_MS, clock.time_fn());
    let mut cw = ChoreWheelSpin::new(g, geom);
    cw.begin(&mut drv, 0, COUNT, WINNER, false);
    clock.set(132);
    let (scene, _) = drv.paint_frame(&base);

    // Twelve strips down the cached region, inset by more than PAD so each padded rect stays
    // inside `region` (a rect nearer the edge legitimately grows — and rebuilds — the cache).
    let inset = 12.min((reg[3] - reg[1]) / 4);
    let (y0, y1) = (reg[1] + inset, reg[3] - inset);
    let rects: Vec<[i32; 4]> = (0..12).map(|i| {
        [reg[0] + inset, y0 + (y1 - y0) * i / 12, reg[2] - inset, y0 + (y1 - y0) * (i + 1) / 12]
    }).collect();
    let (hits0, reb0) = (stat(&r, "backdrop_hit"), stat(&r, "backdrop_rebuild"));
    r.repaint(&scene, &rects);
    assert_eq!(stat(&r, "backdrop_rebuild"), reb0, "a rect inside the cached region must never rebuild the prefix");
    let hits = stat(&r, "backdrop_hit") - hits0;
    assert!(hits >= rects.len(), "every rect must ride the cached prefix (hits {hits} of {} rects)", rects.len());

    full.paint(&scene);
    let (a, b) = (r.pm.data(), full.pm.data());
    let stride = r.pm.width() as usize * 4;
    for rc in &rects {
        for y in rc[1]..rc[3] {
            let o = y as usize * stride + rc[0] as usize * 4;
            let w = (rc[2] - rc[0]) as usize * 4;
            assert_eq!(&a[o..o + w], &b[o..o + w], "multi-rect backdrop repaint diverged inside {rc:?} at y={y}");
        }
    }
}
