//! F3g-wxtrig — the WEATHER DAY POPUP trigger: a tap on a forecast cell (`div.wxday`) of the
//! DASHBOARD opens `#pop.weatherpop` for that forecast day in the overlay slot.
//!
//! The tap is driven through the loop's own seams, in the loop's own order: the press is resolved by
//! `actions::resolve` against the BASE scene (the strip is dashboard chrome), exactly as `frame.rs`
//! resolves it, and the resulting `Action::WeatherDayPopup` goes through `surfaces::dispatch` — the
//! one call `frame.rs` makes for a resolved action. No rect is computed here: the cells are scene
//! items and the hit geometry is the scene's own.
//!
//! Behaviour taken from 1.5.26 (`app/ui/js`): `weather-now.js:24-35` binds ONE delegated tap on
//! `#wx14` and calls `showWxDayPopup(index)` with the index the cell's `[data-weather-day]` maps to;
//! `showWxDayPopup` (`weather-icons.js:311-355`) is a `popupOpenTransaction`
//! (`popup-overlays.js:156-181`) — `setPopupMode("weatherpop")` re-classes the one `#pop` panel and
//! `replaceChildren`s `#popbody`, then `openScrim()` shows the one `#scrim`. It therefore REPLACES
//! the slot's contents and has no back-stack, which is asserted below (the composed frame while the
//! popup is up is base + popup, and dismissing returns to the DASHBOARD byte for byte).
//!
//! Non-vacuity rides inside the tests: the strip's own container resolves to NO action (so the
//! trigger is not "any sidebar tap"), a different forecast cell opens ITS day (not the tapped one's),
//! and the "no table" case asserts the emitted line is unchanged.
use std::cell::RefCell;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture};
use dashgo_kiosk::input::keys::KeyEvent;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::overlay::{compose_over, on_key, OverlayKind, OverlaySlot};
use dashgo_kiosk::kiosk::{regions, surfaces};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{box_items, text_runs};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

fn replay() -> Option<RefCell<Replay>> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(RefCell::new(Replay::new(load_faces(&dir))))
}

fn table() -> StyleTable {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/styles_1024x600.json");
    StyleTable::load(&p).expect("S2 style table")
}

/// The five forecast days the fixture payload carries. Nov 25 2026 is a Wednesday, so index 4 is
/// Sunday Nov 29 — a day whose every string is distinct from its neighbours' on purpose.
const DAYS: [&str; 5] = ["2026-11-25", "2026-11-26", "2026-11-27", "2026-11-28", "2026-11-29"];

/// `div.wxday[k]`'s owner key on the dashboard strip (`#wx14`), k = the forecast index
/// (`weather-now.js:79-80`: `dataset.weatherIndex = String(i)`).
fn cell_key(k: usize) -> String {
    format!("html.profile-lite[0]>body[0]>div.app[0]>div.side[0]>div#wx14[0]>div.wxday[{k}]")
}

fn box_item(owner: &str, r: [f64; 4]) -> Value {
    json!({
        "k": "b", "r": r, "owner": owner, "pos": 0, "op": 1,
        "bw": [0, 0, 0, 0], "rad": [0, 0, 0, 0],
        "bs": ["none", "none", "none", "none"],
        "bc": ["rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)"],
    })
}

/// The dashboard the popup opens over: a body box (the popup's viewport + V2 owner root) plus the
/// forecast cells and the strip that holds them.
fn base_scene() -> Scene {
    let body = "html.profile-lite[0]>body[0]";
    let mut items = vec![
        box_item(body, [0.0, 0.0, 1024.0, 600.0]),
        box_item(&format!("{body}>div.app[0]"), [0.0, 0.0, 1024.0, 600.0]),
        box_item(&format!("{body}>div.app[0]>div.side[0]"), [744.0, 0.0, 280.0, 600.0]),
        box_item(&format!("{body}>div.app[0]>div.side[0]>div#wx14[0]"), [750.0, 90.0, 268.0, 200.0]),
    ];
    for k in 0..DAYS.len() {
        items.push(box_item(&cell_key(k), [752.0, 92.0 + 40.0 * k as f64, 264.0, 36.0]));
    }
    Scene::from_json(&json!({ "bodyBg": "rgb(10,10,13)", "items": items }))
}

