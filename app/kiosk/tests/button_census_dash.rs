#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX60-1 — the DASHBOARD BUTTON CENSUS: every tappable target the native dashboard PAINTS is
//! listed here with the 1.5.26 handler it stands for, and every row is driven through the loop's
//! own seams (hit test -> `actions::resolve` -> `surfaces::dispatch`).
//!
//! The census is a GATE, not a sample: [`families_in`] walks the REAL built dashboard (the same
//! `build_dashboard` call the frame makes), classifies every item, and fails when an item carries a
//! target token that [`family`] does not know — so a new button cannot be painted without a census
//! row. Each row then asserts the resolved [`Action`] (a row whose dispatch is stubbed out fails
//! [`every_dashboard_action_opens_its_surface`]), and [`CENSUS`] carries the 1.5.26 citation the
//! owner reads.
//!
//! Scope: the DASHBOARD surface (not Dashboard Control — FX61/FX63 own the console). Popups and
//! app bodies are `tests/button_census_popups.rs` / `tests/button_census_apps.rs`.
use std::path::PathBuf;

use dashgo_kiosk::data::model::EventsCache;
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture};
use dashgo_kiosk::kiosk::alertbar::AlertBar;
use dashgo_kiosk::kiosk::dock::{self, Act as DockAct};
use dashgo_kiosk::kiosk::overlay::{OverlayKind, OverlaySlot};
use dashgo_kiosk::kiosk::{regions, surfaces};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{box_items, build_dashboard_docked, data_from_payload, text_runs, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

const VP: (f64, f64) = (1920.0, 1080.0);
const PIN: [i64; 6] = [2026, 10, 19, 12, 0, 0]; // Nov 19 2026 (payload months are 0-based)

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn jsonf(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

// ---- the census table --------------------------------------------------------------------------

/// One painted dashboard target: the selector family, the gesture it binds, the action it must
/// resolve to, and the 1.5.26 file:line the row is transcribed from.
pub struct Row {
    pub family: &'static str,
    pub gesture: TapGesture,
    pub action: &'static str,
    /// 1.5.26 citation (file:line — the handler).
    pub js: &'static str,
    /// A key shape the family paints (used when the scene carries no instance, e.g. the hidden
    /// family-board footer: it paints only with an urgent note).
    pub sample: &'static str,
    /// False when the target is painted by 1.5.26 but NOT yet by the native dashboard — a named
    /// gap in the owner's table, not a silent pass.
    pub painted: bool,
}

/// Every dashboard target, in the order `actions.rs` documents them.
pub const CENSUS: &[Row] = &[
    Row { family: "daycell", gesture: TapGesture::Tap, action: "DayPopup", js: "calendar-grid-rows.js:132 showDayPopup(day,evs)", sample: "…>div.weekrow#r2[2]>div.daycell.today[3]", painted: true },
    Row { family: "more", gesture: TapGesture::Tap, action: "DayPopup", js: "calendar-grid-rows.js:132 (bubbles from div.more)", sample: "…>div.daycell[3]>div.evlist[1]>div.more[6]", painted: true },
    Row { family: "chip", gesture: TapGesture::Tap, action: "EventPopup", js: "calendar-grid-rows.js:120 showEventPopup(ev)", sample: "…>div.daycell[3]>div.evlist[1]>div.ev[0]", painted: true },
    Row { family: "appcalgroup", gesture: TapGesture::Tap, action: "AppGroupPopup", js: "calendar-grid-rows.js:113 showAppCalendarGroupPopup(day,rowData)", sample: "…>div.daycell[3]>div.evlist[1]>div.ev.appcalgroup[0]", painted: true },
    Row { family: "spanbar", gesture: TapGesture::Tap, action: "EventPopup", js: "calendar-grid-rows.js:64 (bar's own listener) showEventPopup(it.ev)", sample: "…>div.weekrow#r2[2]>div.spanbar[3]~c0", painted: true },
    Row { family: "agenda", gesture: TapGesture::Tap, action: "AgendaEventPopup", js: "calendar-agenda.js:9-15 data-agenda-evid -> showEventPopup(ev)", sample: "…>div#agendalist[1]>div.agday[0]>div.agev[1]", painted: true },
    Row { family: "wxday", gesture: TapGesture::Tap, action: "WeatherDayPopup", js: "weather-now.js:29-36 showWxDayPopup(index)", sample: "…>div#wx14[1]>div.wxday[3]", painted: true },
    Row { family: "snapback", gesture: TapGesture::Tap, action: "SnapBackHome", js: "settings-idle-scroll.js:241 controller.returnNow()", sample: "…>button.show#snapback[0]", painted: true },
    Row { family: "launcher", gesture: TapGesture::Tap, action: "AppLauncher", js: "boot.js:83 bindTap(cbButton, openAppLauncher)", sample: "…>button.cb-launch#cblaunch[0]", painted: true },
    Row { family: "moon", gesture: TapGesture::TripleTap, action: "Control", js: "boot.js:79 bindTripleTap(moonButton, openCtrl, 650)", sample: "…>div#sun[0]>span.moon[0]>svg[0]", painted: true },
    Row { family: "wxnow", gesture: TapGesture::TripleTap, action: "Radar", js: "boot.js:81 bindTripleTap(wxPanel, openRadar, 650)", sample: "…>div#wxnow[0]", painted: true },
    // The lane's `#comptext` has no row in the COMMITTED style table (every capture hid the message
    // lane), so this fixture build paints neither the text nor the section box; on the device the
    // themed table paints both (`tests/triple_tap_sites.rs` gates the live gesture end to end).
    Row { family: "lane", gesture: TapGesture::TripleTap, action: "MessageOptions", js: "messages-options.js:208-224 attachTaps({maxTaps:3,gap:800}) -> openMessageOptionsPopup", sample: "…>section.has-app-launcher#compliment[1]>div#comptext[2]~t0", painted: false },
    Row { family: "stale", gesture: TapGesture::TripleTap, action: "HealthWarning", js: "health-warning-actions.js:119-134 bindTripleTap(pill, openHealthWarningSilencePopup, 700)", sample: "…>section.has-app-launcher#compliment[1]>button.show#stale[2]", painted: true },
    // 1.5.26 paints the footer whenever the family board has an urgent note (`fx()` feeds the
    // summary `fixtures/visual/payload/family.json` carries, so this build paints the card).
    Row { family: "footer", gesture: TapGesture::Tap, action: "FamilyBoard", js: "family-board-footer.js:50 bindTap(root, openFamilyBoard)", sample: "…>section.has-app-launcher#compliment[1]>button.family-board-footer.mode-message#familyboardfooter[1]", painted: true },
];

/// Targets that are painted but inert in 1.5.26 — listed so the census does not demand an action.
/// `#sun`'s times/icon sit inside the lane, whose triple-tap handler SKIPS them
/// (`messages-options.js:196-198`), and a `div.evlist`/row wrapper carries no handler of its own
/// (its children bubble to the cell).
const INERT: &[(&str, &str)] = &[
    ("sun", "messages-options.js:196-198: the lane ignores presses inside `#sun`; only `.moon` binds"),
    ("evlist", "div.evlist has no listener: a chip's own click bubbles through it (calendar-grid-rows.js:120)"),
    ("weekrow", "div.weekrow has no listener: a cell's click bubbles through it (calendar-grid-rows.js:132)"),
    ("wrappers", "calendar/agenda/sidebar wrappers: no handler, only their painted children act"),
];

/// The owner-key tokens that mean "a finger can hit this". An item carrying one of them must
/// classify into [`CENSUS`] (or [`INERT`]) or the census fails.
const TOKENS: &[&str] = &["daycell", "div.ev", "div.more", "div.agev", "div.wxday", "div#wxnow", "span.moon", "cb-launch", "snapback", "spanbar", "familyboardfooter", "button#stale", "button.show#stale",
    // F23-3: the fit dock's five controls. They paint only in the `dense`/`min` dock states, so the
    // 1920x1080 census build never carries them — `every_fit_dock_control_resolves_and_opens_the_sheet`
    // walks them at 1000x540 and drives each one through the same route.
    "fitdock-weather-toggle", "fitdock-weather-compact", "fitdock-agenda-tab", "fitdock-weather-tab", "fitdockclose"];

/// The family of one painted owner key, most-specific first — the same precedence
/// `actions::resolve` uses (the launcher and `#sun` live INSIDE the lane).
pub fn family(owner: &str) -> Option<&'static str> {
    if owner.contains("span.moon") { return Some("moon"); }
    if owner.contains("cb-launch") { return Some("launcher"); }
    if owner.contains("div#wxnow") { return Some("wxnow"); }
    if owner.contains("button#stale") || owner.contains("button.show#stale") { return Some("stale"); }
    if owner.contains("div#sun") { return Some("sun"); }
    if owner.contains("familyboardfooter") { return Some("footer"); }
    if owner.contains("div#comptext") { return Some("lane"); }
    if owner.contains("section.has-app-launcher#compliment") { return Some("lane"); }
    if owner.contains("snapback") { return Some("snapback"); }
    // F23-3: the fit dock's controls (the sheet's own close included).
    if owner.contains("fitdock-weather-toggle") { return Some("fitdock-weather-toggle"); }
    if owner.contains("fitdock-weather-compact") { return Some("fitdock-weather-compact"); }
    if owner.contains("fitdock-agenda-tab") { return Some("fitdock-agenda-tab"); }
    if owner.contains("fitdock-weather-tab") { return Some("fitdock-weather-tab"); }
    if owner.contains("fitdockclose") { return Some("fitdockclose"); }
    if owner.contains("div.wxday") { return Some("wxday"); }
    if owner.contains("div.agev") { return Some("agenda"); }
    if owner.contains("div.ev.appcalgroup") { return Some("appcalgroup"); }
    // The chip's own segment is `div.ev[0]` / `div.ev.cont[0]`; `div.evlist[1]` is its wrapper.
    if owner.split('>').any(|s| s.starts_with("div.ev[") || s.starts_with("div.ev.")) { return Some("chip"); }
    if owner.contains("spanbar") { return Some("spanbar"); }
    if owner.contains("div.more") { return Some("more"); }
    if owner.contains("daycell") { return Some("daycell"); }
    if owner.contains("div.evlist") { return Some("evlist"); }
    if owner.contains("div.weekrow") { return Some("weekrow"); }
    None
}

// ---- the fixture -------------------------------------------------------------------------------

struct Fx {
    data: DashboardData,
    seam: DashScene,
    table: StyleTable,
    chrome: CalChrome,
    z: Zone,
    today: Date,
}

/// One payload event + its cache row, so a chip and the popup it opens read the same event.
fn event(z: &Zone, d: i64, title: &str, uid: &str, all_day: bool, h: i64, min: i64, dur: i64) -> (Value, Value) {
    let start = if all_day { z.utc_from_local_pick(2026, 11, 19 + d, 0, 0, 0, false) } else { z.utc_from_local_pick(2026, 11, 19 + d, h, min, 0, false) };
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
    (chip, row)
}

/// A pinned day with: an all-day event + a timed event on today (chip + bar), a crowded tomorrow
/// (`+N more`), an agenda row, an app-calendar group chip, a multi-day span bar, and a stale pill.
fn fx(dock: bool) -> Fx {
    let z = Zone::load_named("America/Chicago");
    let mut chips = Vec::new();
    let mut rows = Vec::new();
    for (d, title, uid, all_day, h, min, dur) in [
        (0i64, "Standup", "uid-standup", false, 9i64, 0i64, 30i64),
        (0, "Holiday Party", "uid-allday", true, 0, 0, 0),
        (1, "Dentist", "uid-dentist", false, 14, 0, 60),
    ] {
        let (c, r) = event(&z, d, title, uid, all_day, h, min, dur);
        chips.push(c);
        rows.push(r);
    }
    for i in 0..6 {
        let (c, r) = event(&z, 1, &format!("Load {i}"), &format!("uid-load{i}"), false, 8 + i, 0, 30);
        chips.push(c);
        if i == 0 { rows.push(r); }
    }
    // An app-calendar chip: `cell_display_rows` groups every event whose calendar carries an app
    // OWNER into ONE `div.ev.appcalgroup` row (`calendar-grid-rows.js:113`), whatever its count.
    // The chip payload's owner field is what `cal_events` reads (`visual/feed.rs:260`).
    // (an empty day of the same week, so the group chip is not pushed behind `+N more`)
    chips.push(json!({ "d": -3, "title": "Wipe Porch Rail", "uid": "uid-chore", "h": 7, "mi": 0, "dur": 30,
        "owner": "chore-wheel", "color": "#7fc4c4" }));
    rows.push(json!({ "start": z.utc_from_local_pick(2026, 11, 16, 7, 0, 0, false), "title": "Wipe Porch Rail",
        "uid": "uid-chore", "cal": { "name": "Chores", "color": "#7fc4c4", "owner": "chore-wheel" } }));
    // A multi-day all-day chip: `dur` in minutes, so the plan lays a `div.spanbar` (`:52-67`).
    chips.push(json!({ "d": 1, "title": "Trip", "uid": "uid-trip", "allDay": true, "dur": 3 * 1440,
        "color": "#8ab4d4" }));
    let mut payload = jsonf(&fix("payload/dash.json"));
    payload["pin"] = json!(PIN);
    payload["events"] = json!(chips);
    let mut data = data_from_payload(&payload);
    // A compliment message paints `#comptext` — the lane's own triple-tap target.
    data.messages.compliment_texts = vec!["Synthetic compliment.".into()];
    data.settings.raw = json!({ "timezone": "America/Chicago", "todo": { "dashboardDock": dock } });
    // One cache ISSUE is what 1.5.26 turns into the `#stale` pill (`pill_text` -> "Check soon: …",
    // `calstale.rs:80`); its triple tap opens the health-warning silence controls.
    data.events = EventsCache::from_value(&json!({ "version": 11, "generatedAt": 1, "issues": ["1 calendar unreadable"], "events": rows }));
    data.health = dashgo_kiosk::data::model::Health { warnings: vec![], raw: json!({}) };
    // FX68: an urgent family note paints `#familyboardfooter` (`family-board-footer.js:6-27`) — the
    // census's own summary document is the one the committed `family_*` captures were taken with.
    data.family_board = dashgo_kiosk::data::model::FamilyBoard::from_value(
        &jsonf(&fix("payload/family.json"))["summary"]);

    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let fs = FeedScene::load(fix("scenes/dash_1920x1080.json").to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let chrome = CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    Fx { data, seam: DashScene::from_payload(&payload), table, chrome, z, today: Date::new(2026, 11, 19) }
}

impl Fx {
    fn build(&self, rp: &mut Replay) -> Scene { self.build_at(rp, VP) }

    /// The same dashboard at another viewport (the styles/chrome pair that pins it). A NARROW cell
    /// CLAMPS the app-calendar group chip's title, which is what makes the `~g` mark necessary.
    fn build_at(&self, rp: &mut Replay, vp: (f64, f64)) -> Scene {
        let (w, h) = (vp.0 as u32, vp.1 as u32);
        let table = StyleTable::load(&fix(&format!("styles_{w}x{h}.json"))).expect("style table");
        let fs = FeedScene::load(fix(&format!("scenes/dash_{w}x{h}.json")).to_str().expect("utf-8 path"));
        let app_path = fs.app();
        let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
        let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
        let chrome = CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
        let clock = self.seam.clock(true);
        let profile = table.profile.clone();
        let on = self.data.settings.raw.get("todo").and_then(|t| t.get("dashboardDock")).and_then(Value::as_bool) == Some(true);
        // The dock painter reads the ANNOTATED summary (`DockUi::apply`) — that is what the loop's
        // `dock_doc(data)` hands it, and what paints the tabs / toolbar / task rows when expanded.
        let dock = on.then(|| {
            let raw = jsonf(&fix("payload/dock.json"))["summary"].clone();
            let slot = raw["slots"].as_array().and_then(|a| a.first()).and_then(|s| s["slot"].as_str()).unwrap_or("home").to_string();
            let mut ui = self.data.dock_ui.clone();
            if ui.slot.is_empty() { ui.slot = slot; }
            ui.apply(&raw)
        });
        build_dashboard_docked(&self.data, &self.seam, vp, &profile, &clock, &self.z, &chrome, &table, rp, dock.as_ref()).scene
    }
}

/// `showAppCalendarGroupPopup(day,rowData)` routes on `rowData.owner` (`calendar-grid-rows.js:108`).
/// In a NARROW cell the chip's painted title is CLAMPED ("Chores · 1" -> "Cho"), so a resolver that
/// read the text would open nothing; the `~g<owner>` mark on the chip's key is what makes the tap
/// work at every width. This is the narrow-viewport half of the census.
#[test]
fn the_app_calendar_group_tap_survives_a_clamped_chip_title() {
    let Some(mut rp) = replay() else { return };
    let f = fx(false);
    let sc = f.build_at(&mut rp, (1024.0, 600.0));
    let key = sc.items.iter().filter_map(|i| i.owner.as_deref()).find(|o| o.contains("appcalgroup")).map(str::to_string)
        .expect("the group chip paints");
    // The clamp really happens: the chip's title run is shorter than the label it came from.
    let title = text_runs(&sc).into_iter().find(|(o, _, _, _)| o.contains("appcalgroup") && o.contains("etitle")).map(|(_, t, _, _)| t).unwrap_or_default();
    assert!(title.len() < "Chores · 1".len(), "the narrow cell clamps the group title (painted {title:?})");
    let act = actions::resolve(&sc, f.today, &key, TapGesture::Tap).expect("the group chip resolves");
    assert_eq!(act, Action::AppGroupPopup { date: Date::new(2026, 11, 16), group: "Chores".into() },
        "the tap names the GROUP, never the clamped run: {act:?}");
}

fn replay() -> Option<Replay> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(Replay::new(load_faces(&dir)))
}

/// Every family painted in the scene, with the first key that named it.
fn families_in(scene: &Scene) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = Vec::new();
    for it in &scene.items {
        let Some(o) = it.owner.as_deref() else { continue };
        if !TOKENS.iter().any(|t| o.contains(t)) { continue; }
        let Some(f) = family(o) else {
            panic!("CENSUS GAP: a painted target ({o}) has no row — add it to CENSUS with its 1.5.26 handler");
        };
        if !out.iter().any(|(g, _)| *g == f) { out.push((f, o.to_string())); }
    }
    out
}

