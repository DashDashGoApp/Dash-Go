//! F3g day-popup LIST view + view bar — `dtBuildListView` / `dtBuildViewBar` / `dtBuildListCard`
//! (`event-popup.js:277-349`) and 1.5.26's initial-view rule (`day-popup.js:189`).
//!
//! An ALL-DAY-ONLY day opens on the LIST: the popup paints `div.dt-list` with one
//! `button.dt-list-card` per event (title + `All day`), the view bar offers the List toggle ALONE
//! (the day has no timeline, so `dtBuildViewBar` never adds the Timeline button), and neither the
//! `.dt-allday.dt-allday-only` section nor a grid exists anywhere in the frame.
//!
//! A day with any timed row offers BOTH toggles, and the INITIAL view is the TIMELINE: D52 made the
//! kiosk ONE tier (Balanced), so 1.5.26's `dtLiteDayPopupProfile()` branch of `initial`
//! (`day-popup.js:145`) is never taken — whatever class an old base display list carries on `html`.
//! The List is one tap away (`event-popup.js:335-349`).
//!
//! No WebKit capture of either state exists for the kiosk's payload (the captures are a timed day
//! in the timeline and a household live capture of a timed day in the list), so these are
//! STRUCTURE / TEXT assertions over the built display list — never a pixel comparison.
use std::cell::RefCell;
use std::path::PathBuf;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache};
use dashgo_kiosk::kiosk::actions::{Action, Date};
use dashgo_kiosk::kiosk::daypop;
use dashgo_kiosk::kiosk::overlay::{self, OverlayKind, OverlaySlot};
use dashgo_kiosk::kiosk::regions;
use dashgo_kiosk::layout::day_timeline::build_day_model;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{box_items, build_popup_day, text_runs, DayText};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as popup_day)");
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}

fn base_scene() -> Scene { body_scene("html>body[0]") }

/// The BASE tier (`html>body[0]`) and the LITE tier the dev device runs (`html.profile-lite[0]>body[0]`)
/// differ only in the body owner: `popup_day::frame_of` reads `lite` off that key, which is how
/// `dtLiteDayPopupProfile()`'s tier reaches the popup (`day-popup.js:130,145`).
fn lite_base_scene() -> Scene { body_scene("html.profile-lite[0]>body[0]") }

fn body_scene(owner: &str) -> Scene {
    Scene::from_json(&json!({
        "bodyBg": "rgb(10,10,13)",
        "items": [{
            "k": "b", "r": [0.0, 0.0, 1024.0, 600.0], "owner": owner, "pos": 0, "op": 1,
            "bw": [0, 0, 0, 0], "rad": [0, 0, 0, 0],
            "bs": ["none", "none", "none", "none"],
            "bc": ["rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)"],
        }],
    }))
}

fn table() -> StyleTable { StyleTable::load(&fix("styles_1024x600.json")).expect("S2 style table") }

const DAY_MS: i64 = 1_795_100_400_000; // 2026-11-19 00:00 America/Chicago
const HOUR: i64 = 3_600_000;

/// A payload day object plus the model rows `build_day_model` takes. Titles are neutral filler.
fn day_of(rows: &[(&str, i64, Option<i64>, bool)]) -> (Value, Vec<(i64, Option<i64>, bool)>) {
    let events: Vec<Value> = rows.iter()
        .map(|(t, s, e, ad)| json!({ "title": t, "startMs": s, "endMs": e, "allDay": ad }))
        .collect();
    let evs = rows.iter().map(|(_, s, e, ad)| (*s, *e, *ad)).collect();
    (json!({ "d": 0, "events": events }), evs)
}

fn boxes_ending(sc: &Scene, suffix: &str) -> Vec<[f32; 4]> {
    let want = format!(">{suffix}");
    box_items(sc).into_iter().filter(|(o, _)| o.ends_with(&want)).map(|(_, r)| r).collect()
}

fn box_ending(sc: &Scene, suffix: &str) -> Option<[f32; 4]> {
    boxes_ending(sc, suffix).into_iter().next()
}

