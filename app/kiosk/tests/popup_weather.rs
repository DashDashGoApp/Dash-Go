//! F3g-wxpop gate — the WEATHER DAY POPUP surface built by `scene_build::popup_weather`.
//!
//! There is NO committed WebKit capture of this popup (the S2 style table is captured with every
//! popup CLOSED), so this gate is STRUCTURE and TEXT only: paint order, owner paths, the painted
//! strings, wrap behaviour, containment, the compact hourly grid and the read-back panel/close
//! rects. The spec is `app/ui/js/weather-icons.js:311-355` (`showWxDayPopup` + the body it
//! builds) and the numbers in `dashboard/popups-alerts-maps.css:2-45,140-152,241-296`.
use std::cell::RefCell;

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::popup_weather::{build_popup_weather, build_popup_weather_expanded, Units, WeatherDayFacts, WeatherHour, WeatherPopup};
use dashgo_kiosk::kiosk::wxpop;
use dashgo_kiosk::scene_build::{box_items, icons, popup_weather_icons, svg_full, text_runs};
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::json;

fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as scene_dashboard)");
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}

/// The base display list the popup opens over: a `body` item supplies the viewport and the V2 owner
/// root (`popup_weather`'s `frame_of` contract). One box is enough — the popup paints its own surface.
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

/// The S2 table with no popup entries, so the builder falls back to the basic palette exactly as
/// the committed base table does.
fn table(vw: u32, vh: u32) -> StyleTable {
    let text = format!(
        r#"{{"viewport":{{"w":{vw},"h":{vh}}},"profile":"base","engine":"webkit-2.52.6","elements":[],"signatures":{{}},"ambiguousBaseSignatures":0}}"#
    );
    StyleTable::parse(&text).expect("minimal style table parses")
}

fn hour(time: &str, code: u16, temp: f64, precip: f64) -> WeatherHour {
    WeatherHour { time: time.into(), code, temp: Some(temp), precip_chance: Some(precip) }
}

/// Wed Nov 25: the five metric rows plus six hourly rows (the compact set: 6 on the base tier).
fn facts() -> WeatherDayFacts {
    WeatherDayFacts {
        day_label: "Wednesday, November 25".into(),
        condition: "Mostly cloudy".into(),
        code: 2,
        high: Some(44.6),
        low: Some(31.2),
        feels: Some(38.0),
        precip_chance: Some(60.0),
        precip_total_mm: Some(3.0),
        wind_max: Some(12.4),
        uv: Some(4.0),
        sunrise: "06:52".into(),
        sunset: "16:31".into(),
        hours: vec![
            hour("12:00", 2, 45.0, 10.0), hour("13:00", 3, 46.0, 20.0), hour("14:00", 61, 44.0, 40.0),
            hour("15:00", 61, 43.0, 55.0), hour("16:00", 63, 41.0, 60.0), hour("17:00", 3, 39.0, 25.0),
        ],
        notes: Vec::new(),
        // No provider list ⇒ no `WEATHER SOURCES` card, the JS's `if(!srcRows.length) return`
        // (`weather-icons.js:139`). The card itself is gated by `popup_weather_capture`.
        sources: Vec::new(),
        icon_style: icons::Style::Soft,
        units: Units::default(),
    }
}

fn owners(pop: &WeatherPopup, base: &Scene) -> (Vec<String>, Vec<(String, String)>) {
    let scene = base.with_items(pop.items.clone());
    (box_items(&scene).into_iter().map(|(o, _)| o).collect(), text_runs(&scene).into_iter().map(|(o, t, _, _)| (o, t)).collect())
}

