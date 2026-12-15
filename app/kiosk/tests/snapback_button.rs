//! F3d-a — the pinned TODAY button (`#snapback`), 1.5.26 semantics.
//!
//! Rules under test (all quoted from the 1.5.26 sources in `app/ui/`):
//! * hidden at home, shown away: `settings-idle-scroll.js:72` `onAway(!atHome())` with
//!   `atHome() = |scrollTop-home| < 8` (`:52`, `tolerance:8` at `:227`); `.show` off is
//!   `opacity:0; pointer-events:none` (`css/dashboard/calendar.css:141-149`).
//! * a tap returns the calendar to the current week's top: `:241` `returnNow()` → `:120`
//!   `scrollTo({top, behavior:"smooth"})` — WebKit smooth = ≤200 ms ease-in-out (the
//!   `Scroller` tween port), with a 700 ms verify fallback (`:10`, `:122`).
//!
//! The painted half is proven on PIXELS: the button box rect is sampled on every present
//! (gold-pixel count), so "paints nothing visible" and "paints" are literal assertions.
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache, Weather};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture};
use dashgo_kiosk::kiosk::{Host, LiveScene, RunOpts, SceneSource, regions, run};
use serde_json::json;
use tiny_skia::Pixmap;

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    /// (t, rects) of every present
    presents: Vec<(u64, Vec<[i32; 4]>)>,
    /// (t, gold-pixel count inside `probe`) of every present
    gold: Vec<(u64, u32)>,
    probe: [u32; 4],
}

/// The loop's wall clock, PINNED: F3g-display's display modes default ON (settings-runtime.js:9),
/// so an unpinned clock would dim every frame between 23:00 and 04:00 and take a burn-in shift step
/// whenever a run crossed a wall-clock minute — a full-frame present that breaks the hold-still /
/// "this port did not repaint" assertions below. `CLOCK` is a fixed local noon on `NOW`'s own day:
/// outside the shipped 23→4 window, so the dim is 0, and constant, so no minute ever rolls.
const CLOCK: i64 = 1_790_269_200_000;

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { CLOCK }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        match self.queue.first().map(|(t, _)| *t) {
            Some(at) if at <= limit => self.t = self.t.max(at),
            _ => {
                std::thread::sleep(std::time::Duration::from_micros(300));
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
    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        self.presents.push((self.t, rects.to_vec()));
        let [x0, y0, x1, y1] = self.probe;
        let mut n = 0u32;
        for y in y0..y1 {
            for x in x0..x1 {
                if let Some(p) = pm.pixel(x, y) {
                    // gold-family pixel: warm and saturated (the button fill rgb(217,192,116));
                    // the calendar's dark cells, white day numbers and blue chips all fail this.
                    let (r, g, b) = (p.red() as i32, p.green() as i32, p.blue() as i32);
                    if r > 190 && g > 150 && b < 150 && r - b > 50 { n += 1; }
                }
            }
        }
        self.gold.push((self.t, n));
    }
}

fn ptr(kind: &str, x: f64, y: f64, t: u64) -> InputEvent {
    match kind {
        "down" => InputEvent::PointerDown { button: 1, x, y, t_ms: t },
        "move" => InputEvent::PointerMove { button: 1, x, y, t_ms: t },
        _ => InputEvent::PointerUp { button: 1, x, y, t_ms: t },
    }
}

/// Thu 2026-09-24 09:00 local: the grid's `weeksAbove` puts the current week at row 2, so the
/// home offset is a nonzero row distance (the case where the button matters at all).
const NOW: i64 = 1_790_236_800_000;

fn live() -> Option<LiveScene> {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() { eprintln!("SKIP no DASHGO_KIOSK_FONTS"); return None; }
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual");
    Some(LiveScene::load((1920, 1080), &fixtures).expect("live scene source"))
}

fn ev(title: &str, start: i64, dur_min: i64, all_day: bool) -> CalendarEvent {
    CalendarEvent {
        id: format!("id-{title}"), title: title.into(), desc: String::new(), location: String::new(), start_ms: start,
        end_ms: (!all_day).then(|| start + dur_min * 60_000), all_day,
        uid: format!("uid-{title}"), app_owner: "test-cal".into(), cal_name: "Test".into(),
        cal_color: "#8ab4d4".into(), cal_owner: "test".into(), raw: json!(null),
    }
}

