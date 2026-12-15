// T1 timing bench (ignored by default): p50/p95 of the public update path over N iterations (env
// DASHGO_KIOSK_BENCH_N, default 50). Run: cargo test --test bench -- --ignored --nocapture --test-threads=1
use std::path::PathBuf;
use std::time::Instant;

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use serde_json::Value;

fn fonts() -> String { std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory") }
fn root() -> PathBuf { PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or(env!("CARGO_MANIFEST_DIR").into())) }
fn load(s: &str) -> Value { serde_json::from_slice(&std::fs::read(root().join("fixtures").join(format!("{s}.json"))).unwrap()).unwrap() }
fn n() -> usize { std::env::var("DASHGO_KIOSK_BENCH_N").ok().and_then(|v| v.parse().ok()).unwrap_or(50) }

fn tick_text(dl: &Value, area: [f32; 4]) -> Value {
    let mut n = dl.clone();
    for it in n["items"].as_array_mut().unwrap() {
        if it["k"] != "t" { continue; }
        let g = it["g"].as_array().unwrap();
        if g.is_empty() || !g.iter().all(|g| { let (x, y) = (g[1].as_f64().unwrap() as f32, g[2].as_f64().unwrap() as f32);
            x >= area[0] && y >= area[1] && x <= area[2] && y <= area[3] }) { continue; }
        let mut chars = String::new();
        for g in it["g"].as_array_mut().unwrap() {
            let c = g[0].as_str().unwrap().chars().next().unwrap();
            let c2 = if c.is_ascii_digit() { (b'0' + (c as u8 - b'0' + 1) % 10) as char } else if c.is_ascii_uppercase() { (b'A' + (c as u8 - b'A' + 1) % 26) as char } else { c };
            g[0] = Value::String(c2.to_string());
            chars.push(c2);
        }
        it["s"] = Value::String(chars);
        return n;
    }
    panic!("no text item inside {area:?}");
}

fn with_overlay(base: &Value, scene: &Value) -> Value {
    let mut n = base.clone();
    let top: Vec<Value> = scene["items"].as_array().unwrap().iter()
        .filter(|it| it["zp"].as_array().and_then(|a| a.first()).and_then(|v| v.as_i64()).unwrap_or(0) >= 95).cloned().collect();
    n["items"].as_array_mut().unwrap().extend(top);
    n
}

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p).round() as usize]
}

/// alternate a ↔ b through update(); report the a→b and b→a timings separately (ms)
/// `cold`: drop cached text runs before each step, so every changed text item is shaped/placed again
fn cycle(r: &mut Replay, a: &Scene, b: &Scene, iters: usize, cold: bool) -> (Vec<f64>, Vec<f64>) {
    let (mut fwd, mut back) = (vec![], vec![]);
    for _ in 0..iters {
        if cold { r.drop_text_runs(); }
        let t = Instant::now(); r.update(a, b); fwd.push(t.elapsed().as_secs_f64() * 1e3);
        if cold { r.drop_text_runs(); }
        let t = Instant::now(); r.update(b, a); back.push(t.elapsed().as_secs_f64() * 1e3);
    }
    (fwd, back)
}

fn report(name: &str, mut v: Vec<f64>) {
    let (p50, p95, max) = (pct(&mut v, 0.5), pct(&mut v, 0.95), pct(&mut v, 1.0));
    println!("BENCH {name:<19} n={:<3} p50 {p50:8.2} ms  p95 {p95:8.2} ms  max {max:8.2} ms", v.len());
}

#[test]
#[ignore]
fn update_path_timings() {
    let fdir = fonts();
    let iters = n();
    let main = load("main");
    let clock = tick_text(&main, [1540.0, 60.0, 1920.0, 140.0]);
    let chip = tick_text(&main, [0.0, 100.0, 1500.0, 1000.0]);
    let day = with_overlay(&main, &load("day"));
    let menu = with_overlay(&main, &load("menu"));
    let osk = with_overlay(&main, &load("osk"));
    // parse cost of one display list (JSON → Scene), paid once per incoming list, outside update()
    let raw = load("main");
    let mut parse = vec![];
    for _ in 0..iters.min(20) { let t = Instant::now(); std::hint::black_box(Scene::from_json(&raw)); parse.push(t.elapsed().as_secs_f64() * 1e3); }
    report("scene parse", parse);
    let sc = |v: &Value| Scene::from_json(v);
    let (main, clock, chip, day, menu, osk) = (sc(&main), sc(&clock), sc(&chip), sc(&day), sc(&menu), sc(&osk));
    let mut r = Replay::new(load_faces(&fdir));
    let t = Instant::now();
    r.paint(&main);
    println!("BENCH first full paint {:.2} ms", t.elapsed().as_secs_f64() * 1e3);
    for cold in [true, false] {
        let s = if cold { "cold" } else { "warm" };
        let (a, b) = cycle(&mut r, &main, &clock, iters, cold); report(&format!("clock tick {s}"), a.into_iter().chain(b).collect());
        let (a, b) = cycle(&mut r, &main, &chip, iters, cold); report(&format!("cal chip {s}"), a.into_iter().chain(b).collect());
        let (a, b) = cycle(&mut r, &main, &day, iters, cold); report(&format!("popup open {s}"), a); report(&format!("popup close {s}"), b);
        let (a, b) = cycle(&mut r, &main, &menu, iters, cold); report(&format!("launcher open {s}"), a); report(&format!("launcher clos {s}"), b);
        let (a, b) = cycle(&mut r, &main, &osk, iters, cold); report(&format!("keyboard open {s}"), a); report(&format!("keyboard clos {s}"), b);
    }
}

