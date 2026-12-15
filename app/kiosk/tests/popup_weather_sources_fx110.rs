//! FX110 (RB2) — `Show weather sources` opens the WEATHER SOURCES card on the native kiosk.
//!
//! Spec: `appendWeatherSourceDetails` (`weather-icons.js:135-190`) — a `<details>` the user taps
//! open/closed (`card.open`, summary verb `show`/`hide`, `:142-146`) — and the open-state CSS
//! `#pop.weatherpop .wxsources[open]{padding:0 10px 10px}` (`popups-alerts-maps.css:297`); row text
//! from `weatherSourceRowsForDay` (`weather-blend.js:279-303`) over `/api/weather`'s `sources[]`.
//! The loop-seam half of the gate is `button_census_popups::the_weather_popup_controls_all_act`
//! (the census now presses `summary` disclosures too — RED before this fix: the summary was DEAD).
use std::cell::RefCell;

use dashgo_kiosk::kiosk::overlay::{on_tap, Overlay, OverlayKind, OverlaySlot};
use dashgo_kiosk::kiosk::wxpop;
use dashgo_kiosk::render::{load_faces, Item, Replay, Scene};
use dashgo_kiosk::scene_build::icons;
use dashgo_kiosk::scene_build::popup_weather::{sources_from, Units, WeatherDayFacts, WeatherHour};
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

const DAY: &str = "2026-11-25";

fn replay() -> RefCell<Replay> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must point at the kiosk font dir — a skipped gate proves nothing");
    RefCell::new(Replay::new(load_faces(&dir)))
}

fn base(vw: f64, vh: f64) -> Scene {
    let bc = json!(["rgb(232, 232, 234)", "rgb(232, 232, 234)", "rgb(232, 232, 234)", "rgb(232, 232, 234)"]);
    Scene::from_json(&json!({
        "bodyBg": "rgb(10, 10, 13)",
        "items": [{
            "k": "b", "owner": "html.profile-lite[0]>body[0]", "zp": [], "o": 0, "z": 0, "pos": 0, "op": 1,
            "clip": [0, 0, vw, vh], "r": [0, 0, vw, vh], "bg": "rgb(10, 10, 13)",
            "bw": [0, 0, 0, 0], "bs": ["none", "none", "none", "none"], "bc": bc, "rad": [0, 0, 0, 0]
        }]
    }))
}

