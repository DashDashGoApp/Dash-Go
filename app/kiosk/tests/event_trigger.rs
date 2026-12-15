//! F3g-eventtrig — the EVENT POPUP trigger: a tap INSIDE an open day popup that lands on one of
//! its event cards opens the event popup in the same overlay slot.
//!
//! The tap is driven through the loop's own seam: the day popup is opened by `daypop::dispatch`
//! exactly as `frame.rs` opens it, the card box is found in the SLOT'S OWN painted items (the
//! `button.dt-list-card[k]` / `button.dt-event.dt-event-<mode>[e]` boxes the builder drew), and the
//! press goes through `surfaces::tap` — the one call `frame.rs` makes for a resolved press. Nothing
//! here computes a rect from layout maths, so the test fails if the hit geometry drifts from the
//! picture.
//!
//! Behaviour taken from 1.5.26 (`app/ui/js`): `dtMarkEventCard` stamps `data-dt-evid` on every
//! `button.dt-list-card` / `button.dt-event` / `button.dt-allday-card` (`event-popup.js:263-266`);
//! `showDayPopup`'s delegated handler reads it and calls `showEventPopup(ev)`
//! (`day-popup.js:167-172`), which is a `popupOpenTransaction` — it REPLACES `#pop`'s mode, title,
//! `#popwhen` and `#popbody` (`event-popup.js:69`, `popup-overlays.js:156-181`). There is no stack,
//! so this slot holds ONLY the event popup and closing it returns to the DASHBOARD; the day popup
//! does not come back. That is asserted below (`closing_returns_to_the_base_frame`), not assumed.
//!
//! Non-vacuity rides inside the tests: the panel-background tap asserts a NON-card inside tap opens
//! nothing (so the trigger is not "any inside tap opens the popup"), and the replacement assertion
//! checks the day popup's panel box is GONE from the slot (so it is not stacked under the event
//! popup either).
use std::cell::RefCell;
use std::path::PathBuf;

use dashgo_kiosk::data::model::{CalendarEvent, EventsCache};
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture};
use dashgo_kiosk::kiosk::daypop;
use dashgo_kiosk::kiosk::overlay::{compose_over, OverlayKind, OverlaySlot};
use dashgo_kiosk::kiosk::regions;
use dashgo_kiosk::kiosk::surfaces;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{box_items, text_runs};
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

/// The dashboard the popup opens over: a body box (viewport + V2 owner root, all `build_popup_day`
/// and `build_popup_event` need from the base) plus two plain grid boxes. `lite` selects the tier
/// that decides the day popup's INITIAL view (`day-popup.js:145`): `profile-lite` opens on the
/// List, the base tier on the Timeline — both views are built either way, so both are testable.
fn base_scene(lite: bool) -> Scene {
    let body = if lite { "html.profile-lite[0]>body[0]" } else { "html>body[0]" };
    let items = vec![
        box_item(body, [0.0, 0.0, 1024.0, 600.0]),
        box_item(&format!("{body}>div.app[0]"), [0.0, 0.0, 1024.0, 600.0]),
        box_item(&format!("{body}>div.app[0]>div.cal[0]"), [0.0, 0.0, 700.0, 600.0]),
    ];
    Scene::from_json(&json!({ "bodyBg": "rgb(10,10,13)", "items": items }))
}

/// The two calendar cells the action table reads: TODAY at row 1 / column 3, and the cell one
/// column to its right — the tap target (`row 1`, `col 4` => today + 1 day).
const TODAY_CELL: &str = "html>body[0]>div.app[0]>div.calscroll[0]>div.weekrow#r1[1]>div.daycell.today[3]";
const NEXT_CELL: &str = "html>body[0]>div.app[0]>div.calscroll[0]>div.weekrow#r1[1]>div.daycell[4]";

fn cell_scene() -> Scene {
    let items = vec![box_item(TODAY_CELL, [300.0, 100.0, 90.0, 80.0]), box_item(NEXT_CELL, [395.0, 100.0, 90.0, 80.0])];
    Scene::from_json(&json!({ "bodyBg": "rgb(10,10,13)", "items": items }))
}

