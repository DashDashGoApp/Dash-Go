#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX41 (R16) — the INTEGER-copy blit for inline SVG and bitmaps, proved on the real chalkboard.
//!
//! `paint_svg`/`paint_img` used to send every layer through tiny-skia's pattern pipeline. For the
//! case the kiosk actually draws — layer already box-sized (scale 1), an INTEGER target origin, full
//! opacity, no clip mask — that pipeline is a plain pixel copy: tiny-skia forces `Nearest` whenever
//! the transform is a translate (`tiny-skia-0.12.0/src/shaders/pattern.rs:112-123`, which also notes
//! "integer translate, bilerp == nearest neighbor"). `render::fast::blit_layer` is that copy with the
//! per-16-pixel stage dispatch removed, so the routing must not change a byte.
//!
//! What this gate holds:
//!  1. a full paint of the captured chalkboard (1882x907 board SVG + icons + a 63 KB doodle SVG)
//!     through the fast compositor is BYTE-IDENTICAL to the same paint with `exact_fast = false`
//!     (tiny-skia's pipelines, including the pattern blit);
//!  2. the routing ENGAGED: the fast arm counts integer blits, the reference arm counts none;
//!  3. the numbers: full paint and a board-sized region repaint, fast vs reference (rig, warm).
use std::time::Instant;

use dashgo_kiosk::render::{load_faces, Replay, Scene};

const VP: (u32, u32) = (1920, 1080);

fn fonts() -> String { std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory") }

fn capture(name: &str) -> Scene {
    // DASHGO_KIOSK_ROOT lets a cross-built bench run on the device against a staged copy of the scenes.
    let root = std::env::var("DASHGO_KIOSK_ROOT").unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").to_string());
    let p = format!("{root}/fixtures/visual/scenes/{name}.json");
    let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(p).expect("capture")).expect("json");
    Scene::from_json(&raw)
}

fn runs() -> usize { std::env::var("DASHGO_BENCH_RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(12) }

fn p50(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

#[test]
fn integer_svg_blits_are_byte_identical_to_the_pattern_pipeline() {
    let sc = capture("chalk_1920x1080");
    let faces = load_faces(&fonts());
    let n = runs();

    // (1) full paint, both arms
    let mut fast = Replay::new(faces.clone());
    let mut refr = Replay::new(faces);
    refr.exact_fast = false;
    fast.paint(&sc);
    refr.paint(&sc);
    assert_eq!(fast.counts().svg, refr.counts().svg, "both arms must raster the same SVGs");
    assert!(fast.counts().svg >= 8, "the chalkboard capture carries the board + icon SVGs, got {}", fast.counts().svg);
    assert_eq!(refr.counts().blits_fast, 0, "the reference arm must not take the integer blit path");
    assert!(fast.counts().blits_fast > 0, "the fast arm must have routed at least the board through blit_layer");
    assert_eq!(fast.pm.data(), refr.pm.data(), "the integer blit path changed pixels");

    // (3) rig numbers: a full paint and the board-sized region repaint, each arm warm.
    let board = [19, 91, 1901, 998]; // the 1882x907 board SVG's box in the capture
    let mut t_fast = vec![];
    let mut t_ref = vec![];
    for _ in 0..n {
        let t = Instant::now();
        fast.paint(&sc);
        t_fast.push(t.elapsed().as_secs_f64() * 1e3);
        let t = Instant::now();
        refr.paint(&sc);
        t_ref.push(t.elapsed().as_secs_f64() * 1e3);
    }
    println!("FX41 R16 full paint     fast {:8.3} ms   reference {:8.3} ms", p50(t_fast), p50(t_ref));
    let mut r_fast = vec![];
    let mut r_ref = vec![];
    for _ in 0..n {
        let t = Instant::now();
        fast.repaint(&sc, &[board]);
        r_fast.push(t.elapsed().as_secs_f64() * 1e3);
        let t = Instant::now();
        refr.repaint(&sc, &[board]);
        r_ref.push(t.elapsed().as_secs_f64() * 1e3);
    }
    println!("FX41 R16 board repaint  fast {:8.3} ms   reference {:8.3} ms  (1882x907)", p50(r_fast), p50(r_ref));
    // The repaint must still be the full paint's pixels inside the board after both arms ran.
    fast.paint(&sc);
    let mut full = Replay::new(load_faces(&fonts()));
    full.paint(&sc);
    let (a, b) = (fast.pm.data(), full.pm.data());
    let stride = full.pm.width() as usize * 4;
    for y in board[1] as usize..board[3] as usize {
        let o = y * stride + board[0] as usize * 4;
        let w = (board[2] - board[0]) as usize * 4;
        assert_eq!(&a[o..o + w], &b[o..o + w], "the board region differs from a full paint at y={y}");
    }
    let _ = VP;

    // Attribution: the same board repaint with the BOARD SVG item removed — the difference is the
    // blit itself, not the fills (which the routing does not touch).
    let no_board: Vec<_> = sc.items.iter().filter(|it| it.bbox[2] - it.bbox[0] < 1800.0).cloned().collect();
    let bare = sc.with_items(no_board);
    let (mut f0, mut r0) = (vec![], vec![]);
    for _ in 0..n {
        let t = Instant::now();
        fast.repaint(&bare, &[board]);
        f0.push(t.elapsed().as_secs_f64() * 1e3);
        let t = Instant::now();
        refr.repaint(&bare, &[board]);
        r0.push(t.elapsed().as_secs_f64() * 1e3);
    }
    println!("FX41 R16 board repaint  fast {:8.3} ms   reference {:8.3} ms  (board SVG removed: fills only)", p50(f0), p50(r0));
}
