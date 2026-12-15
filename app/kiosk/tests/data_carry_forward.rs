//! Soak 2026-12-08 WATCH item: a source that fails ONE refresh (the soak saw ~3-4 % of loads
//! with a single failed source) must not blank its section until the next refresh. The web UI
//! never clears a section on a failed fetch (`loadSettings` skips `applySettings`,
//! `loadEventsCache` returns null and the ICS / last-known path keeps the calendar, `checkTheme`
//! returns on `!probe.ok`); the native loop now carries every failed section forward from the
//! last accepted load. Font-free: the loop case uses a recording `SceneSource`, not the painter.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use dashgo_kiosk::data::load::SOURCES;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache, Settings, Weather};
use dashgo_kiosk::data::{DashboardData, SourceError};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, Loader, RunOpts, SceneSource, run};
use dashgo_kiosk::render::Scene;
use serde_json::{Value, json};
use tiny_skia::Pixmap;

const T0_EPOCH_MS: i64 = 1_781_050_400_000;

fn ev(title: &str, start: i64) -> CalendarEvent {
    CalendarEvent {
        id: format!("id-{title}"), title: title.into(), desc: String::new(), location: String::new(),
        start_ms: start, end_ms: Some(start + 1_800_000), all_day: false, uid: format!("uid-{title}"),
        app_owner: "test-cal".into(), cal_name: "Test".into(), cal_color: "#8ab4d4".into(),
        cal_owner: "test".into(), raw: Value::Null,
    }
}

/// A complete, synthetic load: every source answered.
fn good() -> DashboardData {
    let mut d = DashboardData::default();
    d.theme = "paper".into();
    d.demo = true;
    d.pause_while_open = false;
    d.settings = Settings::from_value(&json!({ "profile": "lite", "clock24": false, "refreshCalMinutes": 1, "refreshWxMinutes": 1 }));
    d.weather = Weather::from_value(&json!({ "current": { "temperature_2m": 66.6, "weather_code": 1 } }));
    let mut cache = EventsCache::default();
    cache.version = 11;
    cache.events = vec![ev("Bin Day", T0_EPOCH_MS), ev("Standup", T0_EPOCH_MS + 3_600_000)];
    d.events = cache;
    d.messages.compliment_texts = vec!["Hello".into()];
    d.messages.compliment_total = 1.0;
    d.messages.cache_items = vec![json!({ "text": "cached" })];
    d.messages.temp_items = vec![json!({ "text": "temp" })];
    d.messages.scheduled_items = vec![json!({ "text": "sched" })];
    d
}

