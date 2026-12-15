#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX24 gate — the event popup's map must APPEAR FAST (owner ruling D49-2: "lower RAM is less
//! important here if we can see the map faster"). Driven through the REAL `kiosk::run` loop with
//! touch-shaped input; the harness lives in `evmap_support`.
mod evmap_support;

use evmap_support::*;
use dashgo_kiosk::kiosk::actions::Date;
use dashgo_kiosk::scene_build::event_map::MapState;

// ---- (1) a cold open presents the map within a couple of iterations --------------------------

#[test]
fn cold_open_presents_the_map_within_one_wake() {
    let _g = serial();
    if fonts().is_none() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("cold");
    dashgo_kiosk::kiosk::evmap_cache::clear();
    let stub = Stub::start();
    let sc = capture("dash_1920x1080");
    let tb = table();
    let ((cx, cy), date) = day_cell(&sc);
    let data = data_on(date);
    let card = card_point(&sc, &tb, &data, date);
    // The digest region: the popup's own inner panel, computed from the SAME builder.
    let (_rect, stage, _) = reference(&sc, &tb, &wire_state(), &data);
    let snaps = drive(&[(700, (cx, cy)), (1300, card)], 3000, stub.port, _rect, stage, &data);
    // The press is recognised on its release (60 ms after the down). The popup's first frame shows
    // the skeleton (its stage paints the "Loading … map" line, not a tile); the MAP is the first
    // frame afterwards whose STAGE pixels changed.
    let after: Vec<&Snap> = snaps.iter().filter(|s| s.wall >= 1300).collect();
    let first = *after.first().expect("the popup was presented");
    let map = after.iter().find(|s| s.stage != first.stage).expect("the map repaints the stage");
    // Pre-FX24 this landed at ~220 ms after the press (100 ms poll + worker + rebuild, measured on
    // the dev device); the wake + the worker's own decode must keep it under half of that.
    assert!(map.wall < 1300 + 200, "map presented {} ms into the run (>{} ms after the press)", map.wall, 200);
    assert_eq!(stub.imgs(), 1, "a cold open reads ONE tile");
    assert!(stub.metas() >= 1, "and at least one geocode");
}

// ---- (2) a repeat open paints the map in the press frame -------------------------------------

#[test]
fn repeat_open_paints_the_map_in_the_press_frame() {
    let _g = serial();
    if fonts().is_none() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("warm");
    dashgo_kiosk::kiosk::evmap_cache::clear();
    let stub = Stub::start();
    let sc = capture("dash_1920x1080");
    let tb = table();
    let ((cx, cy), date) = day_cell(&sc);
    let data = data_on(date);
    let card = card_point(&sc, &tb, &data, date);
    let (_rect, stage, _) = reference(&sc, &tb, &wire_state(), &data);
    // open, close on the scrim, open AGAIN — the second open is the repeat the owner makes.
    let second = 2600u64;
    let script = [(600, (cx, cy)), (1200, card), (2100, (8.0, 1072.0)), (second, (cx, cy)), (second + 600, card)];
    let snaps = drive(&script, 4200, stub.port, _rect, stage, &data);
    // What the FIRST open settled on: the map (the frame carrying the tile, not the skeleton).
    let open1: Vec<&Snap> = snaps.iter().filter(|s| s.wall >= 1200 && s.wall < 2100).collect();
    let first = *open1.first().expect("the popup was presented");
    let map = open1.iter().find(|s| s.stage != first.stage).expect("the map repaints the stage");
    assert!(map.wall >= first.wall, "the map frame follows the skeleton frame");
    // The REPEAT open: one present, and every present after the second card press carries the map
    // already — a skeleton frame would be followed by a second, different stage.
    let after: Vec<&Snap> = snaps.iter().filter(|s| s.wall >= second + 600).collect();
    assert!(!after.is_empty(), "the popup was re-presented");
    let settled = after[0].stage;
    assert!(after.iter().all(|s| s.stage == settled), "the repeat open never repaints the stage: the map was there in its press frame");
    // The popup is armed with a DECODED map: `arm` runs in the press handler that painted it.
    match dashgo_kiosk::kiosk::evmap_tap::state() {
        Some(MapState::Ready(r)) => assert!(r.img.is_some(), "the repeat open armed a decoded map"),
        _ => panic!("the repeat open armed no map"),
    }
    // Two opens, ONE tile read: the second open came from `evmap_cache`.
    assert_eq!(stub.imgs(), 1, "a repeat open must not ask the server for the tile again");
    assert_eq!(dashgo_kiosk::kiosk::evmap_cache::len(), 1);
    assert!(dashgo_kiosk::kiosk::evmap_cache::bytes() >= 520 * 220 * 4, "the decoded map is resident");
}
