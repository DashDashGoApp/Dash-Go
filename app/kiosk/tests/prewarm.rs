#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
// Prewarm + cache-budget exactness (plan T1 first-open / memory work).
//  (1) Replay::prewarm must change no observable state: pm bytes, stats (and, by construction, the
//      overlay base) are untouched; and the first update(main → overlay) after prewarm must be
//      byte-identical to a fresh full paint of the overlay (and the close to a fresh paint of main).
//  (2) The cache byte budgets are a cost knob, not a look knob: running the same overlay lifecycle
//      with tiny budgets (forcing constant eviction) must produce byte-identical frames, and the
//      tiny run must actually evict (otherwise the comparison proves nothing).
use std::path::PathBuf;

use dashgo_kiosk::render::{load_faces, CacheBudgets, Replay, Scene};
use serde_json::Value;

fn fonts() -> String { std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory") }
fn root() -> PathBuf { PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or(env!("CARGO_MANIFEST_DIR").into())) }
fn load(s: &str) -> Value { serde_json::from_slice(&std::fs::read(root().join("fixtures").join(format!("{s}.json"))).unwrap()).unwrap() }

/// main + the overlay layer (top-level z ≥ 95) of another scene — same construction as tests/damage.rs
fn with_overlay(base: &Value, scene: &Value) -> Value {
    let mut n = base.clone();
    let top: Vec<Value> = scene["items"].as_array().unwrap().iter()
        .filter(|it| it["zp"].as_array().and_then(|a| a.first()).and_then(|v| v.as_i64()).unwrap_or(0) >= 95).cloned().collect();
    assert!(!top.is_empty());
    n["items"].as_array_mut().unwrap().extend(top);
    n
}

#[test]
fn prewarm_leaves_frame_identical_and_first_open_matches_full_paint() {
    let fdir = fonts();
    let main = load("main");
    for s in ["day", "menu", "osk"] {
        let (m, o) = (Scene::from_json(&main), Scene::from_json(&with_overlay(&main, &load(s))));
        let mut r = Replay::new(load_faces(&fdir));
        r.paint(&m);
        let (snapshot, stats_before, counts_before) = (r.pm.data().to_vec(), r.stats.clone(), r.counts());
        r.prewarm(&o);
        assert_eq!(r.pm.data(), &snapshot[..], "{s}: prewarm changed the visible frame");
        assert_eq!(r.stats, stats_before, "{s}: prewarm changed stats");
        assert_eq!(r.counts(), counts_before, "{s}: prewarm changed the paint counters");
        // first open after prewarm == a fresh full paint of the overlay scene …
        let mut full = Replay::new(load_faces(&fdir));
        full.paint(&o);
        r.update(&m, &o);
        assert!(r.pm.data() == full.pm.data(), "{s}: first open after prewarm differs from a full paint");
        // … and the close == a fresh full paint of the base
        let mut full = Replay::new(load_faces(&fdir));
        full.paint(&m);
        r.update(&o, &m);
        assert!(r.pm.data() == full.pm.data(), "{s}: close after prewarm differs from a full paint");
    }
}

/// prewarm all three overlays (the intended kiosk use), then open and close each; snapshot every frame
fn lifecycle(b: CacheBudgets, fdir: &str, scenes: &[Scene]) -> (Vec<Vec<u8>>, usize) {
    let mut r = Replay::new(load_faces(fdir));
    r.set_cache_budgets(b);
    let mut frames = vec![];
    r.paint(&scenes[0]);
    frames.push(r.pm.data().to_vec());
    for o in &scenes[1..] { r.prewarm(o); }
    for o in &scenes[1..] {
        r.update(&scenes[0], o);
        frames.push(r.pm.data().to_vec());
        r.update(o, &scenes[0]);
        frames.push(r.pm.data().to_vec());
    }
    let evictions = r.cache_usage().iter().map(|c| c.3).sum();
    (frames, evictions)
}

/// run the lifecycle once and return per-cache (name, bytes, entries, evictions)
fn usage_of(b: CacheBudgets, fdir: &str, scenes: &[Scene]) -> Vec<(&'static str, usize, usize, usize)> {
    let mut r = Replay::new(load_faces(fdir));
    r.set_cache_budgets(b);
    r.paint(&scenes[0]);
    for o in &scenes[1..] { r.prewarm(o); }
    for o in &scenes[1..] { r.update(&scenes[0], o); r.update(o, &scenes[0]); }
    r.cache_usage()
}

#[test]
fn cache_budgets_change_only_cost_never_pixels() {
    let fdir = fonts();
    let main = load("main");
    let scenes: Vec<Scene> = std::iter::once(main.clone())
        .chain(["day", "menu", "osk"].iter().map(|s| with_overlay(&main, &load(s))))
        .map(|v| Scene::from_json(&v)).collect();
    let tiny = CacheBudgets { glyph_bytes: 16 << 10, run_bytes: 16 << 10, shadow_bytes: 16 << 10, svg_bytes: 16 << 10, mask_bytes: 16 << 10, group_bytes: 16 << 10, measure_bytes: 16 << 10 };
    let starve = CacheBudgets { glyph_bytes: 1, run_bytes: 1, shadow_bytes: 1, svg_bytes: 1, mask_bytes: 1, group_bytes: 1, measure_bytes: 1 };
    let (base_frames, base_ev) = lifecycle(CacheBudgets::default(), &fdir, &scenes);
    eprintln!("default budgets: {base_ev} evictions; usage {:?}", usage_of(CacheBudgets::default(), &fdir, &scenes));
    for (name, b) in [("tiny", tiny), ("starve", starve)] {
        let (frames, ev) = lifecycle(b, &fdir, &scenes);
        assert!(ev > 100, "{name}: budgets forced only {ev} evictions — the test would be vacuous");
        for (i, (a, f)) in base_frames.iter().zip(&frames).enumerate() {
            let diff = a.iter().zip(f).filter(|(x, y)| x != y).count();
            assert_eq!(diff, 0, "{name}: frame {i} differs under {name} budgets ({ev} evictions so far)");
        }
        eprintln!("{name} budgets: {ev} evictions, all {} frames byte-identical", frames.len());
    }
    // anchor the default-budget frames to independent full paints: frames are main, open(day),
    // close, open(launcher), close, open(keyboard), close
    let full_paint = |sc: &Scene| { let mut f = Replay::new(load_faces(&fdir)); f.paint(sc); f };
    let (mf, of1, of2, of3) = (full_paint(&scenes[0]), full_paint(&scenes[1]), full_paint(&scenes[2]), full_paint(&scenes[3]));
    let want = [&mf, &of1, &mf, &of2, &mf, &of3, &mf];
    for (i, w) in want.iter().enumerate() {
        assert!(w.pm.data() == base_frames[i], "default-budget lifecycle frame {i} differs from a full paint");
    }
    assert_eq!(base_ev, 0, "default budgets evicted during the fixture lifecycle — budgets too small");
}
