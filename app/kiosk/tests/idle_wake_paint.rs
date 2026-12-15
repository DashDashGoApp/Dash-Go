//! FX17 — an IDLE loop wake must present NOTHING.
//!
//! R1b gave the frame loop a 5 s hang beacon (`alive::Alive::next_wake`), so an idle kiosk now
//! wakes 12 times a minute instead of once. That exposed a bookkeeping bug in the FULL-rebuild
//! path: the rebuild can GROW the scroll-region set (the weather strip's `#wx14` only exists once
//! data has arrived), and `frame.rs` synced its `painted` vector against the `tops` it had sampled
//! from the regions the rebuild REPLACED. `painted` therefore stayed shorter than `regs`, and
//! `frame_step::step`'s index-wise `scrolled` test (`painted.get(i).unwrap_or(f64::MAX)`) reported
//! the unlisted region as moving on every frame — a whole-port blit plus a present on each beacon
//! beat, forever.
//!
//! This gate drives the REAL loop over a virtual clock and asserts the whole contract of an idle
//! wake: the only thing a 60 s silent run may put on the panel is the clock's own boxes (once a
//! second with the seconds shown, once a minute without) and — while an alert is up — the 8 s
//! banner rotation. Every presented rect must be inside one of those boxes, and each of the four
//! combinations (1920x1080 and 1024x600, seconds on and off, no alert and a live alert list) is
//! checked, because the region set, the clock box and the banner geometry all differ between them.
//!
//! The alert list is seeded through the DATA (`/api/weather`'s `alerts`, D45) exactly like the
//! live feed: the load that mounts the bar also grows the region set, which is the frame this test
//! exists to pin.
use std::sync::Arc;
use std::time::Duration;

use dashgo_kiosk::data::model::{CalendarEvent, EventsCache, Settings, Weather};
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::alertbar::{self, AlertBar, Pulse};
use dashgo_kiosk::kiosk::host::fonts_dir;
use dashgo_kiosk::kiosk::{regions, run_with_alerts, Host, LiveScene, Loader, RunOpts, SceneSource};
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::time::tz::Zone;
use serde_json::json;
use tiny_skia::Pixmap;

/// A pinned midday (2026-09-24T12:33 in the pinned zone): night dim is OFF, so no probe colour
/// moves with the suite's run time.
const CLOCK: i64 = 1_790_269_200_000;

/// The loop's frame size. `kiosk::run` renders into `Replay::new`'s 1920x1080 pixmap whatever the
/// scene source's viewport is, so this is the box every damage rect is clamped to.
const CANVAS: [i32; 2] = [1920, 1080];

struct FakeHost {
    t: u64,
    wakes: usize,
    /// (virtual ms, the presented damage rects) — one row per present
    rows: Vec<(u64, Vec<[i32; 4]>)>,
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { CLOCK + self.t as i64 }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        self.wakes += 1;
        // The loader lives on its own thread: give it a moment before the virtual clock moves.
        std::thread::sleep(Duration::from_micros(200));
        self.t = match timeout_ms {
            Some(ms) => self.t.saturating_add(ms.max(1)),
            None => self.t + 1,
        };
        Vec::new()
    }
    fn present(&mut self, _pm: &Pixmap, rects: &[[i32; 4]]) {
        self.rows.push((self.t, rects.to_vec()));
    }
}

fn ev(title: &str, start: i64) -> CalendarEvent {
    CalendarEvent {
        id: format!("id-{title}"),
        title: title.into(),
        desc: String::new(),
        location: String::new(),
        start_ms: start,
        end_ms: Some(start + 30 * 60_000),
        all_day: false,
        uid: format!("uid-{title}"),
        app_owner: "sample-cal".into(),
        cal_name: "Sample".into(),
        cal_color: "#8ab4d4".into(),
        cal_owner: "sample".into(),
        raw: serde_json::Value::Null,
    }
}

