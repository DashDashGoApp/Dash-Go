#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX41 (R6) — the paint counters replaced two instrumentation costs on the production paint path:
//! a `HashMap<&'static str>` probe per glyph (plus a clock read and a probe per item). This gate
//! holds the replacement to the same pixels and the same numbers:
//!
//! 1. a paint with the µs attribution DISARMED (the kiosk default) and one with it ARMED produce
//!    byte-identical frames and identical paint counters;
//! 2. the counters themselves are meaningful: every item the walk saw is counted once, and a
//!    second identical paint doubles nothing but the counts it should;
//! 3. the armed run still exposes the legacy `stats` keys the benches read (`us_*`), while the
//!    disarmed run keeps `stats` empty — that empty map is where the per-glyph SipHasH went.
use dashgo_kiosk::render::{load_faces, Replay, Scene};

fn fonts() -> String { std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory") }

fn capture(name: &str) -> Scene {
    let p = format!("{}/fixtures/visual/scenes/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(p).expect("capture")).expect("json");
    Scene::from_json(&raw)
}

#[test]
fn counters_are_arming_independent_and_count_what_was_painted() {
    let sc = capture("dash_1920x1080");
    let faces = load_faces(&fonts());
    let off = {
        let mut r = Replay::new(faces.clone());
        r.paint(&sc);
        r
    };
    let on = {
        let mut r = Replay::new(faces);
        r.set_paint_stats(true);
        r.paint(&sc);
        r
    };

    // 1) Instrumentation cannot change a pixel.
    assert_eq!(off.pm.data(), on.pm.data(), "armed stats changed the frame");
    // 2) …nor the numbers it is reporting.
    assert_eq!(off.counts(), on.counts(), "armed stats changed the paint counters");
    // 3) The counters are real work, and the item walk is accounted for exactly.
    let c = off.counts();
    assert!(c.glyphs > 0 && c.glyph_hits + c.glyph_misses >= c.glyphs, "no glyphs counted: {:?}", c);
    assert!(c.painted() > 0, "no items counted: {c:?}");
    assert_eq!(c.items(), sc.items.len() as u64, "every item of the walk is counted once (skips included)");
    assert_eq!(c.painted() + c.kinds[5], c.items(), "painted items + skips = items");

    // 4) The legacy attribution map: empty when disarmed (the hot-path cost this chunk removed),
    //    and exactly the µs keys when armed.
    assert!(off.stats.is_empty(), "disarmed paint still wrote attribution: {:?}", off.stats.keys().collect::<Vec<_>>());
    assert!(on.stats.contains_key("us_text"), "armed paint did not time text: {:?}", on.stats);
    assert!(on.stats.keys().all(|k| k.starts_with("us_") || *k == "bd_copy" || *k == "bd_after" || *k == "backdrop_hit"), "unexpected armed keys: {:?}", on.stats);

    // 5) A second paint of the same scene adds the same work again (the counters are per-paint
    //    counts, not cache state).
    let mut again = Replay::new(load_faces(&fonts()));
    again.paint(&sc);
    let first = again.counts();
    again.paint(&sc);
    let both = again.counts();
    assert_eq!(both.items(), 2 * first.items(), "the second paint did not count its items again");
    assert_eq!(both.glyph_hits + both.glyph_misses, 2 * (first.glyph_hits + first.glyph_misses), "the second paint did not count its glyphs");
    assert!(both.run_hits > first.run_hits, "the second paint of an unchanged scene must hit the run cache");
}