fn text_ending(sc: &Scene, suffix: &str) -> Option<String> {
    let want = format!(">{suffix}");
    text_runs(sc).into_iter().find(|(o, _, _, _)| o.ends_with(&want)).map(|(_, s, _, _)| s)
}

/// Built owner keys (leaf only) — enough to assert which CLASSES the surface painted.
fn leaves(sc: &Scene) -> Vec<String> {
    box_items(sc).into_iter().chain(text_runs(sc).into_iter().map(|(o, _, _, _)| (o, [0.0; 4])))
        .map(|(o, _)| o.rsplit('>').next().unwrap_or("").to_string())
        .collect()
}

/// The view-bar buttons the surface painted: `(active, label run, rect)` in DOM order.
fn viewbtns(sc: &Scene) -> Vec<(bool, String, [f32; 4])> {
    let mut out = Vec::new();
    for (o, r) in box_items(sc) {
        let leaf = o.rsplit('>').next().unwrap_or("");
        if !leaf.starts_with("button.dt-viewbtn") {
            continue;
        }
        let label = text_runs(sc)
            .into_iter()
            .find(|(t, _, _, _)| t.starts_with(&format!("{o}~")))
            .map(|(_, s, _, _)| s)
            .unwrap_or_default();
        out.push((leaf.contains("is-active"), label, r));
    }
    out
}

/// Build the popup for `rows` over `base` and return the composed scene (base + surface).
fn popup(rows: &[(&str, i64, Option<i64>, bool)], base: &Scene, rp: &mut Replay) -> Scene {
    let z = Zone::load_named("America/Chicago");
    let (day, evs) = day_of(rows);
    let model = build_day_model(&z, DAY_MS, &evs, 1024.0, 600.0);
    let dt = DayText::of(&day, DAY_MS, &z);
    let pop = build_popup_day(&model, &dt, &table(), base, rp);
    assert!(!pop.items.is_empty(), "the day must paint a surface, got {} items", pop.items.len());
    let mut items = base.items.clone();
    items.extend(pop.items.iter().cloned());
    base.with_items(items)
}

/// ALL-DAY-ONLY: the popup opens on the LIST — `div.dt-list`, one card per event with its title
/// and the literal `All day` time — and paints NO `.dt-allday-only` section and NO grid.
#[test]
fn an_all_day_only_day_opens_on_the_list() {
    let rp = replay();
    let base = base_scene();
    let rows = [
        ("Holiday A", DAY_MS, Some(DAY_MS + 24 * HOUR), true),
        ("Holiday B", DAY_MS, Some(DAY_MS + 24 * HOUR), true),
    ];
    let full = popup(&rows, &base, &mut rp.borrow_mut());

    let panel = box_ending(&full, "div.daytimelinepop#pop[0]").expect("the panel box exists");
    assert!(panel[2] > 100.0 && panel[3] > 100.0, "a real panel, got {panel:?}");
    assert!(panel[0] >= 0.0 && panel[1] >= 0.0 && panel[0] + panel[2] <= 1024.0 && panel[1] + panel[3] <= 600.0,
        "the panel is on screen: {panel:?}");

    // (1) the list exists, with one card per event, stacked inside it.
    let list = box_ending(&full, "div.dt-list[0]").expect("div.dt-list is painted");
    assert!(list[2] > 0.0 && list[3] > 0.0, "the list paints a rect: {list:?}");
    for k in 0..rows.len() {
        let card = box_ending(&full, &format!("button.dt-list-card[{k}]"))
            .unwrap_or_else(|| panic!("list card {k} is missing"));
        assert!(card[1] >= list[1] && card[1] + card[3] <= list[1] + list[3] + 0.01,
            "card {k} sits inside the list: card {card:?} vs list {list:?}");
        // (2) the title and the `All day` time text (`dtBuildListCard`, `event-popup.js:288-291`).
        let title = text_ending(&full, &format!("button.dt-list-card[{k}]>div.dt-list-top[0]>div.dt-list-title[0]~t0"))
            .unwrap_or_else(|| panic!("card {k} has no title run"));
        assert_eq!(title, rows[k].0, "card {k} shows its event's title");
        let time = text_ending(&full, &format!("button.dt-list-card[{k}]>div.dt-list-top[0]>div.dt-list-time[1]~t0"))
            .unwrap_or_else(|| panic!("card {k} has no time run"));
        assert_eq!(time, "All day", "an all-day row's `.dt-list-time` reads 1.5.26's 'All day'");
    }
    assert!(box_ending(&full, "button.dt-list-card[2]").is_none(), "exactly one card per event");

    // (3) NO timeline surface at all: no all-day-only section, no grid, no timeline card.
    let ls = leaves(&full);
    assert!(ls.iter().all(|l| !l.contains("dt-allday")), "no `.dt-allday[.dt-allday-only]` section: {ls:?}");
    assert!(box_ending(&full, "div.dt-grid[0]").is_none(), "an all-day-only day paints no grid");
    assert!(box_ending(&full, "div.dt-wrap[0]").is_none(), "no `.dt-wrap` either");
    assert!(ls.iter().all(|l| !l.starts_with("button.dt-event")), "no timeline cards");
}

