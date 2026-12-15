#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX26e — the Control painter's text measurement goes through the CACHE, and the cache is a cost,
//! never a look.
//!
//! WHY: FX26's audit (Task-2 row 3) found `scene_build/control_painter.rs` shaping the same run 2-3×
//! per build (`centred` measures the run it hands to `run`, which measured it again) and
//! `control_style::lh_normal` reshaping the same `"Xg"` probe dozens of times per build. Both now go
//! through `Replay::measure_cached` (`render/measure.rs:218-233`, documented deterministic: "an
//! evicted entry rebuilds byte-identically — the cache is a cost, never a look"). This gate proves
//! that claim for the REAL console builds, on painted bytes:
//!
//! * a page built COLD, built AGAIN on the warm cache, and built after `drop_measurements()` paints
//!   the same frame (FNV-1a over every pixmap byte) and produces the same display list (item hashes,
//!   bboxes, owners, the text-run seams, the hit table);
//! * a page built on a Replay whose cache was POLLUTED by the other 29 console units first paints the
//!   same frame — this is the key-axis witness: if the measure key dropped an axis (letter-spacing,
//!   weight, px or the family), another page's run would answer for this one;
//! * for a page whose working set fits the cache, the second identical build adds ZERO measurement
//!   entries: every per-run and per-style measure was a hit (the cache is genuinely being used, not
//!   merely passed through).
//!
//! Every build is the console's own (`control::build` through the capture's own inputs,
//! `tests/control_unit`), never a synthetic scene. Non-vacuity: the entry counts and the frame hashes
//! are printed, and the "no new entries" assertion also requires a populated cache.
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::control::ControlBuild;

#[path = "control_unit/mod.rs"]
mod control_unit;
use control_unit::{build_unit, scene_path, UNITS, Unit};

/// FNV-1a over the whole pixmap: two frames pass iff every byte matches (the frame is repainted from
/// scratch by `Replay::paint`, which fills the canvas with the scene's body background first).
fn frame_hash(rp: &Replay) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in rp.pm.data() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

fn mix(h: &mut u64, v: u64) {
    *h ^= v;
    *h = h.wrapping_mul(0x100_0000_01b3);
}

fn mix_f(h: &mut u64, v: f64) {
    mix(h, v.to_bits());
}

/// The display list a build produced, hashed: every item (`hash` covers the text glyph pens), its
/// bbox, its owner key, the painter's run seams, and the hit table.
fn digest(b: &ControlBuild) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    mix(&mut h, b.items.len() as u64);
    for it in &b.items {
        mix(&mut h, it.hash);
        for v in it.bbox {
            mix_f(&mut h, v as f64);
        }
        if let Some(o) = &it.owner {
            for by in o.bytes() {
                mix(&mut h, by as u64);
            }
        }
    }
    mix(&mut h, b.runs.len() as u64);
    for (k, x, y) in &b.runs {
        for by in k.bytes() {
            mix(&mut h, by as u64);
        }
        mix_f(&mut h, *x);
        mix_f(&mut h, *y);
    }
    mix(&mut h, b.hits.len() as u64);
    for hit in &b.hits {
        for by in hit.tag.bytes() {
            mix(&mut h, by as u64);
        }
        for v in hit.rect {
            mix_f(&mut h, v as f64);
        }
    }
    mix(&mut h, b.keys.len() as u64);
    mix_f(&mut h, b.content_h);
    for (tag, r) in &b.cards {
        for by in tag.bytes() {
            mix(&mut h, by as u64);
        }
        for v in r {
            mix_f(&mut h, *v);
        }
    }
    h
}

/// One build + its frame hash, painted on the capture's own body background so only the ITEMS decide
/// the pixels.
fn build_hash(rp: &mut Replay, u: &Unit, cap: &serde_json::Value) -> (u64, u64, ControlBuild) {
    let (b, _) = build_unit(u, rp);
    let sc = Scene::from_json(cap).with_items(b.items.clone());
    rp.paint(&sc);
    (digest(&b), frame_hash(rp), b)
}

