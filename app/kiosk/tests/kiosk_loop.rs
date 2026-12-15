#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! S5b: the kiosk frame loop runs headless — no X server and no HTTP. `frame::run` only
//! talks to a `Host` (present + block for input), a `SceneSource` (one scene build) and a
//! `Loader` (one data fetch), so this test drives the real loop with a virtual clock, a
//! scripted input queue, the REAL `scene_build::build_dashboard` over a synthetic
//! `DashboardData`, and a counting front for `load_dashboard`.
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache, Weather};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, LiveScene, Loader, RunOpts, SceneSource, StaticScene, regions, run, seam_from};
use dashgo_kiosk::render::Scene;
use dashgo_kiosk::time::tz::Zone;
use serde_json::{Value, json};
use tiny_skia::Pixmap;

struct FakeHost {
    t: u64,
    /// (deliver-at ms, event); must stay sorted by time
    queue: Vec<(u64, InputEvent)>,
    presented: usize,
    rects: Vec<[i32; 4]>,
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
                // Let the background fetch thread run: virtual time advances instantly.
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

    fn present(&mut self, _pm: &Pixmap, rects: &[[i32; 4]]) {
        self.presented += 1;
        self.rects.extend_from_slice(rects);
    }
}

/// FX7-T3: a display backend whose connection is gone. The loop must LEAVE through its normal
/// shutdown tail on the next iteration — never spin on (or panic in) a dead X connection.
struct DeadHost {
    t: u64,
}

impl Host for DeadHost {
    fn now_ms(&self) -> u64 { self.t }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        if let Some(ms) = timeout_ms { self.t = self.t.saturating_add(ms.min(16)); }
        Vec::new()
    }
    fn present(&mut self, _pm: &Pixmap, _rects: &[[i32; 4]]) {}
    fn alive(&self) -> bool { false }
}

#[test]
fn a_dead_display_connection_ends_the_loop_cleanly() {
    let mut h = DeadHost { t: 0 };
    let mut src = StaticScene::empty();
    // No `seconds`: only the dead connection can end this run.
    let opts = RunOpts { port: None, seconds: None, scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut src, None);
    assert!(sum.frames <= 1, "the loop left on the first wake (frames={})", sum.frames);
    assert!(h.t <= 16, "the loop did not block on the dead connection (t={}ms)", h.t);
}

fn scene() -> Value {
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/visual/scenes/dash_1920x1080.json");
    serde_json::from_slice(&std::fs::read(p).expect("captured scene fixture")).expect("json")
}

fn ptr(kind: &str, x: f64, y: f64, t: u64) -> InputEvent {
    match kind {
        "down" => InputEvent::PointerDown { button: 1, x, y, t_ms: t },
        "move" => InputEvent::PointerMove { button: 1, x, y, t_ms: t },
        _ => InputEvent::PointerUp { button: 1, x, y, t_ms: t },
    }
}

fn host(queue: Vec<(u64, InputEvent)>) -> FakeHost {
    FakeHost { t: 0, queue, presented: 0, rects: vec![] }
}

fn live() -> Option<LiveScene> {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return None;
    }
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual");
    Some(LiveScene::load((1920, 1080), &fixtures).expect("live scene source"))
}

fn ev(title: &str, start: i64, dur_min: i64, all_day: bool) -> CalendarEvent {
    CalendarEvent {
        id: format!("id-{title}"),
        title: title.into(),
        desc: String::new(),
        location: String::new(),
        start_ms: start,
        end_ms: (!all_day).then(|| start + dur_min * 60_000),
        all_day,
        uid: format!("uid-{title}"),
        app_owner: "test-cal".into(),
        cal_name: "Test".into(),
        cal_color: "#8ab4d4".into(),
        cal_owner: "test".into(),
        raw: Value::Null,
    }
}

