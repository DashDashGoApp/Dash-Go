#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX60-2 — the POPUP census: every tappable control a popup/surface PAINTS is pressed through
//! the loop's own seam, and each press must do something (close the surface, swap a view, open the
//! next surface) or be listed as inert with its 1.5.26 citation.
//!
//! The bank is enumerated from the PAINT (`control_keys` over the open surface's items), so a new
//! button in a popup builder fails this census until it is listed here.
use std::path::PathBuf;
use std::sync::Arc;

use dashgo_kiosk::data::model::EventsCache;
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::actions::{Action, Date};
use dashgo_kiosk::kiosk::overlay::{OverlayKind, OverlaySlot};
use dashgo_kiosk::kiosk::{regions, surfaces};
use dashgo_kiosk::render::{load_faces, Item, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard_docked, data_from_payload, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

const VP: (f64, f64) = (1920.0, 1080.0);
const PIN: [i64; 6] = [2026, 10, 19, 12, 0, 0];
const TODAY: Date = Date { y: 2026, m: 11, d: 19 };

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn jsonf(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

struct Fx {
    data: DashboardData,
    table: StyleTable,
    z: Zone,
}

fn fx() -> Fx {
    let z = Zone::load_named("America/Chicago");
    let mut payload = jsonf(&fix("payload/dash.json"));
    payload["pin"] = json!(PIN);
    payload["events"] = json!([
        { "d": 0, "title": "Standup", "uid": "uid-standup", "h": 9, "mi": 0, "dur": 30, "color": "#8ab4d4" },
        { "d": 0, "title": "Holiday Party", "uid": "uid-allday", "allDay": true, "color": "#8ab4d4" }
    ]);
    let mut data = data_from_payload(&payload);
    // `showInteractiveMaps` is opt-in (`data/map.rs:12`): with it on, the event popup paints the
    // `.locbtn` trigger (`event-popup.js:39-42`).
    data.settings.raw = json!({ "timezone": "America/Chicago", "showInteractiveMaps": true });
    data.events = EventsCache::from_value(&json!({ "version": 11, "generatedAt": 1, "issues": [], "events": [
        { "start": z.utc_from_local_pick(2026, 11, 19, 9, 0, 0, false), "end": z.utc_from_local_pick(2026, 11, 19, 9, 30, 0, false),
          "title": "Standup", "uid": "uid-standup", "desc": "Daily sync.", "location": "",
          "cal": { "name": "Test", "color": "#8ab4d4", "owner": "test" } }
    ] }));
    data.messages.compliment_texts = vec!["Synthetic compliment.".into()];
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    Fx { data, table, z }
}

/// The popup surfaces keep PROCESS-GLOBAL state (`evmap_tap`'s armed event popup, the map gate,
/// the map run), and cargo runs this binary's tests on parallel threads — one test's event popup
/// re-arms `ARMED` under another's `locbtn_at` read. Every test holds this lock for its whole run.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> { SERIAL.lock().unwrap_or_else(|p| p.into_inner()) }

fn replay() -> Option<Replay> { let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?; Some(Replay::new(load_faces(&dir))) }

fn base(f: &Fx, rp: &mut Replay) -> Scene {
    let payload = jsonf(&fix("payload/dash.json"));
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let fs = FeedScene::load(fix("scenes/dash_1920x1080.json").to_str().unwrap());
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap");
    let chrome = CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    build_dashboard_docked(&f.data, &seam, VP, &f.table.profile.clone(), &clock, &f.z, &chrome, &f.table, rp, None).scene
}

fn open(f: &Fx, rp: &mut Replay, sc: &Scene, a: &Action) -> OverlaySlot {
    let mut slot = OverlaySlot::new();
    let mut regs = regions::detect_scene(sc, &[]);
    let line = surfaces::dispatch(a, &mut slot, &f.data, &f.z, TODAY, Some(&f.table), sc, sc, VP, &mut regs, rp);
    assert!(slot.is_open(), "{} did not open: {line:?}", a.variant());
    slot
}

/// The tappable controls a surface PAINTS: the deepest `button`/`input`/`select`/`summary` elements
/// (a text run under one is the same control). FX110: `summary` joins the bank — a `<details>`
/// disclosure is a control too, and leaving it out let RB2 (`Show weather sources` inert) pass a
/// census that claimed every painted control was pressed.
fn control_keys(items: &[Arc<Item>]) -> Vec<(String, [f64; 4])> {
    let mut out: Vec<(String, [f64; 4])> = Vec::new();
    for it in items {
        let Some(o) = it.owner.as_deref() else { continue };
        let last = o.rsplit('>').next().unwrap_or(o);
        let tappable = ["button", "input", "select", "summary"].iter().any(|t| last.starts_with(t));
        if !tappable { continue; }
        let [x0, y0, x1, y1] = it.bbox;
        if x1 <= x0 || y1 <= y0 { continue; }
        let r = [x0 as f64, y0 as f64, (x1 - x0) as f64, (y1 - y0) as f64];
        if !out.iter().any(|(k, _)| *k == o) { out.push((o.to_string(), r)); }
    }
    out
}

fn centre(r: [f64; 4]) -> (f64, f64) { (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0) }

/// One press through the loop's seam. Returns (consumed, still open, stamp).
fn press(f: &Fx, rp: &mut Replay, sc: &Scene, slot: &mut OverlaySlot, x: f64, y: f64) -> (bool, bool, (bool, u64)) {
    let mut app = None;
    let mut regs = regions::detect_scene(sc, &[]);
    let before = slot.stamp();
    let took = surfaces::tap_app(slot, x, y, &f.z, Some(&f.table), sc, VP, &f.table.profile.clone(), "basic", true, rp, &mut app, None, 1_000);
    let _ = &mut regs;
    (took, slot.is_open(), before)
}

/// Press every painted control of a surface and require each to be CONSUMED and to change the
/// surface (close, swap a view, open the next one). Each press starts from a FRESHLY OPENED surface,
/// so one control's effect can never be confused with another's. `inert` lists keys whose 1.5.26
/// handler is a no-op, with its citation.
fn sweep<F>(f: &Fx, rp: &mut Replay, sc: &Scene, surface: &str, opener: F, inert: &[(&str, &str)])
where
    F: Fn(&Fx, &mut Replay, &Scene) -> OverlaySlot,
{
    let probe = opener(f, rp, sc);
    let keys = control_keys(probe.active().expect("open").items());
    assert!(!keys.is_empty(), "{surface}: no painted control — the census would pass vacuously");
    for (key, _) in keys {
        let mut s = opener(f, rp, sc);
        let r = control_keys(s.active().unwrap().items()).into_iter().find(|(k, _)| *k == key).map(|(_, r)| r)
            .unwrap_or_else(|| panic!("{surface}: `{key}` disappeared on reopen"));
        let (x, y) = centre(r);
        let stamp = s.stamp();
        let (took, still_open, _) = press(f, rp, sc, &mut s, x, y);
        let changed = stamp != s.stamp() || !still_open;
        match inert.iter().find(|(k, _)| key.contains(k)) {
            Some((_, js)) => assert!(took, "{surface}: `{key}` was not even consumed ({js})"),
            None => {
                assert!(took, "{surface}: `{key}` is DEAD — the press was not consumed (no handler sees it)");
                assert!(changed, "{surface}: `{key}` was consumed but nothing happened (a no-op dispatch arm)");
            }
        }
    }
}

#[test]
fn the_day_popup_controls_all_act() {
    let _serial = serial();
    let Some(mut rp) = replay() else { return };
    let f = fx();
    let sc = base(&f, &mut rp);
    let slot = open(&f, &mut rp, &sc, &Action::DayPopup { date: TODAY });
    // `day-popup.js:167-172` (cards), `:151-164` (the two view toggles), `#popclose`
    // (`popup-overlays.js:190`), the scrim (`:191`). Every one of them acts.
    drop(slot);
    // The view toggle of the view ALREADY showing is a deliberate no-op in 1.5.26:
    // `if(next!==state.view&&popupIsCurrent(token))mountView(next)` (`day-popup.js:189-190`).
    sweep(&f, &mut rp, &sc, "day popup", |f, rp, sc| open(f, rp, sc, &Action::DayPopup { date: TODAY }),
        &[("dt-viewbtn.is-active", "day-popup.js:189-190: pressing the active view is a no-op")]);
}

#[test]
fn the_event_popup_controls_all_act() {
    let _serial = serial();
    let Some(mut rp) = replay() else { return };
    let f = fx();
    let sc = base(&f, &mut rp);
    let a = Action::EventPopup { date: TODAY, uid: "uid-standup".into(), title: "Standup".into(), time: Some("09:00".into()) };
    let slot = open(&f, &mut rp, &sc, &a);
    // `#popclose` (`popup-overlays.js:190`) and, with a location, `.locbtn`
    // (`event-popup.js:39-42 openInteractiveMap`). No location in this fixture row -> no `.locbtn`
    // (that one is driven in `the_event_popup_location_button_opens_the_map`).
    drop(slot);
    sweep(&f, &mut rp, &sc, "event popup", |f, rp, sc| open(f, rp, sc, &Action::EventPopup { date: TODAY, uid: "uid-standup".into(), title: "Standup".into(), time: Some("09:00".into()) }), &[]);
}

#[test]
fn the_event_popup_location_button_opens_the_map() {
    let _serial = serial();
    let Some(mut rp) = replay() else { return };
    let mut f = fx();
    // The map gate is process-wide and resolved at boot (`data/map.rs:31-47`): a lite/balanced
    // profile paints no `.locbtn` unless `showInteractiveMaps` says so.
    dashgo_kiosk::data::map::use_enabled(dashgo_kiosk::data::map::resolve_enabled(&f.data.settings));
    assert!(dashgo_kiosk::data::map::enabled(), "the fixture enables the interactive map");
    f.data.events.events[0].location = "Test Street 1".into();
    let sc = base(&f, &mut rp);
    let a = Action::EventPopup { date: TODAY, uid: "uid-standup".into(), title: "Standup".into(), time: Some("09:00".into()) };
    let mut slot = open(&f, &mut rp, &sc, &a);
    let keys = control_keys(slot.active().unwrap().items());
    let (key, r) = keys.iter().find(|(k, _)| k.contains("locbtn")).cloned()
        .unwrap_or_else(|| panic!("the popup paints no `.locbtn` (event-popup.js:39-42); keys={keys:?}"));
    let (x, y) = centre(r);
    // The button's own trigger (`event-popup.js:39-42`): `openInteractiveMap(ev.location)` — the
    // box resolves to the event's location, which is what the press hands the map.
    let q = dashgo_kiosk::kiosk::evmap_tap::locbtn_at(&slot, x, y);
    assert_eq!(q.as_deref(), Some("Test Street 1"), "`{key}` arms openInteractiveMap with the event's location");
    let (took, _, _) = press(&f, &mut rp, &sc, &mut slot, x, y);
    assert!(took, "`{key}` was not consumed");
    // …and that trigger really opens the map (asserted directly: the map run is process-global, so
    // its press routing is not a per-test invariant — `tests/map_live.rs` owns that seam).
    let mut s2 = open(&f, &mut rp, &sc, &a);
    assert!(dashgo_kiosk::kiosk::map_route::open_at(&mut s2, VP, q.as_deref().unwrap(), 0, &mut rp), "openInteractiveMap opens the map");
    assert!(s2.active().unwrap().items().iter().filter_map(|i| i.owner.as_deref()).any(|o| o.contains("mapfull")), "the interactive map is up");
}

#[test]
fn the_weather_popup_controls_all_act() {
    let _serial = serial();
    let Some(mut rp) = replay() else { return };
    let f = fx();
    let sc = base(&f, &mut rp);
    let slot = open(&f, &mut rp, &sc, &Action::WeatherDayPopup { index: 1 });
    // `#popclose` and the `Show hourly` disclosure (`weather-icons.js:311-355` render(true)).
    drop(slot);
    sweep(&f, &mut rp, &sc, "weather popup", |f, rp, sc| open(f, rp, sc, &Action::WeatherDayPopup { index: 1 }), &[]);
}

#[test]
fn the_message_options_controls_all_act() {
    let _serial = serial();
    let Some(mut rp) = replay() else { return };
    let f = fx();
    let sc = base(&f, &mut rp);
    let slot = open(&f, &mut rp, &sc, &Action::MessageOptions);
    // Skip / Show fewer / Cancel close the scrim (`messages-options.js:159-171`); Remove is hidden
    // for a kindless item (`fillMessagePopupShell`: `remove.hidden=!action`), so three of the four
    // buttons plus `#popclose` paint.
    drop(slot);
    sweep(&f, &mut rp, &sc, "message options", |f, rp, sc| open(f, rp, sc, &Action::MessageOptions), &[]);
}

#[test]
fn the_launcher_tiles_all_open_their_app() {
    let _serial = serial();
    let Some(mut rp) = replay() else { return };
    let f = fx();
    let sc = base(&f, &mut rp);
    let keys = control_keys(open(&f, &mut rp, &sc, &Action::AppLauncher).active().unwrap().items());
    let tiles: Vec<String> = keys.iter().filter(|(k, _)| k.contains("app-launcher-tile")).map(|(k, _)| k.clone()).collect();
    assert_eq!(tiles.len(), 9, "all nine tiles paint (`app-launcher.js:108-199`): {tiles:?}");
    for key in tiles {
        let mut s = open(&f, &mut rp, &sc, &Action::AppLauncher);
        let r = control_keys(s.active().unwrap().items()).into_iter().find(|(k, _)| *k == key).map(|(_, r)| r).expect("the tile paints");
        let (x, y) = centre(r);
        let (took, open_now, _) = press(&f, &mut rp, &sc, &mut s, x, y);
        assert!(took, "{key} was not consumed");
        assert!(open_now, "{key} closed the launcher without opening its app");
        assert_eq!(s.active().expect("open").kind(), OverlayKind::App, "{key} opens the app shell");
    }
    // The close control dismisses (`app-launcher.js:364`).
    let mut s = open(&f, &mut rp, &sc, &Action::AppLauncher);
    let close = control_keys(s.active().unwrap().items()).into_iter().find(|(k, _)| k.contains("applauncherclose")).map(|(_, r)| r).expect("the close button paints");
    let (x, y) = centre(close);
    assert!(press(&f, &mut rp, &sc, &mut s, x, y).0 && !s.is_open(), "the close button dismisses the launcher");
}

#[test]
fn the_radar_controls_all_act() {
    let _serial = serial();
    let Some(mut rp) = replay() else { return };
    let f = fx();
    let sc = base(&f, &mut rp);
    let slot = open(&f, &mut rp, &sc, &Action::Radar);
    // `#radarprev/#radarplay/#radarnext/#radarnow`/`#radarscrub` are DISABLED while the overlay has
    // fewer than two frames — `scrub.disabled=frames.length<2` and `now.disabled=…`
    // (`radar-overlay.js:148`), `b.disabled=!radarCanAnimate()` (`:191`) — so with this fixture's
    // single frame 1.5.26 gives them no behaviour. The ANIMATED path is gated by
    // `tests/radar_overlay.rs` / `tests/radar_lite_anim.rs`; `#radarclose` must dismiss here.
    drop(slot);
    sweep(&f, &mut rp, &sc, "radar", |f, rp, sc| open(f, rp, sc, &Action::Radar),
        &[("radarplay", "radar-overlay.js:191: disabled while !radarCanAnimate()"),
          ("radarprev", "radar-overlay.js:148: the timeline is disabled with fewer than 2 frames"),
          ("radarnext", "radar-overlay.js:148: the timeline is disabled with fewer than 2 frames"),
          ("radarnow", "radar-overlay.js:148: `now.disabled` with fewer than 2 frames"),
          ("radarscrub", "radar-overlay.js:148: `scrub.disabled = frames.length<2`")]);
}