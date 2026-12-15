#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! Q57 — a screen-pinned fade that crosses an open surface's body port can never be carried.
//!
//! The report was: `layers::paint_damage` hands `paint_fades` the PRESENT set, which `overpaint::
//! present_set` has just padded with the carried texture-shift windows (`keep`); a fade whose box
//! crossed the popup body would then be re-composited over pixels a row move had already carried —
//! a double composite — and the fix would be to hand that pass the PAINT set instead.
//!
//! The mechanism cannot happen: `popscroll::shift_plan` takes the frame's pinned overlays
//! (`overpaint::pinned_rects`: `Scene::fades` + `#snapback`) and turns EVERY row band they cover
//! into damage, so the carried windows are the gaps BETWEEN the pinned bands. `keep` and a pinned
//! box are therefore disjoint by construction, and the rect list handed to `paint_fades` — present
//! or paint — selects the same fades. This test holds that invariant on the surface where the
//! hazard was reported: the weather popup's `Show hourly` body, whose port the dashboard's
//! `#calwrap::after` fade actually crosses (non-vacuity), through a run of integer steps.
//!
//! If a future change lets a carried window reach a fade, the first step here fails: the fade would
//! be painted a second time over pixels that already hold its composite.
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::overlay::{self, OverlaySlot};
use dashgo_kiosk::kiosk::{layers, regions, wxpop};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;

const VP: (u32, u32) = (1920, 1080);

fn root() -> std::path::PathBuf { std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")) }
fn vis(rel: &str) -> std::path::PathBuf { root().join("fixtures/visual").join(rel) }
fn json(p: &std::path::PathBuf) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}
fn int(r: [f32; 4]) -> [i32; 4] { [r[0].floor() as i32, r[1].floor() as i32, r[2].ceil() as i32, r[3].ceil() as i32] }
fn chrome_for(capture: &str) -> CalChrome {
    let fs = FeedScene::load(vis(capture).to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] }
}
/// One forecast day with 24 synthetic hourly rows — the expanded `Show hourly` list.
fn wx_data(hours: usize) -> DashboardData {
    let time: Vec<String> = (0..hours).map(|h| format!("2026-11-25T{:02}:00", h % 24)).collect();
    let mut w = serde_json::Map::new();
    w.insert("time".into(), serde_json::json!(["2026-11-25"]));
    w.insert("weather_code".into(), serde_json::json!([61]));
    w.insert("temperature_2m_max".into(), serde_json::json!([44.6]));
    w.insert("temperature_2m_min".into(), serde_json::json!([31.2]));
    w.insert("apparent_temperature_max".into(), serde_json::json!([38.0]));
    w.insert("precipitation_probability_max".into(), serde_json::json!([60.0]));
    w.insert("precipitation_sum".into(), serde_json::json!([3.0]));
    w.insert("wind_speed_10m_max".into(), serde_json::json!([12.4]));
    w.insert("uv_index_max".into(), serde_json::json!([4.0]));
    w.insert("sunrise".into(), serde_json::json!(["2026-11-25T06:52"]));
    w.insert("sunset".into(), serde_json::json!(["2026-11-25T16:31"]));
    let mut d = DashboardData::default();
    d.settings.raw = serde_json::json!({ "timezone": "America/Chicago" });
    d.weather.raw = serde_json::json!({
        "daily": w,
        "hourly": {
            "time": time,
            "weather_code": vec![61; hours],
            "temperature_2m": (0..hours).map(|h| 40.0 + (h % 9) as f64).collect::<Vec<f64>>(),
            "precipitation_probability": vec![35.0; hours],
        },
    });
    d
}

fn intersect(a: [i32; 4], b: [i32; 4]) -> bool { a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3] }
fn clip(a: [i32; 4], b: [i32; 4]) -> Option<[i32; 4]> {
    let r = [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])];
    (r[2] > r[0] && r[3] > r[1]).then_some(r)
}
fn area(rs: &[[i32; 4]]) -> i64 { rs.iter().map(|r| (r[2] - r[0]) as i64 * (r[3] - r[1]) as i64).sum() }

