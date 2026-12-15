#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! Q61 — the section fingerprint folds the row height the LAYOUT sizes, not the raw preference.
//!
//! `rowHeight` (F3b-4c, `data::geomtype::GeomType`) is stored raw and clamped per tier by
//! `cal_geom::row_height` (`--rowheight: clamp(min, pref, max)`: base 150..280, compact 132..168).
//! `Fp::grow` used to fold `geom.row_height_px` itself, so every preference that the clamp turns
//! into the SAME pixel height still re-built `calendar` and `agenda` — a `rowHeight` of 900 and one
//! of 280 are one calendar at the base tier, and 210 / 240 are one calendar at the compact tier
//! (both clamp to 168). The agenda follows the same fold even though `AgendaSizes` never reads the
//! preference (its rows are width-driven), so a clamp no-op re-built it for nothing too.
//!
//! What must NOT move is the picture: the fingerprint only decides WHAT gets rebuilt, never how, so
//! any two preferences that size identically build byte-identical scenes (asserted here through the
//! full item-hash vector), and a preference that sizes DIFFERENTLY still dirties the same two
//! sections (asserted through `DashboardBuilder::refresh`, the loop's own incremental path).
//! The scene-hash fold witness in `tests/geom_prefs.rs` (test (a)) is untouched: the defaults are
//! 210 at base / clamped 168 at compact, which is what that witness was pinned with.
#[path = "geom_prefs_shared/mod.rs"]
mod shared;
use shared::*;

use serde_json::json;

use dashgo_kiosk::scene_build::Clock;

/// The dirty section list of one refresh, sorted (the loop's order is scene order).
fn refresh(b: &mut DashboardBuilder, rp: &mut Replay, seam: &DashScene, clock: &Clock, c: &Ctx, z: &Zone, d: &DashboardData) -> Vec<&'static str> {
    let (_, dirty) = b.refresh(d, seam, c.vp, &c.profile, clock, z, &c.chrome, &c.table, rp);
    let mut v: Vec<&'static str> = dirty.iter().map(|(n, _)| *n).collect();
    v.sort_unstable();
    v
}

/// Drive a settled builder through a sequence of raw `rowHeight` values and return, per step, the
/// sections its refresh reported dirty (step 0 is the boot refresh).
fn walk(c: &Ctx, values: &[Value]) -> Vec<Vec<&'static str>> {
    let z = Zone::load_named("America/Chicago");
    let seam = DashScene::from_payload(&c.payload);
    let clock = seam.clock(true);
    let mut data = data_from_payload(&c.payload);
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let mut rp = Replay::new(load_faces(&fonts));
    let mut b = DashboardBuilder::new();
    let mut out = Vec::new();
    for v in values {
        raw_set(&mut data.settings, "rowHeight", v.clone());
        out.push(refresh(&mut b, &mut rp, &seam, &clock, c, &z, &data));
    }
    out
}

/// (a) Base tier (150..280): 280 -> 900 is a clamp no-op and must dirty NOTHING; 200 / 280 size
/// differently and must dirty exactly the two sections that read the row height.
#[test]
fn a_clamped_row_height_no_op_dirties_nothing_at_the_base_tier() {
    if !gated() {
        return;
    }
    let c = ctx("1920x1080");
    let steps = walk(&c, &[json!(210), json!(280), json!(900), json!(200), json!(1000), json!(150), json!(100)]);
    assert!(steps[0].len() >= 6, "the boot refresh dirties (nearly) every section: {:?}", steps[0]);
    assert_eq!(steps[1], ["agenda", "calendar"], "210 -> 280 is a REAL row-height change (280 fits the base max)");
    assert_eq!(steps[2], Vec::<&str>::new(), "280 -> 900 clamps to the base max 280: same rows, nothing to rebuild");
    assert_eq!(steps[3], ["agenda", "calendar"], "280 -> 200 sizes differently and must rebuild both");
    assert_eq!(steps[4], ["agenda", "calendar"], "200 -> 1000 clamps to the base max 280, which is NOT 200");
    assert_eq!(steps[5], ["agenda", "calendar"], "280 -> 150 is the base min: a real change");
    assert_eq!(steps[6], Vec::<&str>::new(), "150 -> 100 clamps UP to the base min 150: nothing to rebuild");
    println!("q61 base: dirty counts {:?}", steps.iter().map(|s| s.len()).collect::<Vec<_>>());
}

/// (b) Compact tier (132..168): 210 and 240 both clamp to 168, so switching between them dirties
/// nothing; 132 and 140 are different rows and must dirty both sections.
#[test]
fn a_clamped_row_height_no_op_dirties_nothing_at_the_compact_tier() {
    if !gated() {
        return;
    }
    let c = ctx("1024x600");
    let steps = walk(&c, &[json!(210), json!(240), json!(132), json!(96), json!(140)]);
    assert!(steps[0].len() >= 6, "the boot refresh dirties (nearly) every section: {:?}", steps[0]);
    assert_eq!(steps[1], Vec::<&str>::new(), "210 -> 240 both clamp to the compact max 168: nothing to rebuild");
    assert_eq!(steps[2], ["agenda", "calendar"], "168 -> 132 is the other end of the compact clamp: a real change");
    assert_eq!(steps[3], Vec::<&str>::new(), "132 -> 96 clamps UP to the compact min 132: nothing to rebuild");
    assert_eq!(steps[4], ["agenda", "calendar"], "132 -> 140 sizes differently and must rebuild both");
    println!("q61 compact: dirty counts {:?}", steps.iter().map(|s| s.len()).collect::<Vec<_>>());
}

/// (c) Two raw preferences that size identically build the SAME scene, item for item — the
/// fingerprint decides what is rebuilt, never how, so the clamp no-op must be invisible in paint.
#[test]
fn raw_preferences_that_size_identically_build_the_same_scene() {
    if !gated() {
        return;
    }
    for (wh, a, b, other) in [("1920x1080", 280, 900, 200), ("1024x600", 210, 240, 140)] {
        let c = ctx(wh);
        let sa = build(&c, |s| raw_set(s, "rowHeight", json!(a)));
        let sb = build(&c, |s| raw_set(s, "rowHeight", json!(b)));
        assert_eq!(hashes(&sa), hashes(&sb), "{wh}: rowHeight {a} and {b} size identically, so the two builds must be one scene");
        assert_eq!(fold(&sa), fold(&sb), "{wh}: the whole-scene fold follows the item hashes");
        // ...and a preference the clamp does move is a different scene, or the test would be vacuous.
        let sc = build(&c, |s| raw_set(s, "rowHeight", json!(other)));
        assert_ne!(hashes(&sa), hashes(&sc), "{wh}: a row height the tier honours must change the rows");
        println!("{wh}: {a}/{b} one scene ({} items), {other} is another", sa.items.len());
    }
}