#[test]
fn scrim_first_then_panel_owns_head_body_and_every_fact_row() {
    let rp = replay();
    let b = base(1024.0, 600.0);
    let pop = build_popup_weather(&facts(), &table(1024, 600), &b, &mut rp.borrow_mut());
    let (boxes, _) = owners(&pop, &b);
    assert!(pop.items.len() > 20, "the popup paints a real surface: {} items", pop.items.len());
    assert!(pop.items[0].owner.as_deref().unwrap_or("").ends_with("div.show#scrim[7]"), "the scrim is the FIRST item");
    let panel = pop.items.iter().find(|i| i.owner.as_deref().unwrap_or("").ends_with("div.weatherpop#pop[0]")).expect("panel box");
    let panel_owner = panel.owner.clone().unwrap();
    // Every other item hangs off the panel in the V2 owner grammar.
    for it in pop.items.iter().skip(1) {
        let o = it.owner.as_deref().unwrap_or("");
        assert!(o.starts_with(&panel_owner), "item {o} is outside the panel subtree");
    }
    for want in ["div#pophead[0]", "div#popwhen[1]", "button#popclose[0]", "div#popbody[1]>", "div.wxhero[0]", "div.wxsummarygrid[1]>", "div.wxdetailstack[2]>"] {
        assert!(boxes.iter().any(|o| o.contains(want)), "missing box {want}");
    }
    let scene = b.with_items(pop.items.clone());
    assert!(text_runs(&scene).iter().any(|(o, t, _, _)| o.contains("#poptitle[0]") && t == "Wednesday, November 25"), "#poptitle run");
    // One `div.row.wxsummaryrow` per fact, in `showWxDayPopup`'s row order.
    for (k, label) in ["Precip", "Wind", "UV", "Sunrise", "Sunset"].iter().enumerate() {
        assert!(boxes.iter().any(|o| o.contains(&format!("div.row.wxsummaryrow[{k}]"))), "missing card {k}");
        let scene = b.with_items(pop.items.clone());
        assert!(text_runs(&scene).iter().any(|(o, t, _, _)| o.contains(&format!("div.row.wxsummaryrow[{k}]>span.wxsummarylabel")) && t == label), "card {k} label");
    }
}

#[test]
fn the_facts_are_painted_as_the_js_formats_them() {
    let rp = replay();
    let b = base(1024.0, 600.0);
    let pop = build_popup_weather(&facts(), &table(1024, 600), &b, &mut rp.borrow_mut());
    let (_, runs) = owners(&pop, &b);
    let text = |needle: &str| -> Vec<String> {
        runs.iter().filter(|(o, _)| o.contains(needle)).map(|(_, t)| t.clone()).collect()
    };
    assert_eq!(text("#poptitle[0]"), vec!["Wednesday, November 25"], "FMT.dayLong -> #poptitle");
    assert_eq!(text("#popwhen[1]"), vec!["Mostly cloudy"], "wmo desc -> #popwhen");
    // `wxDegree`: Math.round. `High / low` + `Feels up to`.
    assert_eq!(text("wxherohigh"), vec!["45\u{b0}"]);
    assert_eq!(text("wxherolow"), vec!["/ 31\u{b0}"]);
    assert_eq!(text("wxherometa[1]"), vec!["High / low", "Feels up to 38\u{b0}"]);
    // Card rows: `wxPercent`, `wxNum(v,0)` + `CONFIG.windUnit + " max"`, `wxNum(uv,1)` + uvCategory,
    // `wxTimeOnly` value/unit pairs; precipitation `wxNum(mm/25.4,2) + '" total'`.
    let labels = ["Precip", "Wind", "UV", "Sunrise", "Sunset"];
    for (k, label) in labels.iter().enumerate() {
        assert_eq!(text(&format!("div.row.wxsummaryrow[{k}]>span.wxsummarylabel")), vec![label.to_string()], "label {k}");
    }
    assert_eq!(text("wxsummaryvalue"), vec!["60%", "12", "4", "06:52", "16:31"]);
    // Sunrise/sunset carry no unit at 24-hour time, and an empty span paints no run.
    assert_eq!(text("wxsummaryunit"), vec!["0.12\" total", "mph max", "Moderate"]);
}

