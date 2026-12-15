#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F2b — the compliment lane's geometry against the V3 capture. The lane is `display:flex`
//! with the launcher `position:absolute`, `#sun`'s moon slot and then `#comptext`
//! (`sidebar-weather-messages.css:78-148,186-203`). The icon art is not painted (T5), but the
//! moon slot must still be RESERVED: without it the message column collapses onto the moon.
use std::path::PathBuf;

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{build_dashboard, chrome, data_from_payload, DashScene, keys::CalChrome};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::feed_calendar::port_rect;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

fn cap_box(cap: &Value, suffix: &str) -> [f64; 4] {
    for it in cap["items"].as_array().into_iter().flatten() {
        if it["k"].as_str() != Some("b") { continue; }
        let Some(o) = it["owner"].as_str() else { continue };
        if !o.ends_with(suffix) { continue; }
        let r: Vec<f64> = it["r"].as_array().expect("r").iter().map(|x| x.as_f64().unwrap()).collect();
        return [r[0], r[1], r[2], r[3]];
    }
    panic!("capture has no box {suffix}");
}

fn built_box(sc: &Scene, suffix: &str) -> [f64; 4] {
    for (o, r) in dashgo_kiosk::scene_build::box_items(sc) {
        if o.ends_with(suffix) {
            return [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64];
        }
    }
    panic!("built scene has no box {suffix}");
}

fn close(a: [f64; 4], b: [f64; 4], what: &str, vp: &str) {
    for i in 0..4 {
        assert!((a[i] - b[i]).abs() <= 1.0, "{vp}: {what}[{i}] built {:.2} vs capture {:.2} (built {a:?} cap {b:?})", a[i], b[i]);
    }
}

#[test]
fn the_lane_launcher_and_reserved_moon_slot_match_the_capture() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let z = Zone::load_named("America/Chicago");
    let payload = json(&fix("payload/dash.json"));
    for (file, vw, vh, profile, table) in [
        ("scenes/dash_1920x1080.json", 1920u32, 1080u32, "lite", "styles_1920x1080.json"),
        ("scenes/dash_1024x600.json", 1024, 600, "balanced", "styles_1024x600.json"),
    ] {
        let cap = json(&fix(file));
        let style = StyleTable::load(&fix(table)).expect("S2 style table");
        let fs = FeedScene::load(fix(file).to_str().expect("utf-8 path"));
        let app_path = fs.app();
        let port = port_rect(&fs, &app_path);
        let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
        let chrome_seam = CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
        let data = data_from_payload(&payload);
        let seam = DashScene::from_payload(&payload);
        let clock = seam.clock(true);
        let mut rp = Replay::new(load_faces(&fdir));
        let build = build_dashboard(&data, &seam, (vw as f64, vh as f64), profile, &clock, &z, &chrome_seam, &style, &mut rp);
        let vp = format!("{profile} {vw}x{vh}");

        let lane_sfx = "section.has-app-launcher#compliment[1]";
        let btn_sfx = "button.cb-launch#cblaunch[0]";
        let lane = built_box(&build.scene, lane_sfx);
        close(lane, cap_box(&cap, lane_sfx), "lane", &vp);
        close(built_box(&build.scene, btn_sfx), cap_box(&cap, btn_sfx), "cblaunch", &vp);

        // The moon slot is RESERVED at the capture's box even though no icon item is painted.
        let moon = chrome::sun_box([lane[0], lane[1], lane[2], lane[3]]);
        let cap_moon = {
            let mut got = None;
            for it in cap["items"].as_array().into_iter().flatten() {
                if it["k"].as_str() == Some("s") && it["owner"].as_str().is_some_and(|o| o.contains("span.moon[0]>svg[0]")) {
                    let r: Vec<f64> = it["r"].as_array().expect("r").iter().map(|x| x.as_f64().unwrap()).collect();
                    got = Some([r[0], r[1], r[2], r[3]]);
                }
            }
            got.expect("captured moon box")
        };
        close(moon, cap_moon, "reserved moon", &vp);

        // And the message text starts AFTER the slot: right of the moon plus its gap, never on it.
        let tier = dashgo_kiosk::visual::feed_calendar::sb_fit(vw as f64, vh as f64);
        let text = dashgo_kiosk::kiosk::msglane::Lane::detect_scene(&build.scene, &tier)
            .unwrap_or_else(|| panic!("{vp}: the lane text is built"));
        let (col, right) = (text.rect[0] as f64, text.rect[2] as f64);
        assert!(col >= lane[0] + chrome::TEXT_X, "{vp}: text column x {col} must start at the reserved slot ({}), not on the moon", lane[0] + chrome::TEXT_X);
        assert!(right <= lane[0] + lane[2] - 36.0 + 0.5, "{vp}: lane text stays inside the right padding: right {right} lane {lane:?}");
    }
}