fn live_data(z: &dashgo_kiosk::time::tz::Zone, now: i64) -> DashboardData {
    let day = z.start_of_day_ms(now);
    let h = 3_600_000;
    let dates: Vec<String> = (0..14).map(|i| {
        let l = z.local(day + i as i64 * 86_400_000);
        format!("{:04}-{:02}-{:02}", l.year, l.month, l.day)
    }).collect();
    let mut d = DashboardData::default();
    d.settings.raw = json!({ "timezone": "America/Chicago", "clock24": true });
    d.weather = Weather::from_value(&json!({
        "current": { "temperature_2m": 66.6, "apparent_temperature": 64.0, "wind_speed_10m": 3.0,
                     "relative_humidity_2m": 40.0, "weather_code": 1 },
        "daily": { "time": dates, "weather_code": [1, 2, 3],
                   "temperature_2m_max": [70.0, 71.0, 72.0], "temperature_2m_min": [50.0, 51.0, 52.0],
                   "uv_index_max": [2.0, 3.0, 4.0] }
    }));
    let mut cache = EventsCache::default();
    cache.version = 11;
    cache.events = vec![
        ev("Morning Brief", day + 7 * h, 45, false),
        ev("Bin Day", day, 0, true),
        ev("Tomorrow Standup", day + 24 * h + 9 * h, 30, false),
    ];
    for i in 0..14 { cache.events.push(ev(&format!("Slot {i}"), day + (8 + i) * h + 30 * 60_000, 30, false)); }
    d.events = cache;
    d
}

/// The button items of a built scene (box + text share the owner key).
fn btn_items(sc: &dashgo_kiosk::render::Scene) -> Vec<&dashgo_kiosk::render::Item> {
    sc.items.iter().map(|it| it.as_ref()).filter(|it| it.owner.as_deref().is_some_and(|o| o.contains("button.show#snapback"))).collect()
}

/// The button's CSS box (border box ∪ text line box) — NOT the item bbox union, which a
/// box-shadow widens by its blur reach (the Balanced halo adds 25 px).
fn btn_rect(sc: &dashgo_kiosk::render::Scene) -> [f64; 4] {
    assert!(!btn_items(sc).is_empty(), "the built scene must carry the pinned snapback button");
    let r = dashgo_kiosk::kiosk::snapback::rect(sc).expect("the button's CSS box");
    [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64]
}