#[test]
fn a_long_label_and_description_wrap_instead_of_clipping() {
    let rp = replay();
    let b2 = base(1024.0, 900.0);
    let long = WeatherDayFacts {
        day_label: "Wednesday, November 25 \u{2014} a very long forecast day label that cannot fit one line".into(),
        condition: "Mostly cloudy with scattered rain showers and a chance of afternoon thunderstorms".into(),
        ..facts()
    };
    let pop = build_popup_weather(&long, &table(1024, 900), &b2, &mut rp.borrow_mut());
    let scene = b2.with_items(pop.items.clone());
    let runs = text_runs(&scene);
    let title: Vec<&String> = runs.iter().filter(|(o, _, _, _)| o.contains("#poptitle[0]")).map(|(_, t, _, _)| t).collect();
    let when: Vec<&String> = runs.iter().filter(|(o, _, _, _)| o.contains("#popwhen[1]")).map(|(_, t, _, _)| t).collect();
    assert!(title.len() > 1, "the day label wraps: {title:?}");
    assert!(when.len() > 1, "the condition wraps: {when:?}");
    // The wrapped lines are consecutive runs and every glyph stays inside the panel.
    let [px, py, pw, ph] = pop.panel;
    for it in pop.items.iter() {
        let o = it.owner.as_deref().unwrap_or("");
        if !o.contains("#poptitle[0]") && !o.contains("#popwhen[1]") {
            continue;
        }
        let [x0, y0, x1, y1] = it.bbox;
        assert!(x0 as f64 >= px && (x1 as f64) <= px + pw && y0 as f64 >= py && (y1 as f64) <= py + ph,
            "run {o} [{} {} {} {}] escapes the panel [{px} {py} {pw} {ph}]", x0, y0, x1, y1);
    }
    // ... and the wrapped head grew the panel: the same facts with a short label are shorter.
    let short = build_popup_weather(&facts(), &table(1024, 900), &b2, &mut rp.borrow_mut());
    assert!(pop.panel[3] > short.panel[3], "panel {} vs {} unwrapped", pop.panel[3], short.panel[3]);
}

#[test]
fn the_close_control_sits_inside_the_panel() {
    let rp = replay();
    let b = base(1024.0, 600.0);
    let pop = build_popup_weather(&facts(), &table(1024, 600), &b, &mut rp.borrow_mut());
    let close = pop.close.expect("#popclose painted");
    assert_eq!([close[2], close[3]], [46.0, 46.0], "46x46 (`popups-alerts-maps.css:145-152`)");
    let [px, py, pw, ph] = pop.panel;
    assert!(close[0] >= px && close[1] >= py && close[0] + close[2] <= px + pw && close[1] + close[3] <= py + ph,
        "close {close:?} inside panel {panel:?}", panel = pop.panel);
    let scene = b.with_items(pop.items.clone());
    assert!(text_runs(&scene).iter().any(|(o, t, _, _)| o.ends_with("button#popclose[0]~t0") && t == "\u{d7}"), "the \u{d7} glyph");
}

#[test]
fn the_hourly_grid_is_two_columns_down_first_and_compact() {
    let rp = replay();
    let b = base(1024.0, 600.0);
    let mut f = facts();
    // 9 hours -> `compactHourlyIndexes` keeps 6 on the base tier (step = ceil(9/6) = 2).
    f.hours = (0..9).map(|i| hour(&format!("{i:02}:00"), 2, 40.0, 0.0)).collect();
    let pop = build_popup_weather(&f, &table(1024, 600), &b, &mut rp.borrow_mut());
    let scene = b.with_items(pop.items.clone());
    let rows: Vec<(String, [f32; 4])> = box_items(&scene).into_iter().filter(|(o, _)| o.rsplit('>').next().map(|s| s.starts_with("div.row.hourrow.wxhourrow")).unwrap_or(false)).collect();
    // `step = ceil(9/6) = 2` -> indices 0,2,4,6,8 (the JS filter, `weather-icons.js:198-199`).
    assert_eq!(rows.len(), 5, "the compact set paints 5 rows");
    // Down-first with 5 rows over 2 columns: 0..2 in column 1, 3..4 in column 2.
    for k in 0..2 {
        assert!((rows[k].1[1] - rows[k + 3].1[1]).abs() < 0.01, "rows {k} and {} share a grid line", k + 3);
        assert!(rows[k + 3].1[0] > rows[k].1[0] + rows[k].1[2] - 1.0, "column 2 is to the right");
    }
    let times: Vec<String> = text_runs(&scene).iter().filter(|(o, _, _, _)| o.contains("wxhourtime")).map(|(_, t, _, _)| t.clone()).collect();
    assert_eq!(times, vec!["00:00", "02:00", "04:00", "06:00", "08:00"], "every 2nd index");
}

