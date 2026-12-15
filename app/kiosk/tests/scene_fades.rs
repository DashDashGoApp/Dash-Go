//! B12 — scroll-edge fades: mechanism, geometry, stops, and the tier difference, pinned from the
//! 1.5.26 CSS + the live-captured style tables (all data synthetic; payload/tables are the repo's
//! synthetic captures).
//!
//! Mechanisms, verified line-by-line in `app/ui/css/dashboard/` (full line-by-line in the
//! `scene_build/fades.rs` header): the calendar fade is the `#calwrap::after` OVERLAY at BOTH
//! tiers (calendar.css:207-216, 26 px, `linear-gradient(to bottom,rgba(0,0,0,0),var(--bg))` —
//! deliberately not a mask under `WEBKIT_DISABLE_COMPOSITING_MODE=1`); the agenda/`#wx14` fade is
//! a 22 px MASK on the base tier (`sidebar-weather-messages.css:207`, and the base table carries
//! no `::after` row — a mask produces no display-list element) and a 22 px `::after` OVERLAY at
//! lite (`lite-dashboard.css:34-35` drops the `mask-image`, `:38-49` repaints the identical fade
//! as an overlay, per its own comment "the same fade is repainted as an overlay ::after, never
//! composited into the scroller"). So the audit's "fade-off" shorthand for lite means the MASK is
//! off, not the fade: the live lite capture table proves WebKit paints `#agendalist::after` /
//! `#wx14::after`. Native paints all three as compositor fades in `Scene::fades` — the base-tier
//! mask as its pixel-identical overlay-equivalent (valid because the panel under the scroller is
//! the opaque `rgb(10, 10, 13)` the gradient ends at, proven from the tables below) — and never
//! as an item, so no fade can ride a scroll layer (screen-fixedness pixel-tested in
//! `tests/kiosk_scroll.rs`).
use dashgo_kiosk::kiosk::{LiveScene, SceneSource};
use dashgo_kiosk::render::Scene;
use dashgo_kiosk::scene_build::data_from_payload;
use dashgo_kiosk::scene_build::fades::fade_boxes;
use serde_json::Value;

// stops carry the renderer's raw channel values (0-255 + alpha), same form `parse_color` emits.
const BG: [f32; 4] = [10.0, 10.0, 13.0, 1.0]; // `--bg` / panels' `rgb(10, 10, 13)`

fn fix(rel: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}

/// The pinned-instant synthetic dashboard built at `vp` (1920x1080 -> lite table, 1024x600 -> base).
fn built(vp: (u32, u32)) -> Scene {
    let payload: Value = serde_json::from_slice(&std::fs::read(fix("payload/dash.json")).expect("payload")).unwrap();
    // payload pin: [2026, 10, 19, 12, 34, 56] local (America/Chicago, CDT -> UTC-5).
    let days = {
        let mut y = 1970i64;
        let mut d = 0i64;
        while y < 2026 {
            d += if (y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)) { 366 } else { 365 };
            y += 1;
        }
        d + 291 // Jan..Sep full days + Oct 19 -> day-of-year offset for Oct 19
    };
    let epoch_ms = (days * 86_400 + (12 - 5) * 3600 + 34 * 60 + 56) * 1000;
    let mut src = LiveScene::load(vp, &fix(".")).expect("live scene");
    src.build(&data_from_payload(&payload), epoch_ms).0
}

fn find<'a>(fs: &'a [(String, [f32; 4], Vec<[f32; 4]>)], key: &str) -> &'a (String, [f32; 4], Vec<[f32; 4]>) {
    fs.iter().find(|(o, _, _)| o.ends_with(key)).unwrap_or_else(|| panic!("no fade ending {key}: {:?}", fs.iter().map(|f| &f.0).collect::<Vec<_>>()))
}

fn near(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 0.5)
}

