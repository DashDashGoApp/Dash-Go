//! F3g-trigger — the DAY POPUP TRIGGER: `Action::DayPopup` builds the day's popup and opens it in
//! the overlay slot; the slot closes on an outside tap, on its own `#popclose`, and on `Escape`;
//! and a SECTIONWISE refresh composes THROUGH the slot so an open surface survives it.
//!
//! The tap is driven end to end minus X: a `.today` cell and its neighbour are display-list items,
//! `actions::resolve` turns the neighbour's owner key into `Action::DayPopup { date }` exactly as
//! the router's owner key arrives from a real hit test, and `daypop::dispatch` is the loop's own
//! seam call (frame.rs) — so the scene, the date arithmetic and the build are the production ones.
//!
//! Non-vacuity rides inside the tests: `closed_slot_is_the_base` (the byte-identity posture),
//! the mutant in `refresh_keeps_the_open_surface` (the bypass really loses every surface item),
//! and the close-button assertions (a popup with NO dismiss box must NOT close on an inside tap —
//! asserted first, so `on_tap` is not simply closing on every inside hit).
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache};
use dashgo_kiosk::input::keys::KeyEvent;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture};
use dashgo_kiosk::kiosk::daypop;
use dashgo_kiosk::kiosk::overlay::{compose, compose_over, compose_refreshed, on_key, on_tap, OverlaySlot};
use dashgo_kiosk::kiosk::regions;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

/// The replay, or None when the rig-local fonts are not configured (same posture as kiosk_loop).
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

/// The dashboard the popup opens over: a body box (viewport + V2 owner root, which is all
/// `build_popup_day` needs from the base) plus two uniform boxes standing in for the grid.
fn base_scene() -> Scene {
    let items = vec![
        box_item("html>body[0]", [0.0, 0.0, 1024.0, 600.0]),
        box_item("html>body[0]>div.app[0]", [0.0, 0.0, 1024.0, 600.0]),
        box_item("html>body[0]>div.app[0]>div.cal[0]", [0.0, 0.0, 700.0, 600.0]),
    ];
    Scene::from_json(&json!({ "bodyBg": "rgb(10,10,13)", "items": items }))
}

/// The two calendar cells the action table reads: TODAY at row 1 / column 3, and the cell one
/// column to its right — the tap target (`row 1`, `col 4` ⇒ today + 1 day).
const TODAY_CELL: &str = "html>body[0]>div.app[0]>div.calscroll[0]>div.weekrow#r1[1]>div.daycell.today[3]";
const NEXT_CELL: &str = "html>body[0]>div.app[0]>div.calscroll[0]>div.weekrow#r1[1]>div.daycell[4]";

fn cell_scene() -> Scene {
    let items = vec![box_item(TODAY_CELL, [300.0, 100.0, 90.0, 80.0]), box_item(NEXT_CELL, [395.0, 100.0, 90.0, 80.0])];
    Scene::from_json(&json!({ "bodyBg": "rgb(10,10,13)", "items": items }))
}

fn ev(title: &str, start: i64, dur_min: i64) -> CalendarEvent {
    CalendarEvent {
        id: format!("id-{title}"),
        title: title.into(),
        desc: String::new(),
        location: String::new(),
        start_ms: start,
        end_ms: Some(start + dur_min * 60_000),
        all_day: false,
        uid: format!("uid-{title}"),
        app_owner: "test-cal".into(),
        cal_name: "Test".into(),
        cal_color: "#8ab4d4".into(),
        cal_owner: "test".into(),
        raw: Value::Null,
    }
}

/// The dashboard data the cells are built from: two events on `today + 1` (the tapped cell) and
/// one the day after (so the popup's own "2 events" cannot be satisfied by a neighbouring day).
fn data_for(z: &Zone, today_ms: i64) -> DashboardData {
    let h = 3_600_000;
    let mut cache = EventsCache::default();
    cache.version = 11;
    let d1 = z.add_days_ms(today_ms, 1);
    cache.events = vec![
        ev("Standup", d1 + 9 * h, 30),
        ev("Dentist", d1 + 14 * h, 60),
        ev("Later", z.add_days_ms(today_ms, 2) + 10 * h, 45),
    ];
    let mut d = DashboardData::default();
    d.settings.raw = json!({ "timezone": "America/Chicago" });
    d.events = cache;
    d
}

fn table() -> StyleTable { StyleTable::load(&fix("styles_1024x600.json")).expect("S2 style table") }