#[test]
fn every_painted_dashboard_target_has_a_census_row() {
    let Some(mut rp) = replay() else { return };
    let f = fx(false);
    let sc = f.build(&mut rp);
    let seen = families_in(&sc);
    // Every PAINTED row of the table must appear in the real build (a selector that stops
    // painting is a dead row, and a target painted under an unknown key already panicked above).
    for r in CENSUS.iter().filter(|r| r.painted) {
        assert!(seen.iter().any(|(g, _)| *g == r.family), "row {:?} ({}) paints nothing in the dashboard — the census would pass vacuously", r.family, r.js);
    }
    // And no unknown family slipped through.
    for (g, _) in &seen {
        assert!(CENSUS.iter().any(|r| r.family == *g) || INERT.iter().any(|(i, _)| i == g), "unclassified family {g:?}");
    }
    eprintln!("DASH CENSUS families: {:?}", seen.iter().map(|(g, _)| *g).collect::<Vec<_>>());
}

#[test]
fn every_census_row_resolves_to_its_1_5_26_action() {
    let Some(mut rp) = replay() else { return };
    let f = fx(false);
    let sc = f.build(&mut rp);
    let seen = families_in(&sc);
    let mut checked = 0;
    for r in CENSUS {
        // A row with no painted instance is driven on its documented key shape instead.
        let key = match seen.iter().find(|(g, _)| *g == r.family) {
            Some((_, k)) => k.clone(),
            None => { assert!(!r.painted, "{} paints nothing", r.family); r.sample.replace('…', "html.profile-lite[0]>body[0]>div#app[4]") }
        };
        let got = actions::resolve(&sc, f.today, &key, r.gesture);
        match got {
            Some(a) => assert_eq!(a.variant(), r.action, "{} resolved to {a:?} ({} cites {})", r.family, r.js, r.js),
            None => panic!("{} at {key} resolved to NO action — {} is dead", r.family, r.js),
        }
        checked += 1;
    }
    assert_eq!(checked, CENSUS.len(), "every row was driven");
    // Inert keys really are inert (not silently resolving to somebody else's action).
    for (fname, js) in INERT {
        if let Some((_, k)) = seen.iter().find(|(g, _)| g == fname) {
            assert_eq!(actions::resolve(&sc, f.today, k, TapGesture::Tap), None, "{fname} must be inert ({js})");
        }
    }
}