#[test]
fn empty_facts_give_a_minimal_but_well_formed_surface() {
    let rp = replay();
    let b = base(1024.0, 600.0);
    let pop = build_popup_weather(&WeatherDayFacts::default(), &table(1024, 600), &b, &mut rp.borrow_mut());
    assert!(pop.boxes >= 5 && pop.runs >= 7, "scrim/panel/head/close + hero + five cards: {} boxes {} runs", pop.boxes, pop.runs);
    assert!(pop.panel[2] > 0.0 && pop.panel[3] > 0.0);
    assert!(pop.panel[0] >= 0.0 && pop.panel[1] >= 0.0 && pop.panel[0] + pop.panel[2] <= 1024.0, "panel inside the viewport");
    assert!(pop.close.is_some(), "the close control always exists");
    let (boxes, runs) = owners(&pop, &b);
    assert!(runs.iter().any(|(o, t)| o.contains("#poptitle[0]") && t == "\u{2014}"), "label fallback");
    assert!(runs.iter().any(|(o, t)| o.contains("#popwhen[1]") && t == "\u{2014}"), "condition fallback");
    let vals: Vec<&String> = runs.iter().filter(|(o, _)| o.contains("wxsummaryvalue")).map(|(_, t)| t).collect();
    assert_eq!(vals.iter().filter(|t| **t == "\u{2014}").count(), 5, "every unset metric value is an em dash: {vals:?}");
    let units: Vec<&String> = runs.iter().filter(|(o, _)| o.contains("wxsummaryunit")).map(|(_, t)| t).collect();
    assert_eq!(units.iter().filter(|t| **t == "\u{2014} total").count(), 1, "precip total fallback: {units:?}");
    assert!(!boxes.iter().any(|o| o.contains("wxhourblock")), "no hourly block without hours");
}

// --- F3g-wxdone: the metric glyphs, the notes card and the hourly disclosure ------------------

#[test]
fn the_five_summary_cards_paint_the_js_metric_card_glyphs() {
    let rp = replay();
    let b = base(1024.0, 600.0);
    let pop = build_popup_weather(&facts(), &table(1024, 600), &b, &mut rp.borrow_mut());
    let scene = b.with_items(pop.items.clone());
    let glyphs: Vec<(String, [f32; 4], f32, String)> = svg_full(&scene)
        .into_iter()
        .filter(|(o, _, _, _)| o.contains("div.row.wxsummaryrow[") && o.ends_with("svg[0]"))
        .collect();
    assert_eq!(glyphs.len(), 5, "one `wxMetricIcon(row.key)` per card (`weather-icons.js:287`)");
    // `showWxDayPopup`'s row order -> the row's `key` (`:338-344`).
    for (k, kind) in ["precipTotal", "wind", "uv", "sunrise", "sunset"].iter().enumerate() {
        let (o, r, op, svg) = &glyphs[k];
        assert!(o.contains(&format!("div.row.wxsummaryrow[{k}]")), "card {k} owns its glyph: {o}");
        assert_eq!((r[2], r[3]), (22.0, 22.0), "`.wxstaticon` 22x22 (`popups-alerts-maps.css:254`)");
        assert!((op - 0.78).abs() < 1e-6, "`opacity:.78` (`:254`): {op}");
        // The art is the JS table's, with `currentColor` resolved to the card's `color:var(--fg)`.
        assert_eq!(svg, &popup_weather_icons::svg(kind, "rgb(232, 232, 234)", 22.0), "card {k} art");
        assert!(!svg.contains("currentColor"), "the art's `currentColor` is resolved before paint");
    }
    // Distinct art per kind, and none of it is one of the five weather-icon sets.
    assert_ne!(popup_weather_icons::art("wind"), popup_weather_icons::art("uv"));
    for kind in ["precipTotal", "wind", "uv", "sunrise", "sunset"] {
        assert!(!icons::js_markup(icons::Style::Soft, "partly").contains(popup_weather_icons::art(kind)));
    }
    // `wxMetricIcon` falls back to `other` for a kind the table does not name (`:308-310`).
    assert_eq!(popup_weather_icons::art("nope"), popup_weather_icons::art("other"));
    // The wide tier sizes the same art at 24 px (`:288`).
    let bw = base(1440.0, 900.0);
    let wide = build_popup_weather(&facts(), &table(1440, 900), &bw, &mut rp.borrow_mut());
    let ws = bw.with_items(wide.items.clone());
    let sizes: Vec<f32> = svg_full(&ws).into_iter()
        .filter(|(o, _, _, _)| o.contains("div.row.wxsummaryrow[") && o.ends_with("svg[0]"))
        .map(|(_, r, _, _)| r[2]).collect();
    assert_eq!(sizes, vec![24.0; 5], "`.wxstaticon` 24x24 on the wide tier (`:288`)");
}

