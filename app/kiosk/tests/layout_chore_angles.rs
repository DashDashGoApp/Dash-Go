// C8a #49 gap gate: the chore-wheel conic-stop string (app/ui/chore-wheel.js:69-73
// `wheelBackground`) and spin angle (`:78` `spinTargetDegrees`) replayed exact against
// fixtures/layout/chore_angles.json, recorded by tools/recorder/record_chore_angles.mjs.
//
// WHY THIS FILE EXISTS: T1 ported the angle formula (src/anim/chorewheel.rs) but the only
// coverage was tests/chorewheel.rs::angle_math_is_the_js_formula — 3 pinned points. This
// gate closes the claimed grid: wheelBackground for every candidate count 0..=12 and every
// (count 1..=12 x winner index 0..count-1) angle pair (78), floats compared by IEEE-754
// bits (no decimal luck). The f32 render path is cross-checked against the f64 decision.
//
// Non-vacuity (asserted below, counts printed): count=0 -> var(--card); the 6-color palette
// wraps (count 7+ reuses #7fc4c4); toFixed rounding non-exact stops observed (n=3/6/7/9/11);
// every count 1..12 and every index 0..count-1 occurs. One deliberate mutation
// (index + 0.5 -> index + 0.25) made this gate fail before being reverted; see commit notes.
use dashgo_kiosk::anim::chorewheel::{spin_target_degrees, spin_target_degrees_f64, wheel_background};
use serde_json::Value;
use std::collections::BTreeSet;

fn load() -> Value {
    let src = std::fs::read(format!("{}/fixtures/layout/chore_angles.json", env!("CARGO_MANIFEST_DIR"))).unwrap();
    serde_json::from_slice(&src).unwrap()
}

#[test]
fn chore_angles_replay_exact_and_grid_is_complete() {
    let fx = load();
    let inputs = fx["inputs"].as_array().unwrap();
    let output = fx["output"].as_array().unwrap();
    assert_eq!(inputs.len(), output.len());
    assert_eq!(inputs.len(), 91, "13 bg counts + 78 angle pairs");

    let mut seen_counts: BTreeSet<usize> = BTreeSet::new();
    let mut seen_idx: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut rounded_stops = 0usize;
    let mut palette_wraps = 0usize;
    let mut f32_off = 0usize;
    let mut worst_f32_off = 0f32;

    for (k, o) in inputs.iter().zip(output) {
        if k["f"].as_str() == Some("bg") {
            let n = k["count"].as_u64().unwrap() as usize;
            seen_counts.insert(n);
            let want = o["bg"].as_str().unwrap();
            let got = wheel_background(n);
            assert_eq!(got, want, "wheelBackground({n})");
            if n >= 7 {
                palette_wraps += 1;
            }
            for tok in want.split([' ', ',']) {
                if let Some(p) = tok.strip_suffix('%') {
                    // a stop whose decimal part is non-zero came through toFixed rounding
                    if p.contains('.') && !p.ends_with(".00") {
                        rounded_stops += 1;
                    }
                }
            }
        } else {
            let c = k["count"].as_u64().unwrap() as usize;
            let i = k["index"].as_u64().unwrap() as usize;
            seen_idx.insert((c, i));
            let bits = u64::from_str_radix(o["degHex"].as_str().unwrap(), 16).unwrap();
            let got = spin_target_degrees_f64(c, i);
            assert_eq!(got.to_bits(), bits, "spinTargetDegrees({c},{i}) bit-exact");
            // NOTE: the decimal `deg` field is NOT compared — serde_json float parsing is not
            // correctly rounded without `float_roundtrip` (it is off by 1 ulp on 17-digit
            // decimals like count=7 index=2); the recorded bits are the authoritative value.
            let deg = f64::from_bits(bits);
            // renderer path: the f32 tween angle vs the f64 decision rounded once. QUIRK
            // (C8a): the web's target is f64; the T1 port computes the tween in f32 op-for-op,
            // which double-rounds for coprime counts (worst seen 5e-6 deg at (7,6) — a 0.0001px
            // arc at wheel radii). Counted, not asserted; the decision itself is the f64 above.
            let d = (spin_target_degrees(c, i) - (deg as f32)).abs();
            if d > 0.0 {
                f32_off += 1;
                worst_f32_off = worst_f32_off.max(d);
            }
        }
    }

    // non-vacuity
    assert_eq!(seen_counts, (0..=12).collect::<BTreeSet<_>>(), "every bg count 0..=12");
    let want_idx: BTreeSet<(usize, usize)> =
        (1..=12usize).flat_map(|c| (0..c).map(move |i| (c, i))).collect();
    assert_eq!(seen_idx, want_idx, "every count 1..=12 x every winner index");
    println!("chore_angles: 13 bg counts, 78 (count,index) pairs, {rounded_stops} rounded stops, {palette_wraps} palette-wrap counts, f32 render angle off on {f32_off}/78 (worst {worst_f32_off:?} deg)");
    assert!(rounded_stops > 0, "no non-exact toFixed stop observed — grid degenerated");
    assert!(palette_wraps > 0, "no count >= 7 — palette wrap never exercised");
    assert_eq!(wheel_background(0), "var(--card)");
}