/// The next load: `failing` sources errored, so their sections are at their defaults — exactly
/// what `load_dashboard` returns for a failed fetch.
fn partial(failing: &[&'static str]) -> DashboardData {
    let mut d = DashboardData::default();
    d.theme = "basic".into(); // load_dashboard's own fallback when config.local.js is not read
    for s in failing {
        d.errors.push(SourceError { source: s, detail: "timed out".into() });
    }
    d
}

#[test]
fn every_failed_section_keeps_the_last_accepted_value() {
    let prev = good();
    let mut d = partial(&["config", "settings", "weather", "events", "compliments", "message-cache", "temp-messages", "scheduled-messages"]);
    d.carry_forward(&prev);
    assert_eq!(d.theme, "paper", "a transient config.local.js miss keeps the theme on screen");
    assert!(d.demo && !d.pause_while_open, "demo / pauseWhileOpen ride with the theme");
    assert_eq!(d.settings.profile, "lite", "a failed settings.json keeps the settings, not the defaults");
    assert!(!d.settings.clock24);
    assert!(d.weather.current.is_some(), "a failed weather fetch keeps the last forecast");
    assert_eq!(d.events.events.len(), 2, "a failed events cache keeps the calendar");
    assert_eq!(d.messages.compliment_texts, vec!["Hello".to_string()]);
    assert_eq!(d.messages.cache_items.len(), 1);
    assert_eq!(d.messages.temp_items.len(), 1);
    assert_eq!(d.messages.scheduled_items.len(), 1);
    assert_eq!(d.errors.len(), 8, "the errors stay, so staleness still sees the miss");
}

#[test]
fn a_successful_source_is_never_overwritten_by_the_previous_load() {
    let prev = good();
    let mut d = partial(&["weather"]);
    d.settings = Settings::from_value(&json!({ "profile": "balanced" }));
    d.carry_forward(&prev);
    assert_eq!(d.settings.profile, "balanced", "settings answered: the NEW value wins");
    assert_eq!(d.events.events.len(), 0, "events answered (empty): an empty calendar is real data");
    assert_eq!(d.theme, "basic", "config answered (404 / no theme): no carry");
    assert!(d.weather.current.is_some(), "only weather failed, only weather carried");
}

#[test]
fn the_first_load_has_nothing_to_carry() {
    let mut d = partial(&["settings", "events", "config"]);
    d.carry_forward(&DashboardData::default());
    assert_eq!(d.theme, "basic", "no previous theme: the loader's own fallback stays");
    assert_eq!(d.settings.profile, Settings::default().profile);
    assert!(d.events.events.is_empty());
}

#[test]
fn the_source_list_names_every_reported_source() {
    // `ok=` in the DATA log line is SOURCES.len() - errors (it was a stale literal 9 for 13 sources).
    assert_eq!(SOURCES.len(), 14);
    for s in ["config", "settings", "weather", "aqi", "calendars", "events", "compliments", "message-cache",
              "temp-messages", "scheduled-messages", "family-board", "todo-dock", "health", "birthdays"] {
        assert!(SOURCES.contains(&s), "{s} missing from SOURCES");
    }
}

// ---- the live loop: the carry happens on the real adoption path ----

struct FakeHost { t: u64 }

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { T0_EPOCH_MS + self.t as i64 }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        // Let the background fetch thread finish before virtual time jumps.
        std::thread::sleep(std::time::Duration::from_micros(300));
        if let Some(ms) = timeout_ms { self.t = self.t.saturating_add(ms); }
        Vec::new()
    }
    fn present(&mut self, _pm: &Pixmap, _rects: &[[i32; 4]]) {}
}

/// Records what each build was handed; paints nothing.
struct Recorder { seen: Arc<Mutex<Vec<(usize, String, String)>>> }

impl SceneSource for Recorder {
    fn build(&mut self, data: &DashboardData, _epoch_ms: i64) -> (Scene, f64) {
        self.seen.lock().unwrap().push((data.events.events.len(), data.settings.profile.clone(), data.theme.clone()));
        (Scene::from_json(&json!({ "bodyBg": "rgb(10,10,13)", "items": [] })), 0.0)
    }
}

#[test]
fn a_refresh_with_failed_sources_repaints_the_previous_sections() {
    let calls = Arc::new(AtomicUsize::new(0));
    let c = Arc::clone(&calls);
    // load 1: everything answers; every later load: events + settings + config time out while
    // weather answers — so the load is `usable` and the OLD code adopted it wholesale (a partial
    // load with nothing usable was already kept, which would make this case vacuous).
    let loader: Loader = Arc::new(move || {
        if c.fetch_add(1, Ordering::SeqCst) == 0 { return good(); }
        let mut p = partial(&["events", "settings", "config"]);
        p.weather = Weather::from_value(&json!({ "current": { "temperature_2m": 70.0, "weather_code": 2 } }));
        p
    });
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut src = Recorder { seen: Arc::clone(&seen) };
    let mut h = FakeHost { t: 0 };
    // refreshCalMinutes = 1: the second fetch is due 60 s after the first is adopted.
    let opts = RunOpts { port: Some(1), seconds: Some(150_000), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut src, Some(loader));

    assert!(sum.data_loads >= 2, "a good load then at least one partial load: {}", sum.data_loads);
    let seen = seen.lock().unwrap();
    let builds_with_data: Vec<_> = seen.iter().filter(|(_, _, theme)| !theme.is_empty()).collect();
    assert!(builds_with_data.len() >= 2, "a build per adopted load: {seen:?}");
    let last = builds_with_data.last().unwrap();
    assert_eq!(last.0, 2, "the partial load kept the calendar's events: {seen:?}");
    assert_eq!(last.1, "lite", "the partial load kept the settings: {seen:?}");
    assert_eq!(last.2, "paper", "the partial load kept the theme: {seen:?}");
}
