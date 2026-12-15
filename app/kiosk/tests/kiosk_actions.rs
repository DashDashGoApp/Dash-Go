//! S5d: the dashboard TAP ACTION TABLE (kiosk::actions) — every 1.5.26 row resolves from a
//! BUILT-SHAPED scene owner key, unknown targets resolve to None, and the one executed row
//! (`#snapback`) really scrolls the calendar to its home offset through the frame loop.
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture};
use dashgo_kiosk::kiosk::evtap;
use dashgo_kiosk::kiosk::{Host, RunOpts, SceneSource, run};
use dashgo_kiosk::render::Scene;
use serde_json::{Value, json};
use tiny_skia::Pixmap;

const APP: &str = "html.profile-lite[0]>body[0]>div#app[4]";

fn wrap() -> String { format!("{APP}>section#calwrap[0]") }
fn scroll() -> String { format!("{}>div#calscroll[1]", wrap()) }

fn cell_key(ri: usize, ci: usize, today: bool) -> String {
    let row = format!("{}>div.weekrow#r{ri}[{ri}]", scroll());
    let cls = if today { "div.daycell.today" } else { "div.daycell" };
    format!("{row}>{cls}[{ci}]")
}

/// A chip key as the S3 builder paints it: the event uid rides the element's own segment
/// (`scene_build::evuid`), an app-group chip (not an event) carries none.
fn chip_key(ri: usize, ci: usize, group: bool) -> String {
    let ev = format!("{}>div.evlist[1]", cell_key(ri, ci, false));
    let cls = if group { "div.ev.appcalgroup" } else { "div.ev.cont" };
    let key = format!("{ev}>{cls}[0]");
    if group { key } else { evtap::mark(&key, Some("uid-standup")) }
}

fn agenda_row() -> String {
    let key = format!("{APP}>section#agenda[1]>div#agendalist[1]>div.day[0]>div.agev[1]");
    evtap::mark(&key, Some("uid-dentist"))
}

fn box_item(owner: &str, r: [f64; 4], clip: [f64; 4]) -> Value {
    json!({ "k": "b", "owner": owner, "zp": [], "o": 0, "z": 0, "pos": 0, "op": 1,
        "clip": clip, "r": r, "bg": "rgb(10, 10, 13)", "bw": [0, 0, 0, 0],
        "bs": ["none", "none", "none", "none"], "bc": ["rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)"],
        "rad": [0, 0, 0, 0] })
}

fn text_item(owner: &str, s: &str, r: [f64; 4], clip: [f64; 4]) -> Value {
    json!({ "k": "t", "owner": owner, "zp": [], "o": 4, "z": 0, "pos": 1, "op": 1, "clip": clip,
        "r": r, "s": s, "ws": "nowrap", "f": "DM Mono", "fw": "600", "fs": 14, "ls": 0,
        "c": "rgb(232,232,234)" })
}

