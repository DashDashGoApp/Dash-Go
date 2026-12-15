#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX75 (Q30) paint gate: a dashboard built with a NULL weather payload shows the `#wxnow`
//! placeholder — not the previous readings and not a NaN-junk block.
//!
//! 1.5.26's `renderWeather` returns at `if(!WX)return;` (`weather-now.js:37`), so a null payload
//! left the last-painted block on screen; a payload without `current` threw at `:38`, before
//! `replaceChildren`, with the same effect. The native port keeps no stale copy (each refresh
//! rebuilds the dashboard from `DashboardData::default()`), so the null case rebuilds `#wxnow`.
//! FX75 gives that block the pre-data placeholder (`app/index.html:44`'s "weather…"), painted
//! through the captured `.meta b` style, and paints no `.big` temperature and no metric tokens.
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::{DashScene, build_dashboard, data_from_payload};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{Value, json};

fn fix(rel: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}

#[test]
fn null_weather_paints_the_placeholder_and_no_temperature() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let z = Zone::load_named("America/Chicago");
    let mut payload: Value = serde_json::from_slice(&std::fs::read(fix("payload/dash.json")).unwrap()).unwrap();
    // The one thing this test changes: the weather document is gone.
    payload["wx"] = Value::Null;
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let fs = FeedScene::load(fix("scenes/dash_1920x1080.json").to_str().expect("utf-8 path"));
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let chrome = dashgo_kiosk::scene_build::keys::CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    let data = data_from_payload(&payload);
    assert!(data.weather.raw.is_null(), "the typed weather document is the null payload");
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let mut rp = Replay::new(load_faces(&fdir));
    let build = build_dashboard(&data, &seam, (1920.0, 1080.0), "lite", &clock, &z, &chrome, &table, &mut rp);

    // `#wxnow`'s subtree: `.meta > b` (the description slot) carries the placeholder run.
    let owners: Vec<&str> = build.scene.items.iter().filter_map(|i| i.owner.as_deref()).collect();
    let wxnow_b: Vec<&&str> = owners.iter().filter(|o| o.contains("#wxnow") && o.contains(">div.meta[2]>b[0]")).collect();
    assert_eq!(wxnow_b.len(), 1, "exactly one placeholder run in the now block: {wxnow_b:?}");
    // No `.big` temperature run and no metric tokens: nothing was invented from a missing payload.
    for bad in [">div.big[1]", "wx-feels-token", "wx-wind-token", "wx-wind-token>span.wx-metric-sep[0]"] {
        assert!(!owners.iter().any(|o| o.contains("#wxnow") && o.contains(bad)), "no {bad} run in the null-weather now block");
    }
    // The unstyled-key list stays empty: the placeholder resolves the captured `.meta b` style.
    assert!(build.missing_style.is_empty(), "missing styles: {:?}", build.missing_style);

    // A populated payload still builds the full now block (the same harness, one control case).
    let mut ok_payload: Value = serde_json::from_slice(&std::fs::read(fix("payload/dash.json")).unwrap()).unwrap();
    ok_payload["wx"] = json!({ "current": { "temperature_2m": 66.6, "apparent_temperature": 64.0,
        "wind_speed_10m": 3.0, "relative_humidity_2m": 40.0, "weather_code": 1 },
        "daily": { "time": ["2026-03-14"], "weather_code": [1], "temperature_2m_max": [70.0], "temperature_2m_min": [50.0] } });
    let data2 = data_from_payload(&ok_payload);
    let seam2 = DashScene::from_payload(&ok_payload);
    let clock2 = seam2.clock(true);
    let build2 = build_dashboard(&data2, &seam2, (1920.0, 1080.0), "lite", &clock2, &z, &chrome, &table, &mut rp);
    let owners2: Vec<&str> = build2.scene.items.iter().filter_map(|i| i.owner.as_deref()).collect();
    assert!(owners2.iter().any(|o| o.contains("#wxnow") && o.contains(">div.big[1]")), "the control build paints the temperature");
    assert!(owners2.iter().filter(|o| o.contains("#wxnow") && o.contains(">div.meta[2]>b[0]")).count() >= 1, "the control build paints its real description");
}