fn ev(title: &str, start: i64, dur_min: i64, location: &str, desc: &str) -> CalendarEvent {
    CalendarEvent {
        id: format!("id-{title}"),
        title: title.into(),
        desc: desc.into(),
        location: location.into(),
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

/// The dashboard data the cells are built from: two events on `today + 1` (the tapped cell), the
/// second carrying a location and a description so the opened popup has a meta row and a body.
fn data_for(z: &Zone, today_ms: i64) -> DashboardData {
    let h = 3_600_000;
    let mut cache = EventsCache::default();
    cache.version = 11;
    let d1 = z.add_days_ms(today_ms, 1);
    cache.events = vec![
        ev("Standup", d1 + 9 * h, 30, "", ""),
        ev("Dentist", d1 + 14 * h, 60, "123 Main St", "Bring the insurance card."),
    ];
    let mut d = DashboardData::default();
    d.settings.raw = json!({ "timezone": "America/Chicago" });
    d.events = cache;
    d
}

fn table() -> StyleTable { StyleTable::load(&fix("styles_1024x600.json")).expect("S2 style table") }

/// Open the day popup for `today + 1` through the loop's own seam, on the tier `lite` selects.
fn open_day_popup(rp: &mut Replay, lite: bool) -> (OverlaySlot, Scene) {
    let z = Zone::load_named("America/Chicago");
    let today_ms = z.utc_from_local_pick(2026, 11, 19, 0, 0, 0, false);
    let today = Date::new(2026, 11, 19);
    let data = data_for(&z, today_ms);
    let base = base_scene(lite);
    let cur = cell_scene();
    let action = actions::resolve(&cur, today, NEXT_CELL, TapGesture::Tap).expect("the day cell resolves");
    let Action::DayPopup { date } = action else { panic!("a day cell must resolve to DayPopup, got {action:?}") };
    assert_eq!(date, Date::new(2026, 11, 20), "the cell one column right of TODAY is the next day");
    let mut slot = OverlaySlot::new();
    let mut regs = regions::detect_scene(&base, &[]);
    let line = daypop::dispatch(&action, &mut slot, &data, &z, today, Some(&table()), &base, &cur, (1024.0, 600.0), &mut regs, rp);
    assert!(line.is_empty(), "the day popup opens silently: {line:?}");
    assert_eq!(slot.active().expect("open").kind(), OverlayKind::DayPopup);
    (slot, base)
}

/// The painted items of whatever the slot holds, folded over the base so `box_items`/`text_runs`
/// can read them.
fn slot_scene(slot: &OverlaySlot, base: &Scene) -> Scene {
    base.with_items(slot.active().expect("open").items().to_vec())
}

/// The screen box `[x, y, w, h]` of the first painted item whose owner ends with `suffix`.
fn box_of(sc: &Scene, suffix: &str) -> Option<[f64; 4]> {
    let want = format!(">{suffix}");
    box_items(sc).into_iter().find_map(|(o, r)| o.ends_with(&want).then_some([r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64]))
}

fn runs_matching(sc: &Scene, needle: &str) -> Vec<String> {
    text_runs(sc).into_iter().filter(|(o, _, _, _)| o.contains(needle)).map(|(_, t, _, _)| t).collect()
}

fn center(r: [f64; 4]) -> (f64, f64) { (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0) }

/// D52: the day popup presents the TIMELINE first (`initial`, `day-popup.js:145`, Balanced tier),
/// so a test that drives the LIST taps the List toggle — the `.dt-viewbtn` that is not `is-active`
/// (bar order Timeline then List, `event-popup.js:335-349`).
fn show_list(slot: &mut OverlaySlot, base: &Scene, rp: &mut Replay) {
    let z = Zone::load_named("America/Chicago");
    let sc = slot_scene(slot, base);
    let r = box_items(&sc).into_iter()
        .find(|(o, _)| o.contains(".dt-viewbtn[") && !o.contains("is-active"))
        .map(|(_, r)| [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])
        .expect("the day popup paints a List toggle");
    let (x, y) = center(r);
    assert!(surfaces::tap(slot, x, y, &z, Some(&table()), base, (1920.0, 1080.0), "lite", rp),
        "the List toggle is consumed");
    assert_eq!(slot.active().and_then(|o| o.active_view()), Some(1), "the day popup now presents the LIST");
}

#[test]
fn tapping_a_list_card_opens_the_event_popup() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let (mut slot, base) = open_day_popup(&mut rp, true);
    // D52: the popup opens on the TIMELINE; the List is one toggle tap away.
    assert_eq!(slot.active().and_then(|o| o.active_view()), Some(0), "the Balanced tier presents the Timeline first");
    show_list(&mut slot, &base, &mut rp);
    let z = Zone::load_named("America/Chicago");
    let sc = slot_scene(&slot, &base);

    // The List really presents the cards, and a card stands for the day's first event
    // (`dtBuildListView`'s order: all-day first, then start/end/title).
    assert!(box_of(&sc, "button.dt-list-card[0]").is_some(), "the List view's first card is painted");
    assert_eq!(runs_matching(&sc, "div.dt-list-title"), vec!["Standup".to_string(), "Dentist".to_string()]);

    let card = box_of(&sc, "button.dt-list-card[1]").expect("the second list card"); // 14:00 Dentist
    let (x, y) = center(card);
    assert!(surfaces::tap(&mut slot, x, y, &z, Some(&table()), &base, (1920.0, 1080.0), "lite", &mut rp), "the card tap is consumed");

    let o = slot.active().expect("the slot still holds a surface");
    assert_eq!(o.kind(), OverlayKind::EventPopup, "a card tap opens the EVENT popup");
    let ev = slot_scene(&slot, &base);

    // The popup spells the event the card stood for — title, `#popwhen` and the body rows.
    assert_eq!(runs_matching(&ev, "div#poptitle[0]"), vec!["Dentist".to_string()], "the card's own event title");
    assert_eq!(runs_matching(&ev, "div#popwhen[1]"), vec!["Starts Fri, Nov 20 \u{b7} 14:00".to_string(), "Ends 15:00".to_string()]);
    assert_eq!(runs_matching(&ev, "span.eventlocationtext"), vec!["123 Main St".to_string()], "location from the cache row");
    assert_eq!(runs_matching(&ev, "span.eventcalname"), vec!["Test".to_string()]);
    assert!(runs_matching(&ev, "div.eventpopupdesc").iter().any(|t| t.contains("insurance")), "the description is painted");

    // REPLACEMENT, not stacking: the day popup's own panel is gone from the slot (`popupOpenTransaction`
    // re-writes `#pop`; `event-popup.js:69`), so nothing of the day surface is left underneath.
    let owners: Vec<String> = o.items().iter().filter_map(|i| i.owner.clone()).collect();
    assert!(owners.iter().all(|o| !o.contains("daytimelinepop") && !o.contains("dt-list-card")), "the day popup was replaced: {owners:?}");
    assert!(owners.iter().any(|o| o.ends_with("div.eventpop#pop[0]")), "the event panel is painted");
    // The EVENT popup is the surface on top: its #popclose box is the slot's dismiss control.
    assert!(o.dismiss().is_some(), "the event popup's #popclose is the slot's dismiss area");
}

#[test]
fn tapping_a_timeline_card_opens_that_events_popup() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let (mut slot, base) = open_day_popup(&mut rp, false); // base tier => the TIMELINE view is active
    let z = Zone::load_named("America/Chicago");
    let sc = slot_scene(&slot, &base);

    // A 30-minute row is a `tiny` card, the hour-long one `compact` (`dtBuildTimelineCard`), so
    // the mode class in the owner key is part of the picture and is asserted here, not skipped.
    let card = box_of(&sc, "button.dt-event.dt-event-tiny[0]").expect("the timeline's first card");
    // `dtBuildTimelineCard` marks the card with the PAYLOAD row (`dtMarkEventCard`), so the first
    // laid segment must be the 09:00 event.
    let (x, y) = center(card);
    assert!(surfaces::tap(&mut slot, x, y, &z, Some(&table()), &base, (1920.0, 1080.0), "lite", &mut rp));
    assert_eq!(slot.active().expect("open").kind(), OverlayKind::EventPopup);
    let ev = slot_scene(&slot, &base);
    assert_eq!(runs_matching(&ev, "div#poptitle[0]"), vec!["Standup".to_string()]);
    assert_eq!(runs_matching(&ev, "div#popwhen[1]"), vec!["Starts Fri, Nov 20 \u{b7} 09:00".to_string(), "Ends 09:30".to_string()]);
}