#[test]
fn a_fade_crossing_the_popup_body_is_never_carried() {
    let Some(fonts) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        println!("q57: no DASHGO_KIOSK_FONTS, skipped");
        return;
    };
    let z = Zone::load_named("America/Chicago");
    let payload = json(&vis("payload/dash.json"));
    let data = dashgo_kiosk::scene_build::data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let table = StyleTable::load(&vis("styles_1920x1080.json")).expect("S2 style table");
    let chrome = chrome_for("scenes/dash_1920x1080.json");
    let mut rp = Replay::new(load_faces(&fonts));
    let scene = build_dashboard(&data, &seam, (VP.0 as f64, VP.1 as f64), "lite", &clock, &z, &chrome, &table, &mut rp).scene;
    let regs = regions::detect_scene(&scene, &[]);
    let lyr = layers::build(&scene, &regs, &mut rp);
    let mut slot = OverlaySlot::new();
    assert!(wxpop::open(&mut slot, &wx_data(24), 0, &z, Some(&table), &scene, &mut rp), "the weather popup opens");
    let tog = dashgo_kiosk::scene_build::box_items(&scene.with_items(slot.active().unwrap().painted()))
        .into_iter().find(|(o, _)| o.ends_with("button.wxhourtoggle[0]")).map(|(_, r)| r).expect("the disclosure paints");
    assert!(overlay::on_tap(&mut slot, (tog[0] + tog[2] / 2.0) as f64, (tog[1] + tog[3] / 2.0) as f64), "the disclosure takes the tap");
    let bb = slot.active().and_then(|o| o.scroll()).expect("body port").body;
    let body = int([bb[0], bb[1], bb[0] + bb[2], bb[1] + bb[3]]);

    // The pinned overlays (fades + #snapback) of the composed frame, and the ones this port crosses.
    let pinned = overlay::pinned_rects(&scene);
    let crossing: Vec<[i32; 4]> = pinned.iter().copied().filter(|p| intersect(*p, body)).collect();
    assert!(!crossing.is_empty(), "vacuity: no pinned overlay crosses the body port {body:?} (pinned {pinned:?}) — this test proves nothing");

    // A run of integer steps, each decided exactly as `frame_step` decides it.
    // The frame must first BE a paint of this build at this offset (the shift's precondition).
    {
        let c = overlay::compose_over(&overlay::compose(&scene, &regs, None, "", "", "", &[], None), &slot);
        rp.paint(&c);
        if let Some(o) = slot.active() {
            if let Some(sb) = o.scroll() { o.paint_rec().note(o.items(), sb.offset); }
        }
    }
    let mut fired = 0;
    let mut carried_rows = 0i64;
    for d in [24.0f32, 24.0, -24.0, 24.0, -24.0, 48.0] {
        if !slot.scroll_by(d) {
            continue;
        }
        rp.shift = None;
        let Some(damage) = overlay::shift_step(&mut rp, &slot, &pinned) else { continue };
        fired += 1;
        let (keep, dmg) = rp.shift.clone().expect("a step that returned damage armed the shift");
        assert!(keep.is_empty() || damage == dmg);
        for k in &keep {
            carried_rows += (k[3] - k[1]) as i64;
            for p in &crossing {
                assert!(!intersect(*k, *p), "step {d:+.0}: the carried window {k:?} covers the pinned overlay {p:?}; \
                    a present-only fade rect would composite it a second time");
            }
        }
        // Non-vacuity the other way: the crossing overlays are in the DAMAGE, i.e. repainted from the
        // composed scene (once) rather than carried.
        for p in &crossing {
            let Some(c) = clip(*p, body) else { continue };
            let cov: Vec<[i32; 4]> = dmg.iter().filter_map(|r| clip(*r, c)).collect();
            assert_eq!(area(&cov), area(&[c]), "step {d:+.0}: the pinned band {c:?} is not fully damage — it is partly carried");
        }
    }
    assert!(fired >= 4, "the shift fired on only {fired} steps; the invariant was not exercised");
    assert!(carried_rows > 0, "no rows were carried at all, so the disjointness check is vacuous");
    println!("q57: {fired} steps, {} pinned overlays crossing the port, {carried_rows} carried rows, none covering a fade",
        crossing.len());
}