/// The view bar of an all-day-only day: the LIST toggle alone, active — `dtBuildViewBar` adds the
/// Timeline button only when `model.timed.length > 0` (`event-popup.js:335-349`).
#[test]
fn an_all_day_only_day_has_only_the_list_toggle() {
    let rp = replay();
    let base = base_scene();
    let rows = [("Holiday A", DAY_MS, Some(DAY_MS + 24 * HOUR), true)];
    let full = popup(&rows, &base, &mut rp.borrow_mut());
    let btns = viewbtns(&full);
    assert_eq!(btns.len(), 1, "one toggle button, got {btns:?}");
    assert_eq!(btns[0].1, "LIST");
    assert!(btns[0].0, "and it is the active one");
    let bar = box_ending(&full, "div.dt-viewbar[0]").expect("the view bar is painted");
    assert!(btns[0].2[1] >= bar[1] && btns[0].2[1] + btns[0].2[3] <= bar[1] + bar[3], "the toggle sits in the bar");
}

/// A TIMED day on the BASE tier opens on the TIMELINE and offers BOTH toggles, Timeline active.
#[test]
fn a_timed_day_opens_on_the_timeline_with_both_toggles() {
    let rp = replay();
    let base = base_scene();
    let rows = [("Standup", DAY_MS + 9 * HOUR, Some(DAY_MS + 10 * HOUR), false)];
    let full = popup(&rows, &base, &mut rp.borrow_mut());

    assert!(box_ending(&full, "div.dt-grid[0]").is_some(), "the default view is the timeline grid");
    assert!(box_ending(&full, "div.dt-list[0]").is_none(), "and not the list");
    let btns = viewbtns(&full);
    assert_eq!(btns.len(), 2, "both toggles: {btns:?}");
    assert_eq!(btns[0].1, "TIMELINE");
    assert!(btns[0].0, "Timeline is the active toggle");
    assert_eq!(btns[1].1, "LIST");
    assert!(!btns[1].0, "List is not");
}

/// A TIMED day opens on the TIMELINE even when the base display list's body owner still carries the
/// legacy `html.profile-lite` class: D52 made the kiosk ONE tier, and `popup_day` no longer reads the
/// root class (it reads `tier::is_lite`, which is false everywhere). The old `a_lite_tier_*` gates
/// described a tier that no longer exists; this keeps their coverage as the base-tier rule — the
/// Timeline first, the List one tap away behind the unchanged two-toggle bar.
#[test]
fn a_lite_classed_root_still_opens_on_the_timeline_with_both_toggles() {
    let rp = replay();
    let rows = [("Standup", DAY_MS + 9 * HOUR, Some(DAY_MS + 10 * HOUR), false)];
    for base in [base_scene(), lite_base_scene()] {
        let full = popup(&rows, &base, &mut rp.borrow_mut());
        assert!(owns(&full, "div.dt-grid[0]"), "the initial view is the timeline grid on every root class");
        assert_eq!(text_ending(&full, "div.dt-event-title[0]~t0").as_deref(), Some("Standup"),
            "with the day's timeline card painted");
        assert!(!owns(&full, "div.dt-list[0]"), "and not the list: {}", full.items.len());
        let btns = viewbtns(&full);
        assert_eq!(btns.len(), 2, "both toggles: {btns:?}");
        assert_eq!(btns[0].1, "TIMELINE", "the bar order is Timeline then List");
        assert!(btns[0].0, "Timeline is the active toggle");
        assert_eq!(btns[1].1, "LIST");
        assert!(!btns[1].0, "List is not");
    }
}