#[test]
fn a_tap_on_the_panel_background_opens_nothing() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let (mut slot, base) = open_day_popup(&mut rp, true);
    show_list(&mut slot, &base, &mut rp); // D52: cards live in the List view
    let z = Zone::load_named("America/Chicago");
    let sc = slot_scene(&slot, &base);

    let panel = box_of(&sc, "div.daytimelinepop#pop[0]").expect("the day panel");
    let cards: Vec<[f64; 4]> = (0..8).filter_map(|k| box_of(&sc, &format!("button.dt-list-card[{k}]"))).collect();
    assert!(cards.len() >= 2, "both cards are painted");
    // A point inside the panel that is on NO control: the builder's own card boxes plus the close
    // control are the exclusion set, so this stays honest if the card layout moves.
    let mut blocked = cards.clone();
    blocked.extend(box_of(&sc, "button#popclose[0]"));
    blocked.extend((0..4).filter_map(|k| box_of(&sc, &format!("button.dt-viewbtn[{k}]"))));
    blocked.extend((0..4).filter_map(|k| box_of(&sc, &format!("button.dt-viewbtn.is-active[{k}]"))));
    let mut point = None;
    let mut y = panel[1];
    while y < panel[1] + panel[3] && point.is_none() {
        let mut x = panel[0];
        while x < panel[0] + panel[2] {
            let free = blocked.iter().all(|c| !(x >= c[0] && x < c[0] + c[2] && y >= c[1] && y < c[1] + c[3]));
            if free { point = Some((x, y)); break; }
            x += 2.0;
        }
        y += 2.0;
    }
    let (x, y) = point.expect("the panel has a non-card interior");

    // The tap is CONSUMED (the surface keeps its own taps) and the day popup stays — no event popup.
    assert!(surfaces::tap(&mut slot, x, y, &z, Some(&table()), &base, (1920.0, 1080.0), "lite", &mut rp), "an inside tap is consumed");
    assert_eq!(slot.active().expect("open").kind(), OverlayKind::DayPopup, "a panel-background tap opens no popup");
    let after = slot_scene(&slot, &base);
    assert!(box_of(&after, "div.eventpop#pop[0]").is_none(), "no event panel was built");
    assert!(box_of(&after, "div.daytimelinepop#pop[0]").is_some(), "the day popup is still up, unchanged");
}

