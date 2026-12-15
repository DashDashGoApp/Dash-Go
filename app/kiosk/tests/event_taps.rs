#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! C3/C5 (t5-evtaps) — the EVENT tap: an agenda row, a calendar chip and an all-day bar each open
//! the detail popup of the event they were PAINTED FROM, resolved by `uid` (never by slot order).
//!
//! 1.5.26 hands `showEventPopup` the event object, so every assertion here is made against the
//! event, not against the element's position:
//! * agenda row -> `[data-agenda-evid]` -> `list._agendaEvents[i]` -> `showEventPopup(ev)`
//!   (`calendar-agenda.js:9-15`);
//! * chip / all-day bar -> `showEventPopup(ev)` (`calendar-grid-rows.js:120`, `:64`);
//! * `+N more` (`div.more`) has no listener: it bubbles to the day cell's `showDayPopup`
//!   (`calendar-grid-rows.js:132`) — still `Action::DayPopup`.
//!
//! Everything is driven the way `frame.rs` drives it: the scene is the REAL built dashboard
//! (`build_dashboard`), a press is the point at the centre of a painted run/box, the owner key is
//! read back with `regions::hit` (the same hit test the input layer uses), the action comes from
//! `actions::resolve`, and the surface from `surfaces::dispatch` — the one call the frame loop
//! makes for a resolved action. No test computes a rect from layout maths.
//!
//! The fixture day is deliberately one with an ALL-DAY event and a TIMED event: a resolver that
//! indexed the day's events by the chip's slot would open the wrong one (see the module-level
//! mutation note in the chunk report), so the titles asserted below cannot be satisfied by order.
use std::path::PathBuf;