#[test]
fn the_day_popup_paints_no_aqi_because_the_js_day_popup_has_none() {
    // The payload: AQI is its own endpoint (`GET /api/weather/aqi`, `weather.js:29-44` ->
    // `data/model.rs::Aqi::us_aqi`), never a `WX.daily` key, and `showWxDayPopup` never reads it.
    let rp = replay();
    let b = base(1024.0, 600.0);
    let pop = build_popup_weather(&facts(), &table(1024, 600), &b, &mut rp.borrow_mut());
    let scene = b.with_items(pop.items.clone());
    let aqi: Vec<String> = text_runs(&scene)
        .into_iter()
        .map(|(_, t, _, _)| t)
        .filter(|t| t.to_ascii_lowercase().contains("aqi"))
        .collect();
    assert!(aqi.is_empty(), "the day popup paints no AQI row the JS does not have: {aqi:?}");

    // The spec itself: no AQI anywhere inside `showWxDayPopup`.
    let js = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../ui/js/weather-icons.js")).expect("weather-icons.js");
    let start = js.find("function showWxDayPopup").expect("showWxDayPopup");
    let end = start + js[start..].find("\n}").expect("function end");
    assert!(!js[start..end].to_ascii_lowercase().contains("aqi"), "showWxDayPopup reads no AQI");
    // ... and the one surface that DOES paint it is `#wxnow`'s pill (`weather-now.js:52`).
    let now = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../ui/js/weather-now.js")).expect("weather-now.js");
    assert!(now.contains("\"AQI \"") && now.contains("aqiCategory"), "AQI lives in the #wxnow pill");
}

