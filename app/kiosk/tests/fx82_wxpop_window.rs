//! FX82 gate — FX79's residual: the WEATHER DAY POPUP reads `WX.daily`, the WINDOWED daily list,
//! and the native path must apply the same window (`GeomType::wx_forecast_days`).
//!
//! 1.5.26: `showWxDayPopup(i)` reads `d = WX.daily` (`weather-icons.js:311-315`), and `WX.daily` is
//! built by the blend from `Object.keys(byDate).sort().slice(0, max(1, CONFIG.weatherForecastMaxDays))`
//! (`weather-blend.js:257`). So a day index past the setting does not exist in the popup's world —
//! there is no row to tap and `d.time[i]` is `undefined`.
//!
//! The kiosk paints the SERVER's merge, which is sized by the server's own provider config and can
//! be longer than `weatherForecastMaxDays`; the strip (`weather-now.js:62-66`), the calendar chips
//! (`calendar-grid.js:38`) and now the popup all cut it to the same window.
//!
//! RED on the base commit (checked: without the window `facts(3)` returns `Some` for a 16-day
//! payload with `weatherForecastMaxDays: 3`); mutation: drop the `index >= days` guard and the
//! first assertion fails.
use std::path::PathBuf;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::geomtype::GeomType;
use dashgo_kiosk::kiosk::wxpop;
use dashgo_kiosk::layout::calendar::cal_wx::Wx;
use dashgo_kiosk::scene_build::data_from_payload;
use dashgo_kiosk::time::tz::Zone;
use serde_json::Value;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(rel) }

fn payload() -> Value {
    let p = fix("visual/payload/dash.json");
    serde_json::from_slice(&std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

/// The fixture's weather, with `weatherForecastMaxDays` set to `days`.
fn data_with_window(days: u64) -> DashboardData {
    let p = payload();
    let mut d = data_from_payload(&p);
    d.weather.raw = p["wx"].clone();
    d.settings.weather_forecast_max_days = days;
    d
}

#[test]
fn the_popup_only_places_days_inside_the_daily_window() {
    let z = Zone::load_named("America/Chicago");
    let d = data_with_window(3);
    assert_eq!(GeomType::from_settings(&d.settings).wx_forecast_days, 3);
    assert!(d.weather.raw["daily"]["time"].as_array().map_or(0, Vec::len) >= 16, "the payload carries a full window");
    // Inside the window: the day resolves to the payload's own day.
    let f = wxpop::facts(&d, 2, &z).expect("day 2 is inside the 3-day window");
    let day2 = d.weather.raw["daily"]["time"][2].as_str().unwrap();
    assert!(!f.day_label.is_empty(), "the day label ({day2}) is painted");
    let wx = Wx::from_json(&d.weather.raw).windowed(GeomType::from_settings(&d.settings).wx_forecast_days);
    assert_eq!(wx.daily.as_ref().unwrap().time.as_ref().unwrap().len(), 3, "the windowed list the chip path sees");
    // Past the window: 1.5.26 has no such entry, so nothing opens (the action stays emitted).
    assert!(wxpop::facts(&d, 3, &z).is_none(), "day 3 is past `weatherForecastMaxDays: 3`");
    assert!(wxpop::facts(&d, 15, &z).is_none(), "the payload's last day is outside the window too");
    // The default (16) still places it — the guard is the SETTING, not a fixed 3.
    let wide = data_with_window(16);
    assert!(wxpop::facts(&wide, 15, &z).is_some(), "with the shipped 16-day window the last day opens");
    // A window longer than the payload is the payload's length, never past it.
    let long = data_with_window(40);
    assert!(wxpop::facts(&long, 15, &z).is_some());
    assert!(wxpop::facts(&long, 16, &z).is_none(), "there is no 17th day in the payload");
}

/// `kiosk::wxpop::open` is the tap's own path: it must refuse the day and leave the slot empty, so
/// the press stays an `ACTION ... (emitted)` line instead of opening a popup 1.5.26 cannot show.
#[test]
fn opening_a_day_past_the_window_leaves_the_slot_empty() {
    let z = Zone::load_named("America/Chicago");
    let d = data_with_window(3);
    let mut slot = dashgo_kiosk::kiosk::overlay::OverlaySlot::new();
    let base = dashgo_kiosk::render::Scene::from_json(&serde_json::json!({ "items": [] }));
    let mut rp = dashgo_kiosk::render::Replay::new(dashgo_kiosk::render::load_faces(
        &std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS")));
    assert!(!wxpop::open(&mut slot, &d, 4, &z, None, &base, &mut rp), "no table, no popup");
    assert!(wxpop::facts(&d, 4, &z).is_none(), "and the day itself is outside the window");
}