/// A scene with the same owner-key SHAPE the S3 builders emit: six week rows (today at row 2,
/// column 3), one timed chip, one app-group chip, an agenda row, a forecast cell, `#wxnow`,
/// `#cblaunch` inside the lane, `#sun .moon` and the family-board footer.
fn scene_json() -> Value {
    let page = [0.0, 0.0, 800.0, 600.0];
    let port = [0.0, 0.0, 800.0, 500.0];
    let mut items = vec![];
    for ri in 0..6 {
        let row = format!("{}>div.weekrow#r{ri}[{ri}]", scroll());
        let y = ri as f64 * 200.0;
        items.push(box_item(&row, [0.0, y, 800.0, 200.0], port));
        for ci in 0..7 {
            let today = ri == 2 && ci == 3;
            let k = cell_key(ri, ci, today);
            items.push(box_item(&k, [ci as f64 * 100.0, y, 100.0, 200.0], port));
            let d = format!("{k}>div.dnum[0]>span.dwrap[0]>span.d[0]");
            items.push(text_item(&d, &format!("{}", 10 + ci), [ci as f64 * 100.0, y, 30.0, 20.0], port));
        }
    }
    // one timed chip + one app-group chip in the today cell
    let chip = chip_key(2, 3, false);
    items.push(box_item(&chip, [310.0, 460.0, 80.0, 22.0], port));
    items.push(text_item(&format!("{chip}>span.t[0]"), "09:00", [312.0, 460.0, 40.0, 11.0], port));
    items.push(text_item(&format!("{chip}>span.etitle[1]"), "Standup", [352.0, 460.0, 60.0, 11.0], port));
    let grp = chip_key(2, 4, true);
    items.push(box_item(&grp, [410.0, 460.0, 80.0, 22.0], port));
    items.push(text_item(&format!("{grp}>span.etitle[0]"), "Chores", [412.0, 460.0, 60.0, 11.0], port));
    items.push(text_item(&format!("{grp}>span.appgroup-hint[1]"), "2", [470.0, 460.0, 8.0, 11.0], port));
    // agenda
    let row = agenda_row();
    items.push(box_item(&row, [0.0, 120.0, 280.0, 30.0], [0.0, 120.0, 280.0, 300.0]));
    items.push(text_item(&format!("{row}>span.at[0]>span.start[0]"), "14:30", [4.0, 120.0, 40.0, 12.0], [0.0, 120.0, 280.0, 300.0]));
    items.push(text_item(&format!("{row}>span.agtitle[1]"), "Dentist", [48.0, 120.0, 150.0, 12.0], [0.0, 120.0, 280.0, 300.0]));
    // weather block + forecast cell
    let wxnow = format!("{APP}>section#sidebar[1]>div#weather[2]>div#wxnow[0]");
    items.push(box_item(&wxnow, [520.0, 40.0, 260.0, 90.0], page));
    items.push(text_item(&format!("{wxnow}>div.big[1]"), "21°", [600.0, 60.0, 60.0, 30.0], page));
    let wx14 = format!("{APP}>section#sidebar[1]>div#weather[2]>div#wx14[1]");
    let day = format!("{wx14}>div.wxday[3]");
    items.push(box_item(&day, [520.0, 140.0, 260.0, 40.0], [520.0, 140.0, 260.0, 240.0]));
    items.push(text_item(&format!("{day}>div.dd[0]"), "Wed", [524.0, 142.0, 50.0, 16.0], [520.0, 140.0, 260.0, 240.0]));
    // launcher inside the lane
    let lane = format!("{APP}>section.has-app-launcher#compliment[1]");
    items.push(box_item(&lane, [0.0, 510.0, 790.0, 90.0], page));
    items.push(box_item(&format!("{lane}>button.cb-launch#cblaunch[0]"), [10.0, 530.0, 100.0, 50.0], page));
    items.push(box_item(&format!("{lane}>button.cb-launch#cblaunch[0]>span.cb-launch-dots[0]"), [20.0, 540.0, 60.0, 30.0], page));
    // moon (not built by S3b today) + family-board footer
    items.push(box_item(&format!("{APP}>section#sidebar[1]>div#sun[0]>span.moon[0]"), [700.0, 10.0, 40.0, 20.0], page));
    items.push(box_item(&format!("{lane}>div#familyboardfooter[1]"), [600.0, 560.0, 180.0, 30.0], page));
    // snap-back (page clip: it floats over the port, outside #calscroll)
    items.push(box_item(&format!("{}>button.show#snapback[0]", wrap()), [650.0, 540.0, 100.0, 42.0], page));
    json!({ "bodyBg": "rgb(10,10,13)", "items": items })
}

fn scene() -> Scene { Scene::from_json(&scene_json()) }

fn today() -> Date { Date::new(2026, 11, 22) }

fn resolve(key: &str, g: TapGesture) -> Option<Action> { actions::resolve(&scene(), today(), key, g) }