/// (b) a tap on the button's owner key resolves to `SnapBackHome` with the CURRENT WEEK's row
/// top as `home` — the number asserted against the calendar's own row geometry, not a literal.
#[test]
fn tap_resolves_to_snapback_at_the_current_week_top() {
    use dashgo_kiosk::time::tz::Zone;
    let Some(mut probe) = live() else { return };
    let z = Zone::load_named("America/Chicago");
    let (sc, _) = probe.build(&live_data(&z, NOW), NOW);
    let l = z.local(NOW);
    let key = btn_items(&sc)[0].owner.clone().unwrap();
    let act = actions::resolve(&sc, Date::new(l.year as i32, l.month as u8, l.day as u8), &key, TapGesture::Tap);
    let home = match act { Some(Action::SnapBackHome { home }) => home, a => panic!("expected SnapBackHome, got {a:?}") };

    // Independent expectation, re-derived from the scene's own weekrow geometry.
    fn row(it: &dashgo_kiosk::render::Item) -> &str { it.owner.as_deref().unwrap_or("") }
    // Purely geometric, from the calendar's own items (the scene builder names the current
    // week's container `div.weekrow#currentweek[R]`): home = that row's top minus the FIRST
    // row's top — the content-coordinate rule of CALENDAR_SCROLL_HOME (grid-rows.js:149).
    let first = sc.items.iter().filter(|it| row(it).contains("div.weekrow"))
        .map(|it| it.bbox[1]).fold(f32::MAX, f32::min);
    assert!(first.is_finite(), "the built grid must carry weekrow items");
    let home_row = sc.items.iter().find(|it| row(it).contains("div.weekrow#currentweek"))
        .expect("the current week's row container").bbox[1];
    let expected = (f64::from(home_row) - f64::from(first)).round();
    assert!(expected > 0.0, "fixture must not put the current week on row 0 (home {expected})");
    assert!((home - expected).abs() <= 1.0, "home {home} != today-row top {expected}");

    // (a, geometry) the button's captured box: pinned bottom-right inside the calendar wrap,
    // 14 px inset on both axes (`scene_build/snapback.rs` SNAPBACK_INSET; calendar.css `right:14px;bottom:14px`).
    // `#calwrap`'s own border box (`box_items` = `[x, y, w, h]`), not the union of everything it
    // contains — that union includes the button's halo and would move with it.
    let wrap = {
        let (_, w) = dashgo_kiosk::scene_build::box_items(&sc).into_iter()
            .find(|(o, _)| o.ends_with("section#calwrap[0]")).expect("#calwrap's box");
        [w[0] as f64, w[1] as f64, (w[0] + w[2]) as f64, (w[1] + w[3]) as f64]
    };
    let b = btn_rect(&sc);
    // The BOTTOM inset belongs to the button's BORDER box (`Kind::Box`); the CSS rect also unions
    // the glyph run's line box, whose ascent/descent overshoots the box by ~6 px.
    let box_bottom = dashgo_kiosk::scene_build::box_items(&sc).into_iter()
        .find(|(o, _)| o.ends_with("button.show#snapback[0]")).map(|(_, r)| r[1] + r[3]).expect("the button box");
    assert!((wrap[2] - 14.0 - b[2]).abs() <= 2.0, "button right {} vs wrap right {}", b[2], wrap[2]);
    assert!((wrap[3] - 14.0 - f64::from(box_bottom)).abs() <= 2.0, "button box bottom {box_bottom} vs wrap bottom {}", wrap[3]);
}

/// One scripted live-loop run; returns the host telemetry + summary.
fn drive(script: Vec<(u64, InputEvent)>, probe: [f64; 4]) -> (FakeHost, dashgo_kiosk::kiosk::Summary) {
    use dashgo_kiosk::time::tz::Zone;
    let z = Zone::load_named("America/Chicago");
    let mut src = live().expect("live scene");
    let mut h = FakeHost { t: 0, queue: script, presents: vec![], gold: vec![],
        probe: [probe[0].floor() as u32, probe[1].floor() as u32, probe[2].ceil() as u32, probe[3].ceil() as u32] };
    let opts = RunOpts { port: None, seconds: Some(3000), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut src, Some(std::sync::Arc::new({
        let z2 = z.clone(); move || live_data(&z2, NOW)
    })));
    (h, sum)
}