/// The weather payload the dashboard was built from: `wx.daily` for the five days plus `wx.hourly`
/// for the tapped day. Every field `showWxDayPopup` reads is present, so a drop in the adapter
/// shows up as a "—" in the painted popup.
fn data() -> DashboardData {
    let mut d = DashboardData::default();
    d.settings.raw = json!({ "timezone": "America/Chicago" });
    d.weather.raw = json!({
        "daily": {
            "time": DAYS,
            "weather_code": [2, 61, 3, 71, 61],
            "temperature_2m_max": [52.4, 48.0, 41.0, 35.0, 44.6],
            "temperature_2m_min": [40.0, 38.0, 33.0, 28.0, 31.2],
            "apparent_temperature_max": [50.0, 45.0, 38.0, 30.0, 38.0],
            "precipitation_probability_max": [10.0, 20.0, 30.0, 40.0, 55.0],
            "precipitation_sum": [0.0, 1.0, 2.0, 5.0, 3.0],
            "wind_speed_10m_max": [8.0, 9.0, 10.0, 11.0, 12.4],
            "uv_index_max": [2.0, 3.0, 3.5, 2.5, 4.0],
            "sunrise": ["2026-11-25T06:50", "2026-11-26T06:51", "2026-11-27T06:52",
                        "2026-11-28T06:53", "2026-11-29T07:05"],
            "sunset": ["2026-11-25T16:35", "2026-11-26T16:34", "2026-11-27T16:33",
                       "2026-11-28T16:32", "2026-11-29T16:31"],
        },
        "hourly": {
            "time": ["2026-11-28T23:00", "2026-11-29T12:00", "2026-11-29T14:00", "2026-11-30T01:00"],
            "weather_code": [71, 61, 63, 3],
            "temperature_2m": [30.0, 43.0, 41.0, 33.0],
            "precipitation_probability": [40.0, 20.0, 65.0, 5.0],
        },
    });
    d
}

fn today() -> Date { Date::new(2026, 11, 25) }

/// Resolve a tap on forecast cell `k` and dispatch it, the way `frame.rs` does for one press.
fn tap_cell(slot: &mut OverlaySlot, k: usize, tbl: Option<&StyleTable>, rp: &mut Replay) -> String {
    let base = base_scene();
    let a = actions::resolve(&base, today(), &cell_key(k), TapGesture::Tap).expect("a forecast cell resolves");
    let Action::WeatherDayPopup { index } = a else { panic!("a div.wxday tap must resolve to WeatherDayPopup, got {a:?}") };
    assert_eq!(index, k, "the cell's own index is the forecast index");
    let z = Zone::load_named("America/Chicago");
    let mut regs = regions::detect_scene(&base, &[]);
    surfaces::dispatch(&a, slot, &data(), &z, today(), tbl, &base, &base, (1024.0, 600.0), &mut regs, rp)
}

fn slot_scene(slot: &OverlaySlot, base: &Scene) -> Scene {
    base.with_items(slot.active().expect("open").items().to_vec())
}

fn runs_matching(sc: &Scene, needle: &str) -> Vec<String> {
    text_runs(sc).into_iter().filter(|(o, _, _, _)| o.contains(needle)).map(|(_, t, _, _)| t).collect()
}

fn box_of(sc: &Scene, suffix: &str) -> Option<[f64; 4]> {
    let want = format!(">{suffix}");
    box_items(sc).into_iter().find_map(|(o, r)| o.ends_with(&want).then_some([r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64]))
}