/// The capture unit for a scene name at the device viewport. Inlined into the test bodies (a `const`
/// array has no `'static` backing storage to hand out a reference to).
macro_rules! unit {
    ($scene:expr) => {
        UNITS.iter().find(|u| u.scene == $scene && u.wh == "1920x1080").unwrap_or_else(|| panic!("no unit {}", $scene))
    };
}

fn fonts() -> Option<String> { std::env::var("DASHGO_KIOSK_FONTS").ok() }

#[test]
fn the_measure_cache_never_changes_a_console_frame() {
    let Some(dir) = fonts() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    // Overview (the page every console session starts on) and three heavy ones: the Calendars page
    // with its 14-row manager document, an OPEN card body, and an open System console.
    for scene in ["control", "controlcals", "controlhealth", "controlsysupdate"] {
        let u = unit!(scene);
        let cap: serde_json::Value = serde_json::from_slice(&std::fs::read(scene_path(u.scene, u.wh)).expect("capture")).expect("json");
        // A — COLD: a Replay that has never measured anything.
        let mut rp = Replay::new(load_faces(&dir));
        let (d_cold, px_cold, b_cold) = build_hash(&mut rp, u, &cap);
        // B — WARM: the same build again, every measure a cache hit.
        let (n, bytes, e0, ev0) = rp.measure_cache_usage();
        let (d_warm, px_warm, b_warm) = build_hash(&mut rp, u, &cap);
        let (_, _, e1, ev1) = rp.measure_cache_usage();
        assert_eq!((d_cold, px_cold), (d_warm, px_warm), "{scene}: a warm cache painted a different frame");
        assert_eq!(digest(&b_warm), digest(&b_cold), "{scene}: warm display list differs");
        assert!(e0 > 20, "{scene}: non-vacuity — only {e0} measured runs went through the cache");
        // Calendars' working set is the largest; only a page that fits (no evictions) can demand
        // zero new entries on a repeat build.
        if ev0 == ev1 {
            assert_eq!(e1, e0, "{scene}: the second identical build added {} entries — not all hits", e1 as i64 - e0 as i64);
        }
        // C — CLEARED: eviction/`drop_measurements` rebuilds byte-identically.
        rp.drop_measurements();
        let (d_clear, px_clear, _) = build_hash(&mut rp, u, &cap);
        assert_eq!((d_cold, px_cold), (d_clear, px_clear), "{scene}: an empty cache painted a different frame");
        // D — POLLUTED: every other console unit measured into this Replay first. A cache key that
        // dropped an axis would let one of those runs answer for this page's runs.
        let mut rp2 = Replay::new(load_faces(&dir));
        for other in UNITS.iter() {
            if other.wh == "1920x1080" {
                let _ = build_unit(other, &mut rp2);
            }
        }
        let (d_pol, px_pol, _) = build_hash(&mut rp2, u, &cap);
        assert_eq!((d_cold, px_cold), (d_pol, px_pol), "{scene}: a cross-unit cache changed the frame");
        let (_n, _b, e2, _ev) = rp2.measure_cache_usage();
        println!("{scene:<16} items {:>4} runs {:>4} digest {d_cold:016x} px {px_cold:016x} | cache {n} {bytes}B {e0} entries ({ev0} ev) -> {e1} ({ev1} ev) | polluted {e2}", b_cold.items.len(), b_cold.runs.len());
    }
}

#[test]
fn the_same_console_built_twice_is_the_same_frame() {
    // The same claim without any cache manipulation: two Replays that each build the page once from
    // cold paint the same bytes (the baseline the three cache states above are compared to).
    let Some(dir) = fonts() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let u = unit!("controlcals");
    let cap: serde_json::Value = serde_json::from_slice(&std::fs::read(scene_path(u.scene, u.wh)).expect("capture")).expect("json");
    let mut a = Replay::new(load_faces(&dir));
    let mut b = Replay::new(load_faces(&dir));
    let (da, pa, _) = build_hash(&mut a, u, &cap);
    let (db, pb, _) = build_hash(&mut b, u, &cap);
    assert_eq!((da, pa), (db, pb), "two cold Replays disagreed");
}