/// (a)+(c): at home the button paints NOTHING; a drag away shows it; a tap then animates the
/// calendar back to the current week (many intermediate region presents inside the JS smooth's
/// own ≤200 ms, not one jump and not the 700 ms fallback) and hides the button again.
#[test]
fn button_shows_when_away_and_a_tap_returns_home_animated() {
    use dashgo_kiosk::time::tz::Zone;
    let Some(mut probe_src) = live() else { return };
    let z = Zone::load_named("America/Chicago");
    let (sc, _) = probe_src.build(&live_data(&z, NOW), NOW);
    let home = actions::calendar_home_top(&sc);
    assert!(home > 8.0);
    let b = btn_rect(&sc);
    let ctr = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
    let regs = regions::detect_scene(&sc, &[]);
    let port = regs.iter().find(|g| g.name == "calendar").expect("calendar region").rect;

    // Drag away (top = 360, released slowly enough to not fling), then tap the shown button.
    let script = vec![
        (700, ptr("down", 300.0, 700.0, 700)), (750, ptr("move", 300.0, 580.0, 750)),
        (800, ptr("move", 300.0, 460.0, 800)), (850, ptr("move", 300.0, 340.0, 850)),
        (1150, ptr("up", 300.0, 340.0, 1150)),
        (1400, ptr("down", ctr.0, ctr.1, 1400)), (1430, ptr("up", ctr.0, ctr.1, 1430)),
    ];
    let (h, sum) = drive(script, b);

    let gold_in = |a: u64, z_: u64| h.gold.iter().filter(|(t, _)| *t >= a && *t <= z_).map(|(_, n)| *n).max().unwrap_or(u32::MAX);
    let gold_all_zero = |a: u64, z_: u64| h.gold.iter().filter(|(t, _)| *t >= a && *t <= z_).all(|(_, n)| *n == 0);
    assert!(gold_all_zero(450, 690), "button must paint NOTHING while at home (gold max {} in [450,690])", gold_in(450, 690));
    assert!(gold_in(1200, 1390) > 200, "button must paint after scrolling away (gold max {} in [1200,1390])", gold_in(1200, 1390));

    // The tap landed on the button's owner key while it was shown.
    assert!(sum.taps.iter().any(|t| t.owner.as_deref().is_some_and(|o| o.contains("button.show#snapback"))),
        "tap owner: {:?}", sum.taps.iter().map(|t| t.owner.clone()).collect::<Vec<_>>());

    // (c) the return is the JS smooth: many region frames spaced ~16 ms within ~200 ms of the
    // release (a WebKit smooth ≤200 ms; a one-frame jump or the 700 ms verify fallback fails).
    let covers = |r: &[i32; 4]| r[0] < port[2] as i32 && r[2] > port[0] as i32 && r[1] < port[3] as i32 && r[3] > port[1] as i32;
    let mut frames: Vec<u64> = h.presents.iter().filter(|(t, rs)| *t > 1430 && *t <= 2000 && rs.iter().any(|r| covers(r))).map(|(t, _)| *t).collect();
    frames.sort_unstable();
    assert!(frames.len() >= 8, "the return must animate ({} region presents after the tap, expected >= 8)", frames.len());
    let last = *frames.last().unwrap();
    assert!(last <= 1430 + 300, "return finished at t={last} — later than the JS smooth duration + margin (200+100 ms)");
    assert!(gold_all_zero(1900, 2900), "button must hide again after returning home (gold max {} in [1900,2900])", gold_in(1900, 2900));

    // (c) final offset == home within 1 px.
    let top = sum.scrolls.iter().find(|(n, _, _)| *n == "calendar").expect("calendar scroll report").1;
    assert!((top - home).abs() <= 1.0, "final calendar top {top} != home {home}");
}

/// (d): a tap while at home does NOT move the calendar — and it does not even hit the button:
/// `.show` off is `pointer-events:none` (calendar.css:148), so the press falls through to the
/// day cell underneath (`regions::hit` skips items with `op` <= 0.02). "At home" is the boot
/// state (the grid opens at the current week: calendar-grid-rows.js:162, restore_home).
#[test]
fn tapping_at_home_does_not_move_the_calendar() {
    let Some(mut probe_src) = live() else { return };
    let z = dashgo_kiosk::time::tz::Zone::load_named("America/Chicago");
    let (sc, _) = probe_src.build(&live_data(&z, NOW), NOW);
    let b = btn_rect(&sc);
    let ctr = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
    let (h, sum) = drive(vec![(500, ptr("down", ctr.0, ctr.1, 500)), (530, ptr("up", ctr.0, ctr.1, 530))], b);
    assert!(!sum.taps.iter().any(|t| t.owner.as_deref().is_some_and(|o| o.contains("button.show#snapback"))),
        "a tap at home must fall THROUGH the hidden button (pointer-events:none), owner: {:?}",
        sum.taps.iter().map(|t| t.owner.clone()).collect::<Vec<_>>());
    let top = sum.scrolls.iter().find(|(n, _, _)| *n == "calendar").expect("calendar scroll report").1;
    let home = actions::calendar_home_top(&sc);
    assert!((top - home).abs() <= 1.0, "the grid must open at home AND a tap there must not move it: top {top}, home {home}");
    assert!(h.gold.iter().all(|(_, n)| *n == 0), "the button never paints while at home");
}