#[test]
fn both_tiers_paint_all_three_fades_as_compositor_fades_never_as_items() {
    for vp in [(1920, 1080), (1024, 600)] {
        let sc = built(vp);
        let fs = fade_boxes(&sc);
        assert_eq!(fs.len(), 3, "{vp:?}: expected agenda/wx14/calendar fades, got {:?}", fs.iter().map(|f| &f.0).collect::<Vec<_>>());
        // No fade may sit in the item list: `layers::one` rasters the region items into scroll
        // layers, and anything in there would ride the scroll instead of the screen. At lite this
        // is also the audit's B-1 point: the agenda/wx14 fade is NOT a scroller-composited mask
        // there (lite-dashboard.css:34-35), so the scroll layer must not contain it.
        let in_items = sc.items.iter().filter(|i| i.owner.as_deref().is_some_and(|o| o.ends_with("::after"))).count();
        assert_eq!(in_items, 0, "{vp:?}: a ::after fade was built as an (scrollable) item");
        // Geometry: the cited heights — 22 px agenda/#wx14, 26 px calendar.
        // fade rects are [x, y, w, h] (`edge_fade`): height is the 4th field.
        // D52: the agenda/#wx14 fades are owned by their ELEMENTS now (the Balanced layer masks
        // them; there is no `::after` box on base), so only `#calwrap::after` still names a pseudo.
        let band = |k: &str| find(&fs, k).1[3];
        assert!((band("#agendalist[1]") - 22.0).abs() < 0.01, "{vp:?} agenda fade h {}", band("#agendalist[1]"));
        assert!((band("#wx14[1]") - 22.0).abs() < 0.01, "{vp:?} #wx14 fade h {}", band("#wx14[1]"));
        assert!((band("#calwrap[0]::after") - 26.0).abs() < 0.01, "{vp:?} calendar fade h {}", band("#calwrap[0]::after"));
        // Stops: `transparent -> rgb(10, 10, 13)`. At lite these are the captured `::after`
        // gradient (lite-dashboard.css:46-48 `rgba(0,0,0,0), var(--bg)`); at the base tier they
        // are the mask-equivalence of sidebar-weather-messages.css:207, whose ramp fades the
        // content toward the panel background the mask reveals — the panel's own rgb(10, 10, 13).
        for (o, _, s) in &fs {
            assert!(!s.is_empty(), "{o}: stop list");
            assert!(near(s[0], [0.0, 0.0, 0.0, 0.0]), "{o}: top stop {:?}", s[0]);
            assert!(near(*s.last().unwrap(), BG), "{o}: bottom stop {:?}", s);
        }
    }
}

#[test]
fn the_style_tables_show_the_two_different_mechanisms() {
    // The base (1024x600, profile=balanced) table has NO `::after` row for agenda/#wx14: WebKit's
    // 22 px mask (sidebar-weather-messages.css:207) is applied to the scroller itself, so the
    // display list carries nothing to paint on top. The lite (profile-lite) table DOES carry them:
    // lite-dashboard.css:38-49 replaces the mask with a painted 22 px overlay — proof the fade
    // still exists at lite, only produced differently.
    let base = std::fs::read_to_string(fix("styles_1024x600.json")).expect("base table");
    // OT5-1: the SHIPPED 1920x1080 table is the Balanced capture now; the LITE table is the retained
    // fixture, and it is the one that carries the two `::after` overlays.
    let shipped = std::fs::read_to_string(fix("styles_1920x1080.json")).expect("shipped table");
    let lite = std::fs::read_to_string(fix("styles_1920x1080_lite.json")).expect("lite table");
    for key in ["#agendalist[1]::after", "#wx14[1]::after"] {
        assert!(!base.contains(key), "base table must not carry {key} (the mask paints nothing)");
        assert!(!shipped.contains(key), "the shipped Balanced table must not carry {key}");
        assert!(lite.contains(key), "lite table must carry {key} (lite-dashboard.css:38-49)");
    }
    assert!(base.contains("#calwrap[0]::after") && lite.contains("#calwrap[0]::after"), "both tiers paint #calwrap::after (calendar.css:207-216)");
    // Both gradients end at rgb(10, 10, 13) — the captured lite `bgi` proves it for the overlay;
    // for the base mask, the equivalence needs the panel under the scroller to be that same
    // opaque colour, which the base table's own panel rows prove.
    assert!(lite.contains("linear-gradient(rgba(0, 0, 0, 0), rgb(10, 10, 13))"), "lite overlay gradient stops");
    let v: Value = serde_json::from_str(&base).expect("base json");
    let sigs = v["signatures"].as_object().expect("signatures");
    for e in v["elements"].as_array().expect("elements") {
        let o = e["owner"].as_str().unwrap_or("");
        if o.ends_with("section#agenda[0]") || o.ends_with("section#weather[1]") {
            let bg = sigs[e["sig"].as_str().unwrap_or("")]["bg"].as_str().unwrap_or("?");
            assert!(bg.contains("10, 10, 13") && !bg.contains("rgba"), "{o}: panel background {bg} must be the opaque rgb(10, 10, 13) the mask reveals");
        }
    }
}