#[test]
fn table_rows_resolve_to_their_actions() {
    let sb = format!("{}>button.show#snapback[0]", wrap());
    // home = today's week row (row 2) at 200 px per row = 400 (bbox rounding: 399..400)
    match resolve(&sb, TapGesture::Tap) {
        Some(Action::SnapBackHome { home }) => assert!((home - 400.0).abs() <= 1.0, "home={home}"),
        other => panic!("expected SnapBackHome, got {other:?}"),
    }

    // today cell is row 2 col 3; the cell at row 2 col 5 is +2 days.
    let cell = cell_key(2, 5, false);
    assert_eq!(resolve(&cell, TapGesture::Tap), Some(Action::DayPopup { date: Date::new(2026, 11, 24) }));
    // `+N more` lives in the evlist and bubbles to the cell's day popup.
    let more = format!("{}>div.evlist[1]>div.more[2]", cell_key(2, 3, false));
    assert_eq!(resolve(&more, TapGesture::Tap), Some(Action::DayPopup { date: Date::new(2026, 11, 22) }));
    // tapping the chip's own title run resolves through the chip (descendant key).
    let chip = format!("{}>span.etitle[1]", chip_key(2, 3, false));
    assert_eq!(
        resolve(&chip, TapGesture::Tap),
        Some(Action::EventPopup { date: Date::new(2026, 11, 22), uid: "uid-standup".into(), title: "Standup".into(), time: Some("09:00".into()) })
    );
    let grp = chip_key(2, 4, true);
    assert_eq!(
        resolve(&grp, TapGesture::Tap),
        Some(Action::AppGroupPopup { date: Date::new(2026, 11, 23), group: "Chores".into() })
    );
    assert_eq!(
        resolve(&agenda_row(), TapGesture::Tap),
        Some(Action::AgendaEventPopup { uid: "uid-dentist".into(), title: "Dentist".into(), time: Some("14:30".into()) })
    );
    let day = format!("{APP}>section#sidebar[1]>div#weather[2]>div#wx14[1]>div.wxday[3]>div.dd[0]");
    assert_eq!(resolve(&day, TapGesture::Tap), Some(Action::WeatherDayPopup { index: 3 }));
    assert_eq!(resolve(&format!("{APP}>section#sidebar[1]>div#weather[2]>div#wxnow[0]"), TapGesture::TripleTap), Some(Action::Radar));
    let lane = format!("{APP}>section.has-app-launcher#compliment[1]");
    assert_eq!(resolve(&lane, TapGesture::TripleTap), Some(Action::MessageOptions));
    assert_eq!(resolve(&format!("{lane}>button.cb-launch#cblaunch[0]"), TapGesture::Tap), Some(Action::AppLauncher));
    // the dots are the button's painted children: still the launcher tap
    assert_eq!(
        resolve(&format!("{lane}>button.cb-launch#cblaunch[0]>span.cb-launch-dots[0]>span[1]"), TapGesture::Tap),
        Some(Action::AppLauncher)
    );
    assert_eq!(resolve(&format!("{lane}>div#familyboardfooter[1]"), TapGesture::Tap), Some(Action::FamilyBoard));
    assert_eq!(resolve(&format!("{APP}>section#sidebar[1]>div#sun[0]>span.moon[0]"), TapGesture::TripleTap), Some(Action::Control));
    // the launcher button is inside the lane but its tap stays a launcher tap
    assert_eq!(resolve(&format!("{lane}>button.cb-launch#cblaunch[0]"), TapGesture::TripleTap), None);
}

#[test]
fn the_real_moon_key_inside_the_lane_opens_control_not_message_options() {
    // The CAPTURED owner keys (fixtures/visual/scenes/dash_1920x1080.json): `#sun` sits INSIDE the
    // lane `section#compliment`, so the moon's key also contains the lane's key. boot.js:79 binds
    // the moon to openCtrl and the lane ignores `#sun,#stale` (messages-options.js:196-198).
    let sun = format!("{APP}>section.has-app-launcher#compliment[1]>div#sun[0]");
    assert_eq!(resolve(&format!("{sun}>span.moon[0]>svg[0]"), TapGesture::TripleTap), Some(Action::Control));
    assert_eq!(actions::triple_gap_ms(&format!("{sun}>span.moon[0]>svg[0]")), Some(650.0), "bindTripleTap default gap, not the lane's 800");
    // sunrise/sunset text: no binding at all (the lane ignores #sun)
    assert_eq!(resolve(&format!("{sun}>span.suntimes[1]>span#sunrise[0]~t0"), TapGesture::TripleTap), None);
    // the lane itself still opens message options
    assert_eq!(resolve("html.profile-lite[0]>body[0]>div#app[4]>section.has-app-launcher#compliment[1]>div#comptext[2]", TapGesture::TripleTap), Some(Action::MessageOptions));
}

#[test]
fn unknown_and_wrong_gesture_targets_resolve_to_none() {
    assert_eq!(resolve("html[0]>body[0]>div#app[4]>section#calwrap[0]>div#calhead[0]", TapGesture::Tap), None);
    assert_eq!(resolve("", TapGesture::Tap), None);
    // the snap-back row is a single tap only
    assert_eq!(resolve(&format!("{}>button.show#snapback[0]", wrap()), TapGesture::TripleTap), None);
    // a single tap on the weather block has no row (only the triple-tap radar gesture does)
    let wxnow = format!("{APP}>section#sidebar[1]>div#weather[2]>div#wxnow[0]");
    assert_eq!(resolve(&wxnow, TapGesture::Tap), None);
    assert_eq!(resolve(&wxnow, TapGesture::DoubleTap), None);
}

// ---- the executed row: snap-back through the real frame loop -------------------------

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    presented: usize,
}

