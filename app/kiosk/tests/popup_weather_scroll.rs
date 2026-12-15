//! F3g-wxscroll — the WEATHER DAY POPUP's `#popbody` is a SCROLL viewport, not a cropped picture.
//!
//! The spec: `#pop{max-height:82vh;min-height:0;overflow-y:auto;overflow-x:hidden;
//! scrollbar-width:none;touch-action:pan-y;overscroll-behavior:contain}` with the sticky
//! `#pophead` (`popups-alerts-maps.css:11-21`, `:24-25`) — the PANEL is the one native modal
//! scroll root for the event/weather/message popups (`:16-19`); `#pop.weatherpop` keeps `max-height`
//! at 86vh only on the wide tier (`:280`). `#popbody` (`:39`) has no overflow rule of its own.
//! `showWxDayPopup` (`weather-icons.js:311-355`) never assigns `scrollTop`, and its hourly
//! disclosure only `replaceChildren`s the rows (`:257-266`), so the toggle KEEPS the scroll
//! position (the browser clamps it to the new extents) — the rule these gates pin.
//!
//! At 1024x900 the clamp is 82vh = 738 px. What is pinned here:
//! * an expanded day (every hour) stops the panel at the clamp, and the content beyond it is
//!   reachable — not clipped away;
//! * a wheel notch and a drag move the body rows by the EXACT delta, and neither can pass either
//!   end (`overscroll-behavior:contain`);
//! * the hourly disclosure is flow content of `#popbody` (`:141`, no `position:sticky`), so at an
//!   offset it is tapped where it is PAINTED, not where the unscrolled build put it;
//! * a short collapsed day neither clamps nor scrolls (the extent is 0 and the painted list is the
//!   built list, `Arc` for `Arc`).
use std::cell::RefCell;
use std::sync::Arc;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::overlay::{on_key, on_tap, OverlaySlot};
use dashgo_kiosk::kiosk::surfaces;
use dashgo_kiosk::kiosk::wxpop;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::box_items;
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

fn replay() -> Option<RefCell<Replay>> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(RefCell::new(Replay::new(load_faces(&dir))))
}

fn box_item(owner: &str, r: [f64; 4]) -> Value {
    json!({
        "k": "b", "r": r, "owner": owner, "pos": 0, "op": 1,
        "bw": [0, 0, 0, 0], "rad": [0, 0, 0, 0],
        "bs": ["none", "none", "none", "none"],
        "bc": ["rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)"],
    })
}

/// The 1024x900 dashboard the popup opens over: a body box (viewport + V2 owner root) is all the
/// builder reads (`popup_weather::frame_of`).
fn base() -> Scene {
    let body = "html.profile-lite[0]>body[0]";
    Scene::from_json(&json!({
        "bodyBg": "rgb(10,10,13)",
        "items": [
            box_item(body, [0.0, 0.0, 1024.0, 900.0]),
            box_item(&format!("{body}>div.app[0]"), [0.0, 0.0, 1024.0, 900.0]),
        ],
    }))
}

/// The S2 table with no popup entries: the builder falls back to the basic palette.
fn table() -> StyleTable {
    let text = r#"{"viewport":{"w":1024,"h":900},"profile":"base","engine":"webkit-2.52.6","elements":[],"signatures":{},"ambiguousBaseSignatures":0}"#;
    StyleTable::parse(text).expect("minimal style table parses")
}

/// One forecast day (2026-11-25) with `hours` synthetic hourly rows, every field `showWxDayPopup`
/// reads present so nothing falls back to a dash.
fn data(hours: usize) -> DashboardData {
    let mut d = DashboardData::default();
    d.settings.raw = json!({ "timezone": "America/Chicago" });
    let time: Vec<String> = (0..hours).map(|h| format!("2026-11-25T{:02}:00", h % 24)).collect();
    d.weather.raw = json!({
        "daily": {
            "time": ["2026-11-25"],
            "weather_code": [61],
            "temperature_2m_max": [44.6],
            "temperature_2m_min": [31.2],
            "apparent_temperature_max": [38.0],
            "precipitation_probability_max": [60.0],
            "precipitation_sum": [3.0],
            "wind_speed_10m_max": [12.4],
            "uv_index_max": [4.0],
            "sunrise": ["2026-11-25T06:52"],
            "sunset": ["2026-11-25T16:31"],
        },
        "hourly": {
            "time": time,
            "weather_code": vec![61; hours],
            "temperature_2m": (0..hours).map(|h| 40.0 + (h % 9) as f64).collect::<Vec<f64>>(),
            "precipitation_probability": vec![35.0; hours],
        },
    });
    d
}

