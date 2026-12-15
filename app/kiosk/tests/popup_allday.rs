//! F3g all-day — the day popup's ALL-DAY section (`day-popup.js:10-14,51-57`).
//!
//! The C3 day model has always partitioned all-day rows (`DayModel::all_day_idx`) and the viewport
//! JavaScript gives them their own block: a `.dt-allday` section whose `div.dt-section-label` reads
//! "All day" over one `button.dt-allday-card` per event, and — when the day has NO timed rows — the
//! `.dt-allday.dt-allday-only` variant that IS the popup body.
//!
//! NO WebKit capture of an all-day day exists: the committed `payload/day.json` carries no all-day
//! rows, so there is no `scenes/day_*` counterpart and no PNG to gate. These are STRUCTURE and
//! TEXT assertions over the built display list — surface non-vacuity, the panel box, the label
//! string, one titled card per all-day event, and the section's place above the timeline — never a
//! pixel comparison.
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache};
use dashgo_kiosk::kiosk::actions::{Action, Date};
use dashgo_kiosk::kiosk::daypop;
use dashgo_kiosk::kiosk::overlay::OverlaySlot;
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

fn box_item(owner: &str, r: [f64; 4]) -> Value {
    json!({
        "k": "b", "r": r, "owner": owner, "pos": 0, "op": 1,
        "bw": [0, 0, 0, 0], "rad": [0, 0, 0, 0],
        "bs": ["none", "none", "none", "none"],
        "bc": ["rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)"],
    })
}

/// The dashboard the popup opens over: all `build_popup_day` needs is the body box (viewport + the
/// V2 owner root), exactly the seam `tests/daypop_open.rs` uses.
fn base_scene() -> Scene {
    Scene::from_json(&json!({
        "bodyBg": "rgb(10,10,13)",
        "items": [box_item("html>body[0]", [0.0, 0.0, 1024.0, 600.0])],
    }))
}

fn table() -> StyleTable { StyleTable::load(&fix("styles_1024x600.json")).expect("S2 style table") }

const DAY_MS: i64 = 1_795_100_400_000; // 2026-11-19 00:00 America/Chicago
const HOUR: i64 = 3_600_000;

/// A payload day object plus the model rows `build_day_model` takes. Titles are neutral filler —
/// no household data.
fn day_of(rows: &[(&str, i64, Option<i64>, bool)]) -> (Value, Vec<(i64, Option<i64>, bool)>) {
    let events: Vec<Value> = rows.iter()
        .map(|(t, s, e, ad)| json!({ "title": t, "startMs": s, "endMs": e, "allDay": ad }))
        .collect();
    let evs = rows.iter().map(|(_, s, e, ad)| (*s, *e, *ad)).collect();
    (json!({ "d": 0, "events": events }), evs)
}

/// Built box rects of `sc` keyed by the owner-key suffix test.
fn boxes_ending(sc: &Scene, suffix: &str) -> Vec<[f32; 4]> {
    let want = format!(">{suffix}");
    box_items(sc).into_iter().filter(|(o, _)| o.ends_with(&want)).map(|(_, r)| r).collect()
}

fn box_ending(sc: &Scene, suffix: &str) -> Option<[f32; 4]> {
    boxes_ending(sc, suffix).into_iter().next()
}

/// Same, for an owner key whose leaf carries a class list the test cannot spell exactly
/// (`button.dt-event.dt-event-normal[0]`, `...dt-event-compact...`).
fn boxes_with(sc: &Scene, needle: &str) -> Vec<[f32; 4]> {
    box_items(sc).into_iter().filter(|(o, _)| o.rsplit('>').next().is_some_and(|leaf| leaf.starts_with(needle)))
        .map(|(_, r)| r).collect()
}

fn text_ending(sc: &Scene, suffix: &str) -> Option<String> {
    let want = format!(">{suffix}");
    text_runs(sc).into_iter().find(|(o, _, _, _)| o.ends_with(&want)).map(|(_, s, _, _)| s)
}

/// Build the popup for `rows` over `base` and return the composed scene (base + surface).
fn popup(rows: &[(&str, i64, Option<i64>, bool)], base: &Scene, rp: &mut Replay) -> Scene {
    let z = Zone::load_named("America/Chicago");
    let (day, evs) = day_of(rows);
    let model = build_day_model(&z, DAY_MS, &evs, 1024.0, 600.0);
    let dt = DayText::of(&day, DAY_MS, &z);
    let pop = build_popup_day(&model, &dt, &table(), base, rp);
    assert!(!pop.items.is_empty(), "the all-day day must paint a surface, got {} items", pop.items.len());
    let mut items = base.items.clone();
    items.extend(pop.items.iter().cloned());
    base.with_items(items)
}