/// A press on the first painted element under `needle` — the frame loop's path: hit test (the
/// owner key the paint carries), resolve, dispatch.
fn press(f: &Fx, rp: &mut Replay, sc: &Scene, needle: &str) -> (Action, OverlaySlot, String) {
    let key = sc.items.iter().filter_map(|i| i.owner.as_deref()).find(|o| o.contains(needle)).map(str::to_string)
        .unwrap_or_else(|| panic!("nothing painted under {needle}"));
    let act = actions::resolve(sc, f.today, &key, TapGesture::Tap).unwrap_or_else(|| panic!("{key} resolves"));
    let mut slot = OverlaySlot::new();
    let mut regs = regions::detect_scene(sc, &[]);
    let line = surfaces::dispatch(&act, &mut slot, &f.data, &f.z, f.today, Some(&f.table), sc, sc, VP, &mut regs, rp);
    (act, slot, line)
}

fn triple(f: &Fx, rp: &mut Replay, sc: &Scene, needle: &str) -> (Action, OverlaySlot, String) {
    let key = sc.items.iter().filter_map(|i| i.owner.as_deref()).find(|o| o.contains(needle)).map(str::to_string)
        .unwrap_or_else(|| panic!("nothing painted under {needle}"));
    let act = actions::resolve(sc, f.today, &key, TapGesture::TripleTap).expect("triple resolves");
    let mut slot = OverlaySlot::new();
    let mut regs = regions::detect_scene(sc, &[]);
    let line = surfaces::dispatch(&act, &mut slot, &f.data, &f.z, f.today, Some(&f.table), sc, sc, VP, &mut regs, rp);
    (act, slot, line)
}

