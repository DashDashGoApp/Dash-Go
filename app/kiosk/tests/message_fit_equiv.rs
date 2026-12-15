//! FX42 — the lane's fit is a pure function of its inputs, so memoising the width seam may not
//! move a single number.
//!
//! `layout/lite_fit/walk.rs::MeasureCtx::width` now reads `Replay::measure_cached` (a documented
//! deterministic memo keyed on `(text, stack, weight, px, ls)`); it used to call
//! `Replay::measure` uncached and shape every probe from scratch. This file pairs the two seams
//! — `msgtext::lane_plan` (cached) against `msgtext::lane_plan_reference` (uncached), and
//! `msgtext::fit` against `msgtext::fit_reference` — over:
//!
//! * **the whole built-in pool** (`data/default_builtins.rs`, 248 entries) at both shipped
//!   viewports (1920x1080 → tier `base`, 1024x600 → tier `compact`) and both text-size
//!   multipliers of the ladder (1.00 default, 1.08 at `messageTextSize: 1`);
//! * **adversarial input**: an over-long unbreakable token (the per-glyph chunk walk), a
//!   multi-paragraph message (the `displayText` line split), one that is unreadable at the
//!   1024x600 lane (the `None` verdict), a priority (temp/scheduled/birthday) item on both
//!   branches, emoji/CJK (multi-byte, cluster shaping), the empty and whitespace-only strings,
//!   and a `%holiday%` template.
//!
//! Equality is asserted BIT-EXACT on the size (`f64` bits), the target-line count and every
//! painted line string: the size is what the lane paints with, so a 1-ULP drift would move a
//! glyph box.
use std::path::PathBuf;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::default_builtins;
use dashgo_kiosk::kiosk::msglane::Lane;
use dashgo_kiosk::kiosk::{LiveScene, SceneSource};
use dashgo_kiosk::render::{Replay, load_faces};
use dashgo_kiosk::scene_build::msgtext::{self, MAX_LINES};
use dashgo_kiosk::visual::feed_calendar::sb_fit;
use serde_json::Value;

const T0: i64 = 1_781_000_000_000;

fn fonts() -> Option<String> {
    match std::env::var("DASHGO_KIOSK_FONTS") {
        Ok(f) => Some(f),
        Err(_) => {
            eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
            None
        }
    }
}

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual")
}

/// The lane as the live frame loop takes it at `vp` (`sb_fit` tier + `Lane::detect_scene`).
fn lane_at(vp: (u32, u32)) -> (Lane, [f64; 2]) {
    let mut src = LiveScene::load(vp, &fixtures()).expect("live scene source");
    let (sc, _) = src.build(&DashboardData::default(), T0);
    let tier = sb_fit(vp.0 as f64, vp.1 as f64);
    let lane = Lane::detect_scene(&sc, &tier).expect("the builder produces the compliment lane");
    let (w, h) = ((lane.rect[2] - lane.rect[0]) as f64, (lane.rect[3] - lane.rect[1]) as f64);
    (lane, [w, h])
}

/// The catalog's texts, in `CONFIG.compliments` order.
fn catalog_texts() -> Vec<String> {
    default_builtins::ENTRIES
        .iter()
        .map(|e| {
            let v: Value = serde_json::from_str(e).expect("catalog row parses");
            v["text"].as_str().expect("every catalog row has text").to_string()
        })
        .collect()
}

fn adversarial() -> Vec<(&'static str, String, bool)> {
    vec![
        ("over-long token", "z".repeat(700), false),
        ("paragraphs", "First line of the note.\nSecond line, a bit longer than the first.\n\nFourth.".to_string(), false),
        ("xlong prose", "A synthetic compliment long enough to need a size under the readable two-line floor so the planner calls it unreadable, which is what the device message did".to_string(), false),
        ("priority long", "A synthetic priority notice that has to be squeezed into the lane whatever size it lands on".to_string(), true),
        ("emoji+cjk", "Keep going — 今日もありがとう ❤️ you are doing great".to_string(), false),
        ("empty", String::new(), false),
        ("spaces", "   \t  ".to_string(), false),
        ("holiday template", "Happy %holiday% from all of us at the kitchen table".to_string(), false),
        ("one word", "Thanks".to_string(), false),
        ("narrow nbsp", "Warm\u{00a0}wishes\u{00a0}and\u{00a0}good\u{00a0}company".to_string(), false),
    ]
}