#[test]
fn the_source_notes_card_paints_every_note_and_disappears_when_empty() {
    let rp = replay();
    // The wide tier: the card is the LAST block in `#popbody`. At 1440x900 the day fits, so the
    // card is visible without scrolling; on an overflowing day the body scrolls it into view
    // (`tests/popup_weather_scroll.rs`, F3g-wxscroll). 1440x900 is the tier the kiosk runs at.
    let b = base(1440.0, 900.0);
    let mut f = facts();
    f.notes = vec![
        "This day uses 2 of 3 available sources.".into(),
        "High: 2/3 sources used, 1 outlier ignored".into(),
        "Only stale provider data was available for this day.".into(),
        "Hourly: 24 hours from 2 sources \u{2014} no shared timestamps, so one provider's hours are shown. This row is deliberately long enough that it cannot fit on one line at the wide tier's card width.".into(),
    ];
    let pop = build_popup_weather(&f, &table(1440, 900), &b, &mut rp.borrow_mut());
    let scene = b.with_items(pop.items.clone());
    let boxes = box_items(&scene);
    let card = boxes.iter().find(|(o, _)| o.ends_with("div.wxsourcecompare.wxsourcenotes[1]")).expect("the notes card, after the hourly block");
    let runs = text_runs(&scene);
    assert!(runs.iter().any(|(o, t, _, _)| o.contains("div.wxsourcehead[0]") && t == "Source notes"),
        "the card's head (`weather-review-notes.js:41`)");
    for (i, note) in f.notes.iter().enumerate() {
        let painted: Vec<&String> = runs.iter().filter(|(o, _, _, _)| o.contains(&format!("div.row.wxnoterow[{i}]~t"))).map(|(_, t, _, _)| t).collect();
        assert!(!painted.is_empty(), "note {i} painted");
        // The card is one text node in the JS; the painter wraps it, so the runs rejoin on a space.
        let joined = painted.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" ");
        assert_eq!(joined.split_whitespace().collect::<Vec<_>>().join(" "), note.split_whitespace().collect::<Vec<_>>().join(" "),
            "note {i} text, wrapped not truncated");
    }
    assert!(runs.iter().filter(|(o, _, _, _)| o.contains("div.row.wxnoterow[3]")).count() > 1, "a long note wraps");
    // Below the hourly block, inside the panel.
    let hour = boxes.iter().find(|(o, _)| o.contains("div.wxhourblock[0]")).expect("hourly block");
    assert!(card.1[1] >= hour.1[1] + hour.1[3], "the notes card follows the hourly rows: {card:?} vs {hour:?}");
    let [px, py, pw, ph] = pop.panel;
    let c = [card.1[0] as f64, card.1[1] as f64, card.1[2] as f64, card.1[3] as f64];
    assert!(c[0] >= px && c[0] + c[2] <= px + pw && c[1] >= py && c[1] + c[3] <= py + ph,
        "the card stays inside the panel");

    // No notes -> no card at all (`weather-review-notes.js:39`).
    let none = build_popup_weather(&facts(), &table(1440, 900), &b, &mut rp.borrow_mut());
    let s2 = b.with_items(none.items.clone());
    assert!(!box_items(&s2).iter().any(|(o, _)| o.contains("wxsourcenotes")), "an empty note list paints no card");
}

#[test]
fn the_hourly_toggle_expands_to_every_hour_and_flips_its_label() {
    let rp = replay();
    let b = base(1024.0, 900.0);
    let mut f = facts();
    f.hours = (0..9).map(|i| hour(&format!("{i:02}:00"), 2, 40.0, 0.0)).collect();
    let closed = build_popup_weather(&f, &table(1024, 900), &b, &mut rp.borrow_mut());
    let open = build_popup_weather_expanded(&f, &table(1024, 900), &b, &mut rp.borrow_mut());
    let rows = |p: &WeatherPopup| {
        let s = b.with_items(p.items.clone());
        box_items(&s).into_iter()
            .filter(|(o, _)| o.rsplit('>').next().map(|x| x.starts_with("div.row.hourrow.wxhourrow")).unwrap_or(false))
            .count()
    };
    assert_eq!(rows(&closed), 5, "`compactHourlyIndexes(9, 6)`: step 2 -> 0,2,4,6,8");
    assert_eq!(rows(&open), 9, "`render(true)` paints ALL of `idxs` (`weather-icons.js:243`)");
    let label = |p: &WeatherPopup| -> Vec<String> {
        let s = b.with_items(p.items.clone());
        text_runs(&s).into_iter().filter(|(o, _, _, _)| o.ends_with("button.wxhourtoggle[0]~t0")).map(|(_, t, _, _)| t).collect()
    };
    assert_eq!(label(&closed), vec!["Show hourly"], "the button's initial label (`:234`)");
    assert_eq!(label(&open), vec!["Show fewer"], "`expanded?\"Show fewer\":\"Show hourly\"` (`:262`)");
    // The button exists only when the day publishes more than six hours (`:237`).
    let six = build_popup_weather(&facts(), &table(1024, 900), &b, &mut rp.borrow_mut());
    assert!(six.toggle.is_none(), "six hours -> no disclosure");
    assert_eq!(label(&six), Vec::<String>::new());
    // `render(expanded)` sets `textContent` (`weather-icons.js:262`), so the pill RESIZES with the
    // label: its RIGHT edge is what stays put (the head is `justify-content:space-between`). The two
    // captures pin both widths — 107 (`Show hourly`, 11 chars) and 100 (`Show fewer`, 10) at 12 px
    // DM Mono's whole-px advance of 7 (`wxdaycol` / `wxday`).
    let (c, o) = (closed.toggle.expect("closed toggle"), open.toggle.expect("open toggle"));
    assert_eq!(c[0] + c[2], o[0] + o[2], "the toggle's right edge is anchored in both views");
    assert_eq!((c[2], o[2]), (107.0, 100.0), "11 chars -> 107 px, 10 chars -> 100 px");
    let t = closed.toggle.unwrap();
    let [px, py, pw, ph] = closed.panel;
    assert!(t[0] >= px && t[0] + t[2] <= px + pw && t[1] >= py && t[1] + t[3] <= py + ph,
        "toggle {t:?} inside the panel {:?}", closed.panel);
    assert!((t[3] - 48.0).abs() < 0.01, "`min-height:48px` (`touch-radar.css:15`, over `:142`)");
}

