// T2e font-swap refit bench (ignored by default). The gate: a FULL-SCENE font swap — rescan +
// parse the whole font set, swap the registry into the running Replay (which flushes the
// face-keyed caches), and a full repaint of fixture `main` with every text item on the new area
// stacks — must complete in <= 1000 ms on the dev device (plan T2: "settings font-change -> re-fetch,
// atlas flush, refit <= 1 s"). Mirrors the dev device procedure of tests/bench.rs: build with
// --target aarch64-unknown-linux-musl, run under DASHGO_KIOSK_ROOT/DASHGO_KIOSK_FONTS with nice.
// Run: cargo test --release --test fontswap -- --ignored --nocapture --test-threads=1
// (DASHGO_KIOSK_BENCH_N rounds, default 7).
use std::path::PathBuf;
use std::time::Instant;

use dashgo_kiosk::render::fontpresets;
use dashgo_kiosk::render::fontstate::FontState;
use dashgo_kiosk::render::{Replay, Scene};
use serde_json::Value;

fn fonts() -> String { std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory") }
fn root() -> PathBuf { PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or(env!("CARGO_MANIFEST_DIR").into())) }
fn load(s: &str) -> Value { serde_json::from_slice(&std::fs::read(root().join("fixtures").join(format!("{s}.json"))).unwrap()).unwrap() }
fn n() -> usize { std::env::var("DASHGO_KIOSK_BENCH_N").ok().and_then(|v| v.parse().ok()).unwrap_or(7) }

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p).round() as usize]
}
fn report(name: &str, mut v: Vec<f64>) {
    let (p50, p95, max) = (pct(&mut v, 0.5), pct(&mut v, 0.95), pct(&mut v, 1.0));
    println!("BENCH {name:<24} n={:<3} p50 {p50:8.2} ms  p95 {p95:8.2} ms  max {max:8.2} ms", v.len());
}

#[test]
#[ignore]
fn font_swap_refit() {
    let fdir = fonts();
    let iters = n();
    let readable = fontpresets::preset_stacks("readable").0;

    // fixture main, then the same page with EVERY text item moved onto the readable-preset stack
    // (a whole-preset settings change: the worst case the 1 s gate covers)
    let raw = load("main");
    let base = Scene::from_json(&raw);
    let pairs: Vec<(&str, &str)> = base.font_stacks().iter().map(|s| (*s, readable)).collect();
    let target = base.with_stacks(&pairs);

    let state = FontState::new(&fdir);
    let mut r = Replay::new(state.build());
    r.paint(&base); // the page as it stands before the settings change

    let (mut rescan, mut swap, mut paint, mut total) = (vec![], vec![], vec![], vec![]);
    for _ in 0..iters {
        let t0 = Instant::now();
        let faces = state.build(); // re-fetch + parse every face (the reloadDashboardFontFaces cost)
        let t1 = Instant::now();
        r.swap_faces(faces); // registry swap + face-cache flush (runs/measures/glyphs/groups/backdrop)
        let t2 = Instant::now();
        r.paint(&target); // full repaint under the new stacks, face caches cold
        let t3 = Instant::now();
        rescan.push(t1.elapsed().as_secs_f64() * 1e3);
        swap.push((t2 - t1).as_secs_f64() * 1e3);
        paint.push((t3 - t2).as_secs_f64() * 1e3);
        total.push((t3 - t0).as_secs_f64() * 1e3);
    }
    report("swap rescan+parse", rescan);
    report("swap install+flush", swap);
    report("swap full repaint", paint);
    let max = total.iter().cloned().fold(0.0f64, f64::max);
    report("SWAP TOTAL (gate 1000)", total);
    assert!(max <= 1000.0, "font-swap refit max {max:.1} ms over the 1000 ms gate");
}