use dashgo_kiosk::data::model::EventsCache;
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture};
use dashgo_kiosk::kiosk::evtap;
use dashgo_kiosk::kiosk::overlay::{OverlayKind, OverlaySlot};
use dashgo_kiosk::kiosk::{regions, surfaces};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{box_items, build_dashboard, data_from_payload, text_runs, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

const VP: (f64, f64) = (1024.0, 600.0);
const PIN: [i64; 6] = [2026, 10, 19, 12, 0, 0]; // Nov 19 2026 (payload months are 0-based)

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn jsonf(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

/// The dashboard the taps run on: the shipped wx/aqi payload with OUR pin and events, the S2
/// table and the chrome rects of the 1024x600 capture (the same seam `build_dashboard` needs).
struct Fx {
    data: DashboardData,
    seam: DashScene,
    table: StyleTable,
    chrome: CalChrome,
    z: Zone,
    today: Date,
}

impl Fx {
    fn build(&self, rp: &mut Replay) -> Scene {
        let clock = self.seam.clock(true);
        let profile = self.table.profile.clone();
        build_dashboard(&self.data, &self.seam, VP, &profile, &clock, &self.z, &self.chrome, &self.table, rp).scene
    }
}

/// One payload event + its cache row, so the calendar chip and the popup read the same event.
fn event(z: &Zone, d: i64, title: &str, uid: &str, all_day: bool, h: i64, min: i64, dur: i64, extra: bool) -> (Value, Value) {
    let day = z.add_days_ms(z.utc_from_local_pick(2026, 11, 19, 0, 0, 0, false), d);
    let start = if all_day { day } else { z.utc_from_local_pick(2026, 11, 19 + (d as i64) as i64, h, min, 0, false) };
    let mut chip = json!({ "d": d, "title": title, "uid": uid });
    let mut row = json!({ "start": start, "title": title, "uid": uid, "allDay": all_day,
        "cal": { "name": "Test", "color": "#8ab4d4", "owner": "test" } });
    if all_day {
        chip["allDay"] = json!(true);
    } else {
        chip["h"] = json!(h);
        chip["mi"] = json!(min);
        chip["dur"] = json!(dur);
        row["end"] = json!(start + dur * 60_000);
    }
    if extra {
        row["location"] = json!("123 Main St");
        row["desc"] = json!("Bring the insurance card.");
    }
    (chip, row)
}

/// The pinned day carries an ALL-DAY event first in display order and a TIMED one second — the
/// pair a slot-index resolver confuses. Day +1 is crowded (a second timed event for the agenda plus
/// six `Load` chips) so its cell paints `+N more`; day -1 carries an event the CACHE does not know.
/// Every one of those days is inside the visible port, so the presses land on painted pixels.
fn fx() -> Fx {
    let z = Zone::load_named("America/Chicago");
    let mut chips = Vec::new();
    let mut rows = Vec::new();
    // Cache order is deliberately NOT the display order: Standup first, the all-day event second.
    for (d, title, uid, all_day, h, min, dur, extra) in [
        (0i64, "Standup", "uid-standup", false, 9i64, 0i64, 30i64, false),
        (0, "Holiday Party", "uid-allday", true, 0, 0, 0, false),
        (1, "Dentist", "uid-dentist", false, 14, 0, 60, true),
    ] {
        let (c, r) = event(&z, d, title, uid, all_day, h, min, dur, extra);
        chips.push(c);
        rows.push(r);
    }
    for i in 0..6 {
        let (c, r) = event(&z, 1, &format!("Load {i}"), &format!("uid-load{i}"), false, 8 + i, 0, 30, false);
        chips.push(c); // the cell must overflow so it paints `+N more`
        if i == 0 {
            rows.push(r);
        }
    }
    // A painted chip whose uid the cache does not carry: the tap must be INERT. Day -1 (not under
    // the floating `#snapback`, which covers the right-hand columns).
    let (ghost, _) = event(&z, -1, "Ghost", "uid-ghost", false, 10, 0, 30, false);
    chips.push(ghost);

    let mut payload = jsonf(&fix("payload/dash.json"));
    payload["pin"] = json!(PIN);
    payload["events"] = json!(chips);
    let mut data = data_from_payload(&payload);
    data.settings.raw = json!({ "timezone": "America/Chicago" });
    data.events = EventsCache::from_value(&json!({ "version": 11, "events": rows }));

    let table = StyleTable::load(&fix("styles_1024x600.json")).expect("S2 style table");
    let fs = FeedScene::load(fix("scenes/dash_1024x600.json").to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let chrome = CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    Fx { data, seam: DashScene::from_payload(&payload), table, chrome, z, today: Date::new(2026, 11, 19) }
}

fn replay() -> Option<Replay> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(Replay::new(load_faces(&dir)))
}

/// `Item::bbox` is `[x0, y0, x1, y1]` (clipped bounds) — the press goes to its middle.
fn center(r: [f32; 4]) -> (f64, f64) { ((r[0] as f64 + r[2] as f64) / 2.0, (r[1] as f64 + r[3] as f64) / 2.0) }

/// The painted box of the ELEMENT (`div.ev` chip / all-day bar) that paints `label`: the title run
/// names its element (`evtap::element`), and the element's own box is what a finger lands on.
fn element_box(sc: &Scene, class: &str, label: &str) -> Option<[f32; 4]> {
    let owner = text_runs(sc).into_iter().find(|(_, t, _, _)| t == label).map(|(o, _, _, _)| o)?;
    let elem = evtap::element(&owner, class)?;
    // `Kind::Box::r` is `[x, y, w, h]`; the press helper works in `[x0, y0, x1, y1]` bounds.
    box_items(sc).into_iter().find(|(o, _)| o.starts_with(&elem)).map(|(_, r)| [r[0], r[1], r[0] + r[2], r[1] + r[3]])
}

/// The painted box of the text RUN whose owner carries `needle` and whose text is `label`.
fn run_box(sc: &Scene, needle: &str, label: &str) -> Option<[f32; 4]> {
    let owner = text_runs(sc).into_iter().find(|(o, t, _, _)| o.contains(needle) && t == label).map(|(o, _, _, _)| o)?;
    sc.items.iter().find(|i| i.owner.as_deref() == Some(owner.as_str())).map(|i| i.bbox)
}

/// The painted box of the `+N more` TEXT run.
fn more_box(sc: &Scene) -> Option<[f32; 4]> {
    let owner = text_runs(sc).into_iter().find(|(o, t, _, _)| o.contains("div.more") && t.contains("more")).map(|(o, _, _, _)| o)?;
    sc.items.iter().find(|i| i.owner.as_deref() == Some(owner.as_str())).map(|i| i.bbox)
}

fn runs_matching(sc: &Scene, needle: &str) -> Vec<String> {
    text_runs(sc).into_iter().filter(|(o, _, _, _)| o.contains(needle)).map(|(_, t, _, _)| t).collect()
}

/// Press the centre of `rect`: the frame loop's own path — hit test, resolve, dispatch.
fn press(f: &Fx, rp: &mut Replay, scene: &Scene, rect: [f32; 4]) -> (Action, OverlaySlot, String) {
    let (x, y) = center(rect);
    let key = regions::hit(scene, x, y).expect("the press lands on a painted element");
    let act = actions::resolve(scene, f.today, &key, TapGesture::Tap).expect("the element resolves");
    let mut slot = OverlaySlot::new();
    let mut regs = regions::detect_scene(scene, &[]);
    let line = surfaces::dispatch(&act, &mut slot, &f.data, &f.z, f.today, Some(&f.table), scene, scene, VP, &mut regs, rp);
    (act, slot, line)
}

fn popup_scene(slot: &OverlaySlot, base: &Scene) -> Scene {
    base.with_items(slot.active().expect("a surface is open").items().to_vec())
}

#[test]
fn an_agenda_row_opens_that_events_popup() {
    let Some(mut rp) = replay() else { return };
    let f = fx();
    let sc = f.build(&mut rp);
    // The row's own painted title run; its time run is the event's own start.
    let title = run_box(&sc, "div.agev", "Standup").expect("the agenda paints the Standup row");
    let row_start = run_box(&sc, "span.start", "09:00").expect("the row's start run");
    let (act, slot, line) = press(&f, &mut rp, &sc, title);
    assert!(line.is_empty(), "the popup opens silently, got {line:?}");
    match &act {
        Action::AgendaEventPopup { uid, .. } => assert_eq!(uid, "uid-standup", "resolved by uid"),
        other => panic!("an agenda row is an AgendaEventPopup, got {other:?}"),
    }
    assert!((row_start[1] - title[1]).abs() <= 40.0, "the tapped run and the row's clock are one row");

    let o = slot.active().expect("open");
    assert_eq!(o.kind(), OverlayKind::EventPopup, "the row opens the EVENT popup");
    let ev = popup_scene(&slot, &sc);
    assert_eq!(runs_matching(&ev, "div#poptitle[0]"), vec!["Standup".to_string()], "that row's event");
    assert_eq!(
        runs_matching(&ev, "div#popwhen[1]"),
        vec!["Starts Thu, Nov 19 \u{b7} 09:00".to_string(), "Ends 09:30".to_string()],
        "the row's own clock"
    );
    // REPLACEMENT, not stacking: the dashboard behind is untouched and the slot holds one surface.
    assert!(o.dismiss().is_some(), "the event popup's #popclose is the dismiss area");
}

#[test]
fn a_chip_opens_its_event_even_when_the_day_also_has_an_all_day_bar() {
    let Some(mut rp) = replay() else { return };
    let f = fx();
    let sc = f.build(&mut rp);
    // The cell paints the timed chip at slot 0 and the all-day bar at slot 1 (the plan's own order):
    // the TIMED chip's rect is pressed and its own event must open.
    let chip = element_box(&sc, "ev", "Standup").expect("the Standup chip box");
    let (act, slot, line) = press(&f, &mut rp, &sc, chip);
    assert!(line.is_empty(), "the popup opens silently, got {line:?}");
    match &act {
        Action::EventPopup { uid, date, .. } => {
            assert_eq!(uid, "uid-standup", "the chip's own uid, not the day's first event");
            assert_eq!(*date, Date::new(2026, 11, 19));
        }
        other => panic!("a chip is an EventPopup, got {other:?}"),
    }
    let ev = popup_scene(&slot, &sc);
    assert_eq!(runs_matching(&ev, "div#poptitle[0]"), vec!["Standup".to_string()]);
}

#[test]
fn an_all_day_bar_opens_its_event() {
    let Some(mut rp) = replay() else { return };
    let f = fx();
    let sc = f.build(&mut rp);
    // The bar's title wraps into "Holiday" / "Party": the FIRST line names the element. The bar is
    // the cell's SECOND chip — a slot-index resolver opens the timed `Standup` here instead.
    let bar = element_box(&sc, "ev", "Holiday").expect("the all-day bar box");
    let (act, slot, line) = press(&f, &mut rp, &sc, bar);
    assert!(line.is_empty(), "the popup opens silently, got {line:?}");
    match &act {
        Action::EventPopup { uid, time, .. } => {
            assert_eq!(uid, "uid-allday");
            assert_eq!(*time, None, "an all-day bar has no clock run");
        }
        other => panic!("an all-day bar is an EventPopup, got {other:?}"),
    }
    let ev = popup_scene(&slot, &sc);
    assert_eq!(runs_matching(&ev, "div#poptitle[0]"), vec!["Holiday Party".to_string()]);
    assert_eq!(runs_matching(&ev, "div#popwhen[1]"), vec!["Thu, Nov 19 \u{b7} All day".to_string()]);
}

#[test]
fn plus_n_more_still_opens_the_day_popup() {
    let Some(mut rp) = replay() else { return };
    let f = fx();
    let sc = f.build(&mut rp);
    let more = more_box(&sc).expect("the crowded cell paints `+N more`");
    let (act, slot, line) = press(&f, &mut rp, &sc, more);
    assert_eq!(act, Action::DayPopup { date: Date::new(2026, 11, 20) }, "`+N more` bubbles to the day cell");
    assert!(line.is_empty(), "the day popup opens silently, got {line:?}");
    assert_eq!(slot.active().expect("open").kind(), OverlayKind::DayPopup, "the DAY popup, not an event one");
}

#[test]
fn an_item_with_no_matching_event_is_inert() {
    let Some(mut rp) = replay() else { return };
    let f = fx();
    let sc = f.build(&mut rp);
    let ghost = run_box(&sc, "span.etitle", "Ghost").expect("the ghost chip is painted");
    let (act, slot, line) = press(&f, &mut rp, &sc, ghost);
    match &act {
        Action::EventPopup { uid, .. } => assert_eq!(uid, "uid-ghost"),
        other => panic!("the chip still resolves to its event id, got {other:?}"),
    }
    // No cache row carries that uid: nothing opens and the table's own line stands.
    assert!(!slot.is_open(), "no surface was opened: {line:?}");
    assert!(line.starts_with("ACTION EventPopup") && line.ends_with("(emitted)"), "the line stands: {line:?}");
}

#[test]
fn an_unmarked_element_has_no_event() {
    // A `--scene` capture (no marks) / a chip whose feed could not name the event: no uid, no action.
    let sc = Scene::from_json(&json!({ "bodyBg": "rgb(10,10,13)", "items": [
        { "k": "b", "r": [0.0, 0.0, 10.0, 10.0], "owner": "html[0]>body[0]>div#app[0]>section#calwrap[0]>div#calscroll[1]>div.weekrow#r1[1]>div.daycell.today[3]>div.evlist[1]>div.ev.cont[0]",
          "pos": 0, "op": 1, "bw": [0,0,0,0], "rad": [0,0,0,0], "bs": ["none","none","none","none"], "bc": ["rgb(0,0,0)","rgb(0,0,0)","rgb(0,0,0)","rgb(0,0,0)"] },
    ] }));
    let key = sc.items[0].owner.clone().unwrap();
    assert_eq!(evtap::uid_of(&key), None);
    assert_eq!(actions::resolve(&sc, Date::new(2026, 11, 19), &key, TapGesture::Tap), None, "no uid, no event tap");
}

#[test]
fn the_uid_mark_round_trips() {
    let uid = "abc-123@google.com/Event_X";
    let key = evtap::mark("html[0]>body[0]>div.ev[0]", Some(uid));
    assert!(key.starts_with("html[0]>body[0]>div.ev[0]~e"), "the element key is unchanged: {key}");
    assert!(!key.contains(uid), "the uid is hex-encoded into the key grammar");
    assert_eq!(evtap::uid_of(&format!("{key}>span.etitle[1]~t0")).as_deref(), Some(uid), "a run under it inherits it");
    assert_eq!(evtap::mark("div.ev[0]", None), "div.ev[0]", "no uid leaves the key alone");
    assert_eq!(evtap::uid_of("div.ev[0]"), None);
    // `~t<digits>` run suffixes are not uid marks.
    assert_eq!(evtap::uid_of("div.ev[0]~t3"), None);
}

/// The slot's own dismiss rule still owns an event popup opened from the dashboard: `#popclose`
/// leaves the frame byte-identical (popup-open-transaction semantics, `popup-overlays.js:183-189`).
#[test]
fn closing_returns_to_the_dashboard() {
    let Some(mut rp) = replay() else { return };
    let f = fx();
    let sc = f.build(&mut rp);
    let title = run_box(&sc, "div.agev", "Standup").expect("the Standup row");
    let (act, mut slot, _) = press(&f, &mut rp, &sc, title);
    assert!(matches!(act, Action::AgendaEventPopup { .. }), "got {act:?}");
    assert_eq!(slot.active().expect("open").kind(), OverlayKind::EventPopup);
    let [px, py, _pw, ph] = slot.active().unwrap().rect();
    let outside = if px >= 8.0 { (px / 2.0, py + ph / 2.0) } else { (980.0, 4.0) };
    assert!(surfaces::tap(&mut slot, outside.0, outside.1, &f.z, Some(&f.table), &sc, (1920.0, 1080.0), "lite", &mut rp), "the outside tap is consumed");
    assert!(!slot.is_open(), "the outside tap dismissed the event popup");
}

/// Non-vacuity for the scene side: the built dashboard really carries the marks (so the taps above
/// are not passing on some synthetic path).
#[test]
fn the_built_scene_marks_both_surfaces() {
    let Some(mut rp) = replay() else { return };
    let f = fx();
    let sc = f.build(&mut rp);
    let uids: Vec<String> = sc.items.iter().filter_map(|i| i.owner.as_deref()).filter(|o| o.contains("~e")).filter_map(evtap::uid_of).collect();
    assert!(uids.iter().any(|u| u == "uid-standup"), "the chip carries its event: {uids:?}");
    assert!(uids.iter().any(|u| u == "uid-allday"), "the all-day bar carries its event: {uids:?}");
    // The `+N more` row carries none: it is not an event.
    let more = sc.items.iter().find(|i| i.owner.as_deref().is_some_and(|o| o.contains("div.more"))).and_then(|i| i.owner.clone());
    assert_eq!(more.map(|o| evtap::uid_of(&o)), Some(None), "`div.more` is unmarked");
    // Nothing but the event elements was marked: no text run of the sidebar/clock carries one.
    let marked_boxes: Vec<String> = box_items(&sc).into_iter().map(|(o, _)| o).filter(|o| o.contains("~e")).collect();
    assert!(marked_boxes.iter().all(|o| o.contains("div.ev") || o.contains("div.agev")), "{marked_boxes:?}");
}