/// …and the List stays REACHABLE on a root that carries the legacy class: opening through the
/// trigger paints the Timeline, a tap on the List toggle swaps the presented owner set to the
/// `div.dt-list` card stack (and the Timeline toggle swaps back) — the same `ViewSet` swap on every
/// tier, since there is only one.
#[test]
fn the_list_toggle_reaches_the_list_on_a_lite_classed_day() {
    let rp = replay();
    let z = Zone::load_named("America/Chicago");
    let today = Date::new(2026, 11, 19);
    let today_ms = z.utc_from_local_pick(2026, 11, 19, 0, 0, 0, false);
    let mut cache = EventsCache::default();
    cache.version = 7;
    cache.events = vec![ev("Standup", today_ms + 9 * HOUR, Some(today_ms + 10 * HOUR), false)];
    let mut data = DashboardData::default();
    data.settings.raw = json!({ "timezone": "America/Chicago" });
    data.events = cache;

    let base = lite_base_scene();
    let mut regs = regions::detect_scene(&base, &[]);
    let mut slot = OverlaySlot::new();
    let line = daypop::dispatch(&Action::DayPopup { date: today }, &mut slot, &data, &z, today, Some(&table()),
        &base, &base, (1024.0, 600.0), &mut regs, &mut rp.borrow_mut());
    assert!(line.is_empty(), "the popup opens silently, got {line:?}");
    let sc = sc_of_on(&base, &slot);
    assert!(owns(&sc, "div.dt-grid[0]"), "the trigger presents the timeline first");
    assert!(!owns(&sc, "div.dt-list[0]"), "and not the list");
    assert_eq!(toggle_labels(&sc), vec!["TIMELINE", "LIST"], "both toggles, same order");

    let (x, y) = toggle_center(&sc, "LIST").expect("the List toggle is painted");
    let stamp = slot.stamp();
    assert!(overlay::on_tap(&mut slot, x, y), "the toggle tap is consumed");
    assert_ne!(slot.stamp(), stamp, "a view switch changes the presented frame");
    let sc = sc_of_on(&base, &slot);
    assert!(owns(&sc, "div.dt-list[0]"), "the list is now presented");
    assert!(owns(&sc, "button.dt-list-card[0]"), "with the event's card");
    assert!(!owns(&sc, "div.dt-grid[0]"), "and the grid is gone");

    let (tx, ty) = toggle_center(&sc, "TIMELINE").expect("the Timeline toggle is painted");
    assert!(overlay::on_tap(&mut slot, tx, ty), "the toggle tap is consumed");
    assert!(owns(&sc_of_on(&base, &slot), "div.dt-grid[0]"), "the timeline is back");
    assert!(slot.is_open(), "the popup stays open");
}

