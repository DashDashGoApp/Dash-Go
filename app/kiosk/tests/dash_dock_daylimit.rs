//! FX82 gate — F23-2's deferred `dashboardFitWeatherDayLimit`: the docked `#wx14` is a 3-DAY
//! PREVIEW, and the native pass must build it from the capped rows (F23-3's sheet then re-renders
//! the FULL window, `fitdocksheet_body`, which is why the limit is `0` while the sheet is open).
//!
//! 1.5.26: `renderWeather` asks `dashboardFitWeatherDayLimit()` (`weather-now.js:65`, `:62-66`) and
//! takes `n = Math.min(configuredDays, times.length, limit)` rows; the answer is
//! `dashboardFitState`'s `#app.fit-dock-weather` (`dashboard-fit.js:211-224`), i.e. the RESOLVED
//! class — which the native builder only knows after its geometry pass, one render later.
//!
//! Three things are gated:
//!  * the RULE (`Classes::weather_day_limit` == the replay-gated
//!    `DockController::weather_day_limit`) at the states the captures pin;
//!  * the WIRING: a 1000x540 pass (dense, `fit-dock-weather`) caps the tree exactly once
//!    (`sections_wx::limits()`), while a 1920x1080 pass never does — the owner viewport is
//!    byte-identical, no rows are dropped there at all;
//!  * the CAPPED TREE is the tree `render_weather` builds at that limit, row for row — including
//!    `_weatherIndexByDay`, which the row taps read (`weather-now.js:30-34`).
//!
//! RED on the base commit (the wiring did not exist: `limits()` stays 0 across the 1000x540 pass);
//! mutation: drop the `limit_strip` call from `sections_dock::resolve` and the wiring assertion
//! fails, or cap at `n + 1` and the tree-equivalence assertion fails.
use std::path::PathBuf;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::geomtype::GeomType;
use dashgo_kiosk::layout::fit_dock::FitState;
use dashgo_kiosk::layout::sidebar_geom::Classes;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::sections::DashboardBuilder;
use dashgo_kiosk::scene_build::{data_from_payload, geowx, sections_wx, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(rel) }
fn jsonf(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

/// `dashboardFitWeatherDayLimit`'s rule, from the three captured class states (`dash_grid_*`): the
/// docked weather state previews 3 days, every other state the whole window, and Lite / an open
/// sheet always the whole window (`dashboard-fit.js:212`).
#[test]
fn the_day_limit_follows_the_resolved_classes() {
    let cases = [
        (Classes { dock_weather: false, dock_sidebar: false, stack: false }, 0),
        (Classes { dock_weather: true, dock_sidebar: false, stack: false }, 3),
        (Classes { dock_weather: true, dock_sidebar: true, stack: false }, 3),
        (Classes { dock_weather: true, dock_sidebar: true, stack: true }, 3),
    ];
    for (c, want) in cases {
        assert_eq!(c.weather_day_limit(false), want, "{c:?}");
        assert_eq!(c.weather_day_limit(true), 0, "{c:?}: the sheet re-renders the full window");
    }
    // D52: the Lite `dashboardFitLiteProfile()` half of `:212` is gone (one tier), so the only other
    // input is the sheet — pinned above by the `true` arm.
    // ... and the replay-gated controller answers identically (one rule, two readers).
    let ctl = dashgo_kiosk::layout::fit_dock::DockController::new(&["fit-dock-weather".into()]);
    assert_eq!(ctl.weather_day_limit(false), 3);
    assert_eq!(ctl.weather_day_limit(true), 0);
    let none = dashgo_kiosk::layout::fit_dock::DockController::new(&[]);
    assert_eq!(none.weather_day_limit(false), 0);
    // The captured 1000x540 dock-weather state resolves to `100`, whose limit is the preview.
    let dense = FitState { tier: "dense".into(), dock_weather: true, dock_sidebar: false, stack: false, calendar_too_narrow: false, weather_too_short: true, agenda_too_short: false, sidebar_too_short: false };
    assert_eq!(Classes::from_state(&dense).weather_day_limit(false), 3, "the capture's `bal-natural` state");
}

struct Env {
    z: Zone,
    payload: Value,
    table: StyleTable,
    rp: Replay,
}

impl Env {
    fn new() -> Env {
        let fdir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
        let payload = jsonf(&fix("visual/payload/dash.json"));
        Env {
            z: Zone::load_named("America/Chicago"),
            table: StyleTable::load(&fix("visual/styles_1024x600.json")).expect("style table"),
            rp: Replay::new(load_faces(&fdir)),
            payload,
        }
    }

    /// One whole-dashboard build at `vp` (the kiosk's own `DashboardBuilder`, which is where the
    /// dock classes are resolved); returns how many times the pass capped the strip.
    fn build_caps(&mut self, vw: f64, vh: f64) -> u64 {
        let data: DashboardData = data_from_payload(&self.payload);
        let geom = GeomType::from_settings(&data.settings);
        let chrome = dashgo_kiosk::kiosk::grid::chrome_for(&self.table, &mut self.rp, vw, vh, &geom);
        let seam = DashScene::from_payload(&self.payload);
        let clock = seam.clock(true);
        let before = sections_wx::limits();
        let mut b = DashboardBuilder::new();
        let out = b.build(&data, &seam, (vw, vh), "balanced", &clock, &self.z, &chrome, &self.table, &mut self.rp);
        // Non-vacuity: the cap applied exactly in the docked state (`dock_weather` alone decides
        // `weather_day_limit` — D52 removed the Lite arm).
        let docked = out.fit.dock_weather;
        let caps = sections_wx::limits() - before;
        assert_eq!(caps > 0, docked, "{vw}x{vh}: the cap must apply exactly in the docked state");
        caps
    }
}

/// The `SideIn` the section pass builds (for the row-count / tree comparisons).
fn side_in<'a>(data: &'a DashboardData, clock: &'a dashgo_kiosk::scene_build::Clock, events: &'a [Value], day: &'a str) -> dashgo_kiosk::scene_build::sidebar::SideIn<'a> {
    dashgo_kiosk::scene_build::sidebar::SideIn {
        pinned_day: day,
        events,
        wx: &data.weather.raw,
        aqi: &data.aqi.raw,
        clock,
        ct: dashgo_kiosk::data::typography::ClockType::from_settings(&data.settings),
        wt: dashgo_kiosk::data::typography::WxType::from_settings(&data.settings),
        cal: dashgo_kiosk::data::caltype::CalType::from_settings(&data.settings),
        geom: GeomType::from_settings(&data.settings),
        icon_style: dashgo_kiosk::scene_build::icons::Style::parse(data.settings.weather_icon_style()),
        show_uv: data.settings.show_uv,
        show_aqi: data.settings.show_aqi,
        profile: &data.settings.profile,
    }
}

#[test]
fn the_docked_pass_caps_the_strip_and_the_owner_viewport_does_not() {
    let Ok(_) = std::env::var("DASHGO_KIOSK_FONTS") else { eprintln!("SKIP: DASHGO_KIOSK_FONTS unset"); return };
    let mut env = Env::new();
    // The dense dock-weather state at 1000x540: one cap.
    assert_eq!(env.build_caps(1000.0, 540.0), 1, "the docked 1000x540 pass caps #wx14 at the 3-day preview");
    // The owner viewport (1920x1080, base tier) never docks: no row may be dropped — the frame is
    // byte-identical by construction.
    assert_eq!(env.build_caps(1920.0, 1080.0), 0, "1920x1080 has no dock class: the full window");
    // A 800x480 min-tier pass stacks (dock-weather is always on there): one cap.
    assert_eq!(env.build_caps(800.0, 480.0), 1, "the stacked 800x480 pass caps too");
}

#[test]
fn the_capped_tree_is_the_tree_the_renderer_builds_at_that_limit() {
    let Ok(_) = std::env::var("DASHGO_KIOSK_FONTS") else { eprintln!("SKIP: DASHGO_KIOSK_FONTS unset"); return };
    let mut env = Env::new();
    let data: DashboardData = data_from_payload(&env.payload);
    let seam = DashScene::from_payload(&env.payload);
    let clock = seam.clock(true);
    let day = seam.pinned_day();
    let events: Vec<Value> = env.payload["events"].as_array().cloned().unwrap_or_default();
    let inp = side_in(&data, &clock, &events, &day);
    // The renderer's own answer at `limit: 3` (`weather-now.js:62-66`).
    let mut doc = sections_wx::wxin(&inp);
    doc["limit"] = json!(3);
    let want = dashgo_kiosk::layout::weather_now::render_weather(&doc, &day);
    // The pass's answer: the FULL tree (what `weathered` renders), capped afterwards.
    let mut got = sections_wx::weathered(&inp);
    let full_rows = got["strip"]["kids"].as_array().map_or(0, Vec::len);
    assert!(full_rows > 3, "the fixture carries more than the preview ({full_rows} rows)");
    sections_wx::limit_strip(&mut got, 3);
    assert_eq!(got["strip"], want["strip"], "the capped strip (rows + _weatherIndexByDay) must equal the renderer's");
    assert_eq!(got["now"], want["now"], "the #wxnow subtree never follows the day limit");
    // The rows the column measures are the capped ones, and the preview is exactly three days.
    let wx = geowx::wx_boxes(1000.0, 540.0, &inp, &got, &mut env.rp);
    assert_eq!(wx.rows.len(), 3, "the docked column measures three forecast rows");
    // ... and the same tree at the sheet's `limit: 0` keeps the whole window (F23-3's full list).
    let mut full = sections_wx::weathered(&inp);
    sections_wx::limit_strip(&mut full, 0);
    assert_eq!(full["strip"]["kids"].as_array().map_or(0, Vec::len), full_rows, "0 = no cap");
    let rows = wx14_rows_for(&mut env.rp, &inp, &full);
    assert!(rows >= 16, "the sheet's list is the whole payload window ({rows} rows)");
}

fn wx14_rows_for(rp: &mut Replay, inp: &dashgo_kiosk::scene_build::sidebar::SideIn<'_>, tree: &Value) -> usize {
    geowx::wx_boxes(1000.0, 540.0, inp, tree, rp).rows.len()
}