fn table(vw: u32, vh: u32) -> StyleTable {
    let text = format!(r#"{{"viewport":{{"w":{vw},"h":{vh}}},"profile":"base","engine":"webkit-2.52.6","elements":[],"signatures":{{}},"ambiguousBaseSignatures":0}}"#);
    StyleTable::parse(&text).expect("minimal style table parses")
}

/// A synthetic `/api/weather` aggregate: two providers selected, Open-Meteo answered (with one
/// out-of-range UV the JS's `cleanUv` drops), NWS timed out.
fn raw() -> Value {
    json!({
        "selected": ["openmeteo", "nws"],
        "status": [
            { "id": "openmeteo", "liveAttempted": true, "durationMs": 412, "networkCalls": 1, "responseBytes": 20480, "httpStatus": 200 },
            { "id": "nws", "error": "timeout" }
        ],
        "sources": [{
            "_source": "openmeteo",
            "daily": {
                "time": ["2026-11-24", DAY],
                "temperature_2m_max": [60, 71.6], "temperature_2m_min": [40, 50.2],
                "precipitation_probability_max": [0, 20], "precipitation_sum": [0, 2.54],
                "wind_speed_10m_max": [5, 12.3], "uv_index_max": [3, 25]
            }
        }]
    })
}

fn facts(hours: usize) -> WeatherDayFacts {
    let units = Units::default();
    WeatherDayFacts {
        day_label: "Wednesday, November 25".into(), condition: "Mostly cloudy".into(), code: 2,
        high: Some(71.6), low: Some(50.2), feels: Some(70.0), precip_chance: Some(20.0), precip_total_mm: Some(2.54),
        wind_max: Some(12.3), uv: Some(4.0), sunrise: "06:52".into(), sunset: "16:31".into(),
        hours: (0..hours).map(|i| WeatherHour { time: format!("{:02}", 8 + i), code: 2, temp: Some(60.0), precip_chance: Some(10.0) }).collect(),
        notes: Vec::new(),
        sources: sources_from(&raw(), DAY, &units),
        icon_style: icons::Style::Soft,
        units,
    }
}

#[test]
fn each_row_says_what_weather_source_rows_for_day_says() {
    let s = sources_from(&raw(), DAY, &Units::default());
    assert_eq!(s.len(), 2, "both selected providers are listed");
    let om = &s[0].row;
    assert!(om.ok, "Open-Meteo has a `sources[]` entry -> the OK form");
    assert_eq!(om.state, "71.6\u{b0} / 50.2\u{b0}", "`hi / lo` from the day's own index (`weatherSourceDailyIndexFor`)");
    assert_eq!(om.meta, "free \u{b7} no key \u{b7} non-commercial \u{b7} hourly + 16-day \u{b7} 412ms \u{b7} 1 call \u{b7} 20 KB \u{b7} HTTP 200",
        "tier + `weatherSourceHealthText` (`weather-icons.js:100-119`)");
    assert_eq!(om.detail, "rain 20% \u{b7} total 0.1\" \u{b7} wind 12.3 mph \u{b7} UV ignored",
        "inches at 2 dp without ` total`; UV 25 is outside `clampWeatherValue`'s 0..20 -> `UV ignored`");
    let nws = &s[1].row;
    assert!(!nws.ok, "no `sources[]` entry -> the failure form");
    assert_eq!((nws.state.as_str(), nws.detail.as_str()), ("Unavailable", "timeout"), "status `error` is the detail");
    assert!(nws.meta.starts_with("free \u{b7} no key \u{b7} US-only"), "NWS META tier: {}", nws.meta);
    // Celsius switches precipitation to mm (`wxPrecipTotalText`).
    let c = sources_from(&raw(), DAY, &Units { celsius: true, wind: "kmh".into() });
    assert!(c[0].row.detail.contains("total 2.5 mm") && c[0].row.detail.contains("wind 12.3 kmh"), "{}", c[0].row.detail);
}

fn rows_visible(items: &[std::sync::Arc<Item>]) -> Vec<String> {
    // `Item::bbox` from the Builder is NOT clip-intersected, so intersect with the item's painted
    // clip (`[x0,y0,x1,y1]`, `scene_build::item_clips`) — a closed card's rows sit outside it.
    let sc = Scene::from_json(&json!({ "bodyBg": "rgb(0,0,0)", "items": [] })).with_items(items.to_vec());
    let clips = dashgo_kiosk::scene_build::item_clips(&sc);
    items.iter().zip(clips).filter(|(it, _)| {
        let o = it.owner.as_deref().unwrap_or("");
        o.contains("div.wxsourcesgrid") && o.ends_with("~t0") && o.contains(">strong[0]")
    }).filter(|(it, (_, c, _))| {
        let b = it.bbox;
        // > 4 px: a run's conservative bbox pads ~3 px above its glyphs, so a clipped-away row
        // still overlaps its card's clip by a sliver while painting nothing.
        b[2].min(c[2]) - b[0].max(c[0]) > 4.0 && b[3].min(c[3]) - b[1].max(c[1]) > 4.0
    }).map(|(it, _)| it.owner.clone().unwrap()).collect()
}

fn summary_text(items: &[std::sync::Arc<Item>], base: &Scene) -> String {
    let sc = base.with_items(items.to_vec());
    dashgo_kiosk::scene_build::text_runs(&sc).into_iter().find(|(o, _, _, _)| o.contains("summary.wxsourcehead")).map(|(_, t, _, _)| t).unwrap_or_default()
}

#[test]
fn tapping_the_summary_opens_the_card_and_tapping_again_closes_it() {
    let rp = replay();
    {
        let (vw, vh) = (1920.0, 1080.0); // the device viewport: the card is inside the port unscrolled
        let b = base(vw, vh);
        let f = facts(9); // > 6 hours, so the `Show hourly` disclosure exists alongside
        let set = wxpop::views(&f, &table(vw as u32, vh as u32), &b, &mut rp.borrow_mut());
        assert_eq!(set.views.len(), 4, "hourly x sources: four prebuilt lists");
        let closed = &set.views[0];
        let (target, summary) = *closed.toggles.iter().find(|(t, _)| *t == 2).expect("the closed view's summary selects the sources-open view");
        assert_eq!(target, 2);
        assert_eq!(closed.toggles[0].0, 1, "toggles[0] stays the hourly disclosure");
        assert!(rows_visible(&closed.items).is_empty(), "{vw}: CLOSED paints no row (clipped to the summary)");
        assert!(summary_text(&closed.items, &b).ends_with("TAP TO SHOW"), "{vw}: closed verb");

        let mut slot = OverlaySlot::new();
        slot.open(Overlay::new(OverlayKind::WeatherPopup, Vec::new(), set.views[0].panel).with_views(set).with_scrolling_toggles());
        let (cx, cy) = (summary[0] + summary[2] / 2.0, summary[1] + summary[3] / 2.0);
        assert!(on_tap(&mut slot, cx, cy), "{vw}: the summary tap is consumed");
        let o = slot.active().unwrap();
        assert_eq!(o.active_view(), Some(2), "{vw}: sources OPEN, hourly still compact");
        let shown = rows_visible(o.items());
        assert_eq!(shown.len(), 2, "{vw}: both rows paint once open: {shown:?}");
        assert!(summary_text(o.items(), &b).ends_with("TAP TO HIDE"), "{vw}: `updateSummary` flips the verb");
        // Rows sit inside the grown card and the panel.
        let card = o.items().iter().find(|it| it.owner.as_deref().unwrap_or("").ends_with("details.wxsourcecompare.wxsources.wxsources-collapsed[0]")).expect("card box");
        for it in o.items().iter().filter(|it| it.owner.as_deref().unwrap_or("").contains("div.wxsourcerow") && !it.owner.as_deref().unwrap().contains('~')) {
            assert!(it.bbox[1] >= card.bbox[1] && it.bbox[3] <= card.bbox[3] + 0.5, "{vw}: row {:?} inside card {:?}", it.bbox, card.bbox);
        }
        // Tap the summary again (where the OPEN view paints it) -> closed.
        let open_summary = o_summary(&slot);
        on_tap(&mut slot, open_summary.0, open_summary.1);
        assert_eq!(slot.active().unwrap().active_view(), Some(0), "{vw}: tapping again collapses");
    }
    // 1024x600: the panel is at its 82vh clamp, so the card is reached by scrolling; the views
    // and their toggles are the same machinery, and the OPEN list carries both rows' state runs.
    let b = base(1024.0, 600.0);
    let set = wxpop::views(&facts(9), &table(1024, 600), &b, &mut rp.borrow_mut());
    assert!(set.views[0].toggles.iter().any(|(t, _)| *t == 2) && set.views[2].toggles.iter().any(|(t, _)| *t == 0), "1024: sources toggles wired both ways");
    assert!(set.views[3].toggles.iter().any(|(t, _)| *t == 1) && set.views[3].toggles.iter().any(|(t, _)| *t == 2), "1024: both-open view flips each bit");
    let runs = dashgo_kiosk::scene_build::text_runs(&b.with_items(set.views[2].items.clone()));
    assert!(runs.iter().any(|(o, t, _, _)| o.contains(">strong[0]") && t == "71.6\u{b0} / 50.2\u{b0}"), "1024: OK row state painted");
}

fn o_summary(slot: &OverlaySlot) -> (f64, f64) {
    let it = slot.active().unwrap().items().iter().find(|it| {
        let o = it.owner.as_deref().unwrap_or("");
        o.ends_with("summary.wxsourcehead[0]")
    }).expect("open summary box");
    (((it.bbox[0] + it.bbox[2]) / 2.0) as f64, ((it.bbox[1] + it.bbox[3]) / 2.0) as f64)
}

#[test]
fn the_open_card_grows_the_panel_by_its_grid() {
    let rp = replay();
    let b = base(1920.0, 1080.0);
    let f = facts(6);
    let set = wxpop::views(&f, &table(1920, 1080), &b, &mut rp.borrow_mut());
    let (closed, open) = (set.views[0].panel, set.views[2].panel);
    // Two 82 px rows side by side at the 1600x900 tier (245 px tracks), + 10 px bottom padding.
    assert!(open[3] >= closed[3] + 82.0 + 10.0 - 0.5 || (open[3] - 0.86 * 1080.0).abs() < 1.0,
        "the panel grows by the grid (or reaches #pop's 86vh clamp): closed {closed:?} open {open:?}");
}

#[test]
fn every_source_row_text_wraps_inside_its_gray_card() {
    // The expanded sources card is a 4-column grid: a single provider's row is one 307 px track.
    // The tier meta and the detail line wrap at that track (WebKit `white-space:normal`); before
    // this gate they painted on one line and ran past the row card's right edge (out to x=931 in
    // the README screenshot, row edge 640).
    let rp = replay();
    let b = base(1920.0, 1080.0);
    let f = facts(9);
    let set = wxpop::views(&f, &table(1920, 1080), &b, &mut rp.borrow_mut());
    let items = &set.views[2].items;
    let rows: Vec<&std::sync::Arc<Item>> = items.iter().filter(|it| {
        let o = it.owner.as_deref().unwrap_or("");
        o.contains("div.wxsourcerow") && !o.contains('~')
    }).collect();
    assert_eq!(rows.len(), 2, "both source rows paint a box");
    let mut tier_runs = 0usize;
    for it in items {
        let o = it.owner.as_deref().unwrap_or("");
        if !o.contains("div.wxsourcerow") || !o.contains('~') { continue; }
        if !o.contains("wxsourcecardmeta") { continue; }
        let row = rows.iter().find(|r| o.starts_with(r.owner.as_deref().unwrap_or("\0"))).expect("run belongs to a row");
        assert!(it.bbox[2] <= row.bbox[2] + 1.0, "run {o} overflows its row card: run right {} > row right {}", it.bbox[2], row.bbox[2]);
        if o.contains("span[0]~t") { tier_runs += 1; }
    }
    assert!(tier_runs >= 3, "the long tier meta wraps onto several lines (got {tier_runs} tier-line runs)");
}