/// The TRIGGER + a real SWITCH: tapping the List toggle of an open timed-day popup swaps the
/// surface to the list (and back to the timeline), and tapping a list card is consumed without
/// dismissing or navigating — the event popup is not built yet, so the tap is a deliberate no-op
/// (`day-popup.js:158-163` calls `showEventPopup`, which this chunk stubs).
#[test]
fn the_view_toggle_switches_views_on_a_tap() {
    let rp = replay();
    let z = Zone::load_named("America/Chicago");
    let today = Date::new(2026, 11, 19);
    let today_ms = z.utc_from_local_pick(2026, 11, 19, 0, 0, 0, false);
    let mut cache = EventsCache::default();
    cache.version = 3;
    cache.events = vec![ev("Standup", today_ms + 9 * HOUR, Some(today_ms + 10 * HOUR), false)];
    let mut data = DashboardData::default();
    data.settings.raw = json!({ "timezone": "America/Chicago" });
    data.events = cache;

    let base = base_scene();
    let mut regs = regions::detect_scene(&base, &[]);
    let mut slot = OverlaySlot::new();
    let line = daypop::dispatch(&Action::DayPopup { date: today }, &mut slot, &data, &z, today, Some(&table()),
        &base, &base, (1024.0, 600.0), &mut regs, &mut rp.borrow_mut());
    assert!(line.is_empty(), "the popup opens silently, got {line:?}");
    assert_eq!(slot.active().expect("open").kind(), OverlayKind::DayPopup);
    assert!(owns(&sc_of(&slot), "div.dt-grid[0]"), "the popup opens on the timeline");

    // The List toggle's own rect, as painted in THIS view.
    let (list_x, list_y) = toggle_center(&sc_of(&slot), "LIST").expect("the List toggle is painted");
    let stamp0 = slot.stamp();
    assert!(overlay::on_tap(&mut slot, list_x, list_y), "the toggle tap is consumed");
    assert_ne!(slot.stamp(), stamp0, "a view switch changes the presented frame");
    assert!(slot.is_open(), "the popup stays open");
    let sc = sc_of(&slot);
    assert!(owns(&sc, "div.dt-list[0]"), "the list is now presented");
    assert!(!owns(&sc, "div.dt-grid[0]"), "and the timeline is gone");
    let time = text_run(&sc, "div.dt-list-time[1]~t0");
    assert_eq!(time.as_deref(), Some("09:00 \u{2013} 10:00"), "the timed row shows its range, not 'All day'");

    // A card tap is CONSUMED and changes nothing (the event popup is not built yet).
    let (cx, cy) = center(&sc, "button.dt-list-card[0]").expect("a list card");
    let stamp1 = slot.stamp();
    assert!(overlay::on_tap(&mut slot, cx, cy), "a list card tap is consumed");
    assert_eq!(slot.stamp(), stamp1, "a list card tap changes nothing (stubbed no-op)");
    assert!(slot.is_open(), "and it does not dismiss");

    // Back to the timeline.
    let (tl_x, tl_y) = toggle_center(&sc_of(&slot), "TIMELINE").expect("the Timeline toggle");
    assert!(overlay::on_tap(&mut slot, tl_x, tl_y), "the toggle tap is consumed");
    assert!(owns(&sc_of(&slot), "div.dt-grid[0]"), "the timeline is back");
}

/// An ALL-DAY-ONLY day opened through the trigger is a list with a single (List) toggle.
#[test]
fn an_all_day_only_day_opens_through_the_trigger_as_a_list() {
    let rp = replay();
    let z = Zone::load_named("America/Chicago");
    let today = Date::new(2026, 11, 19);
    let today_ms = z.utc_from_local_pick(2026, 11, 19, 0, 0, 0, false);
    let d1 = z.add_days_ms(today_ms, 1);
    let mut cache = EventsCache::default();
    cache.version = 5;
    cache.events = vec![ev("Holiday A", d1, Some(d1 + 24 * HOUR), true)];
    let mut data = DashboardData::default();
    data.settings.raw = json!({ "timezone": "America/Chicago" });
    data.events = cache;

    let base = base_scene();
    let mut regs = regions::detect_scene(&base, &[]);
    let mut slot = OverlaySlot::new();
    let line = daypop::dispatch(&Action::DayPopup { date: Date::new(2026, 11, 20) }, &mut slot, &data, &z, today,
        Some(&table()), &base, &base, (1024.0, 600.0), &mut regs, &mut rp.borrow_mut());
    assert!(line.is_empty(), "the all-day-only day opens silently, got {line:?}");
    let sc = sc_of(&slot);
    assert!(owns(&sc, "div.dt-list[0]"), "the surface is the list");
    assert!(owns(&sc, "button.dt-list-card[0]"), "with the event's card");
    assert!(!owns(&sc, "div.dt-grid[0]"), "and no grid");
    assert_eq!(toggle_labels(&sc), vec!["LIST"], "the bar offers List alone");
    let stamp = slot.stamp();
    assert!(overlay::on_tap(&mut slot, 2.0, 2.0), "a tap outside is consumed");
    assert_ne!(slot.stamp(), stamp, "and closes the surface");
    assert!(!slot.is_open(), "dismissed");
}