#[test]
fn closing_returns_to_the_base_frame() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let (mut slot, base) = open_day_popup(&mut rp, true);
    show_list(&mut slot, &base, &mut rp); // D52: cards live in the List view
    let z = Zone::load_named("America/Chicago");
    let card = box_of(&slot_scene(&slot, &base), "button.dt-list-card[0]").expect("first card");
    let (x, y) = center(card);
    assert!(surfaces::tap(&mut slot, x, y, &z, Some(&table()), &base, (1920.0, 1080.0), "lite", &mut rp));
    assert_eq!(slot.active().expect("open").kind(), OverlayKind::EventPopup);

    // 1.5.26 has no back-stack: `showEventPopup` REPLACED the day popup, so a dismissing tap goes
    // to the dashboard (`closeScrim`, `popup-overlays.js:183-189`) — never back to the day popup.
    let [px, py, _pw, ph] = slot.active().unwrap().rect();
    let outside = if px >= 8.0 { (px / 2.0, py + ph / 2.0) } else { (980.0, 4.0) };
    assert!(surfaces::tap(&mut slot, outside.0, outside.1, &z, Some(&table()), &base, (1920.0, 1080.0), "lite", &mut rp), "the outside tap is consumed");
    assert!(!slot.is_open(), "the outside tap dismissed the EVENT popup");
    assert!(compose_over(&base, &slot).same_as(&base), "the frame is the base again, byte for byte");
}

#[test]
fn without_a_style_table_the_card_tap_stays_a_plain_inside_tap() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let (mut slot, base) = open_day_popup(&mut rp, true);
    show_list(&mut slot, &base, &mut rp); // D52: cards live in the List view
    let z = Zone::load_named("America/Chicago");
    let card = box_of(&slot_scene(&slot, &base), "button.dt-list-card[0]").expect("first card");
    let (x, y) = center(card);
    // A `--scene` capture has no style table: the event popup cannot be themed, so the tap must
    // leave the day popup exactly as it was rather than open a half-painted surface.
    assert!(surfaces::tap(&mut slot, x, y, &z, None, &base, (1920.0, 1080.0), "lite", &mut rp), "still consumed");
    assert_eq!(slot.active().expect("open").kind(), OverlayKind::DayPopup, "no unthemed popup opened");
}

/// Non-vacuity for the SLOT's own seam: with a closed slot a press is nobody's business — `tap`
/// must hand it to the dashboard (false), never swallow it.
#[test]
fn a_closed_slot_consumes_nothing() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let base = base_scene(true);
    let z = Zone::load_named("America/Chicago");
    let mut slot = OverlaySlot::new();
    assert!(!surfaces::tap(&mut slot, 10.0, 10.0, &z, Some(&table()), &base, (1920.0, 1080.0), "lite", &mut rp));
    assert!(!slot.is_open());
}