/// The dispatch side of every row: the surface each action opens (or the scroll it moves). A
/// stubbed-out dispatch arm leaves the slot closed and an `(emitted)` line — this test fails.
#[test]
fn every_dashboard_action_opens_its_surface() {
    let Some(mut rp) = replay() else { return };
    let f = fx(false);
    let sc = f.build(&mut rp);

    // 1. day cell -> the day popup
    let (a, slot, line) = press(&f, &mut rp, &sc, "div.daycell.today");
    assert!(matches!(a, Action::DayPopup { .. }), "{a:?}");
    assert!(line.is_empty(), "the day popup opens silently, got {line:?}");
    assert_eq!(slot.active().expect("open").kind(), OverlayKind::DayPopup);

    // 2. chip -> the event popup
    let (a, slot, line) = press(&f, &mut rp, &sc, "div.ev[0]");
    assert!(matches!(a, Action::EventPopup { .. }), "{a:?}");
    assert!(line.is_empty(), "the event popup opens silently, got {line:?}");
    assert_eq!(slot.active().expect("open").kind(), OverlayKind::EventPopup);

    // 3. agenda row -> the same event popup
    let (a, slot, line) = press(&f, &mut rp, &sc, "div.agev");
    assert!(matches!(a, Action::AgendaEventPopup { .. }), "{a:?}");
    assert!(line.is_empty(), "{line:?}");
    assert_eq!(slot.active().expect("open").kind(), OverlayKind::EventPopup);

    // 4. app-calendar group -> the shared small popup
    let (a, slot, line) = press(&f, &mut rp, &sc, "div.ev.appcalgroup");
    assert!(matches!(a, Action::AppGroupPopup { .. }), "{a:?}");
    assert!(line.is_empty(), "the group popup opens silently, got {line:?}");
    assert_eq!(slot.active().expect("open").kind(), OverlayKind::Simple);

    // 5. forecast cell -> the weather day popup
    let (a, slot, line) = press(&f, &mut rp, &sc, "div.wxday[1]");
    assert!(matches!(a, Action::WeatherDayPopup { .. }), "{a:?}");
    assert!(line.is_empty(), "the weather popup opens silently, got {line:?}");
    assert_eq!(slot.active().expect("open").kind(), OverlayKind::WeatherPopup);

    // 6. launcher -> the launcher
    let (a, slot, line) = press(&f, &mut rp, &sc, "button.cb-launch#cblaunch");
    assert_eq!(a, Action::AppLauncher);
    assert!(line.is_empty(), "the launcher opens silently, got {line:?}");
    assert_eq!(slot.active().expect("open").kind(), OverlayKind::Launcher);

    // 7. #wxnow triple -> the radar overlay
    let (a, slot, line) = triple(&f, &mut rp, &sc, "div#wxnow");
    assert_eq!(a, Action::Radar);
    assert!(line.is_empty(), "the radar opens silently, got {line:?}");
    assert_eq!(slot.active().expect("open").kind(), OverlayKind::App);

    // 8. lane triple -> the message options popup. The committed table paints no `#comptext`
    //    (CENSUS marks the row), so it is driven on the documented lane key shape.
    let lane_key = "html.profile-lite[0]>body[0]>div#app[4]>section.has-app-launcher#compliment[1]>div#comptext[2]~t0";
    let a = actions::resolve(&sc, f.today, lane_key, TapGesture::TripleTap).expect("the lane triple resolves");
    let mut slot = OverlaySlot::new();
    let mut regs = regions::detect_scene(&sc, &[]);
    let line = surfaces::dispatch(&a, &mut slot, &f.data, &f.z, f.today, Some(&f.table), &sc, &sc, VP, &mut regs, &mut rp);
    assert_eq!(a, Action::MessageOptions);
    assert!(line.is_empty(), "the message options open silently, got {line:?}");
    assert_eq!(slot.active().expect("open").kind(), OverlayKind::MessagePopup);

    // 9. moon triple -> Dashboard Control (the console lane owns its contents; this row only has to
    //    OPEN it, `bindTripleTap(moonButton, openCtrl, 650)`).
    let (a, slot, line) = triple(&f, &mut rp, &sc, "span.moon");
    assert_eq!(a, Action::Control);
    assert!(line.is_empty(), "Control mounts silently, got {line:?}");
    assert_eq!(slot.active().expect("open").kind(), OverlayKind::App);

    // 10. snap-back -> the calendar scrolls home (executed, not emitted)
    let key = sc.items.iter().filter_map(|i| i.owner.as_deref()).find(|o| o.contains("snapback")).unwrap().to_string();
    let a = actions::resolve(&sc, f.today, &key, TapGesture::Tap).expect("snapback resolves");
    let home = match &a { Action::SnapBackHome { home } => *home, other => panic!("{other:?}") };
    let mut regs = regions::detect_scene(&sc, &[]);
    regs.iter_mut().find(|r| r.name == "calendar").expect("calendar region").scroller.scroll_to(0.0, false);
    assert!(actions::apply(&a, &sc, &mut regs), "snap-back is EXECUTED (`returnNow`), not emitted");
    // `returnNow` animates; the loop's scroll step is what lands it.
    let reg = regs.iter_mut().find(|r| r.name == "calendar").unwrap();
    assert!(reg.scroller.is_moving(), "the calendar is scrolling home (home={home})");
    for t in 1..40 { reg.scroller.step(t * 40); }
    let after = reg.scroller.top();
    assert!((after - home).abs() <= 1.5, "landed on the home offset (home={home}, after={after})");

    // 11. family-board footer -> the Family Board app (`family-board-footer.js:50`). FX68 PAINTS it
    //     (the census's summary carries an urgent note), so the row is driven on the painted key.
    let key = sc.items.iter().filter_map(|i| i.owner.as_deref()).find(|o| o.contains("#familyboardfooter")).map(str::to_string)
        .unwrap_or_else(|| panic!("the footer paints — FX68"));
    assert!(key.contains("button.family-board-footer.mode-message#familyboardfooter"), "the painted card key: {key}");
    let a = actions::resolve(&sc, f.today, &key, TapGesture::Tap).expect("the footer row resolves");
    assert_eq!(a, Action::FamilyBoard);
    let mut slot = OverlaySlot::new();
    let mut regs = regions::detect_scene(&sc, &[]);
    let line = surfaces::dispatch(&a, &mut slot, &f.data, &f.z, f.today, Some(&f.table), &sc, &sc, VP, &mut regs, &mut rp);
    assert!(line.is_empty(), "openFamilyBoard opens the app, it is not an `(emitted)` line — got {line:?}");
    assert_eq!(slot.active().expect("the Family Board opens").kind(), OverlayKind::App, "the footer opens the Family Message Board");
}