/// First-open latency (the measured T1 problem: the first open in a fresh process pays glyph
/// rasterization, shaping, the blurred shadow layers and clip masks). A fresh Replay per round,
/// paint main, optionally prewarm the overlay, then time the FIRST update(main → overlay).
/// The no-prewarm rows reproduce the old first-open numbers on the same binary.
#[test]
#[ignore]
fn first_open_timings() {
    let fdir = fonts();
    let faces = load_faces(&fdir); // Face is Copy: clone the vec per Replay instead of re-reading (and leaking) the font files
    let rounds: usize = std::env::var("DASHGO_KIOSK_FIRST_N").ok().and_then(|v| v.parse().ok()).unwrap_or(21).max(10);
    let main = load("main");
    let main = Scene::from_json(&main);
    for (name, fix) in [("day", "day"), ("launcher", "menu"), ("keyboard", "osk")] {
        let ov = Scene::from_json(&with_overlay(&load("main"), &load(fix)));
        let (mut cold, mut warm, mut pw) = (vec![], vec![], vec![]);
        for _ in 0..rounds {
            let mut r = Replay::new(faces.clone());
            r.paint(&main);
            let t = Instant::now();
            r.update(&main, &ov);
            cold.push(t.elapsed().as_secs_f64() * 1e3);
            let mut r = Replay::new(faces.clone());
            r.paint(&main);
            let t = Instant::now();
            r.prewarm(&ov);
            pw.push(t.elapsed().as_secs_f64() * 1e3);
            let t = Instant::now();
            r.update(&main, &ov);
            warm.push(t.elapsed().as_secs_f64() * 1e3);
        }
        report(&format!("{name} first-open cold"), cold);
        report(&format!("{name} first-open warm"), pw);
        report(&format!("{name} first-open after"), warm);
    }
}

/// Render-cache memory: paint main, prewarm all three overlays, one open/close cycle each, then
/// report process VmHWM/VmRSS and per-cache bytes (budgets documented in render/cache.rs).
#[test]
#[ignore]
fn prewarm_memory_footprint() {
    let fdir = fonts();
    let main = load("main");
    let main = Scene::from_json(&main);
    let ovs: [(&str, Scene); 3] = [("day", "day"), ("launcher", "menu"), ("keyboard", "osk")]
        .map(|(n, f)| (n, Scene::from_json(&with_overlay(&load("main"), &load(f)))));
    let mut r = Replay::new(load_faces(&fdir));
    r.paint(&main);
    for (n, o) in &ovs {
        let t = Instant::now();
        r.prewarm(o);
        println!("BENCH prewarm {n:<9} {:.2} ms", t.elapsed().as_secs_f64() * 1e3);
    }
    for (_, o) in &ovs { r.update(&main, o); r.update(o, &main); }
    let mut mem = ("?".to_string(), "?".to_string());
    if let Ok(st) = std::fs::read_to_string("/proc/self/status") {
        for l in st.lines() {
            if let Some(v) = l.strip_prefix("VmHWM:") { mem.0 = v.trim().to_string(); }
            if let Some(v) = l.strip_prefix("VmRSS:") { mem.1 = v.trim().to_string(); }
        }
    }
    let b = dashgo_kiosk::render::CacheBudgets::default();
    println!("MEM VmHWM {}  VmRSS {}  (budgets: glyph {} MiB, run {} MiB, shadow {} MiB, svg {} MiB, mask {} MiB, total {} MiB)",
        mem.0, mem.1, b.glyph_bytes >> 20, b.run_bytes >> 20, b.shadow_bytes >> 20, b.svg_bytes >> 20, b.mask_bytes >> 20,
        (b.glyph_bytes + b.run_bytes + b.shadow_bytes + b.svg_bytes + b.mask_bytes) >> 20);
    for (n, bytes, entries, ev) in r.cache_usage() { println!("CACHE {n:<7} {bytes:>10} bytes  {entries:>5} entries  {ev:>4} evictions"); }
}