/// `#pop{max-height:82vh}` at 900 px.
const CLAMP_900: f32 = 738.0;

struct Open {
    slot: OverlaySlot,
    base: Scene,
    table: StyleTable,
    z: Zone,
}

/// Open the weather popup for the day through the loop's own trigger (`wxpop::open`, which is what
/// `surfaces::dispatch` calls) — so the wiring under test is the wired one.
fn open(rp: &mut Replay, hours: usize) -> Open {
    let z = Zone::load_named("America/Chicago");
    let b = base();
    let t = table();
    let mut slot = OverlaySlot::new();
    assert!(wxpop::open(&mut slot, &data(hours), 0, &z, Some(&t), &b, rp), "the weather popup opened");
    Open { slot, base: b, table: t, z }
}

impl Open {
    fn painted(&self) -> Scene {
        self.base.with_items(self.slot.active().expect("open").painted())
    }

    fn box_of(&self, suffix: &str) -> Option<[f32; 4]> {
        let want = format!(">{suffix}");
        box_items(&self.painted()).into_iter().find(|(o, _)| o.ends_with(&want)).map(|(_, r)| r)
    }

    /// `#pop`'s own box (`Kind::Box.r` — the slot's `rect()` is the shadow-inflated bbox).
    fn panel(&self) -> [f32; 4] {
        self.box_of("div.weatherpop#pop[0]").expect("#pop panel box")
    }

    fn scroll(&self) -> (f32, f32, f32, [f32; 4]) {
        let s = self.slot.active().and_then(|o| o.scroll()).expect("a scroll port");
        (s.offset, s.base, s.max(), s.body)
    }

    /// Every painted `.hourrow.wxhourrow` box, in row order.
    fn hour_rows(&self) -> Vec<[f32; 4]> {
        let mut rows: Vec<(usize, [f32; 4])> = box_items(&self.painted())
            .into_iter()
            .filter_map(|(o, r)| {
                let last = o.rsplit('>').next()?;
                let k = last.strip_prefix("div.row.hourrow.wxhourrow[")?.strip_suffix(']')?.parse().ok()?;
                Some((k, r))
            })
            .collect();
        rows.sort_by_key(|(k, _)| *k);
        rows.into_iter().map(|(_, r)| r).collect()
    }

    /// The disclosure button's PAINTED box (it travels with the body content).
    fn toggle(&self) -> [f32; 4] {
        self.box_of("button.wxhourtoggle[0]").expect("the disclosure button")
    }

    /// Press the disclosure once: compact -> expanded (`render(true)`).
    fn expand(&mut self) {
        let t = self.toggle();
        let (cx, cy) = ((t[0] + t[2] / 2.0) as f64, (t[1] + t[3] / 2.0) as f64);
        assert!(on_tap(&mut self.slot, cx, cy), "the disclosure tap is consumed");
        assert_eq!(self.slot.active().unwrap().active_view(), Some(1), "the expanded view is presented");
    }
}

#[test]
fn the_expanded_day_clamps_the_panel_at_82vh_and_scrolls_the_body() {
    let Some(rp) = replay() else { return };
    let mut o = open(&mut rp.borrow_mut(), 24);
    o.expand();

    let [px, py, pw, ph] = o.panel();
    assert!((ph - CLAMP_900).abs() <= 1.0, "the panel stops at 82vh of 900 ({CLAMP_900} px), got {ph} at {px},{py} {pw}x{ph}");
    assert!(py + ph <= 900.0 + 0.01, "the clamped panel is on screen");

    let (offset, base, max, body) = o.scroll();
    assert_eq!((offset, base), (0.0, 0.0), "a fresh open sits at the top (`showWxDayPopup` never sets scrollTop)");
    assert!(max > 200.0, "24 hours overflow the clamped body: max scroll {max}");
    assert!(body[3] < ph, "the body port is shorter than the panel (the head takes the rest)");
    assert!((body[0] - (px + 1.0)).abs() < 0.01 && (body[2] - (pw - 2.0)).abs() < 0.01, "the port is the panel's inner width");
    assert!(body[1] >= py + ph * 0.1 && body[1] + body[3] <= py + ph + 0.01, "the port sits inside the panel, below the head: body {body:?} panel {:?}", [px, py, pw, ph]);

    // The clamp is what makes the scroll necessary: at offset 0 the LAST row runs past the port
    // (this is the crop the popup used to show with no way down).
    let rows = o.hour_rows();
    assert_eq!(rows.len(), 24, "`render(true)` paints every hour: {}", rows.len());
    let last = *rows.last().unwrap();
    assert!(last[1] + last[3] > body[1] + body[3] + 1.0, "the last row sits below the fold: {last:?} vs body {body:?}");
}

