//! FX56 — the GLYPH microbench: a full-screen text run repainted N times.
//!
//! FX46's profile put `blit_mask` at 22 % self time on the dev device; FX56 replaces its scalar
//! per-pixel body with an 8-pixel NEON kernel. This is the counter that says whether that mattered:
//! one synthetic frame whose ink is ~8 000 glyphs of ordinary UI text, painted whole, N times.
//!
//! Everything here is generated in-process (no fixture, no network, no household data), so the same
//! binary measures the rig and the device.
//!
//! Built as a release TEST BINARY, skipped unless `DASHGO_BENCH=1`:
//!   DASHGO_BENCH=1 DASHGO_KIOSK_FONTS=... cargo test --release --test bench_glyph -- --ignored --nocapture
//! and for the device ISA (the NEON body only exists on aarch64):
//!   DASHGO_BENCH=1 DASHGO_KIOSK_FONTS=... qemu-aarch64 target/aarch64-unknown-linux-musl/release/deps/bench_glyph-* --ignored --nocapture
//! The A/B lever is the kernel's own: `DASHGO_FX56_SCALAR=1` in the env routes every blit through
//! `blit_mask_reference` (the FX46 scalar body), so one binary reports both arms.
//!
//! Env: DASHGO_BENCH=1 (required), DASHGO_BENCH_RUNS (default 40), DASHGO_KIOSK_FONTS (required).
use std::time::Instant;

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use serde_json::json;

const VP: (u32, u32) = (1920, 1080);
const ROWS: usize = 34;
const COLS: usize = 6;
const PER_RUN: usize = 44;
const FS: f64 = 21.0;
/// "The quick brown fox" — the usual pangram corpus, cycled, so the run is real UI text.
const SOURCE: &str = "The quick brown fox jumps over the lazy dog 0123456789 ";

fn fonts() -> String { std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory") }
fn runs() -> usize { std::env::var("DASHGO_BENCH_RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(40) }

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p).round() as usize]
}

fn report(name: &str, mut v: Vec<f64>) {
    let (p50, p95, max) = (pct(&mut v, 0.5), pct(&mut v, 0.95), pct(&mut v, 1.0));
    println!("GLYPH {name:<8} n={:<3} p50 {p50:8.3} ms  p95 {p95:8.3} ms  max {max:8.3} ms", v.len());
}

/// A full-screen page of text: `ROWS` × `COLS` runs of `PER_RUN` glyphs, 5-tuple boxes
/// `[ch, pen-x, box-top, advance, box-height]` (no source index, so the pen positions below are the
/// ones painted — this bench measures blitting, not shaping).
fn text_page() -> Scene {
    let chars: Vec<char> = SOURCE.chars().collect();
    let mut items = vec![json!({
        "k": "b", "o": 0, "z": 0, "pos": 0, "op": 1.0,
        "clip": [0, 0, VP.0, VP.1], "r": [0, 0, VP.0, VP.1], "bg": "rgb(12, 12, 16)",
        "bw": [0, 0, 0, 0], "bs": ["none", "none", "none", "none"],
        "bc": ["rgb(0, 0, 0)", "rgb(0, 0, 0)", "rgb(0, 0, 0)", "rgb(0, 0, 0)"], "rad": [0, 0, 0, 0],
    })];
    let ink = ["rgb(232, 232, 234)", "rgb(138, 138, 147)", "rgb(120, 200, 255)", "rgb(255, 196, 120)"];
    let mut order = 1;
    for row in 0..ROWS {
        let top = (row * 31 + 6) as f64;
        for col in 0..COLS {
            let mut g = Vec::with_capacity(PER_RUN);
            let mut pen = (col * 318 + 8) as f64;
            for i in 0..PER_RUN {
                let ch = chars[(row * 7 + col * 13 + i) % chars.len()];
                let adv = 5.4 + (ch as u32 % 7) as f64 * 0.9;
                g.push(json!([ch.to_string(), pen, top, adv, 22.0]));
                pen += adv + 0.35;
            }
            items.push(json!({
                "k": "t", "o": order, "z": 0, "pos": 0, "op": 1.0,
                "clip": [0, 0, VP.0, VP.1], "r": [0, 0, VP.0, VP.1],
                "s": format!("{}", chars.iter().take(PER_RUN).collect::<String>()),
                "ws": "nowrap", "f": "DejaVu Sans", "fw": "400", "fs": FS, "ls": 0.0,
                "c": ink[(row + col) % ink.len()],
                "ff": "\"DejaVu Sans\", \"DM Sans\", sans-serif",
                "g": g,
            }));
            order += 1;
        }
    }
    Scene::from_json(&json!({ "scene": "fx56-glyph-bench", "viewport": {"w": VP.0, "h": VP.1}, "items": items }))
}

#[test]
fn glyph_page_repaint() {
    if std::env::var("DASHGO_BENCH").is_err() {
        println!("bench skipped (set DASHGO_BENCH=1; this is the dev device timing binary)");
        return;
    }
    let sc = text_page();
    let mut r = Replay::new(load_faces(&fonts()));
    r.paint(&sc);
    let c = r.counts();
    println!(
        "GLYPH page: {} items, {} text, {} glyphs blitted, {} glyph raster misses ({})",
        c.items(), c.kinds[1], c.glyphs, c.glyph_misses,
        if std::env::var("DASHGO_FX56_SCALAR").is_ok() { "scalar body" } else { "shipped body" }
    );
    assert!(c.glyphs as usize >= ROWS * COLS * PER_RUN * 9 / 10, "the page must ink nearly every glyph ({})", c.glyphs);

    // non-vacuity: the frame really is painted (a blank page would make this a memset bench)
    let bg = [12u8, 12, 16, 255];
    let inked = r.pm.data().chunks_exact(4).filter(|p| **p != bg).count();
    assert!(inked > 500_000, "the glyph page must ink a large part of the frame ({inked} px)");
    println!("GLYPH page inks {inked} px of {}", VP.0 as usize * VP.1 as usize);

    let n = runs();
    let mut t = Vec::with_capacity(n);
    for _ in 0..n { let s = Instant::now(); r.paint(&sc); t.push(s.elapsed().as_secs_f64() * 1e3); }
    report("full", t);
}
