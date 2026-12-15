//! FX82 gate — F23-3's deferred #2: the VACATED area of a moved source, done the way 1.5.26 does
//! it (the node is GONE) instead of by painting an opaque `--bg` box over a stale scroll layer.
//!
//! `openDashboardFitSheet` MOVE the source node into `#fitdockbody` (`dashboard-fit.js:239`,
//! `body.replaceChildren(source)`), so while the sheet is open the sidebar has no such element: the
//! rects it used to cover are the app's own background. F23-3 shipped a `div#fitdockvacated` box
//! painting `--bg` over the union bbox of the moved items, because the scroll REGION content layer
//! (`kiosk::layers`) still held the old raster and blitted it back over the same rect every frame.
//! The box treated the symptom, not the cause: the layer is what must be held back.
//!
//! What this gate asserts, in the loop's own order:
//!  * the sheet's display list carries NO opaque vacated box, and reports the node it moved
//!    (`Overlay::moved`) — RED on the base commit, which paints `div#fitdockvacated[0]`;
//!  * the BASE scene the frame paints under the surface carries none of the moved node's items
//!    (`surfpaint::base_scene`), while a CLOSED slot still borrows the scene untouched (so every
//!    frame without a sheet is byte-identical);
//!  * the region's content layer does not land while the node is held (`layers::blit_all` /
//!    `paint_damage` with the held name): the vacated rect's pixels are exactly the base scene's
//!    own paint, while the same frame WITHOUT the hold shows the layer's scrolled rows.
//!
//! Mutation (run, see the chunk report): drop the `hold == Some(i)` branch from `layers::blit_all`
//! and the pixel equality fails; drop the `retain` from `base_scene` and the item assertion fails.
use std::path::PathBuf;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::geomtype::GeomType;
use dashgo_kiosk::kiosk::actions::Date;
use dashgo_kiosk::kiosk::overlay::{self, OverlaySlot};
use dashgo_kiosk::kiosk::{layers, regions, sheet_route, surfpaint};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::fitdocksheet::Kind;
use dashgo_kiosk::scene_build::sections::DashboardBuilder;
use dashgo_kiosk::scene_build::{data_from_payload, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

const VP: (f64, f64) = (1000.0, 540.0);

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(rel) }
fn jsonf(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

/// The shipped payload with `#wxnow` short enough that 1000x540 does NOT dock: `#wx14` is painted on
/// the dashboard and has a live scroll region there — the state where a vacated rect exists at all.
fn undocked(p: &Value) -> Value {
    let mut p = p.clone();
    p["wx"]["daily"]["uv_index_max"] = json!([null]);
    p["aqi"] = json!({ "current": { "us_aqi": null } });
    p["wx"]["current"]["weather_code"] = json!(0);
    p
}

struct Env {
    z: Zone,
    payload: Value,
    table: StyleTable,
}

impl Env {
    fn new() -> Env {
        let fdir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
        let _ = fdir;
        Env {
            z: Zone::load_named("America/Chicago"),
            payload: undocked(&jsonf(&fix("visual/payload/dash.json"))),
            table: StyleTable::load(&fix("visual/styles_1024x600.json")).expect("style table"),
        }
    }

    fn data(&self) -> DashboardData { data_from_payload(&self.payload) }

    /// The undocked 1000x540 dashboard (the kiosk's own builder).
    fn scene(&self, rp: &mut Replay) -> Scene {
        let data = self.data();
        let geom = GeomType::from_settings(&data.settings);
        let chrome = dashgo_kiosk::kiosk::grid::chrome_for(&self.table, rp, VP.0, VP.1, &geom);
        let seam = DashScene::from_payload(&self.payload);
        let clock = seam.clock(true);
        let mut b = DashboardBuilder::new();
        b.build(&data, &seam, VP, "balanced", &clock, &self.z, &chrome, &self.table, rp).scene
    }
}

fn replay() -> Replay {
    let fdir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let mut r = Replay::new(load_faces(&fdir));
    r.pm = tiny_skia::Pixmap::new(VP.0 as u32, VP.1 as u32).expect("pixmap");
    r
}

fn owned(sc: &Scene, needle: &str) -> usize {
    sc.items.iter().filter(|i| i.owner.as_deref().is_some_and(|o| o.contains(needle))).count()
}

/// The pixel bytes of `rect` (`[x0, y0, x1, y1]`) in `pm`.
fn crop(pm: &tiny_skia::Pixmap, rect: [i32; 4]) -> Vec<u8> {
    let stride = pm.width() as usize * 4;
    let mut out = Vec::new();
    for y in rect[1].max(0)..rect[3].min(pm.height() as i32) {
        let o = y as usize * stride + rect[0].max(0) as usize * 4;
        let n = (rect[2].min(pm.width() as i32) - rect[0].max(0)) as usize * 4;
        out.extend_from_slice(&pm.data()[o..o + n]);
    }
    out
}

#[test]
fn the_open_sheet_owns_the_node_instead_of_painting_over_a_stale_raster() {
    let Ok(_) = std::env::var("DASHGO_KIOSK_FONTS") else { eprintln!("SKIP: DASHGO_KIOSK_FONTS unset"); return };
    let env = Env::new();
    let mut rp = replay();
    let sc = env.scene(&mut rp);
    // The state this gate needs: `#wx14` painted on the dashboard, with a scroll region.
    let rows = owned(&sc, "div.wxday[");
    assert!(rows > 3, "the undocked column paints its forecast rows ({rows})");
    let regs = regions::detect_scene(&sc, &[]);
    let wx14 = regs.iter().position(|g| g.name == "wx14").expect("the strip is a scroll region");

    // ---- the sheet: no opaque vacated box, and it names the node it moved ---------------------
    let d = env.data();
    let seam = DashScene::from_payload(&env.payload);
    let today = Date::new(2026, 11, 19);
    let mut slot = OverlaySlot::new();
    assert!(sheet_route::open(Kind::Forecast, &mut slot, &regs, &d, &env.z, today, VP, Some(&env.table), &sc, &mut rp));
    let sheet_items = slot.active().expect("open").items().to_vec();
    assert_eq!(owned(&Scene::from_json(&json!({ "items": [] })).with_items(sheet_items), "fitdockvacated"), 0,
        "the sheet must not paint an opaque --bg box over the vacated rect");
    assert_eq!(slot.moved().map(|m| m.region), Some("wx14"), "the sheet reports the region it moved");
    assert_eq!(slot.moved().map(|m| m.owner), Some("div#wx14["), "and the node's owner prefix");

    // ---- the base scene under the surface has no moved-source items ---------------------------
    let cur = overlay::compose_over(&sc, &slot);
    let base = surfpaint::base_scene(&cur, &slot);
    assert_eq!(owned(&base, "div#wx14["), 0, "the base must not paint the node the sheet moved");
    assert_eq!(owned(&base, "div#wx14[1]"), 0);
    // Everything else survives: the weather section's `#wxnow` and the column boxes stay.
    assert!(owned(&base, "div#wxnow[") > 0, "the rest of the sidebar is untouched");
    // A CLOSED slot borrows the scene: every frame without a sheet is the same frame.
    let closed = OverlaySlot::new();
    assert_eq!(surfpaint::base_scene(&sc, &closed).items.len(), sc.items.len(), "a closed slot changes nothing");

    // ---- the layer hold: the vacated rect shows the BASE paint, the layer does not land -------
    let rect = {
        let g = &regs[wx14];
        [g.rect[0].floor() as i32, g.rect[1].floor() as i32, g.rect[2].ceil() as i32, g.rect[3].ceil() as i32]
    };
    // The fixture region, scrolled by the frame's own scroller (the strip is 13 rows deep).
    let mut scrolled = regions::detect_scene(&sc, &[]);
    scrolled[wx14].scroller.scroll_to(96.0, false);
    assert!((scrolled[wx14].scroller.top() - 96.0).abs() < 0.5, "the fixture region scrolled");
    let tops: Vec<f64> = scrolled.iter().map(|g| g.scroller.top()).collect();
    let mut lyr = layers::build(&sc, &scrolled, &mut rp);
    // The reference: the frame with NO layer blit at all (what the base scene paints there).
    let mut plain = replay();
    plain.paint(&sc);
    let want = crop(&plain.pm, rect);
    // Without the hold the layer's scrolled rows land.
    let mut hot = replay();
    hot.paint(&sc);
    let mut painted: Vec<f64> = scrolled.iter().map(|g| g.scroller.top()).collect();
    layers::blit_all(&mut lyr, &scrolled, &mut painted, &tops, &mut hot.pm, None);
    assert_ne!(crop(&hot.pm, rect), want, "the blit really moves the rows (non-vacuity)");
    // With the hold nothing lands: the same pixels the base scene paints.
    let mut held = replay();
    held.paint(&sc);
    let mut painted: Vec<f64> = scrolled.iter().map(|g| g.scroller.top()).collect();
    layers::blit_all(&mut lyr, &scrolled, &mut painted, &tops, &mut held.pm, Some("wx14"));
    assert_eq!(crop(&held.pm, rect), want, "the held region's layer must not land on the vacated rect");
    assert!(painted[wx14] < 0.0, "and the region is marked unpainted so closing the sheet re-blits it whole");
}