#[test]
fn a_scroll_moves_the_body_rows_by_the_exact_delta() {
    let Some(rp) = replay() else { return };
    let mut o = open(&mut rp.borrow_mut(), 24);
    o.expand();
    let (_, base, max, body) = o.scroll();
    assert!(max > 200.0);

    let first = o.hour_rows()[0];
    let head = o.box_of("div#pophead[0]").expect("#pophead");
    assert!(o.slot.scroll_by(60.0), "a 60 px seek moves the picture");
    assert_eq!(o.scroll().0, base + 60.0, "`scrollTop` grew by exactly the delta");
    let moved = o.hour_rows()[0];
    assert!((moved[1] - (first[1] - 60.0)).abs() < 0.01, "the row travelled up by exactly 60 px: {first:?} -> {moved:?}");
    assert!((moved[0] - first[0]).abs() < 0.01 && (moved[2] - first[2]).abs() < 0.01, "and not sideways");

    // A wheel notch over the port is the popup's, and moves the same content by `WHEEL_NOTCH_PX`.
    let (cx, cy) = ((body[0] + body[2] / 2.0) as f64, (body[1] + body[3] / 2.0) as f64);
    assert!(on_key(&mut o.slot, &InputEvent::Wheel { x: cx, y: cy, up: false }), "a notch over the port belongs to the popup");
    assert_eq!(o.scroll().0, base + 160.0, "one notch = 100 px");
    let after = o.hour_rows()[0];
    assert!((after[1] - (first[1] - 160.0)).abs() < 0.01, "the whole body moved with it: {after:?}");
    // The head is sticky: it did NOT move.
    assert_eq!(o.box_of("div#pophead[0]").expect("#pophead"), head, "`position:sticky` head: the box is stable");
}

#[test]
fn both_ends_are_contained_and_the_last_row_is_reachable() {
    let Some(rp) = replay() else { return };
    let mut o = open(&mut rp.borrow_mut(), 24);
    o.expand();
    let (_, base, max, body) = o.scroll();
    let [_, panel_y, _, panel_h] = o.panel();
    let panel_bottom = panel_y + panel_h;
    let (cx, cy) = ((body[0] + body[2] / 2.0) as f64, (body[1] + body[3] / 2.0) as f64);

    // Bottom end: notches stop at `scrollHeight - clientHeight`, and the notch is still consumed.
    for _ in 0..30 { assert!(on_key(&mut o.slot, &InputEvent::Wheel { x: cx, y: cy, up: false })); }
    assert_eq!(o.scroll().0, max, "the bottom end held");
    assert!(!o.slot.scroll_by(10.0), "no motion past the end, no repaint");
    assert!(on_key(&mut o.slot, &InputEvent::Wheel { x: cx, y: cy, up: false }), "`overscroll-behavior:contain`: consumed, not chained");

    // The last row is painted whole, inside the port and inside #pop's border box.
    let last = *o.hour_rows().last().unwrap();
    assert!(last[1] + last[3] <= body[1] + body[3] + 0.5, "the last row ends at/above the port bottom: {last:?} vs {body:?}");
    assert!(last[1] + last[3] <= panel_bottom + 0.5, "and inside #pop ({panel_bottom})");
    let painted_last = o.painted().items.iter().filter(|i| i.owner.as_deref().is_some_and(|x| x.ends_with("div.row.hourrow.wxhourrow[23]"))).cloned().collect::<Vec<_>>();
    assert!(painted_last.iter().any(|i| i.bbox[3] - i.bbox[1] > 10.0), "row 23 has real painted bounds at max scroll");
    for it in o.painted().items.iter() {
        let inside = it.owner.as_deref().is_some_and(|o| o.contains(">div.weatherpop#pop[0]>"));
        assert!(!inside || it.bbox[3] <= panel_bottom + 0.5, "nothing inside #pop paints below it: {:?} {}", it.bbox, it.owner.as_deref().unwrap_or(""));
    }

    // Top end: a drag and a seek both clamp at 0, and the drag's release ends the gesture.
    assert!(o.slot.scroll_by(-10_000.0));
    assert_eq!(o.scroll().0, 0.0, "the top end held");
    assert!(!o.slot.scroll_by(-10.0), "already at the top: no change");
    let (px, py) = (body[0] as f64 + 4.0, cy);
    assert!(surfaces::tap(&mut o.slot, px, py, &o.z, Some(&o.table), &o.base, (1920.0, 1080.0), "lite", &mut rp.borrow_mut()), "the press is consumed as before");
    assert_eq!(o.scroll().0, base, "arming a drag does not scroll by itself");
    assert!(on_key(&mut o.slot, &InputEvent::PointerMove { button: 1, x: px, y: py + 900.0, t_ms: 10 }), "the drag move is consumed");
    assert_eq!(o.scroll().0, 0.0, "a drag past the top stops at 0 (no rubber band, no chain)");
    assert!(on_key(&mut o.slot, &InputEvent::PointerUp { button: 1, x: px, y: 0.0, t_ms: 20 }), "the release ends the gesture");
}