/// Resolve the tap on `NEXT_CELL` and run the loop's seam. Returns the slot (open) and the
/// composed scene the loop would present.
fn open_popup(rp: &mut Replay) -> (OverlaySlot, Scene, Scene, Date) {
    let z = Zone::load_named("America/Chicago");
    let today_ms = z.utc_from_local_pick(2026, 11, 19, 0, 0, 0, false);
    let today = Date::new(2026, 11, 19);
    let data = data_for(&z, today_ms);
    let base = base_scene();
    let cur = cell_scene();
    let action = actions::resolve(&cur, today, NEXT_CELL, TapGesture::Tap).expect("the day cell resolves");
    let Action::DayPopup { date } = action else { panic!("a day cell must resolve to DayPopup, got {action:?}") };
    assert_eq!(date, Date::new(2026, 11, 20), "the cell one column right of TODAY is the next day");

    let mut slot = OverlaySlot::new();
    let mut regs = regions::detect_scene(&base, &[]);
    let line = daypop::dispatch(&action, &mut slot, &data, &z, today, Some(&table()), &base, &cur, (1024.0, 600.0), &mut regs, rp);
    assert!(line.is_empty(), "the happy path prints nothing (the loop keeps ACTION only for unhandled rows): {line:?}");
    sim_assert_open(&slot);
    let composed = compose_over(&base, &slot);
    (slot, composed, base, date)
}

/// The slot really holds a DayPopup, and its panel is the popup's own `#pop` box.
fn sim_assert_open(slot: &OverlaySlot) {
    let o = slot.active().expect("the slot is open");
    assert_eq!(o.kind(), dashgo_kiosk::kiosk::OverlayKind::DayPopup);
    let [x, y, w, h] = o.rect();
    assert!(w > 100.0 && h > 100.0, "a real panel, got {:?}", o.rect());
    assert!(x >= 0.0 && y >= 0.0 && x + w <= 1024.0 && y + h <= 600.0, "the panel is on screen: {:?}", o.rect());
}

#[test]
fn a_day_cell_tap_opens_the_popup_above_the_dashboard() {
    let Some(rp) = replay() else { return };
    let (slot, composed, base, _) = open_popup(&mut rp.borrow_mut());
    assert!(slot.is_open());

    // The base is intact and FIRST, item for item (Arc identity — no rebuild, no re-order) ...
    let n = base.items.len();
    assert_eq!(composed.items.len(), base.items.len() + slot.active().unwrap().items().len());
    assert!(composed.items[..n].iter().zip(&base.items).all(|(a, b)| Arc::ptr_eq(a, b)), "the dashboard stays byte-identical underneath");
    assert!(composed.items[n..].iter().all(|i| i.owner.as_deref().is_some_and(|o| o.contains("div.show#scrim"))), "every overlay item hangs off #scrim");

    // ... and the popup paints ON TOP: its panel box is the last word in the list, above the base.
    let owners: Vec<&str> = composed.items[n..].iter().filter_map(|i| i.owner.as_deref()).collect();
    assert!(owners.iter().any(|o| o.ends_with("div.daytimelinepop#pop[0]")), "the panel box is in the composed scene");
    assert!(owners.iter().any(|o| o.ends_with("div#poptitle[0]~t0")), "the title run is in the composed scene");
    assert!(owners.iter().filter(|o| o.contains("div.dt-event")).count() >= 2, "the day's event cards are built: {owners:?}");
    let last = composed.items.last().and_then(|i| i.owner.clone()).unwrap_or_default();
    assert!(last.contains("div.show#scrim"), "the overlay is last in paint order, got {last:?}");

    // The slot's tap-outside rect is the panel item's own painted box.
    let [px, py, pw, ph] = slot.active().unwrap().rect();
    let panel = composed.items[n..].iter().find(|i| i.owner.as_deref().is_some_and(|o| o.ends_with("div.daytimelinepop#pop[0]"))).expect("panel");
    let [x0, y0, x1, y1] = panel.bbox;
    assert!((px - x0 as f64).abs() < 0.01 && (py - y0 as f64).abs() < 0.01, "panel origin from the item: {px},{py} vs {x0},{y0}");
    assert!((pw - (x1 - x0) as f64).abs() < 0.01 && (ph - (y1 - y0) as f64).abs() < 0.01, "panel size from the item");
}

#[test]
fn an_outside_tap_closes_and_the_frame_returns_to_the_base() {
    let Some(rp) = replay() else { return };
    let (mut slot, _, base, _) = open_popup(&mut rp.borrow_mut());
    assert!(on_tap(&mut slot, 2.0, 2.0), "a tap outside the panel is consumed (the dashboard never sees it)");
    assert!(!slot.is_open(), "the tap outside dismissed the popup");
    assert!(compose_over(&base, &slot).same_as(&base), "back to the base frame, byte for byte");
}

#[test]
fn escape_closes_and_the_frame_returns_to_the_base() {
    let Some(rp) = replay() else { return };
    let (mut slot, _, base, _) = open_popup(&mut rp.borrow_mut());
    let esc = InputEvent::Key { key: KeyEvent::synthetic("Escape"), down: true };
    assert!(on_key(&mut slot, &esc), "Escape is consumed while the popup is open");
    assert!(!slot.is_open());
    assert!(compose_over(&base, &slot).same_as(&base));
}

