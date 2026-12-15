//! FX100 — the Control halo's layer is BUILT in idle time, so the first open after a restart costs
//! no build (the ring blit is `tests/halo_ink.rs`).
//!
//! Phase A of the one-tier round keeps the base look; the look's price on the dev device was the
//! FIRST open after a restart (+272 ms over the tier with no halo) because the 55 px blur layer was
//! built on the interaction path. `kiosk::warm::prewarm_control_halo` builds it while the kiosk is
//! idle. This gate holds the two halves of that claim:
//!
//! 1. without the prewarm the open really does build the layer (`blur_shadow` +1) — otherwise the
//!    measurement would be of nothing;
//! 2. with it, the open builds NOTHING (`blur_shadow` +0, one cache hit) and the painted frame is
//!    byte-identical to the un-prewarmed arm, which is what makes the prewarm invisible.
//!
//! MUTATION THIS TEST BITES: change the prewarm's radius/box/shadow literal (`warm.rs`) and arm 2
//! builds its own layer (`blur_shadow` +1) instead of hitting the open's key.
use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::{overlay, warm};
use dashgo_kiosk::kiosk::overlay::OverlaySlot;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use serde_json::json;

const VP: (f64, f64) = (1920.0, 1080.0);
const NOW: i64 = 1_797_000_000_000;

fn base() -> Scene { Scene::from_json(&json!({ "bodyBg": "rgb(10, 10, 13)", "items": [] })) }

/// Open the console over `base` and paint it; returns (blur layers BUILT by the open, frame bytes).
fn open_and_paint(rp: &mut Replay) -> (usize, Vec<u8>) {
    let before = rp.stats.get("blur_shadow").copied().unwrap_or(0);
    let cs = Session::open_control_at("dashboard-control", Some(1), VP, "balanced", Fresh::default(), NOW, rp).expect("the console mounts");
    let mut slot = OverlaySlot::new();
    slot.open(cs.overlay());
    rp.paint(&overlay::compose_over(&base(), &slot));
    (rp.stats.get("blur_shadow").copied().unwrap_or(0) - before, rp.pm.data().to_vec())
}

#[test]
fn the_prewarm_removes_the_first_opens_halo_build() {
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS (the kiosk faces)");
    // arm 1: a cold Replay — the first open after a restart
    let mut cold = Replay::new(load_faces(&fonts));
    let (built_cold, cold_px) = open_and_paint(&mut cold);
    assert!(built_cold >= 1, "non-vacuity: the first open must build the panel's blur layer (got {built_cold})");
    // arm 2: the same open after the idle prewarm
    let mut warmd = Replay::new(load_faces(&fonts));
    warm::prewarm_control_halo(&mut warmd, VP);
    let layers_after_prewarm = warmd.cache_usage().into_iter().find(|(n, _, _, _)| *n == "shadow").map(|(_, b, e, _)| (b, e)).expect("the shadow cache is reported");
    assert_eq!(layers_after_prewarm.1, 1, "the prewarm must leave exactly one layer cached");
    let cached = warmd.stats.get("blur_shadow_cached").copied().unwrap_or(0);
    let (built_warm, warm_px) = open_and_paint(&mut warmd);
    assert_eq!(built_warm, 0, "after the prewarm the open must build NO blur layer (built {built_warm}) — the prewarm key differs from the open's");
    let hits = warmd.stats.get("blur_shadow_cached").copied().unwrap_or(0) - cached;
    assert!(hits >= 1, "the open must take the prewarmed layer from the cache (hits {hits})");
    assert_eq!(cold_px, warm_px, "the prewarm must not change a pixel: {} bytes differ", cold_px.iter().zip(&warm_px).filter(|(a, b)| a != b).count());
    println!("WARMHALO first-open blur builds {} -> {}; resident layer {} bytes in {} entries", built_cold, built_warm, layers_after_prewarm.0, layers_after_prewarm.1);
}
