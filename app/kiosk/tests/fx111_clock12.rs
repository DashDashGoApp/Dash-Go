//! FX111 — `clock24: false` reaches every event time the native display paints, a tap still finds its
//! event, and a settings write is picked up without a restart. All through `LiveScene`/`run`.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use dashgo_kiosk::data::model::{CalendarEvent, EventsCache, Settings, Weather};
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions::Date;
use dashgo_kiosk::kiosk::overlay::{compose_over, OverlaySlot};
use dashgo_kiosk::kiosk::{daypop, evtap, run, settings_watch, wxpop, Host, LiveScene, Loader, RunOpts, SceneSource};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::evuid::uid_of;
use dashgo_kiosk::time::tz::Zone;
use serde_json::{json, Value};
use tiny_skia::Pixmap;

const H: i64 = 3_600_000;
const VP: (f64, f64) = (1920.0, 1080.0);

fn zone() -> Zone { Zone::load_named("America/Chicago") }
fn now() -> i64 { zone().utc_from_local_pick(2026, 11, 19, 12, 0, 0, false) }
fn fonts() -> String { std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory") }
fn live() -> LiveScene {
    fonts();
    LiveScene::load((1920, 1080), &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual")).expect("live scene source")
}

fn ev(title: &str, start: i64, end: i64) -> CalendarEvent {
    CalendarEvent {
        id: title.into(), title: title.into(), desc: String::new(), location: String::new(), start_ms: start, end_ms: Some(end),
        all_day: false, uid: format!("uid-{title}"), app_owner: String::new(), cal_name: "Test".into(), cal_color: "#8ab4d4".into(),
        cal_owner: "test".into(), raw: Value::Null,
    }
}

/// Midnight, morning, noon, the widest 12-hour string (`10:30 PM`), and a bar across two days.
fn data(settings: Value) -> DashboardData {
    let day = zone().start_of_day_ms(now());
    let mut d = DashboardData::default();
    d.settings = Settings::from_value(&settings);
    d.events = EventsCache::default();
    d.events.version = 11;
    d.events.events = vec![
        ev("Early", day + H / 2, day + H),
        ev("School", day + 6 * H + H / 2, day + 7 * H),
        ev("Lunch", day + 12 * H, day + 13 * H),
        ev("Late", day + 22 * H + H / 2, day + 23 * H),
        ev("Trip", day + 24 * H + 9 * H, day + 72 * H + 19 * H),
    ];
    d.weather = Weather::from_value(&json!({
        "daily": { "time": ["2026-11-19"], "weather_code": [1], "temperature_2m_max": [70.0], "temperature_2m_min": [50.0],
                   "sunrise": ["2026-11-19T06:51"], "sunset": ["2026-11-19T16:33"] },
        "hourly": { "time": ["2026-11-19T00:00", "2026-11-19T13:00"], "weather_code": [1, 1], "temperature_2m": [50.0, 60.0],
                    "precipitation_probability": [0, 10] }
    }));
    d
}
fn settings(c24: bool) -> Value {
    json!({ "timezone": "America/Chicago", "clock24": c24, "profile": "balanced", "weeksAbove": 0, "weeksBelow": 2, "rowHeight": 240, "showSeconds": false })
}

fn texts(sc: &Scene) -> Vec<(String, String, [f32; 4])> {
    dashgo_kiosk::scene_build::text_run_boxes(sc).into_iter().map(|(o, t, [x, y, w, h])| (o, t, [x, y, x + w, y + h])).collect()
}
/// Every painted `H:MM`, with whatever follows it.
fn times(sc: &[(String, String, [f32; 4])], within: &str) -> Vec<String> {
    let mut v: Vec<String> = sc.iter().filter(|(o, _, _)| o.contains(within)).map(|(_, t, _)| t.clone())
        .filter(|t| t.as_bytes().windows(3).any(|w| w[0].is_ascii_digit() && w[1] == b':' && w[2].is_ascii_digit())).collect();
    v.sort();
    v
}

#[test]
fn cells_bars_and_agenda_follow_the_clock_setting() {
    let mut src = live();
    let (h24, _) = src.build(&data(settings(true)), now());
    let (h12, _) = src.build(&data(settings(false)), now());
    let (a, b) = (texts(&h24), texts(&h12));
    let cal24 = times(&a, "#calscroll");
    assert!(cal24.iter().any(|t| t == "06:30") && cal24.iter().any(|t| t == "22:30") && cal24.iter().any(|t| t == "19:00"), "{cal24:?}");
    for (where_, wants) in [("#calscroll", vec!["12:30 AM", "6:30 AM", "12:00 PM", "10:30 PM", "9:00 AM", "7:00 PM"]), ("#agendalist", vec!["12:30 AM", "6:30 AM", "7:00 AM", "10:30 PM"])] {
        let got = times(&b, where_);
        assert_eq!(got.len(), times(&a, where_).len(), "{where_}: a time run was lost: {got:?}");
        assert!(got.iter().all(|t| t.ends_with(" AM") || t.ends_with(" PM")), "{where_}: a 24-hour time is left: {got:?}");
        for w in wants { assert!(got.iter().any(|t| t == w), "{where_}: no {w} in {got:?}"); }
    }
}

/// `H:MM`, alone or with its AM/PM: the runs this file is about.
fn is_time(t: &str) -> bool {
    t.trim_end_matches(" AM").trim_end_matches(" PM").split_once(':').is_some_and(|(h, m)| m.len() == 2 && (h.to_owned() + m).bytes().all(|b| b.is_ascii_digit()))
}

/// The wider text must not run into the title beside it or out of its clip.
#[test]
fn twelve_hour_times_fit() {
    let mut src = live();
    for (c24, size) in [(true, 0.0), (false, -1.0), (false, 0.0), (false, 1.0)] {
        let mut s = settings(c24);
        s["calendarTextSize"] = json!(size);
        let (sc, _) = src.build(&data(s), now());
        let clips = dashgo_kiosk::scene_build::item_clips(&sc);
        let t = texts(&sc);
        let mut seen = 0;
        for (o, txt, r) in t.iter().filter(|(o, x, _)| (o.contains("#calscroll") || o.contains("#agendalist")) && is_time(x)) {
            seen += 1;
            let clip = clips.iter().find(|(k, _, _)| k == o).expect("the run's clip").1;
            assert!(r[0] >= clip[0] - 0.5 && r[2] <= clip[2] + 0.5, "size {size}: {txt} {r:?} leaves its clip {clip:?}");
            for (o2, other, q) in t.iter().filter(|(k, _, _)| k != o && (k.contains("#calscroll") || k.contains("#agendalist"))) {
                let (w, h) = (r[2].min(q[2]) - r[0].max(q[0]), r[3].min(q[3]) - r[1].max(q[1]));
                assert!(w <= 4.0 || h <= 8.0, "size {size}: {txt:?} overlaps {other:?} by {w}x{h}\n{o}\n{o2}");
            }
        }
        assert!(seen >= 10, "clock24={c24} size {size}: only {seen} times painted");
    }
}

/// A timed chip is resolved by its painted time, so a one-sided change makes it dead to taps.
#[test]
fn every_timed_chip_still_opens_its_event() {
    for c24 in [true, false] {
        let (sc, _) = live().build(&data(settings(c24)), now());
        for title in ["Early", "School", "Lunch", "Late", "Trip"] {
            let uid = format!("uid-{title}");
            assert!(texts(&sc).iter().any(|(o, _, _)| o.contains("#calscroll") && uid_of(o).as_deref() == Some(uid.as_str())), "clock24={c24}: {title} cannot be tapped");
        }
    }
}

#[test]
fn popups_follow_the_clock_setting() {
    let mut src = live();
    let mut rp = Replay::new(load_faces(&fonts()));
    let z = zone();
    let d = data(settings(false));
    let (base, _) = src.build(&d, now());
    let table = src.styles().expect("table");
    let day = z.start_of_day_ms(now());
    let mut slot = OverlaySlot::new();
    assert!(daypop::open(&mut slot, &d, &z, Date::new(2026, 11, 19), day, table, &base, VP, &mut rp));
    let popup = |s: &OverlaySlot| -> Vec<String> { texts(&compose_over(&base, s)).into_iter().filter(|(o, _, _)| o.contains("#pop")).map(|(_, t, _)| t).collect() };
    let all = popup(&slot);
    assert!(all.iter().any(|t| t.contains("12:00 PM \u{2013} 1:00 PM")) && all.iter().any(|t| t.ends_with("6:30 AM")), "cards: {all:?}");
    assert!(all.iter().any(|t| t == "Noon"), "hour rail: {all:?}");
    assert!(!all.iter().any(|t| t.contains("06:30") || t.contains("22:30") || t == "07:00"), "24-hour text left: {all:?}");

    let mut slot = OverlaySlot::new();
    assert!(evtap::open(&mut slot, &d, "uid-Trip", &z, Some(table), &base, &mut rp));
    let all = popup(&slot);
    assert!(all.iter().any(|t| t.contains("9:00 AM")) && all.iter().any(|t| t.contains("7:00 PM")), "event popup: {all:?}");

    let w = wxpop::facts(&d, 0, &z).expect("weather day");
    assert_eq!((w.sunrise.as_str(), w.sunset.as_str()), ("6:51 AM", "4:33 PM"));
    assert_eq!(w.hours.iter().map(|h| h.time.as_str()).collect::<Vec<_>>(), ["12 AM", "1 PM"]);
}

/// The reported write, applied by a sectionwise refresh, must equal a display started with it.
#[test]
fn a_refresh_applies_the_whole_settings_write() {
    let old = json!({ "timezone": "America/Chicago", "clock24": true, "profile": "balanced", "weeksAbove": 0, "weeksBelow": 2, "showSeconds": false });
    let mut new = settings(false);
    new["calendarTextSize"] = json!(-1);
    let mut warm = live();
    warm.build(&data(old.clone()), now());
    warm.refresh(&data(old), now()).expect("first refresh");
    let got = texts(&warm.refresh(&data(new.clone()), now()).expect("refresh").scene);
    let want = texts(&live().refresh(&data(new), now()).expect("cold").scene);
    assert_eq!(got.len(), want.len());
    for (g, w) in got.iter().zip(&want) { assert_eq!(g, w); }
}

struct FakeHost { t: u64, write_at: u64, file: std::path::PathBuf, live: Arc<Mutex<Value>> }
impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { now() + self.t as i64 }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        std::thread::sleep(std::time::Duration::from_micros(300));
        let before = self.t;
        self.t += timeout_ms.unwrap_or(1_000);
        if before < self.write_at && self.t >= self.write_at {
            *self.live.lock().unwrap() = settings(false);
            std::fs::write(&self.file, settings(false).to_string()).unwrap();
        }
        Vec::new()
    }
    fn present(&mut self, _pm: &Pixmap, _rects: &[[i32; 4]]) {}
}