/// Synthetic S1 data in the device's configuration. `alerts` seeds `/api/weather`'s alert array
/// (the SAME shape `weather_alerts::active_from_weather` reads, two entries so the bar rotates).
/// No messages: the compliment lane's own rotation is a DIFFERENT timer and is out of scope here
/// (`tests/steady_state.rs` pins it).
fn live_data(z: &Zone, now: i64, show_secs: bool, alerts: bool) -> DashboardData {
    let day = z.start_of_day_ms(now);
    let dates: Vec<String> = (0..14)
        .map(|i| {
            let l = z.local(day + i as i64 * 86_400_000);
            format!("{:04}-{:02}-{:02}", l.year, l.month, l.day)
        })
        .collect();
    let mut d = DashboardData::default();
    // 60-minute refreshes: exactly ONE data arrival in the run, so everything after it is idle.
    d.settings = Settings::from_value(&json!({
        "profile": "lite", "showSeconds": show_secs, "clock24": false,
        "timezone": "America/Chicago", "locale": "en_GB",
        "refreshCalMinutes": 60, "refreshWxMinutes": 60,
    }));
    let alerts_json = if alerts {
        json!([
            { "event": "Severe Thunderstorm Warning", "severity": "severe",
              "areaDesc": "Sample County", "ends": CLOCK + 3_600_000 },
            { "event": "Dense Fog Advisory", "severity": "moderate",
              "areaDesc": "Sample County" }
        ])
    } else {
        json!([])
    };
    d.weather = Weather::from_value(&json!({
        "alerts": alerts_json,
        "current": { "temperature_2m": 66.6, "apparent_temperature": 64.0, "wind_speed_10m": 3.0,
                     "relative_humidity_2m": 40.0, "weather_code": 1, "time": "2026-09-24T12:00" },
        "daily": { "time": dates, "weather_code": [1, 2, 3, 61],
                   "temperature_2m_max": [70.0, 71.0, 72.0, 68.0],
                   "temperature_2m_min": [50.0, 51.0, 52.0, 49.0],
                   "uv_index_max": [2.0, 3.0, 4.0, 5.0] }
    }));
    let mut cache = EventsCache::default();
    cache.version = 3;
    cache.events = vec![ev("Sample Brief", day + 7 * 3_600_000), ev("Sample Standup", day + 9 * 3_600_000)];
    for i in 0..14 {
        cache.events.push(ev(&format!("Sample Slot {i}"), day + (8 + i) * 3_600_000 + 1_800_000));
    }
    d.events = cache;
    d
}

fn vis() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual")
}

/// `true` when `r` sits inside `outer` (a 2 px slack: a damage rect is the item bbox snapped to
/// whole pixels, so it can sit a pixel outside the box it was computed from).
fn within(r: [i32; 4], outer: [i32; 4]) -> bool {
    r[0] >= outer[0] - 2 && r[1] >= outer[1] - 2 && r[2] <= outer[2] + 2 && r[3] <= outer[3] + 2
}

/// Every box an idle frame may legitimately repaint, from the SAME builders the loop uses:
/// `(clock boxes, banner rotation box)`. The clock union covers both builds a run does (the empty
/// startup scene and the live one); the banner box is what `AlertBar::pulse` damages on the 8 s
/// rotation.
///
/// The damage is clamped to the loop's CANVAS, and `kiosk::run` always renders into a 1920x1080
/// pixmap (`Replay::new`): a `vp` of (1024, 600) selects the small-screen LAYOUT (styles table +
/// geometry, hence a different region set and clock/banner boxes), not a smaller canvas.
fn allowed(vp: (u32, u32), canvas: [i32; 2], data: &DashboardData, show_secs: bool, alert_up: bool) -> (Vec<[i32; 4]>, Vec<[i32; 4]>) {
    let ivp = canvas;
    let mut clock: Vec<[i32; 4]> = Vec::new();
    for d in [&DashboardData::default(), data] {
        let mut probe = LiveScene::load(vp, &vis()).expect("probe scene source");
        let (sc, _) = probe.build(d, CLOCK);
        if let Some(c) = regions::Clock::detect_scene(&sc) {
            clock.extend(c.tick_damage(show_secs, ivp));
        }
    }
    let mut rot: Vec<[i32; 4]> = Vec::new();
    if alert_up {
        let mut probe = LiveScene::load(vp, &vis()).expect("probe scene source");
        let (mut sc, _) = probe.build(data, CLOCK);
        let table = probe.styles().expect("style table");
        let z = Zone::load_named("America/Chicago");
        let list = dashgo_kiosk::data::weather_alerts::gated_active(&data.settings.raw, &data.weather.raw, CLOCK);
        assert_eq!(list.len(), 2, "the probe reads the same two alerts the loop is given");
        let mut bar = AlertBar::with_alerts(list);
        alertbar::mount_in(&mut bar, &mut sc, Some(table), CLOCK, &z, &mut Replay::new(load_faces(&fonts_dir())));
        let mut r = Replay::new(load_faces(&fonts_dir()));
        let _ = bar.pulse(0, CLOCK, &z, Some(table), &mut sc, &mut r); // arm only
        match bar.pulse(alertbar::ROTATE_MS, CLOCK + alertbar::ROTATE_MS as i64, &z, Some(table), &mut sc, &mut r) {
            Pulse::Damage(rc) => rot.extend(regions::rect_damage(rc, ivp)),
            other => panic!("the 8 s tick must damage the banner, got {:?}", matches!(other, Pulse::Idle)),
        }
    }
    (clock, rot)
}

