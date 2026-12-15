//! FX15 (2) — the chalkboard's DRAWING cost. Owner report: "There is way too much lag in the
//! chalkboard drawing. It makes it difficult to actually draw."
//!
//! What a move used to cost, measured on the rig before the fix (`cargo test --release`, this same
//! build path, 1920x1080 lite):
//!
//! | board        | `ink_svg` | whole surface build |
//! |--------------|-----------|---------------------|
//! | empty        | 0.004 ms  | 0.283 ms            |
//! | 20 x 50 pts  | 0.366 ms  | 0.583 ms            |
//! | 200 x 50 pts | 3.479 ms  | **3.672 ms**        |
//!
//! …plus, on every accepted move, `app_input` re-OPENED the surface (`OverlaySlot::open` bumps the
//! generation), which the loop turns into a whole-frame damage — a 1920x1080 repaint per segment.
//! After the fix the same 200-stroke board builds in 0.270 ms (ink 0.263 ms for the cached-prefix
//! copy) and a move swaps the surface's items in place, so only the segment's bbox is repainted.
//!
//! The gates here are structural, not wall-clock (a test box is not the device):
//! 1. the ink cache changes NOTHING about what is painted — the display list of a committed board,
//!    of a board mid-stroke and of a board after a commit is item-for-item identical with a warm
//!    cache and a cold one;
//! 2. a move's build cost no longer scales with the committed stroke count (the ink is O(the
//!    stroke being drawn)), which is the whole 13x the table above shows;
//! 3. a burst of moves is ONE surface build, and the surface's generation never moves on a move.
use std::time::Instant;

use serde_json::{json, Value};

use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::app_input;
use dashgo_kiosk::kiosk::overlay::OverlaySlot;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::chalk::{build_themed, ChalkBody};

const VP: (f64, f64) = (1920.0, 1080.0);

fn replay() -> Option<Replay> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(Replay::new(load_faces(&dir)))
}

/// A synthetic board: `n` committed strokes, `pts` points each, far enough in the future that none
/// of them has faded.
fn board(n: usize, pts: usize) -> Value {
    let strokes: Vec<Value> = (0..n)
        .map(|k| {
            let y = 20.0 + (k % 40) as f64 * 18.0;
            let p: Vec<[f64; 2]> = (0..pts).map(|i| [40.0 + i as f64 * 24.0, y + (i % 3) as f64 * 3.0]).collect();
            json!({ "id": k + 1, "tool": "pen", "color": "auto", "w": 3, "pts": p,
                    "persistent": false, "createdAt": 0, "expiresAt": 9_999_999_999i64 })
        })
        .collect();
    json!({ "board": "dark", "strokes": strokes })
}

fn app(pay: &Value) -> dashgo_kiosk::kiosk::apps::chalk::Chalk {
    dashgo_kiosk::kiosk::apps::chalk::Chalk::open(Some(pay), [0.0, 0.0, VP.0, VP.1], true, 0)
}

fn shape(b: &ChalkBody) -> Vec<(u64, [f32; 4], Option<String>)> {
    dashgo_kiosk::scene_build::item_shape(&Scene::from_json(&json!({ "bodyBg": "rgb(0,0,0)", "items": [] })).with_items(b.items.clone()))
}

fn min_build_ms(a: &dashgo_kiosk::kiosk::apps::chalk::Chalk, rp: &mut Replay, n: usize) -> f64 {
    let mut best = f64::MAX;
    for _ in 0..n {
        let t = Instant::now();
        std::hint::black_box(build_themed(a, VP.0, VP.1, "lite", "basic", rp));
        best = best.min(t.elapsed().as_secs_f64() * 1e3);
    }
    best
}

// =============================================================================================
// 1. the cache is INVISIBLE: byte-identical display lists, cold and warm
// =============================================================================================