/// `POST /api/settings` from elsewhere: one extra load, within a clock tick, never a poll storm.
#[test]
fn a_settings_write_is_loaded_without_a_restart() {
    let file = std::env::temp_dir().join(format!("fx111-settings-{}.json", std::process::id()));
    let loads = |write_at: u64| -> usize {
        std::fs::write(&file, settings(true).to_string()).unwrap();
        settings_watch::use_path(file.clone());
        let live_settings = Arc::new(Mutex::new(settings(true)));
        let (n, s) = (Arc::new(AtomicUsize::new(0)), live_settings.clone());
        let c = n.clone();
        let loader: Loader = Arc::new(move || { c.fetch_add(1, Ordering::SeqCst); data(s.lock().unwrap().clone()) });
        let mut h = FakeHost { t: 0, write_at, file: file.clone(), live: live_settings };
        let _ = run(&mut h, &RunOpts { port: Some(1), seconds: Some(240_000), scene: None, png: None, messages: None }, &mut live(), Some(loader));
        n.load(Ordering::SeqCst)
    };
    let (quiet, written) = (loads(u64::MAX), loads(90_000));
    let _ = std::fs::remove_file(&file);
    assert_eq!((quiet, written), (1, 2), "(no write, one write): the 10-minute refresh is outside this 4-minute run");
}