/// One 60 s silent run at `vp`: NOTHING may present except the clock boxes and the banner
/// rotation.
fn idle_run(vp: (u32, u32), show_secs: bool, alerts: bool) {
    let z = Zone::load_named("America/Chicago");
    let mut src = LiveScene::load(vp, &vis()).expect("live scene source");
    let (z2, show2) = (z.clone(), show_secs);
    let loader: Loader = Arc::new(move || live_data(&z2, CLOCK, show2, alerts));
    let probe = live_data(&z, CLOCK, show_secs, alerts);
    let (clock, rot) = allowed(vp, CANVAS, &probe, show_secs, alerts);
    let tag = format!("{}x{} secs={show_secs} alerts={alerts}", vp.0, vp.1);

    let mut h = FakeHost { t: 0, wakes: 0, rows: Vec::new() };
    let opts = RunOpts { port: None, seconds: Some(60_000), scene: None, png: None, messages: None };
    run_with_alerts(&mut h, &opts, &mut src, Some(loader), Vec::new());

    // The data arrival (one fetch, 60-minute interval) mounts the bar / grows the region set: it is
    // a real change, so the window opens after it. Everything past 2.5 s is pure idle.
    let window: Vec<&(u64, Vec<[i32; 4]>)> = h.rows.iter().filter(|(t, _)| (2_500..60_000).contains(t)).collect();
    // Non-vacuity: the beacon really did wake the loop ~12 times and the clock ticks ran.
    assert!(h.wakes >= 12, "{tag}: the run must wake on the beacon, saw {} wakes", h.wakes);
    let rogue: Vec<(u64, [i32; 4])> = window
        .iter()
        .flat_map(|(t, rects)| rects.iter().map(move |r| (*t, *r)))
        .filter(|(_, r)| !clock.iter().chain(rot.iter()).any(|a| within(*r, *a)))
        .map(|(t, r)| (t, r))
        .collect();
    println!("IDLEWAKE {tag}: presents={} clock_boxes={:?} rot_boxes={:?} rogue={:?}",
        window.len(), clock, rot, &rogue[..rogue.len().min(6)]);
    assert!(rogue.is_empty(),
        "{tag}: an idle wake repainted {} rect(s) outside the clock and the banner rotation: {:?}",
        rogue.len(), &rogue[..rogue.len().min(6)]);

    if !alerts {
        // With no alert up there is nothing on a timer but the clock: 0 presents in 57 s of
        // silence with the seconds hidden, one per second with them shown.
        if !show_secs {
            assert!(window.is_empty(), "{tag}: {} present(s) with nothing due: {:?}", window.len(),
                window.iter().map(|(t, r)| (*t, r.clone())).take(4).collect::<Vec<_>>());
        } else {
            assert!(window.len() >= 55, "{tag}: the clock must tick every second, saw {} presents", window.len());
            for (t, _) in &window {
                assert_eq!(t % 1_000, 0, "{tag}: a present landed off the second boundary at {t}");
            }
        }
    } else if !show_secs {
        // The bar rotates every 8 s and nothing else: ~7 presents in 57 s, never a burst.
        assert!(window.len() <= 10, "{tag}: {} presents in 57 s of idle (rotations only): {:?}",
            window.len(), window.iter().map(|(t, r)| (*t, r.clone())).take(6).collect::<Vec<_>>());
    }
}

#[test]
fn an_idle_wake_presents_nothing_but_the_clock_and_the_alert_rotation() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    for vp in [(1920, 1080), (1024, 600)] {
        for show_secs in [false, true] {
            for alerts in [false, true] {
                idle_run(vp, show_secs, alerts);
            }
        }
    }
}