/// The alert bar's two controls (`settings-alerts.js:104-126`): HIDE docks, `.abtxt` opens the
/// weather-alert popup, the docked tab un-docks. 1.5.26 has no third handler on either surface.
#[test]
fn the_alert_bar_and_tab_are_wired() {
    let Some(mut rp) = replay() else { return };
    let f = fx(false);
    let base = f.build(&mut rp);
    let a = dashgo_kiosk::data::alerts::Alert { event: "Test Warning".into(), headline: "A synthetic warning".into(),
        desc: "Synthetic text.".into(), instruction: String::new(), area: "Test area".into(), severity: "severe".into(),
        ends_ms: None };
    let mut bar = AlertBar::with_alerts(vec![a]);
    let Some(sc) = bar.mounted(&base, 1_781_050_400_000, &f.z, &f.table, &mut rp) else { panic!("the bar paints") };
    let text = bar.text_box().expect("the banner's .abtxt box");
    let dockbox = bar.dock_box().expect("the HIDE button box");
    // HIDE docks the bar (`.abdock`, `:119-125`).
    let mut slot = OverlaySlot::new();
    assert!(bar.tap(&mut slot, dockbox[0] + 2.0, dockbox[1] + 2.0, 1_000, &f.z, Some(&f.table), &sc, &mut rp));
    assert!(bar.display.docked, "HIDE sets alertsDocked (settings-alerts.js:119-120)");
    // The tab un-docks (`:104-110`).
    let sc2 = bar.mounted(&base, 1_781_050_400_000, &f.z, &f.table, &mut rp).expect("the tab paints");
    let tab = bar.tab_box().expect("the docked tab box");
    assert!(bar.tap(&mut slot, tab[0] + 2.0, tab[1] + 2.0, 1_000, &f.z, Some(&f.table), &sc2, &mut rp));
    assert!(!bar.display.docked, "the tab un-docks (settings-alerts.js:106)");
    // `.abtxt` opens the alert popup for the alert on screen (`:118`).
    let sc3 = bar.mounted(&base, 1_781_050_400_000, &f.z, &f.table, &mut rp).expect("the bar paints again");
    let mut slot = OverlaySlot::new();
    assert!(bar.tap(&mut slot, text[0] + 2.0, text[1] + 2.0, 1_000, &f.z, Some(&f.table), &sc3, &mut rp));
    assert_eq!(slot.active().expect("the alert popup opens").kind(), OverlayKind::AlertPopup, "showAlertPopup (settings-alerts.js:118)");
}

