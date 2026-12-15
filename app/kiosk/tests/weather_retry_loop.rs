//! 1.5.26's `loadWeather` retries a failed weather fetch after 15 s × the retry count, capped at
//! 2 min, and resets on success (`weather.js:67-90`). The native loop used to wait a whole weather
//! interval (30 min by default) after a miss. Font-free: a recording `SceneSource` and a virtual
//! clock drive the real `run` loop; the loader counts its calls.
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use dashgo_kiosk::data::model::{EventsCache, Settings};
use dashgo_kiosk::data::{DashboardData, SourceError};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::refresh::weather_retry_ms;
use dashgo_kiosk::kiosk::{Host, Loader, RunOpts, SceneSource, run};
use dashgo_kiosk::render::Scene;
use serde_json::json;
use tiny_skia::Pixmap;

struct FakeHost { t: u64 }

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { 1_781_050_400_000 + self.t as i64 }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        std::thread::sleep(std::time::Duration::from_micros(300));
        // Step at most 1 s so a due fetch is started and picked up close to its deadline.
        if let Some(ms) = timeout_ms { self.t = self.t.saturating_add(ms.min(1_000)); }
        Vec::new()
    }
    fn present(&mut self, _pm: &Pixmap, _rects: &[[i32; 4]]) {}
}

struct Blank;
impl SceneSource for Blank {
    fn build(&mut self, _data: &DashboardData, _epoch_ms: i64) -> (Scene, f64) {
        (Scene::from_json(&json!({ "bodyBg": "rgb(10,10,13)", "items": [] })), 0.0)
    }
}

/// A usable load (settings + events answer) on 30-minute intervals; `weather_ok` decides the rest.
fn load(weather_ok: bool) -> DashboardData {
    let mut d = DashboardData::default();
    d.theme = "basic".into();
    d.settings = Settings::from_value(&json!({ "refreshCalMinutes": 30, "refreshWxMinutes": 30 }));
    let mut ev = EventsCache::default();
    ev.version = 11;
    d.events = ev;
    if !weather_ok {
        d.errors.push(SourceError { source: "weather", detail: "timed out".into() });
    }
    d
}

fn loads_in(ms: u64, script: impl Fn(usize) -> bool + Send + Sync + 'static) -> usize {
    let calls = Arc::new(AtomicUsize::new(0));
    let c = Arc::clone(&calls);
    let loader: Loader = Arc::new(move || load(script(c.fetch_add(1, Ordering::SeqCst))));
    let mut h = FakeHost { t: 0 };
    let opts = RunOpts { port: Some(1), seconds: Some(ms), scene: None, png: None, messages: None };
    let _ = run(&mut h, &opts, &mut Blank, Some(loader));
    calls.load(Ordering::SeqCst)
}

#[test]
fn the_backoff_matches_1526s_weather_retry() {
    let got: Vec<u64> = (1..=10).map(weather_retry_ms).collect();
    assert_eq!(got, vec![15_000, 30_000, 45_000, 60_000, 75_000, 90_000, 105_000, 120_000, 120_000, 120_000]);
    assert_eq!(weather_retry_ms(0), 15_000, "a first failure never waits less than 15 s");
}

#[test]
fn a_failing_weather_source_is_retried_on_the_backoff_not_the_interval() {
    // Loads at ~0, +15 s, +30 s, +45 s, +60 s => ~0 / 15 / 45 / 90 / 150 s: five inside 200 s.
    // The old loop fetched ONCE (the next weather deadline was 30 min away).
    let n = loads_in(200_000, |_| false);
    assert!((4..=6).contains(&n), "expected ~5 retries in 200 s on the 15 s backoff, got {n}");
}

#[test]
fn a_good_weather_load_ends_the_retries() {
    // First load fails, the retry 15 s later succeeds: then nothing until the 30-minute interval.
    let n = loads_in(200_000, |i| i >= 1);
    assert_eq!(n, 2, "one failed load + one successful retry, then the normal 30-minute cadence");
}