#[test]
fn tapping_a_forecast_cell_opens_that_days_popup() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let base = base_scene();
    let mut slot = OverlaySlot::new();

    let line = tap_cell(&mut slot, 4, Some(&table()), &mut rp);
    assert!(line.is_empty(), "the popup opens silently: {line:?}");
    let o = slot.active().expect("the slot holds a surface");
    assert_eq!(o.kind(), OverlayKind::WeatherPopup, "a forecast cell opens the WEATHER popup");
    assert!(o.dismiss().is_some(), "the popup's #popclose is the slot's dismiss area");

    // The popup is painted OVER the dashboard (`compose_over`), and every string is cell 4's own
    // forecast day (`WX.daily[3]`), not a neighbour's.
    let sc = slot_scene(&slot, &base);
    assert!(box_of(&sc, "div.weatherpop#pop[0]").is_some(), "the #pop.weatherpop panel is painted");
    // It STACKS OVER the dashboard (the strip it was opened from is still there under the scrim —
    // `#scrim` is the popup's own full-viewport backdrop) and REPLACES the slot's contents: the slot
    // holds the weather popup and nothing else (`popupOpenTransaction` rewrites the one `#pop`).
    let composed = compose_over(&base, &slot);
    assert_eq!(composed.items.len(), base.items.len() + o.items().len(), "the dashboard is the frame's base — the popup is painted over it");
    assert!(box_of(&composed, "div.wxday[4]").is_some(), "the forecast cells are still there under the scrim");
    let owners: Vec<String> = o.items().iter().filter_map(|i| i.owner.clone()).collect();
    assert!(owners.iter().any(|p| p.contains("div.weatherpop#pop[0]")), "the panel is the slot's surface");
    assert!(!owners.iter().any(|p| p.contains("daytimelinepop") || p.contains("eventpop#pop")), "nothing is stacked under it");
    assert_eq!(runs_matching(&sc, "div#poptitle[0]"), vec!["Sunday, November 29".to_string()], "FMT.dayLong of the tapped day");
    assert_eq!(runs_matching(&sc, "div#popwhen[1]"), vec!["Light rain".to_string()], "wmo(code)[0] of the tapped day");
    assert_eq!(runs_matching(&sc, "span.wxherohigh"), vec!["45°".to_string()]);
    assert_eq!(runs_matching(&sc, "span.wxherolow"), vec!["/ 31°".to_string()]);
    assert_eq!(runs_matching(&sc, "span.wxsummarylabel"), vec![
        "Precip".to_string(), "Wind".to_string(), "UV".to_string(), "Sunrise".to_string(), "Sunset".to_string()
    ]);
    assert_eq!(runs_matching(&sc, "span.wxsummaryvalue"), vec![
        "55%".to_string(), "12".to_string(), "4".to_string(), "07:05".to_string(), "16:31".to_string()
    ], "precip chance, wind max, UV, sunrise and sunset of the tapped day");
    assert_eq!(runs_matching(&sc, "span.wxsummaryunit"), vec![
        "0.12\" total".to_string(), "mph max".to_string(), "Moderate".to_string()
    ], "precip total in inches (tempUnit is fahrenheit), the wind unit and the UV category — sunrise/sunset carry no unit run");
    // The hourly block is the tapped day's OWN hours — 23:00 of the 28th and 01:00 of the 30th are
    // in the payload but belong to other days, so they must not be painted.
    // `FMT.hour` is the HOUR ONLY (`data-core.js:83` `{hour:"numeric"}`, zero-padded by Intl) — the
    // WebKit capture's `span.wxhourtime` runs read `00`..`23`, never `HH:MM`.
    assert_eq!(runs_matching(&sc, "span.wxhourtime"), vec!["12".to_string(), "14".to_string()],
        "the tapped day's hourly rows, in time order — no neighbouring day's hours");
}