/// The Lists dock's controls (`lists-dock.js:213,217-222,240-263,288`): every painted dock element
/// resolves to something, and the padding-only article (no handler in 1.5.26) stays inert.
#[test]
fn every_painted_dock_target_resolves() {
    let Some(mut rp) = replay() else { return };
    let mut f = fx(true);
    f.data.dock_ui = dashgo_kiosk::data::todo_dock_ui::DockUi { expanded: true, slot: "home".into() };
    let sc = f.build(&mut rp);
    let mut families: Vec<(&'static str, usize)> = Vec::new();
    for it in &sc.items {
        let Some(o) = it.owner.as_deref() else { continue };
        if !o.contains("listsdock") { continue; }
        // `listsdock-add` also carries `listsdock-action`: the Add action wins (`resolve` order).
        let kind = if o.contains("listsdock-ticker") { "ticker" }
            else if o.contains("listsdock-add") { "add" }
            else if o.contains("listsdock-action") { "action" }
            else if o.contains("button.listsdock-tab") { "tab" }
            else if o.contains("listsdock-check") { "check" }
            else if o.contains("listsdock-task-title") { "row" }
            else if o.contains("article.listsdock-task") { "article" }
            else { "chrome" };
        let act = dock::resolve(o, false);
        match kind {
            "ticker" => assert_eq!(act, DockAct::Expand(true), "{} -> the ticker expands (lists-dock.js:288)", o),
            // The head's View-items/Collapse toggle (`lists-dock.js:327`) expands/collapses; the
            // body's own "Open full list" (`:346`) opens the app.
            "action" => assert!(act == DockAct::Expand(true) || act == DockAct::Open { add: false }, "{o}"),
            "add" => assert_eq!(act, DockAct::Open { add: true }, "{o}"),
            "tab" => assert!(matches!(act, DockAct::Slot(_)), "{o}"),
            "check" => assert!(matches!(act, DockAct::Check(_)), "{o}"),
            "row" => assert_eq!(act, DockAct::Open { add: false }, "{o}"),
            // A press on the row's padding hits the article, which 1.5.26 leaves unbound.
            "article" | "chrome" => assert_eq!(act, DockAct::None, "{o} is inert"),
            _ => unreachable!(),
        }
        let e = families.iter_mut().find(|(k, _)| *k == kind);
        match e { Some(e) => e.1 += 1, None => families.push((kind, 1)) }
    }
    eprintln!("DOCK CENSUS: {families:?}");
    for want in ["ticker", "action", "add", "tab", "check", "row"] {
        assert!(families.iter().any(|(k, _)| *k == want), "the dock paints no {want}: {families:?}");
    }
}

/// Non-vacuity: the chips/agenda rows carry uid marks in the BUILD (so the taps above are not
/// passing on a synthetic key path).
#[test]
fn the_built_dashboard_marks_its_events() {
    let Some(mut rp) = replay() else { return };
    let f = fx(false);
    let sc = f.build(&mut rp);
    let marked: Vec<String> = sc.items.iter().filter_map(|i| i.owner.as_deref()).filter(|o| o.contains("~e")).map(str::to_string).collect();
    assert!(marked.iter().any(|o| o.contains("div.ev")), "a chip is marked: {marked:?}");
    assert!(marked.iter().any(|o| o.contains("div.agev")), "an agenda row is marked: {marked:?}");
    // The bar's mark rides its element segment alongside the `~c<day>` token.
    assert!(marked.iter().any(|o| o.contains("spanbar")), "the multi-day bar is marked: {marked:?}");
    let labels: Vec<String> = text_runs(&sc).into_iter().map(|(_, t, _, _)| t).collect();
    assert!(labels.iter().any(|t| t == "Standup"), "the fixture's event paints");
}
// ---- F23-3: the FIT DOCK's controls ----------------------------------------------------------

/// The five controls that reach the fit dock sheet, and the 1.5.26 binding each stands for. They are
/// painted ONLY in the `dense`/`min` dock states (`dashboardFitControls`, `dashboard-fit.js:115-126`),
/// so this table is driven by [`every_fit_dock_control_resolves_and_opens_the_sheet`] at 1000x540
/// rather than by the 1920x1080 walk above — the same gate, a different viewport.
pub const DOCK_CENSUS: &[Row] = &[
    Row { family: "fitdock-weather-toggle", gesture: TapGesture::Tap, action: "FitDockSheet", js: "dashboard-fit.js:289 bindTap(forecast, () => open('forecast'))", sample: "…>section#weather[1]>button.fitdock-inline-toggle#fitdock-weather-toggle[0]", painted: true },
    Row { family: "fitdock-weather-compact", gesture: TapGesture::Tap, action: "FitDockSheet", js: "dashboard-fit.js:290 bindTap(compact, () => open('weather'))", sample: "…>section#agenda[0]>button.fitdock-inline-toggle#fitdock-weather-compact[0]", painted: true },
    Row { family: "fitdock-agenda-tab", gesture: TapGesture::Tap, action: "FitDockSheet", js: "dashboard-fit.js:291 bindTap(agenda, () => open('agenda'))", sample: "…>div#clock[0]>nav#fitdocktabs[0]>button#fitdock-agenda-tab[0]", painted: true },
    Row { family: "fitdock-weather-tab", gesture: TapGesture::Tap, action: "FitDockSheet", js: "dashboard-fit.js:292 bindTap(weather, () => open('weather'))", sample: "…>div#clock[0]>nav#fitdocktabs[0]>button#fitdock-weather-tab[1]", painted: true },
    Row { family: "fitdockclose", gesture: TapGesture::Tap, action: "FitDockSheetClose", js: "dashboard-fit.js:293 bindTap(close, () => closeDashboardFitSheet())", sample: "html[0]>body[0]>div.show#fitdocksheet[5]>section#fitdockpanel[0]>header#fitdockhead[0]>button#fitdockclose[0]", painted: true },
];

/// The dashboard at 1000x540 (`dense`) — the only tier family that docks (`fit_dock.rs:76`). The
/// 1024x600 style table + capture chrome pin it, exactly like the fit-dock sheet's own gate.
fn dense_dashboard(f: &Fx, rp: &mut Replay) -> (Scene, StyleTable) {
    let table = StyleTable::load(&fix("styles_1024x600.json")).expect("style table");
    let fs = FeedScene::load(fix("scenes/dash_1024x600.json").to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let chrome = CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    let clock = f.seam.clock(true);
    let vp = (1000.0, 540.0);
    let sc = build_dashboard_docked(&f.data, &f.seam, vp, &f.table.profile.clone(), &clock, &f.z, &chrome, &table, rp, None).scene;
    (sc, table)
}

#[test]
fn every_fit_dock_control_resolves_and_opens_the_sheet() {
    let Some(mut rp) = replay() else { return };
    let f = fx(false);
    let (sc, table) = dense_dashboard(&f, &mut rp);
    // 1. The census RULE holds here too: a painted control that no row knows fails.
    for (fam, key) in families_in(&sc) {
        assert!(DOCK_CENSUS.iter().any(|r| r.family == fam) || CENSUS.iter().any(|r| r.family == fam) || INERT.iter().any(|(i, _)| *i == fam),
            "unclassified family {fam:?} at the dock-eligible viewport (key {key})");
    }
    // 2. Witness, not assumption: THIS payload's weather box is tall enough that the measured state
    //    at 1000x540 is class-free (no dock), so the column paints no dock control — and that is what
    //    the walk above must see. The painted geometry + the visibility rules are gated where a dock
    //    state is actually reached: `tests/fitdocksheet.rs::the_dock_controls_follow_the_visibility_rules`
    //    (the measured `fit-dock-weather` column of `docksheetfc0_1000x540.json`) and the forced
    //    `fit-dock-sidebar`/`fit-stack` states of the same file.
    // 2b. D52 flip: this viewport used to take the Lite blank state, so the census payload painted
    //     the whole 14-day strip here. With one Balanced tier the measured state at 1000x540 carries
    //     `fit-dock-weather` (`layout::fit_dock::fit_state`), which hides `#wx14`
    //     (`Classes::wx14_hidden`) — the 3-day preview lives in the sheet the inline toggle opens.
    //     Both facts are the witness that the docking really ran.
    let seen = families_in(&sc);
    assert!(seen.iter().any(|(g, _)| *g == "fitdock-weather-toggle"), "the docked weather paints its forecast toggle: {seen:?}");
    assert!(!seen.iter().any(|(g, _)| *g == "wxday"), "the docked weather hides the 14-day strip: {seen:?}");
    assert!(seen.iter().any(|(g, _)| *g == "agenda"), "the agenda still paints beside it: {seen:?}");
    // 3. Every row resolves through the action table and OPENS the sheet it names.
    let today = f.today;
    let mut fixed = Vec::new();
    for r in DOCK_CENSUS {
        let key = seen.iter().find(|(g, _)| *g == r.family).map(|(_, k)| k.clone()).unwrap_or_else(|| r.sample.replace('…', "html[0]>body[0]>div#app[4]>div#sidebar[0]>section#agenda[0]"));
        let a = actions::resolve(&sc, today, &key, r.gesture).unwrap_or_else(|| panic!("{} resolves from {key}", r.family));
        assert_eq!(a.variant(), r.action, "{}", r.family);
        let mut slot = OverlaySlot::new();
        let mut regs: Vec<regions::Region> = Vec::new();
        if r.action == "FitDockSheetClose" {
            // The close control only exists while the sheet is up.
            let opener = DOCK_CENSUS[0].sample.replace('…', "html[0]>body[0]>div#app[4]>div#sidebar[0]>section#agenda[0]");
            let open = actions::resolve(&sc, today, &opener, TapGesture::Tap).expect("an opener");
            surfaces::dispatch(&open, &mut slot, &f.data, &f.z, today, Some(&table), &sc, &sc, (1000.0, 540.0), &mut regs, &mut rp);
            assert_eq!(slot.active().map(|o| o.kind()), Some(OverlayKind::FitDockSheet), "the sheet is up before the close press");
        }
        let line = surfaces::dispatch(&a, &mut slot, &f.data, &f.z, today, Some(&table), &sc, &sc, (1000.0, 540.0), &mut regs, &mut rp);
        assert!(line.is_empty(), "{} is executed, not emitted", r.family);
        match r.action {
            "FitDockSheetClose" => assert!(!slot.is_open(), "the close control closes the sheet"),
            _ => {
                assert_eq!(slot.active().map(|o| o.kind()), Some(OverlayKind::FitDockSheet), "{} opened the sheet", r.family);
                fixed.push(r.family);
            }
        }
    }
    assert_eq!(fixed.len(), 4);
}