#[test]
fn lane_plan_is_identical_down_both_width_seams() {
    let Some(fdir) = fonts() else { return };
    let mut rp = Replay::new(load_faces(&fdir));
    let mut judged = 0usize;
    let mut readable = 0usize;
    for vp in [(1920u32, 1080u32), (1024, 600)] {
        let (lane, [w, h]) = lane_at(vp);
        for mult in [1.0f64, 1.08] {
            for text in catalog_texts() {
                judged += 1;
                let got = msgtext::lane_plan(&mut rp, &text, &lane.face, w, h, false, mult);
                let want = msgtext::lane_plan_reference(&mut rp, &text, &lane.face, w, h, false, mult);
                match (got, want) {
                    (Some(g), Some(w2)) => {
                        readable += 1;
                        assert_eq!(g.0.to_bits(), w2.0.to_bits(), "{vp:?} x{mult} {text:?}: size bits {} vs {}", g.0, w2.0);
                        assert_eq!(g.1, w2.1, "{vp:?} x{mult} {text:?}: target lines");
                        assert_eq!(g.2, w2.2, "{vp:?} x{mult} {text:?}: painted line pieces");
                    }
                    (None, None) => {}
                    (g, w2) => panic!("{vp:?} x{mult} {text:?}: verdict diverged — cached {g:?} uncached {w2:?}"),
                }
            }
            for (label, text, prio) in adversarial() {
                let got = msgtext::lane_plan(&mut rp, &text, &lane.face, w, h, prio, mult);
                let want = msgtext::lane_plan_reference(&mut rp, &text, &lane.face, w, h, prio, mult);
                match (got, want) {
                    (Some(g), Some(w2)) => {
                        assert_eq!(g.0.to_bits(), w2.0.to_bits(), "{vp:?} x{mult} {label}: size bits");
                        assert_eq!(g.1, w2.1, "{vp:?} x{mult} {label}: target lines");
                        assert_eq!(g.2, w2.2, "{vp:?} x{mult} {label}: line pieces");
                    }
                    (None, None) => {}
                    (g, w2) => panic!("{vp:?} x{mult} {label}: verdict diverged — cached {g:?} uncached {w2:?}"),
                }
                // the legacy wrap tail of `fit` (the paint path's fallback) must agree too
                let (gl, gs) = msgtext::fit(&mut rp, &text, &lane.face, w, h);
                let (wl, ws) = msgtext::fit_reference(&mut rp, &text, &lane.face, w, h);
                assert_eq!(gs.to_bits(), ws.to_bits(), "{vp:?} {label}: fit size bits");
                assert_eq!(gl, wl, "{vp:?} {label}: fit lines");
                assert!(gl.len() <= MAX_LINES, "{vp:?} {label}: fit must stay in the lane's slots");
            }
        }
    }
    assert_eq!(judged, 248 * 4, "every built-in judged at both viewports and both multipliers");
    assert!(readable > judged / 2, "the fixture lane should find most built-ins readable ({readable}/{judged})");
}

/// The memo is doing the work it claims: after the sweep above (a fresh replay here) the
/// measurement cache holds entries and a repeat plan issues no new shaping. Asserted through
/// the public cache counters, so this also fails loudly if the seam silently reverts.
#[test]
fn the_cached_seam_fills_the_measure_cache() {
    let Some(fdir) = fonts() else { return };
    let mut rp = Replay::new(load_faces(&fdir));
    let (lane, [w, h]) = lane_at((1920, 1080));
    let text = "You make hard days feel lighter just by showing up the way you always do, and everyone around you notices it.".to_string();
    let before = rp.measure_cache_usage();
    assert_eq!(before.2, 0, "the cache starts empty");
    let _ = msgtext::lane_plan(&mut rp, &text, &lane.face, w, h, false, 1.0);
    let after = rp.measure_cache_usage();
    assert!(after.2 > 40, "one plan must memoise its width probes ({} entries)", after.2);
    let entries = after.2;
    let _ = msgtext::lane_plan(&mut rp, &text, &lane.face, w, h, false, 1.0);
    let again = rp.measure_cache_usage();
    assert_eq!(again.2, entries, "a repeat plan adds no new keys (all probes hit)");
    assert_eq!(again.0, after.0, "the measurement cache budget is unchanged");

    // the reference seam is the state-free one: it must NOT grow the cache.
    let seeded = rp.measure_cache_usage().2;
    let _ = msgtext::lane_plan_reference(&mut rp, &text, &lane.face, w, h, false, 1.0);
    assert_eq!(rp.measure_cache_usage().2, seeded, "the reference seam never writes to the memo");
}