#[test]
fn a_different_cell_opens_its_own_day_not_the_first_ones() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let base = base_scene();
    let mut slot = OverlaySlot::new();
    assert!(tap_cell(&mut slot, 4, Some(&table()), &mut rp).is_empty());
    let sc = slot_scene(&slot, &base);
    // The strip's own container is NOT a forecast cell: no action, so a sidebar tap opens nothing.
    assert_eq!(actions::resolve(&base, today(), "html.profile-lite[0]>body[0]>div.app[0]>div.side[0]>div#wx14[0]", TapGesture::Tap), None);
    // A different cell is its own day (cell 1 = the 26th, 48° and code 61 vs cell 4's 45°).
    let mut slot2 = OverlaySlot::new();
    assert!(tap_cell(&mut slot2, 1, Some(&table()), &mut rp).is_empty());
    let sc2 = slot_scene(&slot2, &base);
    assert_eq!(runs_matching(&sc2, "div#poptitle[0]"), vec!["Thursday, November 26".to_string(),], "cell 1 is the 26th");
    assert_eq!(runs_matching(&sc2, "span.wxherohigh"), vec!["48°".to_string()], "cell 1's own high");
    assert_eq!(runs_matching(&sc, "div#poptitle[0]"), vec!["Sunday, November 29".to_string()], "cell 4 was unchanged");
}

#[test]
fn outside_tap_and_escape_return_to_the_base_frame() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let base = base_scene();
    let z = Zone::load_named("America/Chicago");
    let tbl = table();
    let mut slot = OverlaySlot::new();
    assert!(tap_cell(&mut slot, 4, Some(&tbl), &mut rp).is_empty());
    assert!(!compose_over(&base, &slot).same_as(&base), "the popup is presented over the dashboard");

    // The scrim covers the whole viewport, so "outside the panel" is the scrim itself — the same
    // `#scrim` click handler 1.5.26 binds (`popup-overlays.js:190-192`).
    let [px, py, _pw, ph] = slot.active().unwrap().rect();
    let outside = if px >= 8.0 { (px / 2.0, py + ph / 2.0) } else { (1016.0, 4.0) };
    assert!(surfaces::tap(&mut slot, outside.0, outside.1, &z, Some(&tbl), &base, (1920.0, 1080.0), "lite", &mut rp), "the outside tap is consumed");
    assert!(!slot.is_open(), "the outside tap dismissed the popup");
    assert!(compose_over(&base, &slot).same_as(&base), "the frame is the base again, byte for byte");

    // Escape does the same (`popup-overlays.js` binds one keydown close for the shared shell).
    assert!(tap_cell(&mut slot, 4, Some(&tbl), &mut rp).is_empty());
    let esc = InputEvent::Key { key: KeyEvent::synthetic("Escape"), down: true };
    assert!(on_key(&mut slot, &esc), "Escape is consumed by the open popup");
    assert!(!slot.is_open(), "Escape dismissed the popup");
    assert!(compose_over(&base, &slot).same_as(&base), "the base frame is back, byte for byte");
}

#[test]
fn without_a_style_table_the_tap_stays_inert() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let mut slot = OverlaySlot::new();
    let line = tap_cell(&mut slot, 4, None, &mut rp);
    assert_eq!(line, "ACTION WeatherDayPopup index=4 (emitted)", "the emitted line is unchanged");
    assert!(!slot.is_open(), "no unthemed popup was opened");
}

/// A day index the payload does not carry is nobody's popup: the action stays emitted rather than
/// opening a surface with no facts behind it.
#[test]
fn a_cell_with_no_forecast_day_opens_nothing() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let mut slot = OverlaySlot::new();
    let base = base_scene();
    let z = Zone::load_named("America/Chicago");
    let mut regs = regions::detect_scene(&base, &[]);
    let a = Action::WeatherDayPopup { index: 9 };
    let line = surfaces::dispatch(&a, &mut slot, &data(), &z, today(), Some(&table()), &base, &base, (1024.0, 600.0), &mut regs, &mut rp);
    assert_eq!(line, "ACTION WeatherDayPopup index=9 (emitted)");
    assert!(!slot.is_open());
}