/// A PINNED wall clock (midday, 2026-06-08T17:33Z CDT) so night dim / burn-in / the day rollover cannot
/// change what this case paints: an unpinned host reads `SystemTime::now()` and the same assertions pass
/// in the afternoon and fail after sunset.
const T0_EPOCH_MS: i64 = 1_781_050_400_000;

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { T0_EPOCH_MS + self.t as i64 }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        match self.queue.first().map(|(t, _)| *t) {
            Some(at) if at <= limit => self.t = self.t.max(at),
            _ => {
                if limit != u64::MAX { self.t = limit; }
                return Vec::new();
            }
        }
        let mut out = Vec::new();
        while self.queue.first().is_some_and(|(t, _)| *t <= self.t) {
            out.push(self.queue.remove(0).1);
        }
        out
    }

    fn present(&mut self, _pm: &Pixmap, _rects: &[[i32; 4]]) { self.presented += 1; }
}

struct Fixed(Scene);

impl SceneSource for Fixed {
    fn build(&mut self, _data: &DashboardData, _epoch_ms: i64) -> (Scene, f64) { (self.0.clone(), 0.0) }
}

fn ptr(up: bool, x: f64, y: f64, t: u64) -> InputEvent {
    if up {
        InputEvent::PointerUp { button: 1, x, y, t_ms: t }
    } else {
        InputEvent::PointerDown { button: 1, x, y, t_ms: t }
    }
}

#[test]
fn repeated_presses_on_one_element_cluster_into_the_triple_gesture() {
    // `#wxnow` binds a triple tap (boot.js:81): three presses inside the gap fire once, at 3.
    let sc = scene();
    let (x, y) = (650.0, 80.0);
    let mut r = actions::TapRouter::new();
    let mut got = vec![];
    for i in 0..3u64 {
        let t = 1000 + i * 150;
        got.extend(r.feed(&ptr(false, x, y, t), &sc, &[]));
        got.extend(r.feed(&ptr(true, x, y, t + 60), &sc, &[]));
    }
    assert_eq!(got.len(), 1, "fired {got:?}");
    assert_eq!(got[0].1, TapGesture::TripleTap);
    let a = actions::resolve(&sc, today(), &got[0].0, got[0].1);
    assert_eq!(a, Some(Action::Radar));

    // The snap-back row is a single tap: three presses are three taps, never a triple.
    let mut r = actions::TapRouter::new();
    let mut got = vec![];
    for i in 0..3u64 {
        let t = 2000 + i * 150;
        got.extend(r.feed(&ptr(false, 700.0, 560.0, t), &sc, &[]));
        got.extend(r.feed(&ptr(true, 700.0, 560.0, t + 60), &sc, &[]));
    }
    assert_eq!(got.len(), 3, "fired {got:?}");
    assert!(got.iter().all(|(_, g)| *g == TapGesture::Tap));

    // One tap on the launcher (inside the lane) is a single tap: it must not inherit the lane's
    // triple binding (messages-options.js:196-198 ignores `.cb-launch` presses).
    let mut r = actions::TapRouter::new();
    let mut got = vec![];
    let (lx, ly) = (45.0, 555.0);
    got.extend(r.feed(&ptr(false, lx, ly, 3000), &sc, &[]));
    got.extend(r.feed(&ptr(true, lx, ly, 3060), &sc, &[]));
    assert_eq!(got.len(), 1, "fired {got:?}");
    assert_eq!(actions::resolve(&sc, today(), &got[0].0, got[0].1), Some(Action::AppLauncher));
}

#[test]
fn snapback_tap_scrolls_the_calendar_to_its_home_offset() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let sc = scene();
    let hit = dashgo_kiosk::kiosk::regions::hit(&sc, 700.0, 560.0);
    assert_eq!(hit.as_deref(), Some(format!("{}>button.show#snapback[0]", wrap()).as_str()));
    let mut r = actions::TapRouter::new();
    let mut got = r.feed(&ptr(false, 700.0, 560.0, 100), &sc, &[]);
    got.extend(r.feed(&ptr(true, 700.0, 560.0, 150), &sc, &[]));
    assert_eq!(got.len(), 1, "router fired {got:?}");
    let mut h = FakeHost { t: 0, queue: vec![(100, ptr(false, 700.0, 560.0, 100)), (150, ptr(true, 700.0, 560.0, 150))], presented: 0 };
    let mut src = Fixed(scene());
    let opts = RunOpts { port: None, seconds: Some(4000), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut src, None);
    let (_, top, max) = *sum.scrolls.iter().find(|s| s.0 == "calendar").expect("calendar region");
    assert!(max > 400.0, "the fixture must be scrollable, max={max}");
    // CALENDAR_SCROLL_HOME.top: today's week row (row 2 of a 200px row grid) = 400.
    assert!((top - 400.0).abs() < 1.5, "snap-back should land on the home offset, top={top} scrolls={:?}", sum.scrolls);
}
