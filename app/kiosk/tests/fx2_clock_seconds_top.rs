#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX2 — owner ruling D48 (2026-11-27, the dev device): "The seconds should be aligned where all of the
//! numbers are top aligned. Seconds should remain the size they currently are."
//!
//! 1.5.26 sets the seconds with `#ctime sup{vertical-align:super; font-size:min(28px,.36em)}`
//! (`sidebar-weather-messages.css:14`); on the dev device (1920x1080 lite, readable clock face at 700)
//! the native port of that rule painted the seconds' digit ink tops 16-17 px BELOW the `HH:MM`
//! digit tops (pixel-measured: hm ink y=67..125, ss ink y=84..103). D48 changes that on purpose:
//! the seconds' cap top equals the `HH:MM` cap top; size, x and right alignment are unchanged.
//!
//! Asserts, painting the LIVE items the kiosk ticks (`regions::Clock::item` + `sec_item`) at
//! 1920x1080 lite and 1024x600 balanced with the owner's clock typography:
//! (a) the first ink row of the seconds digits == the first ink row of the `HH:MM` digits (±1 px);
//! (b) the seconds glyph size is unchanged (`min(28px, .36em)` of the clock size);
//! (c) the tick damage covers every seconds ink row (else the moved glyphs would leave trails).
use std::path::PathBuf;

use dashgo_kiosk::kiosk::regions;
use dashgo_kiosk::layout::clock_inline::SUFFIX_CAP;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::dash::{Clock, DashScene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

fn built(wh: &str) -> (Scene, f64, f64) {
    let (vw, vh): (f64, f64) = (wh[..4].parse().unwrap(), wh[5..].parse().unwrap());
    let table = StyleTable::load(&fix(&format!("styles_{wh}.json"))).expect("style table");
    let payload: Value = serde_json::from_slice(&std::fs::read(fix("payload/dash.json")).unwrap()).unwrap();
    let fs = FeedScene::load(fix(&format!("scenes/dash_{vw}x{vh}.json")).to_str().expect("path"));
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap");
    let chrome = CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    let mut data = data_from_payload(&payload);
    data.settings.clock_text_size = 1;
    data.settings.clock_text_weight = 700;
    data.settings.clock_text_font = Some("readable".into());
    let seam = DashScene::from_payload(&payload);
    let clock = Clock { date: "WED, NOV 25, 2026".into(), time: "12:34".into(), ss: String::new(), ap: String::new() };
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let mut rp = Replay::new(load_faces(&fonts));
    let sc = build_dashboard(&data, &seam, (vw, vh), &table.profile, &clock, &Zone::load_named("America/Chicago"), &chrome, &table, &mut rp).scene;
    (sc, vw, vh)
}

/// First and last rows with ink brighter than the background inside `[x0, x1)`.
fn ink_rows(rp: &Replay, x0: i32, x1: i32) -> Option<(i32, i32)> {
    let w = rp.pm.width() as i32;
    let h = rp.pm.height() as i32;
    let px = rp.pm.pixels();
    let mut rows = (0..h).filter(|&y| (x0.max(0)..x1.min(w)).any(|x| px[(y * w + x) as usize].red() > 100));
    let first = rows.next()?;
    Some((first, rows.last().unwrap_or(first)))
}

#[test]
fn seconds_digit_tops_level_with_the_minutes_digit_tops() {
    let Ok(fonts) = std::env::var("DASHGO_KIOSK_FONTS") else { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set"); return; };
    for wh in ["1920x1080", "1024x600"] {
        let (sc, vw, vh) = built(wh);
        let k = regions::Clock::detect_scene(&sc).expect("clock");
        // paint ONLY the two live runs on a black frame, so ink rows belong to them alone
        let items = vec![k.item("12:34"), k.sec_item("56")];
        let mut frame = Scene::from_json(&serde_json::json!({ "items": [] }));
        frame.items = items;
        let mut rp = Replay::new(load_faces(&fonts));
        rp.paint(&frame);
        let sup = k.sup_rect();
        let (hm0, hm1) = ink_rows(&rp, k.rect[0] as i32, k.run_x1 as i32).expect("hm ink");
        let (ss0, ss1) = ink_rows(&rp, sup[0] as i32, (sup[0] + sup[2]).ceil() as i32).expect("ss ink");
        println!("{wh}: hm ink {hm0}..{hm1}, ss ink {ss0}..{ss1}");
        // (a) top-aligned digits
        assert!((ss0 - hm0).abs() <= 1, "{wh}: seconds top {ss0} vs minutes top {hm0} (D48 top alignment)");
        // (b) size unchanged: the seconds digit height is the .36em/28px run's, well below the hm's
        let fs2 = SUFFIX_CAP.min(0.36 * k.px);
        let (hm_h, ss_h) = ((hm1 - hm0 + 1) as f32, (ss1 - ss0 + 1) as f32);
        assert!((ss_h / hm_h - fs2 / k.px).abs() < 0.06, "{wh}: seconds ink {ss_h} vs minutes {hm_h} — size ratio must stay {:.3}", fs2 / k.px);
        // (c) the tick damage covers the moved seconds glyphs
        let dmg = k.tick_damage(true, [vw as i32, vh as i32]);
        let covered = dmg.iter().any(|d| d[0] <= sup[0] as i32 && d[1] <= ss0 && d[3] >= ss1 + 1);
        assert!(covered, "{wh}: tick damage {dmg:?} misses seconds ink rows {ss0}..{ss1}");
    }
}