#[test]
fn the_hourly_toggle_is_idempotent_and_switches_through_the_overlay_slot() {
    use dashgo_kiosk::kiosk::overlay::{on_tap, Overlay, OverlayKind, OverlaySlot};
    let rp = replay();
    let b = base(1024.0, 900.0);
    let mut f = facts();
    f.hours = (0..9).map(|i| hour(&format!("{i:02}:00"), 2, 40.0, 0.0)).collect();
    let set = wxpop::views(&f, &table(1024, 900), &b, &mut rp.borrow_mut());
    assert_eq!(set.active, 0, "`render(false)` first (`weather-icons.js:259`)");
    let toggle = set.views[0].toggles[0].1;
    let open_toggle = set.views[1].toggles[0].1;
    assert_eq!(set.views[0].toggles[0].0, 1, "the closed view's button selects the open view");
    assert_eq!(set.views[1].toggles[0].0, 0, "and the open view's button collapses it back");

    // Idempotent: presenting the view that is already presented changes nothing.
    let mut o = Overlay::new(OverlayKind::WeatherPopup, Vec::new(), set.views[0].panel).with_views(set);
    assert!(o.select(1), "expand");
    let expanded_len = o.items().len();
    assert!(!o.select(1), "`if(key!==selected)` never re-renders (`event-popup.js:344`)");
    assert_eq!(o.items().len(), expanded_len, "a repeated select paints nothing new");
    assert!(o.select(0), "collapse");
    let compact_len = o.items().len();
    assert!(expanded_len > compact_len, "the expanded list is longer: {expanded_len} vs {compact_len}");

    // The slot: a tap on the button switches the presented list and bumps the stamp.
    let set = wxpop::views(&f, &table(1024, 900), &b, &mut rp.borrow_mut());
    let mut slot = OverlaySlot::new();
    slot.open(Overlay::new(OverlayKind::WeatherPopup, Vec::new(), set.views[0].panel).with_views(set));
    let (cx, cy) = (toggle[0] + toggle[2] / 2.0, toggle[1] + toggle[3] / 2.0);
    let g0 = slot.stamp();
    assert_eq!(slot.active().unwrap().items().len(), compact_len, "compact first (`:259`)");
    assert!(on_tap(&mut slot, cx, cy), "an inside tap is consumed");
    assert_eq!(slot.active().unwrap().active_view(), Some(1), "expanded");
    assert_ne!(slot.stamp(), g0, "the frame recomposes");
    assert_eq!(slot.active().unwrap().items().len(), expanded_len, "the presented display list changed");
    // `#pop` is vertically centred, so a taller expanded list lifts the button: the collapse tap
    // lands where the EXPANDED view paints it (the slot hit-tests the view being presented).
    let (ox, oy) = (open_toggle[0] + open_toggle[2] / 2.0, open_toggle[1] + open_toggle[3] / 2.0);
    on_tap(&mut slot, ox, oy);
    assert_eq!(slot.active().unwrap().active_view(), Some(0), "tapping again collapses");
    assert_eq!(slot.active().unwrap().items().len(), compact_len, "back to the compact list");
    // A tap outside the panel still dismisses, and a closed slot consumes nothing.
    on_tap(&mut slot, 4.0, 4.0);
    assert!(!slot.is_open(), "outside tap closes");
    assert!(!on_tap(&mut slot, cx, cy), "a closed slot consumes nothing");
}
