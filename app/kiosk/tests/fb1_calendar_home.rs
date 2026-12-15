#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FB1-B — the current week's row top must land FLUSH with the top of the calendar scroll port
//! on all three entry points into "go to this week": boot (grid-rows.js:150-167 first build),
//! the `#snapback` TODAY button (`settings-idle-scroll.js:241` → `scrollTo(home)`) and the idle
//! auto-return (`:130-139`). Owner report: "a bit of the previous week's row shows at the top of
//! the calendar … the current week row's top line should be flush with the top".
//!
//! 1.5.26's home is `#currentweek.offsetTop` — the row's BORDER-box top in `#calscroll` content
//! coordinates (boot.js:134, calendar-grid-rows.js:149-163), i.e. exactly the offset that puts
//! the row's top edge at the port's top edge. Native derived it as
//! `bbox(today row) - bbox(first row)` from `Item::bbox`, which is the box rect grown by the 1 px
//! AA margin and then CLIPPED to the port: the first row loses that margin at the port top while
//! the today row keeps it, so home came out exactly 1 px short at 1920x1080 (weeksAbove 2) and the
//! previous week's bottom border stayed visible as a 1 px line.
//!
//! Owner calendar settings: `firstDayOfWeek 0`, `showIsoWeekNumbers true`, `weeksAbove 2`,
//! `weeksBelow 10`; both viewports.
use std::path::PathBuf;

use dashgo_kiosk::data::idletype::IdleType;
use dashgo_kiosk::data::model::Settings;
use dashgo_kiosk::kiosk::{actions, idle_return::IdleReturn, regions, snapback};
use dashgo_kiosk::layout::calendar::cal_wx_geom::FaceAt;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{box_items, build_dashboard, data_from_payload, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap() }

fn build(wh: &str) -> Option<(Scene, Vec<regions::Region>, f64)> {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS not set");
        return None;
    }
    let (vw, vh): (f64, f64) = (wh[..4].parse().unwrap(), wh[5..].parse().unwrap());
    let table = StyleTable::load(&fix(&format!("styles_{wh}.json"))).expect("style table");
    let payload = json(&fix("payload/dash.json"));
    let fs = FeedScene::load(fix(&format!("scenes/dash_{vw}x{vh}.json")).to_str().expect("path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap");
    let chrome = CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    let z = Zone::load_named("America/Chicago");
    let mut data = data_from_payload(&payload);
    // the owner's calendar settings
    data.settings.first_day_of_week = 0;
    data.settings.show_iso_week_numbers = true;
    data.settings.weeks_above = 2;
    data.settings.weeks_below = 10;
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("fonts");
    let mut rp = Replay::new(load_faces(&fonts));
    let sc = build_dashboard(&data, &seam, (vw, vh), &table.profile, &clock, &z, &chrome, &table, &mut rp).scene;
    let regs = regions::detect_scene(&sc, &[]);
    let port_top = regs.iter().find(|g| g.name == "calendar").expect("calendar region").rect[1] as f64;
    let _ = FaceAt { adv: 0.0, ascent: 0.0, descent: 0.0, line_gap: 0.0 };
    Some((sc, regs, port_top))
}

/// The current week row's own layout top in content coordinates: the `.weekrow#currentweek` box
/// rect minus the calendar port's top (what `#currentweek.offsetTop` is in 1.5.26).
fn exact_home(sc: &Scene, port_top: f64) -> (f64, f64) {
    let rows: Vec<(String, [f32; 4])> = box_items(sc).into_iter()
        .filter(|(o, _)| o.rsplit('>').next().is_some_and(|s| s.starts_with("div.weekrow")))
        .collect();
    let cur = rows.iter().find(|(o, _)| o.contains("#currentweek")).expect("currentweek row").1;
    let first = rows.iter().map(|(_, r)| r[1]).fold(f32::MAX, f32::min);
    ((cur[1] as f64 - port_top), (first as f64 - port_top))
}

fn not_short(wh: &str, what: &str, top: f64, exact: f64) {
    assert!((top - exact).abs() <= 0.5, "{wh} {what}: scroll top {top:.2} vs current-week row top {exact:.2}");
    assert!(top >= exact - 0.01, "{wh} {what}: stopped {:.2}px SHORT — the previous week's row shows", exact - top);
}

#[test]
fn boot_today_and_idle_return_land_the_current_week_flush() {
    for wh in ["1920x1080", "1024x600"] {
        let Some((sc, mut regs, port_top)) = build(wh) else { return };
        let (exact, first) = exact_home(&sc, port_top);
        assert_eq!(first, 0.0, "{wh}: row 0 is the content origin (weeksAbove 2 rows paint above)");
        assert!(exact > 0.0, "{wh}: non-vacuity — the current week is not row 0");
        assert_eq!(actions::calendar_home_top(&sc), exact, "{wh}: home is #currentweek's top");

        // (1) boot: the first build opens the grid at the current week (grid-rows.js:150-167)
        snapback::restore_home(&mut regs, &sc, None);
        let cal = |r: &[regions::Region]| r.iter().find(|g| g.name == "calendar").unwrap().scroller.top();
        not_short(wh, "boot", cal(&regs), exact);
        assert!(!snapback::away(&sc, &regs), "{wh}: boot is at home (no snapback button)");

        // (2) TODAY: scroll away, then the button's target + its scroll
        let g = regs.iter_mut().find(|g| g.name == "calendar").unwrap();
        g.scroller.scroll_to(exact + 300.0, false);
        assert!(snapback::away(&sc, &regs), "{wh}: 300 px away shows the button");
        let home = actions::calendar_home_top(&sc);
        let g = regs.iter_mut().find(|g| g.name == "calendar").unwrap();
        g.scroller.scroll_to(home, true); // `scrollTo({top: home, behavior:"smooth"})`
        for t in (0..=600).step_by(16) { g.scroller.step(t); }
        not_short(wh, "TODAY", cal(&regs), exact);
        assert!(!snapback::away(&sc, &regs), "{wh}: TODAY lands at home");

        // (3) idle return: the lane exists at home, the user scrolls away (the pump's scroll
        // event arms it), then the idle deadline fires and the tween lands at home
        let mut idle = IdleReturn::new(&sc, &regs);
        let g = regs.iter_mut().find(|g| g.name == "calendar").unwrap();
        g.scroller.scroll_to(exact + 300.0, false);
        let cfg = IdleType::from_settings(&Settings::default());
        let mut now = 0u64;
        idle.pump(now, &sc, &mut regs, &cfg);
        for _ in 0..240 {
            now += 500;
            idle.pump(now, &sc, &mut regs, &cfg);
            for t in (0..=200).step_by(16) {
                if let Some(g) = regs.iter_mut().find(|g| g.name == "calendar") { g.scroller.step(now + t); }
            }
        }
        not_short(wh, "idle", cal(&regs), exact);
    }
}