/// An ALL-DAY-ONLY day: 1.5.26 opens it on the LIST (`day-popup.js:145`), so the
/// `.dt-allday.dt-allday-only` timeline variant is NEVER painted — no section, no grid. The
/// positive list assertions live in `tests/popup_list.rs`; this pins the absence here so the
/// F3g all-day chunk cannot creep back into the all-day-only surface.
#[test]
fn an_all_day_only_day_paints_no_all_day_section() {
    let rp = replay();
    let base = base_scene();
    let rows = [
        ("Holiday A", DAY_MS, Some(DAY_MS + 24 * HOUR), true),
        ("Holiday B", DAY_MS, Some(DAY_MS + 24 * HOUR), true),
    ];
    let full = popup(&rows, &base, &mut rp.borrow_mut());

    // (1) the panel is the popup's own `#pop` box, on screen.
    let panel = box_ending(&full, "div.daytimelinepop#pop[0]").expect("the panel box exists");
    assert!(panel[2] > 100.0 && panel[3] > 100.0, "a real panel, got {panel:?}");
    assert!(box_ending(&full, "div.show#scrim[7]").is_some(), "the scrim is painted");

    // (2) an all-day-only day is a LIST: no section, no grid, and the list is there instead.
    assert!(box_ending(&full, "div.dt-allday.dt-allday-only[0]").is_none(),
        "the all-day-only timeline variant is unreachable from the UI, so it is never painted");
    assert!(box_ending(&full, "div.dt-allday[0]").is_none(), "no all-day section at all");
    assert!(box_ending(&full, "div.dt-grid[0]").is_none(), "an all-day-only day has no timeline grid");
    assert!(boxes_ending(&full, "button.dt-event[0]").is_empty(), "no timeline cards");
    assert!(box_ending(&full, "div.dt-list[0]").is_some(), "the List view is the surface");
    assert!(boxes_ending(&full, "button.dt-list-card[0]").len() == 1, "one list card per event");
}

/// A MIXED day: the all-day section is appended to `.dt-wrap` ABOVE the timeline grid, and every
/// timeline card sits below it (flex column: section, 12px gap, grid).
#[test]
fn a_mixed_day_puts_the_all_day_section_above_the_timeline() {
    let rp = replay();
    let base = base_scene();
    let rows = [
        ("Holiday A", DAY_MS, Some(DAY_MS + 24 * HOUR), true),
        ("Standup", DAY_MS + 9 * HOUR, Some(DAY_MS + 10 * HOUR), false),
    ];
    let full = popup(&rows, &base, &mut rp.borrow_mut());

    let section = box_ending(&full, "div.dt-allday[0]").expect("the all-day section");
    assert!(box_ending(&full, "div.dt-allday.dt-allday-only[0]").is_none(),
        "a mixed day uses the plain `.dt-allday`, not the only variant");
    let label = text_ending(&full, "div.dt-section-label[0]~t0").expect("the section label run");
    assert_eq!(label, "All day");
    let all_card = box_ending(&full, "button.dt-allday-card[0]").expect("the all-day card");
    let all_title = text_ending(&full, "button.dt-allday-card[0]>div.dt-card-main[0]>span.dt-card-title[0]~t0")
        .expect("the all-day card title");
    assert_eq!(all_title, "Holiday A");

    let grid = box_ending(&full, "div.dt-grid[0]").expect("the timeline grid");
    let timed = boxes_with(&full, "button.dt-event.");
    assert_eq!(timed.len(), 1, "the timed event has a timeline card: {timed:?}");
    // The section — label and cards — ends before the grid starts, and the timed card is below it.
    assert!(section[1] + section[3] <= grid[1] + 0.01,
        "the all-day section ends above the grid: section {:?} vs grid {:?}", section, grid);
    assert!(all_card[1] < timed[0][1], "the all-day card is above the timeline card: {:?} vs {:?}", all_card, timed[0]);
    assert!(all_card[1] + all_card[3] < grid[1], "the all-day card ends above the grid");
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

/// The TRIGGER: tapping the day after today, whose only event is all-day, must OPEN the popup —
/// `daypop::open` returns true, the slot holds a DayPopup, and the loop prints nothing (the
/// unopenable-day path this replaces kept the `ACTION DayPopup ... (emitted)` line).
#[test]
fn an_all_day_only_day_opens_the_popup_through_the_trigger() {
    let rp = replay();
    let z = Zone::load_named("America/Chicago");
    let today = Date::new(2026, 11, 19);
    let today_ms = z.utc_from_local_pick(2026, 11, 19, 0, 0, 0, false);
    let d1 = z.add_days_ms(today_ms, 1);

    let mut cache = EventsCache::default();
    cache.version = 7;
    cache.events = vec![ev("Holiday A", d1, Some(d1 + 24 * HOUR), true)];
    let mut data = DashboardData::default();
    data.settings.raw = json!({ "timezone": "America/Chicago" });
    data.events = cache;

    let base = base_scene();
    let mut regs = regions::detect_scene(&base, &[]);
    let action = Action::DayPopup { date: Date::new(2026, 11, 20) };
    let mut slot = OverlaySlot::new();
    let line = daypop::dispatch(&action, &mut slot, &data, &z, today, Some(&table()), &base, &base,
        (1024.0, 600.0), &mut regs, &mut rp.borrow_mut());
    assert!(line.is_empty(), "the all-day-only day opens silently, got {line:?}");
    assert!(slot.is_open(), "the slot holds the surface");
    let o = slot.active().expect("open");
    assert_eq!(o.kind(), dashgo_kiosk::kiosk::OverlayKind::DayPopup);
    let [x, y, w, h] = o.rect();
    assert!(w > 100.0 && h > 100.0, "a real panel, got {:?}", o.rect());
    assert!(x >= 0.0 && y >= 0.0 && x + w <= 1024.0 && y + h <= 600.0, "on screen: {:?}", o.rect());

    let owners: Vec<&str> = o.items().iter().filter_map(|i: &Arc<_>| i.owner.as_deref()).collect();
    assert!(owners.iter().any(|k| k.ends_with("div.dt-list[0]")), "the list is in the surface: {owners:?}");
    assert!(owners.iter().any(|k| k.ends_with("button.dt-list-card[0]")), "the event card is in the surface: {owners:?}");
}