#[test]
fn the_hourly_toggle_stays_tappable_at_a_scrolled_offset() {
    let Some(rp) = replay() else { return };
    let mut o = open(&mut rp.borrow_mut(), 24);
    o.expand();
    // The button's position in the EXPANDED view at offset 0 — the same build, unscrolled.
    let unscrolled = o.toggle();
    let (_, base, _, body) = o.scroll();
    assert!(o.slot.scroll_by(120.0));
    assert_eq!(o.scroll().0, base + 120.0);

    // `.wxhourhead` is flow content of `#popbody` (`popups-alerts-maps.css:141`, no sticky), so
    // the button is painted 120 px higher — the tap is tested at the PAINTED rect.
    let moved = o.toggle();
    assert!((moved[1] - (unscrolled[1] - 120.0)).abs() < 0.01, "the disclosure travelled with the content: {unscrolled:?} -> {moved:?}");
    assert!(moved[1] >= body[1], "and is still inside the port at this offset");

    // Where the unscrolled build put it there is nothing to press any more: the tap is consumed
    // (inside `#pop`) but selects nothing.
    let (sx, sy) = ((unscrolled[0] + unscrolled[2] / 2.0) as f64, (unscrolled[1] + unscrolled[3] / 2.0) as f64);
    assert!(on_tap(&mut o.slot, sx, sy), "an inside tap is consumed");
    assert_eq!(o.slot.active().unwrap().active_view(), Some(1), "the stale rect is not the button");

    let (mx, my) = ((moved[0] + moved[2] / 2.0) as f64, (moved[1] + moved[3] / 2.0) as f64);
    assert!(on_tap(&mut o.slot, mx, my), "the painted button's tap is consumed");
    assert_eq!(o.slot.active().unwrap().active_view(), Some(0), "and it collapses the list");
    // The JS never resets `#pop`'s scrollTop on the toggle; it carries (clamped to the new extent).
    let (carried, _, max, _) = o.scroll();
    assert!((carried - 120.0f32.min(max)).abs() < 0.01, "the offset carried over, clamped: {carried} of max {max}");
}

#[test]
fn a_collapsed_short_day_does_not_clamp_or_scroll() {
    let Some(rp) = replay() else { return };
    let mut o = open(&mut rp.borrow_mut(), 6);
    let (offset, base, max, body) = o.scroll();
    assert_eq!((offset, base, max), (0.0, 0.0, 0.0), "six rows fit: no extent, no offset");
    assert!(body[3] > 0.0);
    let [_, py, _, ph] = o.panel();
    assert!(ph < CLAMP_900 - 1.0, "the short panel grows only as far as its content: {ph} at y={py}");
    assert!(o.slot.active().unwrap().scroll().is_some(), "a port still exists — it is just empty");

    assert!(!o.slot.scroll_by(100.0));
    assert!(on_key(&mut o.slot, &InputEvent::Wheel { x: body[0] as f64 + 4.0, y: body[1] as f64 + 4.0, up: false }), "consumed (`contain`), no motion");
    assert_eq!(o.scroll().0, 0.0);
    let built = o.slot.active().unwrap().items();
    let painted = o.slot.active().unwrap().painted();
    assert!(built.iter().zip(&painted).all(|(a, b)| Arc::ptr_eq(a, b)), "an unscrolled body paints the built items unchanged");
}
