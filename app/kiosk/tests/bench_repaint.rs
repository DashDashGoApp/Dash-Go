#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX41 — the REPAINT microbench: what one partial repaint of a real dashboard capture costs, and
//! what each extra damage rect adds. This is the counter the partial-paint path (render/damage.rs
//! `repaint`, kiosk/overpaint.rs `window_paint`) is optimised against: per-rect target allocation,
//! backdrop-key recomputation and per-item/per-glyph stats all land here.
//!
//! Built as a release TEST BINARY, skipped unless `DASHGO_BENCH=1`:
//!   DASHGO_BENCH=1 DASHGO_KIOSK_FONTS=... cargo test --release --test bench_repaint -- --ignored --nocapture
//!
//! Env: DASHGO_BENCH=1 (required), DASHGO_BENCH_RUNS (default 50), DASHGO_KIOSK_FONTS (required).
//! Inputs are the sanitized fixtures only — no household data, no network, read-only.
//!
//! Timed units (ms, p50/p95/max over N runs):
//!   full        Replay::paint of the whole scene
//!   repaint 1   Replay::repaint of one clock-sized band (the per-tick shape)
//!   repaint 8   Replay::repaint of eight bands spread down the frame (a multi-region step)
//! Every unit paints the SAME scene, so all three are comparable and the frame stays a fixed point
//! (a repaint of a band leaves exactly a full paint's pixels there — asserted at the end).
use std::time::Instant;

use dashgo_kiosk::render::{load_faces, Replay, Scene};

fn fonts() -> String { std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory") }

fn capture(name: &str) -> Scene {
    // DASHGO_KIOSK_ROOT lets a cross-built bench run on the device against a staged copy of the scenes.
    let root = std::env::var("DASHGO_KIOSK_ROOT").unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").to_string());
    let p = format!("{root}/fixtures/visual/scenes/{name}.json");
    let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(p).expect("capture")).expect("json");
    Scene::from_json(&raw)
}

fn runs() -> usize { std::env::var("DASHGO_BENCH_RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(50) }

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p).round() as usize]
}

fn report(name: &str, mut v: Vec<f64>) {
    let (p50, p95, max) = (pct(&mut v, 0.5), pct(&mut v, 0.95), pct(&mut v, 1.0));
    println!("REPAINT {name:<10} n={:<3} p50 {p50:8.3} ms  p95 {p95:8.3} ms  max {max:8.3} ms", v.len());
}

/// Integer bounds of the painted items, thinned to `n` bands spread top to bottom (each a real
/// item's damage, i.e. rects with heterogeneous sizes — the case a per-rect target allocation pays).
fn bands(sc: &Scene, n: usize) -> Vec<[i32; 4]> {
    let cap = 1920 * 1080 / 10;
    let mut v: Vec<[i32; 4]> = sc.items.iter().filter_map(|it| {
        let b = it.bbox;
        let r = [b[0].floor() as i32, b[1].floor() as i32, b[2].ceil() as i32, b[3].ceil() as i32];
        let a = (r[2] - r[0]).max(0) * (r[3] - r[1]).max(0);
        (r[2] > r[0] && r[3] > r[1] && a >= 4000 && a <= cap).then_some(r)
    }).collect();
    v.sort_by_key(|r| (r[1], r[0]));
    v.dedup();
    if v.len() <= n { return v; }
    (0..n).map(|i| v[i * (v.len() - 1) / (n - 1).max(1)]).collect()
}

#[test]
#[ignore]
fn repaint_microbench() {
    if std::env::var("DASHGO_BENCH").is_err() {
        println!("bench skipped (set DASHGO_BENCH=1; this is the dev device timing binary)");
        return;
    }
    let n = runs();
    let sc = capture("dash_1920x1080");
    let mut r = Replay::new(load_faces(&fonts()));
    r.paint(&sc);
    let one = bands(&sc, 8)[4];
    let eight = bands(&sc, 8);
    println!("REPAINT damage 1 {one:?}  8 {eight:?}");

    let mut t_full = vec![];
    for _ in 0..n { let t = Instant::now(); r.paint(&sc); t_full.push(t.elapsed().as_secs_f64() * 1e3); }
    report("full", t_full);
    let mut t1 = vec![];
    for _ in 0..n { let t = Instant::now(); r.repaint(&sc, &[one]); t1.push(t.elapsed().as_secs_f64() * 1e3); }
    report("repaint 1", t1);
    let mut t8 = vec![];
    for _ in 0..n { let t = Instant::now(); r.repaint(&sc, &eight); t8.push(t.elapsed().as_secs_f64() * 1e3); }
    report("repaint 8", t8);

    // Witness: every repainted band now holds exactly a full paint's pixels.
    let mut full = Replay::new(load_faces(&fonts()));
    full.paint(&sc);
    r.repaint(&sc, &eight);
    let (fw, d, refd) = (r.pm.width() as usize, r.pm.data(), full.pm.data());
    for b in &eight {
        for y in b[1].max(0) as usize..(b[3] as usize).min(r.pm.height() as usize) {
            let (o, e) = (y * fw * 4 + b[0].max(0) as usize * 4, y * fw * 4 + (b[2] as usize).min(fw) * 4);
            assert_eq!(&d[o..e], &refd[o..e], "repaint of {b:?} differs from a full paint at row {y}");
        }
    }
    println!("REPAINT witness ok: {} bands byte-identical to a full paint", eight.len());
}
