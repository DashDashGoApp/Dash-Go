//! FX8f gate — NOTHING a popup paints may land outside its `#pop` border box, at ANY scroll
//! offset.
//!
//! 1.5.26 makes `#pop` the one native scroll root for the event/weather/message popups
//! (`popups-alerts-maps.css:11-19` @ v1.5.26: `overflow-y:auto;overflow-x:hidden;
//! overscroll-behavior:contain`) and the day timeline overrides it with
//! `#pop.daytimelinepop #popbody{overflow-y:auto}` (`day-timeline-popup.css:9-15`). In every case
//! the port CLIPS its content in SCREEN space: scrolling moves the contents layer under a fixed
//! port, so a scroll can never change a pixel outside the panel.
//!
//! The gate is a PIXEL gate, because that is the only way to see it: the port clip lives on the
//! item, and the painter decides what it honours. Each case paints the SAME popup at two scroll
//! offsets and requires the frames to be byte-identical OUTSIDE the panel's border box. The panel,
//! its 60 px shadow reach and the sticky head do not move between the two builds, so they cancel
//! exactly — no tolerance, no shadow heuristic — while `Show hourly` and the scroll move every row
//! of the body. Non-vacuity is asserted too: the two frames MUST differ inside the port.
//!
//! The three surfaces are the three scroll shapes the family has:
//! * the WEATHER DAY popup — `#pop.weatherpop` scrolls the PANEL under a sticky `#pophead`
//!   (`popups-alerts-maps.css:24-25,280`), driven here through the real slot seam (`wxpop::open`,
//!   the `Show hourly` tap, the wheel);
//! * the DAY popup's TIMELINE — `#popbody` is its own scroll root (`day-timeline-popup.css:9-15`),
//!   scrolled through `popscroll::painted`, the exact function the slot composes with;
//! * the EVENT popup — FX8c's `#pop.eventpop` scroll root, its head NOT sticky, so the whole column
//!   travels (`event-popup-compact.css:1-7`).
use std::cell::RefCell;
use std::sync::Arc;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::overlay::{on_key, on_tap, OverlaySlot};
use dashgo_kiosk::kiosk::popscroll::{self, ScrollBox};
use dashgo_kiosk::kiosk::wxpop;
use dashgo_kiosk::layout::day_timeline::build_day_model;
use dashgo_kiosk::render::{load_faces, Item, Replay, Scene};
use dashgo_kiosk::scene_build::{box_items, build_popup_day, build_popup_event, DayText, DayView, EventFacts};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::pin_today;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};
use tiny_skia::Pixmap;

const VW: f64 = 1024.0;
const VH: f64 = 900.0;

fn replay() -> Option<RefCell<Replay>> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(RefCell::new(Replay::new(load_faces(&dir))))
}

/// The 1024x900 page the popup opens over: one body box (viewport + V2 owner root), which is all
/// the popup builders read (`frame_of`). The `profile-lite` tier matches the owner's dev device.
fn base() -> Scene { base_at(VW, VH) }

fn base_at(vw: f64, vh: f64) -> Scene {
    let body = "html.profile-lite[0]>body[0]";
    let item = json!({
        "k": "b", "r": [0.0, 0.0, vw, vh], "owner": body, "pos": 0, "op": 1, "bg": "rgb(10,10,13)",
        "bw": [0, 0, 0, 0], "rad": [0, 0, 0, 0], "bs": ["none", "none", "none", "none"],
        "bc": ["rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)"],
    });
    Scene::from_json(&json!({ "bodyBg": "rgb(10,10,13)", "items": [item] }))
}