#[test]
fn the_ink_cache_paints_exactly_what_the_uncached_builder_painted() {
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    // Stays under `LITE_CAP` (120): a 121st stroke makes `pointer_up` trim the OLDEST temporary one
    // (`enforceCap`), which is a different (also faithful) story than the cache's.
    for (n, pts) in [(0usize, 0usize), (1, 1), (5, 50), (100, 50)] {
        let pay = board(n, pts);
        // A COLD cache (a fresh app) and a WARM one (built twice: the second build reuses the
        // committed bodies).
        let mut cold = app(&pay);
        let cold_shape = shape(&build_themed(&cold, VP.0, VP.1, "lite", "basic", &mut rp));
        build_themed(&mut cold, VP.0, VP.1, "lite", "basic", &mut rp);
        let warm_shape = shape(&build_themed(&cold, VP.0, VP.1, "lite", "basic", &mut rp));
        assert_eq!(cold_shape, warm_shape, "the cached build must BE the uncached build ({n} strokes x {pts} pts)");

        // FX38: mid-stroke, the board svg (`svg#cbsvg`) does NOT change: the stroke in flight paints
        // as `#cblive` segment items (1.5.26's live canvas), one per point, so the cached board raster
        // is never re-rasterized by a move.
        cold.pointer_down([500.0, 400.0], true, 1_000);
        cold.pointer_move([560.0, 430.0], 1_001);
        let live = shape(&build_themed(&cold, VP.0, VP.1, "lite", "basic", &mut rp));
        let is_live = |o: &Option<String>| o.as_deref().is_some_and(|o| o.contains("canvas#cblive"));
        let kept: Vec<_> = live.iter().filter(|it| !is_live(&it.2)).cloned().collect();
        assert_eq!(kept, warm_shape, "a stroke in flight changes no existing item, board svg included ({n} strokes)");
        assert_eq!(live.iter().filter(|it| is_live(&it.2)).count(), 2, "the dot + one segment ({n} strokes)");
        let mid = dashgo_kiosk::scene_build::chalk::ink_svg(&cold, [0.0, 0.0, 1882.0, 907.0]);
        assert!(mid.contains("500.0,400.0 560.0,430.0"), "the live stroke IS painted: {mid}");
        // Commit it: the LOGICAL ink is the same, and the release still leaves the board svg alone —
        // the committed stroke keeps painting as segments until the pen rests.
        cold.pointer_up();
        let after = shape(&build_themed(&cold, VP.0, VP.1, "lite", "basic", &mut rp));
        let committed = dashgo_kiosk::scene_build::chalk::ink_svg(&cold, [0.0, 0.0, 1882.0, 907.0]);
        assert_eq!(mid, committed, "the committed ink is the ink that was drawn ({n} strokes)");
        let kept: Vec<_> = after.iter().filter(|it| !is_live(&it.2)).cloned().collect();
        assert_eq!(kept.iter().filter(|it| it.2.as_deref().is_some_and(|o| o.ends_with("svg#cbsvg[0]"))).collect::<Vec<_>>(),
            warm_shape.iter().filter(|it| it.2.as_deref().is_some_and(|o| o.ends_with("svg#cbsvg[0]"))).collect::<Vec<_>>(),
            "the release does not touch the board svg ({n} strokes)");
        assert_eq!(cold.pending().len(), 1, "one stroke waits to fold");
        // The pen rests: the fold moves it into the board svg, which now paints exactly the logical ink.
        assert!(!cold.fold_due(cold.last_up_ms() + 10) && cold.fold_due(cold.last_up_ms() + dashgo_kiosk::kiosk::apps::chalk::FOLD_MS));
        cold.settle_all_now();
        let folded = build_themed(&cold, VP.0, VP.1, "lite", "basic", &mut rp);
        assert!(!shape(&folded).iter().any(|it| is_live(&it.2)), "nothing paints as segments after the fold");
        let board_svg = folded.items.iter().find_map(|it| it.svg_src().filter(|v| v.contains("cbsvg")).map(str::to_string)).unwrap();
        assert_eq!(board_svg, committed, "the folded board svg IS the logical ink ({n} strokes)");
    }
}

// =============================================================================================
// 2. the build cost no longer scales with the committed stroke count
// =============================================================================================