fn ev(title: &str, start: i64, end: Option<i64>, all_day: bool) -> CalendarEvent {
    CalendarEvent {
        id: format!("id-{title}"),
        title: title.into(),
        desc: String::new(),
        location: String::new(),
        start_ms: start,
        end_ms: end,
        all_day,
        uid: format!("uid-{title}"),
        app_owner: "test-cal".into(),
        cal_name: "Test".into(),
        cal_color: "#8ab4d4".into(),
        cal_owner: "test".into(),
        raw: Value::Null,
    }
}

/// The open slot's surface as a Scene (the compose path `compose_over` produces), so the
/// inspection helpers (`box_items` / `text_runs`) can read it.
fn sc_of(slot: &OverlaySlot) -> Scene {
    sc_of_on(&base_scene(), slot)
}

/// The open slot's surface composed over `base` — needed when the base's body owner (and so the
/// tier) matters.
fn sc_of_on(base: &Scene, slot: &OverlaySlot) -> Scene {
    base.with_items(slot.active().expect("an open surface").items().to_vec())
}

/// Does the surface own an item whose key ends with `suffix`?
fn owns(sc: &Scene, suffix: &str) -> bool {
    let want = format!(">{suffix}");
    box_items(sc).into_iter().any(|(o, _)| o.ends_with(&want))
        || text_runs(sc).into_iter().any(|(o, _, _, _)| o.ends_with(&want))
}

/// The painted view-bar labels, in DOM order (`text-transform:uppercase` is the painted text).
fn toggle_labels(sc: &Scene) -> Vec<String> {
    box_items(sc)
        .into_iter()
        .filter(|(o, _)| o.rsplit('>').next().is_some_and(|l| l.starts_with("button.dt-viewbtn")))
        .filter_map(|(key, _)| {
            text_runs(sc).into_iter().find(|(o, _, _, _)| o.starts_with(&format!("{key}~"))).map(|(_, s, _, _)| s)
        })
        .collect()
}

/// Centre of the first painted box whose leaf starts with `leaf_start`.
fn center(sc: &Scene, leaf_start: &str) -> Option<(f64, f64)> {
    let (_, r) = box_items(sc).into_iter().find(|(o, _)| o.rsplit('>').next().is_some_and(|l| l.starts_with(leaf_start)))?;
    Some((r[0] as f64 + r[2] as f64 / 2.0, r[1] as f64 + r[3] as f64 / 2.0))
}

/// Centre of the view-bar button whose painted label reads `label`.
fn toggle_center(sc: &Scene, label: &str) -> Option<(f64, f64)> {
    for (key, r) in box_items(sc).into_iter().filter(|(o, _)| o.rsplit('>').next().is_some_and(|l| l.starts_with("button.dt-viewbtn"))) {
        let hit = text_runs(sc).into_iter().any(|(o, s, _, _)| o.starts_with(&format!("{key}~")) && s == label);
        if hit {
            return Some((r[0] as f64 + r[2] as f64 / 2.0, r[1] as f64 + r[3] as f64 / 2.0));
        }
    }
    None
}

fn text_run(sc: &Scene, suffix: &str) -> Option<String> {
    let want = format!(">{suffix}");
    text_runs(sc).into_iter().find(|(o, _, _, _)| o.ends_with(&want)).map(|(_, s, _, _)| s)
}