/// Synthetic S1 data laid out around `now` (never a real data root, never a fixture date).
fn live_data(z: &Zone, now: i64) -> DashboardData {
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
        ev("Kitchen Deep Clean", day + 9 * h, 60, false),
        ev("Bin Day", day, 0, true),
        ev("Tomorrow Standup", day + 24 * h + 9 * h, 30, false),
    ];
    // enough rows that the agenda list is genuinely taller than its viewport
    for i in 0..14 {
        cache.events.push(ev(&format!("Slot {i}"), day + (8 + i) * h + 30 * 60_000, 30, false));
    }
    d.events = cache;
    d
}

/// The live source with a build counter in front, so the test sees one build per rebuild.
struct Counting {
    inner: LiveScene,
    builds: Arc<AtomicUsize>,
}

impl SceneSource for Counting {
    fn build(&mut self, data: &DashboardData, epoch_ms: i64) -> (Scene, f64) {
        self.builds.fetch_add(1, Ordering::SeqCst);
        self.inner.build(data, epoch_ms)
    }
}

#[test]
fn loop_presents_ticks_the_clock_logs_a_tap_and_scrolls() {
    // `--scene FILE`: the captured display list through the same loop.
    let src = StaticScene::load(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/visual/scenes/dash_1920x1080.json"))
        .expect("capture");
    let n = Arc::new(AtomicUsize::new(0));
    let c = Arc::clone(&n);
    let loader: Loader = Arc::new(move || { c.fetch_add(1, Ordering::SeqCst); DashboardData::default() });
    let mut h = host(vec![
        // tap on an agenda event title (owner …span.agtitle), then a drag up the calendar grid
        (300, ptr("down", 1700.0, 285.0, 300)),
        (330, ptr("up", 1700.0, 285.0, 330)),
        (600, ptr("down", 700.0, 700.0, 600)),
        (650, ptr("move", 700.0, 520.0, 650)),
        (700, ptr("move", 700.0, 340.0, 700)),
        (750, ptr("up", 700.0, 340.0, 750)),
    ]);
    let opts = RunOpts { port: Some(1), seconds: Some(2000), scene: None, png: None, messages: None };
    let mut s = src;
    let sum = run(&mut h, &opts, &mut s, Some(loader));

    assert!(sum.frames >= 3, "initial frame + clock tick + scroll frames: {}", sum.frames);
    assert!(sum.clock_ticks >= 1, "one tick per second of loop time: {}", sum.clock_ticks);
    assert_eq!(n.load(Ordering::SeqCst), 1, "one background fetch in 2 s (10 min interval)");
    assert_eq!(sum.taps.len(), 1, "one tap logged: {:?}", sum.taps.iter().map(|t| &t.owner).collect::<Vec<_>>());
    let owner = sum.taps[0].owner.as_deref().unwrap_or("");
    assert!(owner.contains("span.agtitle"), "hit-tested owner key, got {owner:?}");
    let cal = sum.scrolls.iter().find(|(n, _, _)| *n == "calendar").expect("calendar region");
    assert!(cal.1 > 0.0, "drag scrolled the calendar: {}", cal.1);
    assert!(h.rects.iter().any(|r| r[0] >= 1540 && r[3] <= 167),
        "clock damage rect presented: {:?}", h.rects.iter().find(|r| r[0] >= 1540));
}

#[test]
fn regions_and_clock_come_from_the_capture_owner_keys() {
    let raw = scene();
    let base = Scene::from_json(&raw);
    let regs = regions::detect_scene(&base, &[]);
    let cal = regs.iter().find(|r| r.name == "calendar").expect("calendar region");
    let ag = regs.iter().find(|r| r.name == "agenda").expect("agenda region");
    assert!(cal.content_h > (cal.rect[3] - cal.rect[1]) as f64, "calendar content is taller than its viewport");
    assert!(ag.content_h > (ag.rect[3] - ag.rect[1]) as f64, "agenda content is taller than its viewport");
    assert_eq!(cal.rect[0], 0.0);
    assert!(ag.rect[0] >= 1540.0, "agenda sits in the sidebar: {:?}", ag.rect);
    let clock = regions::Clock::detect_scene(&base).expect("clock item");
    assert!(clock.rect[2] > clock.rect[0] && clock.rect[3] > clock.rect[1]);
    let owner = regions::hit(&base, 1600.0, 100.0).unwrap_or_default();
    assert!(owner.contains("span.hm"), "clock owner key, got {owner:?}");
}

#[test]
fn live_build_draws_the_real_dashboard_and_its_regions() {
    let Some(mut src) = live() else { return };
    let z = Zone::load_named("America/Chicago");
    let now = 1_790_000_000_000i64;
    let data = live_data(&z, now);
    let (sc, ms) = src.build(&data, now);
    eprintln!("build {ms:.2} ms items={} missing_style={:?}", sc.items.len(), src.last_missing_keys);
    assert!(sc.items.len() > 250, "a full dashboard display list, got {}", sc.items.len());
    assert!(src.last_missing_keys.len() <= 1, "unexpected style misses: {:?}", src.last_missing_keys);
    let owners: Vec<&str> = sc.items.iter().filter_map(|i| i.owner.as_deref()).collect();
    assert!(owners.iter().any(|o| o.contains("span.hm")), "the built clock run is in the scene");
    assert!(owners.iter().filter(|o| o.contains("div.agev")).count() >= 3, "agenda rows built");
    assert!(owners.iter().any(|o| o.contains("span.agtitle")), "agenda titles built");
    let regs = regions::detect_scene(&sc, &[]);
    let cal = regs.iter().find(|r| r.name == "calendar").expect("calendar region");
    let ag = regs.iter().find(|r| r.name == "agenda").expect("agenda region");
    assert!(cal.content_h > (cal.rect[3] - cal.rect[1]) as f64, "calendar content taller than the port");
    assert!(ag.content_h > (ag.rect[3] - ag.rect[1]) as f64, "agenda content taller than the list");
    assert!(ag.rect[0] > 1500.0, "agenda viewport is the sidebar list: {:?}", ag.rect);
    let clock = regions::Clock::detect_scene(&sc).expect("built clock item");
    assert!(clock.rect[0] > 1500.0 && clock.rect[2] < 1920.0, "clock rect sits in the sidebar: {:?}", clock.rect);
    // pin/clock seam is the wall clock, not a fixture date
    let seam = seam_from(&data, &z, now);
    let l = z.local(now);
    assert_eq!(seam.pin[0..3], [l.year, l.month as i64 - 1, l.day as i64]);
    assert_eq!(seam.payload["events"].as_array().map(Vec::len), Some(data.events.events.len()));
}

#[test]
fn data_arrival_rebuilds_and_repaints_the_whole_frame() {
    let Some(src) = live() else { return };
    let z = Zone::load_named("America/Chicago");
    let now = T0_EPOCH_MS;
    let data = live_data(&z, now);
    let builds = Arc::new(AtomicUsize::new(0));
    let mut counting = Counting { inner: src, builds: Arc::clone(&builds) };
    let (z2, now2) = (z.clone(), now);
    let loader: Loader = Arc::new(move || live_data(&z2, now2));
    // tap on a built agenda title, located in that same build (the sidebar's top is the clock)
    let (tx, ty) = {
        let Some(mut probe) = live() else { return };
        let (sc, _) = probe.build(&data, now);
        let it = sc.items.iter().find(|i| i.owner.as_deref().is_some_and(|o| o.contains("span.agtitle"))).expect("agenda title");
        (((it.bbox[0] + it.bbox[2]) / 2.0) as f64, ((it.bbox[1] + it.bbox[3]) / 2.0) as f64)
    };
    let mut h = host(vec![(900, ptr("down", tx, ty, 900)), (930, ptr("up", tx, ty, 930))]);
    let opts = RunOpts { port: Some(1), seconds: Some(1200), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut counting, Some(loader));

    assert_eq!(sum.rebuilds, 2, "startup build + one on the data arrival");
    assert_eq!(builds.load(Ordering::SeqCst), 2);
    let full = h.rects.iter().filter(|r| r[0] == 0 && r[1] == 0 && r[2] == 1920 && r[3] == 1080).count();
    assert!(full >= 2, "each build presented the whole frame (got {full})");
    assert!(sum.data_loads == 1 && sum.data_kept == 0, "one usable load: {} / kept {}", sum.data_loads, sum.data_kept);
    let owner = sum.taps.first().and_then(|t| t.owner.clone()).unwrap_or_default();
    assert!(owner.contains("span.agtitle"), "tap lands on a built agenda row, got {owner:?}");
}

#[test]
fn clock_tick_damages_only_the_clock_boxes() {
    let Some(src) = live() else { return };
    let now = T0_EPOCH_MS;
    // the loop's startup build uses the empty DashboardData: measure that scene's clock rect
    let clock = {
        let Some(mut probe) = live() else { return };
        let (sc, _) = probe.build(&DashboardData::default(), now);
        regions::Clock::detect_scene(&sc).expect("clock in the empty build")
    };
    // The tick's damage may reach the seconds box (a `<sup>` OUTSIDE the digit box) as well as
    // the digits: the union of the two boxes is the bound, never anything else on the frame.
    let show_secs = DashboardData::default().settings.show_seconds;
    let allowed = clock.tick_damage(show_secs, [1920, 1080]).into_iter().fold(
        [i32::MAX, i32::MAX, i32::MIN, i32::MIN],
        |a, r| [a[0].min(r[0]), a[1].min(r[1]), a[2].max(r[2]), a[3].max(r[3])],
    );
    let mut counting = Counting { inner: src, builds: Arc::new(AtomicUsize::new(0)) };
    // no loader: only clock ticks can damage anything
    let mut h = host(vec![]);
    let opts = RunOpts { port: None, seconds: Some(1500), scene: None, png: None, messages: None };
    let min0 = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() / 60;
    let sum = run(&mut h, &opts, &mut counting, None);
    let min1 = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() / 60;
    // The once-a-minute display pass (pixel shift + night dim, defaults ON) moves the WHOLE page
    // (`display-health.js:159-164`), so a run that straddles a wall-clock minute legitimately
    // presents one full frame. That is the only full frame allowed, and only then.
    let crossed_minute = min1 != min0;

    assert!(sum.clock_ticks >= 1, "a tick happened");
    assert_eq!(sum.rebuilds, 1, "no data, no midnight: one build");
    let body = &h.rects[1..]; // h.rects[0] is the startup full frame
    assert!(!body.is_empty(), "clock ticks painted");
    let mut full_frames = 0;
    for r in body {
        if crossed_minute && *r == [0, 0, 1920, 1080] { full_frames += 1; continue; }
        assert!(r[0] >= allowed[0] && r[1] >= allowed[1] && r[2] <= allowed[2] && r[3] <= allowed[3],
            "damage {r:?} stays inside the clock's boxes {allowed:?}");
    }
    assert!(full_frames <= 1, "at most one minute pass inside a 1.5 s run, saw {full_frames}");
}

#[test]
fn empty_startup_and_a_failed_fetch() {
    let Some(src) = live() else { return };
    // empty data: the scene is built anyway (no crash), and it is the only build with no data
    let mut counting = Counting { inner: src, builds: Arc::new(AtomicUsize::new(0)) };
    let mut h = host(vec![]);
    let opts = RunOpts { port: None, seconds: Some(300), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut counting, None);
    assert_eq!(sum.rebuilds, 1, "startup build only");
    assert!(sum.frames >= 1, "an empty dashboard still presents");

    // a fetch that produced NOTHING usable keeps the last scene
    let loader: Loader = Arc::new(|| {
        let mut d = DashboardData::default();
        d.errors.push(dashgo_kiosk::data::SourceError { source: "events", detail: "connection refused".into() });
        d
    });
    let Some(s2) = live() else { return };
    let mut counting = Counting { inner: s2, builds: Arc::new(AtomicUsize::new(0)) };
    let mut h = host(vec![]);
    let opts = RunOpts { port: Some(1), seconds: Some(400), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut counting, Some(loader));
    assert_eq!(sum.data_loads, 1);
    assert_eq!(sum.data_kept, 1, "the failed load was not painted");
    assert_eq!(sum.rebuilds, 1, "no rebuild from a total failure");
}