#[test]
fn a_build_costs_the_same_on_an_empty_board_and_on_a_full_one() {
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let empty = app(&board(0, 0));
    let full = app(&board(200, 50));
    // Warm both caches, then take the BEST of 20 (a shared box can be noisy; the ratio is what the
    // gate is about — before the fix it was 13x, now it is ~1.1x).
    build_themed(&empty, VP.0, VP.1, "lite", "basic", &mut rp);
    build_themed(&full, VP.0, VP.1, "lite", "basic", &mut rp);
    let t0 = min_build_ms(&empty, &mut rp, 20);
    let t1 = min_build_ms(&full, &mut rp, 20);
    eprintln!("FX15 (2) build: empty {t0:.3} ms, 200 strokes x 50 pts {t1:.3} ms ({:.2}x)", t1 / t0);
    assert!(t1 < t0 * 3.0, "a 200-stroke board must not cost 3x an empty one to build: {t1:.3} ms vs {t0:.3} ms");
    // …and the absolute budget the owner's lag was about (the rig measures ~0.3 ms; the device is
    // 10-20x slower, which is why the move ALSO stops taking a whole-frame repaint).
    assert!(t1 < 2.0, "one surface build stays far under a frame: {t1:.3} ms");
}

// =============================================================================================
// 3. a burst of moves is ONE surface build, and a move never re-opens the surface
// =============================================================================================

/// The session path: `app_input` + `drag_flush` is exactly what the frame step runs (`frame_step`
/// calls the same flush for every frame it presents).
#[test]
fn the_frame_step_flushes_the_parked_build_once() {
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let stub = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = stub.local_addr().unwrap().port();
    std::thread::spawn(move || {
        use std::io::{Read, Write};
        for c in stub.incoming() {
            let Ok(mut c) = c else { continue };
            let mut buf = vec![0u8; 65536];
            let _ = c.read(&mut buf);
            let body = r#"{"board":"dark","strokes":[]}"#;
            let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
        }
    });
    let Some(mut s) = Session::open("chalkboard", Some(port), VP, "lite", "basic", &mut rp) else {
        eprintln!("SKIP: no chalkboard session");
        return;
    };
    let b = s.chalk.as_ref().unwrap().board_rect;
    let mut ov = OverlaySlot::new();
    ov.open(s.overlay());
    let mut app = Some(s);
    let (x, y) = (b[0] + 200.0, b[1] + 300.0);
    use dashgo_kiosk::input::xevents::InputEvent as Ev;
    app_input::pointer(&Ev::TouchBegin { id: 1, x, y, t_ms: 1_000 }, &mut ov, &mut app, &mut rp);
    let stamp = ov.stamp();
    for i in 1..=4 {
        let ev = Ev::TouchUpdate { id: 1, x: x + i as f64 * 12.0, y: y + i as f64 * 3.0, t_ms: 1_000 + i };
        let d = app_input::pointer(&ev, &mut ov, &mut app, &mut rp).expect("a touch step past 0.7 px appends");
        assert!(d.len() == 1, "each move reports its own segment bbox");
        assert_eq!(ov.stamp(), stamp, "and never re-opens the surface (a move at t={} changed the stamp)", 1_000 + i);
    }
    let builds_before = app.as_ref().unwrap().builds;
    assert!(app_input::drag_flush(app.as_mut().unwrap(), &mut ov, &mut rp), "the frame step flushes the burst");
    assert_eq!(app.as_ref().unwrap().builds, builds_before + 1, "ONE surface build for the whole burst");
    assert!(!app_input::drag_flush(app.as_mut().unwrap(), &mut ov, &mut rp), "and nothing more in this frame");
    assert_eq!(ov.stamp(), stamp, "the flush is an in-place swap: the stamp still has not moved");
    let live = dashgo_kiosk::scene_build::chalk::ink_svg(app.as_ref().unwrap().chalk.as_ref().unwrap(), b);
    assert!(live.contains(&format!("{:.1},{:.1}", 200.0 + 48.0, 300.0 + 12.0)), "every flushed point is painted: {live}");
}