#[test]
fn inside_taps_are_consumed_and_the_close_button_dismisses() {
    let Some(rp) = replay() else { return };
    let (mut slot, _, _, _) = open_popup(&mut rp.borrow_mut());
    let [x, y, w, h] = slot.active().unwrap().rect();
    let close = slot.active().unwrap().dismiss().expect("#popclose box");

    // NON-VACUITY: an inside tap AWAY from the close box is swallowed and keeps the surface up.
    // (A slot whose dismiss area were the whole panel would close here — this asserts it does not.)
    for (px, py) in [(x + w / 2.0, y + h / 2.0), (x + 4.0, y + h - 4.0)] {
        assert!(on_tap(&mut slot, px, py), "an inside tap is consumed at {px},{py}");
        assert!(slot.is_open(), "an inside tap must not dismiss at {px},{py}");
    }
    // The close control closes from the inside.
    let (cx, cy) = (close[0] + close[2] / 2.0, close[1] + close[3] / 2.0);
    assert!(on_tap(&mut slot, cx, cy), "the close tap is consumed");
    assert!(!slot.is_open(), "a tap on #popclose dismisses the popup");
}

#[test]
fn refresh_keeps_the_open_surface() {
    let Some(rp) = replay() else { return };
    let (mut slot, composed, base, _) = open_popup(&mut rp.borrow_mut());
    let regs = regions::detect_scene(&base, &[]);
    assert!(slot.is_open());

    // The refresh path's own compose call (`refresh::Rfx::apply` → `overlay::compose_refreshed`).
    let refreshed = compose_refreshed(&base, &regs, None, "", "", "", &[], None, &slot);
    let n = base.items.len();
    assert_eq!(refreshed.items.len(), composed.items.len(), "the surface survives the refresh");
    assert!(refreshed.items[n..].iter().zip(slot.active().unwrap().items()).all(|(a, b)| Arc::ptr_eq(a, b)), "the popup's items are still composed, in order");

    // MUTATION: the bypass this chunk removed — `compose(...)` alone, no slot — loses every
    // surface item. Same base, same call, one argument short: the gate must see the difference.
    let bypassed = compose(&base, &regs, None, "", "", "", &[], None);
    assert_eq!(bypassed.items.len(), n, "the bypass paints only the base");
    assert!(!bypassed.items.iter().any(|i| i.owner.as_deref().is_some_and(|o| o.contains("div.show#scrim"))), "no surface in the bypassed frame");
    assert_ne!(refreshed.items.len(), bypassed.items.len());

    // Closed: the same call is exactly the plain composer (refresh behaviour unchanged).
    slot.close();
    assert!(compose_refreshed(&base, &regs, None, "", "", "", &[], None, &slot).same_as(&compose(&base, &regs, None, "", "", "", &[], None)));
}

/// The CALLER, not the function: `Rfx::apply` is the only place the refresh path composes, and it
/// must route `cur` through the slot. A behavioural test that calls `compose_refreshed` itself
/// cannot see a caller that reverts to the bare `compose(...)` bypass this chunk removed — this
/// pins the one line that decides it.
#[test]
fn the_refresh_path_writes_cur_through_the_slot() {
    let src = include_str!("../src/kiosk/refresh.rs");
    let cur: Vec<&str> = src.lines().filter(|l| l.trim_start().starts_with("*self.cur =")).collect();
    assert_eq!(cur.len(), 1, "one composer writes `cur` in the refresh path: {cur:?}");
    assert!(cur[0].contains("compose_refreshed") && cur[0].contains("self.ov"),
        "the refresh must compose THROUGH the overlay slot, got: {}", cur[0].trim());
}

/// A `--scene` capture has no style table, so the day popup cannot theme itself: the loop must keep
/// its `ACTION DayPopup date=... (emitted)` line rather than opening a half-painted surface.
#[test]
fn without_a_style_table_the_action_line_is_kept() {
    let Some(rp) = replay() else { return };
    let z = Zone::load_named("America/Chicago");
    let today = Date::new(2026, 11, 19);
    let today_ms = z.utc_from_local_pick(2026, 11, 19, 0, 0, 0, false);
    let data = data_for(&z, today_ms);
    let base = base_scene();
    let cur = cell_scene();
    let mut regs = regions::detect_scene(&base, &[]);
    let action = Action::DayPopup { date: Date::new(2026, 11, 20) };
    let mut slot = OverlaySlot::new();
    let line = daypop::dispatch(&action, &mut slot, &data, &z, today, None, &base, &cur, (1024.0, 600.0), &mut regs, &mut rp.borrow_mut());
    assert_eq!(line, "ACTION DayPopup date=2026-11-20 (emitted)");
    assert!(!slot.is_open(), "no table, no surface — the frame is untouched");
}
