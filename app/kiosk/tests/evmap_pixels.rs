#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX24 gate — the map the fast path paints is the map the wire delivered, byte for byte. The
//! harness lives in `evmap_support`.
mod evmap_support;

use evmap_support::*;
use dashgo_kiosk::kiosk::actions::Date;
use dashgo_kiosk::scene_build::event_map::MapState;
use serde_json::json;

// ---- (3) the cached pixels ARE the wire pixels ------------------------------------------------

#[test]
fn cached_map_is_byte_identical_to_the_served_tile() {
    let _g = serial();
    let _dir = state_dir("bytes");
    dashgo_kiosk::kiosk::evmap_cache::clear();
    let stub = Stub::start();
    dashgo_kiosk::kiosk::evmap::use_port(Some(stub.port));
    dashgo_kiosk::kiosk::evmap::use_style(&json!({ "mapImageStyle": "standard" }));
    let cold = dashgo_kiosk::kiosk::evmap::fetch(LOC);
    let MapState::Ready(r) = &cold else { panic!("the stub answers a map") };
    let wire = r.img.clone().expect("a decoded tile");
    let warm = dashgo_kiosk::kiosk::evmap_cache::cached(LOC, "standard").expect("the second call is a cache hit");
    let MapState::Ready(w) = &warm else { panic!("the cached state is Ready") };
    let cached = w.img.clone().expect("a decoded tile");
    assert_eq!(wire.data(), cached.data(), "cached pixels are the wire pixels, byte for byte");
    assert_eq!((cached.width(), cached.height()), (520, 220));
    // And the same pixels reach the POPUP: the same builder over the same capture, painted from the
    // wire pixmap and from the cached one, is the same picture inside the panel.
    let sc = capture("dash_1920x1080");
    let tb = table();
    let data = data_on(Date::new(2026, 6, 8));
    let (rect, stage, from_wire) = reference(&sc, &tb, &wire_state(), &data);
    let (rect2, stage2, from_cache) = reference(&sc, &tb, &MapState::Ready(w.clone()), &data);
    assert_eq!((rect, stage), (rect2, stage2));
    assert_eq!(fold(&from_wire, stage), fold(&from_cache, stage), "the cached map paints the wire map");
    assert_eq!(from_wire.data(), from_cache.data(), "byte for byte, the whole frame");
    dashgo_kiosk::kiosk::evmap::use_port(None);
}