/// The theme table the popups resolve against: the committed S2 styles with the dark palette's
/// custom properties installed (the F25-5 seam — `--panel` is the raw wash, which is what the
/// opacity gate is about; the clip is independent of it).
fn table() -> StyleTable {
    let mut t = StyleTable::load(&std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/styles_1920x1080.json"))
        .expect("S2 style table");
    for (k, v) in [
        ("--accent", "#7fd6a8"), ("--bg", "#0a0a0d"), ("--dim", "#8a8a93"), ("--dimmer", "#6c6c76"),
        ("--endtime", "#8f9bc5"), ("--fg", "#e8e8ea"), ("--line", "#43454f"), ("--line-soft", "#303239"),
        ("--panel", "rgba(255,255,255,0.045)"),
    ] {
        t.vars.insert(k.to_string(), v.to_string());
    }
    t
}

fn paint(items: &[Arc<Item>], base: &Scene, rp: &RefCell<Replay>) -> Pixmap {
    let sc = base.with_items(items.to_vec());
    let mut r = rp.borrow_mut();
    r.paint(&sc);
    r.pm.clone()
}

fn px(pm: &Pixmap, x: i32, y: i32) -> [u8; 4] {
    let i = ((y as usize) * pm.width() as usize + x as usize) * 4;
    let d = pm.data();
    [d[i], d[i + 1], d[i + 2], d[i + 3]]
}

/// `(outside, inside)` differing-pixel counts between two frames, split on the panel's border box,
/// plus the first outside miss.
fn compare(a: &Pixmap, b: &Pixmap, panel: [f64; 4], vw: i32, vh: i32) -> (usize, usize, Option<(i32, i32, [u8; 4], [u8; 4])>) {
    let (mut out, mut inn, mut first) = (0, 0, None);
    for y in 0..vh {
        for x in 0..vw {
            if px(a, x, y) == px(b, x, y) { continue }
            let inside = (x as f64) >= panel[0] && (x as f64) < panel[0] + panel[2]
                && (y as f64) >= panel[1] && (y as f64) < panel[1] + panel[3];
            if inside { inn += 1; continue; }
            out += 1;
            first.get_or_insert((x, y, px(a, x, y), px(b, x, y)));
        }
    }
    (out, inn, first)
}

fn check_vp(name: &str, top: &Pixmap, scrolled: &Pixmap, panel: [f64; 4], vw: i32, vh: i32) {
    let (vw, vh) = (vw, vh);
    let (out, inn, first) = compare(top, scrolled, panel, vw, vh);
    assert!(inn > 0, "{name}: the scroll moved NOTHING inside the panel — the case is vacuous");
    assert_eq!(out, 0,
        "{name}: {out} pixels OUTSIDE the #pop border box changed when the body scrolled (first at \
         {first:?}) — 1.5.26 clips the port in SCREEN space \
         (popups-alerts-maps.css:11-19, day-timeline-popup.css:9-15)");
}

fn check(name: &str, top: &Pixmap, scrolled: &Pixmap, panel: [f64; 4]) {
    check_vp(name, top, scrolled, panel, VW as i32, VH as i32);
}

// --- (1) the WEATHER DAY popup, through the slot seam -------------------------------------

fn weather_data(hours: usize) -> DashboardData {
    let mut d = DashboardData::default();
    d.settings.raw = json!({ "timezone": "America/Chicago" });
    let time: Vec<String> = (0..hours).map(|h| format!("2026-11-25T{:02}:00", h % 24)).collect();
    d.weather.raw = json!({
        "daily": { "time": ["2026-11-25"], "weather_code": [61],
            "temperature_2m_max": [44.6], "temperature_2m_min": [31.2],
            "apparent_temperature_max": [38.0], "precipitation_probability_max": [60.0],
            "precipitation_sum": [3.0], "wind_speed_10m_max": [12.4], "uv_index_max": [4.0],
            "sunrise": ["2026-11-25T06:52"], "sunset": ["2026-11-25T16:31"] },
        "hourly": { "time": time, "weather_code": vec![61; hours],
            "temperature_2m": (0..hours).map(|h| 40.0 + (h % 9) as f64).collect::<Vec<f64>>(),
            "precipitation_probability": vec![35.0; hours] },
    });
    d
}

#[test]
fn the_weather_popup_paints_nothing_outside_its_frame_at_any_scroll() {
    let Some(rp) = replay() else { return };
    let z = Zone::load_named("America/Chicago");
    let b = base();
    let t = table();
    let mut slot = OverlaySlot::new();
    assert!(wxpop::open(&mut slot, &weather_data(24), 0, &z, Some(&t), &b, &mut rp.borrow_mut()), "the weather popup opened");

    // `Show hourly` — `render(true)` (`weather-icons.js:243`), the tap the owner pressed.
    let tg = box_items(&b.with_items(slot.active().unwrap().painted())).into_iter()
        .find(|(o, _)| o.ends_with(">button.wxhourtoggle[0]")).map(|(_, r)| r).expect("the disclosure button");
    let (cx, cy) = ((tg[0] + tg[2] / 2.0) as f64, (tg[1] + tg[3] / 2.0) as f64);
    assert!(on_tap(&mut slot, cx, cy), "the disclosure tap is consumed");
    assert_eq!(slot.active().unwrap().active_view(), Some(1), "the expanded view is presented");

    let panel = slot.active().unwrap().rect();
    let body = slot.active().unwrap().scroll().unwrap().body;
    let top = paint(&slot.active().unwrap().painted(), &b, &rp);

    // The body scrolled to its END (`overscroll-behavior:contain` clamps it).
    let (bx, by) = ((body[0] + body[2] / 2.0) as f64, (body[1] + body[3] / 2.0) as f64);
    for _ in 0..40 { assert!(on_key(&mut slot, &InputEvent::Wheel { x: bx, y: by, up: false })); }
    let s = slot.active().unwrap().scroll().unwrap().clone();
    assert_eq!(s.offset, s.max(), "the body is at its end");
    assert!(s.max() > 200.0, "24 hours overflow the clamped body: max scroll {}", s.max());
    let end = paint(&slot.active().unwrap().painted(), &b, &rp);
    check("weather popup, Show hourly at max scroll", &top, &end, panel);

    // ... and back at the MIDDLE, so the gate is not satisfied by one lucky end state.
    assert!(slot.scroll_by(-(s.max() / 2.0)));
    let mid = paint(&slot.active().unwrap().painted(), &b, &rp);
    check("weather popup, Show hourly at half scroll", &top, &mid, panel);
}

// --- (2) the DAY popup's timeline ---------------------------------------------------------

fn day_model() -> (dashgo_kiosk::layout::day_timeline::DayModel, Value, i64) {
    let mut evs_payload = Vec::new();
    // Fourteen timed rows: more than a 1080-high timeline holds, so the body really scrolls.
    for k in 0..14i64 {
        let start = 1795086000000i64 + k * 3600_000;
        evs_payload.push(json!({
            "startMs": start, "endMs": start + 3000_000,
            "title": format!("Row {k}"), "color": if k % 2 == 0 { "#e0524f" } else { "#4f6ad8" },
        }));
    }
    evs_payload.push(json!({ "startMs": 1795068000000i64, "allDay": true, "title": "Bin Day", "color": "#d9c074" }));
    let pay = json!({ "pin": [2026, 10, 19, 12, 0, 0], "day": { "d": 0, "events": evs_payload } });
    let z = Zone::load_named("America/Chicago");
    let today = pin_today(&z, pay["pin"].as_array().unwrap());
    let day = pay["day"].clone();
    let day_ms = z.add_days_ms(today, day["d"].as_i64().unwrap_or(0));
    let evs: Vec<(i64, Option<i64>, bool)> = day["events"].as_array().unwrap().iter()
        .map(|e| (e["startMs"].as_i64().unwrap(), e["endMs"].as_i64(), e["allDay"].as_bool().unwrap_or(false)))
        .collect();
    (build_day_model(&z, day_ms, &evs, VW, VH), day, day_ms)
}

#[test]
fn the_day_popup_timeline_paints_nothing_outside_its_frame_at_any_scroll() {
    let Some(rp) = replay() else { return };
    let b = base();
    let t = table();
    let z = Zone::load_named("America/Chicago");
    let (model, day, day_ms) = day_model();
    let dt = DayText::of(&day, day_ms, &z);
    let pop = { let mut r = rp.borrow_mut(); build_popup_day(&model, &dt, &t, &b, &mut r) };
    let v = pop.views.iter().find(|v| v.view == DayView::Timeline).expect("the Timeline view");

    // The view's OWN `#popbody` port — the `ScrollBox` the slot composes this view with.
    let mut sb = ScrollBox {
        body: [v.body[0] as f32, v.body[1] as f32, v.body[2] as f32, v.body[3] as f32],
        content_h: v.content_h as f32, base: v.base as f32, offset: v.base as f32, key: v.key.clone(),
    };
    let top = paint(&popscroll::painted(&v.items, Some(&sb)), &b, &rp);
    let max = sb.max();
    assert!(max > 200.0, "the timeline body scrolls: max {max} (content {} in port {})", sb.content_h, v.body[3]);
    assert!(sb.set(v.base as f32 + max), "scrollTop reaches the end");
    let end = paint(&popscroll::painted(&v.items, Some(&sb)), &b, &rp);
    check("day popup timeline at max scroll", &top, &end, v.panel);
}

// --- (3) the EVENT popup ------------------------------------------------------------------

#[test]
fn the_event_popup_paints_nothing_outside_its_frame_at_any_scroll() {
    let Some(rp) = replay() else { return };
    // 1024x600: the compact panel clamps (`max-height:calc(100vh - 24px)`,
    // `event-popup-compact.css:1-7`) and `#pop.eventpop` really becomes a scroll root.
    let b = base_at(1024.0, 600.0);
    let t = table();
    let z = Zone::load_named("America/Chicago");
    let facts = EventFacts {
        title: "Studio Session".into(),
        start_ms: 1795100400000, end_ms: Some(1795105800000), all_day: false,
        location: "Room 2".into(),
        // Long enough that the compact panel clamps and `#pop.eventpop` becomes a scroll root.
        description: (0..40).map(|k| format!("Line {k} of a synthetic description.")).collect::<Vec<_>>().join(" "),
        calendar: "Studio".into(),
        writeback: true, writeback_recurring: false, writeback_pin: false, writeback_note: None,
        writeback_input: None,
    };
    let ev = { let mut r = rp.borrow_mut(); build_popup_event(&facts, &z, &t, &b, &mut r) };
    let mut sb = ev.scroll.clone().expect("the event popup's `#pop.eventpop` scroll root");
    let top = paint(&popscroll::painted(&ev.items, Some(&sb)), &b, &rp);
    let max = sb.max();
    assert!(max > 100.0, "the event popup scrolls: max {max} of content {}", sb.content_h);
    assert!(sb.set(max), "scrollTop reaches the end");
    let end = paint(&popscroll::painted(&ev.items, Some(&sb)), &b, &rp);
    check_vp("event popup at max scroll", &top, &end, ev.panel, 1024, 600);
}
