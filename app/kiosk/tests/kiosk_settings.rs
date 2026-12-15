//! S5c: the run loop honours 1.5.26 settings — calendar weeks above/below, `showSeconds` on the
//! clock (text + tick cadence), and the rotating compliment with the A09 fade confined to the
//! lane. Same harness as `kiosk_loop`: a virtual-clock host, the REAL live build and a fake loader.
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache, Settings, Weather};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, LiveScene, Loader, RunOpts, SceneSource, msglane, regions, run};
use dashgo_kiosk::render::Scene;
use dashgo_kiosk::time::tz::Zone;
use serde_json::{Value, json};
use tiny_skia::Pixmap;

struct FakeHost {
    t: u64,
    rects: Vec<[i32; 4]>,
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
        // Let the background fetch thread run: virtual time advances instantly.
        std::thread::sleep(std::time::Duration::from_micros(300));
        if limit != u64::MAX { self.t = limit; }
        Vec::new()
    }

    fn present(&mut self, _pm: &Pixmap, rects: &[[i32; 4]]) {
        self.presented += 1;
        self.rects.extend_from_slice(rects);
    }
}

fn live() -> Option<LiveScene> {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return None;
    }
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual");
    Some(LiveScene::load((1920, 1080), &fixtures).expect("live scene source"))
}

fn ev(title: &str, start: i64) -> CalendarEvent {
    CalendarEvent {
        id: format!("id-{title}"),
        title: title.into(),
        desc: String::new(),
        location: String::new(),
        start_ms: start,
        end_ms: Some(start + 1_800_000),
        all_day: false,
        uid: format!("uid-{title}"),
        app_owner: "test-cal".into(),
        cal_name: "Test".into(),
        cal_color: "#8ab4d4".into(),
        cal_owner: "test".into(),
        raw: Value::Null,
    }
}

/// Synthetic S1 data (never a real data root): weather + events + the message feed, with the
/// settings JSON the test varies.
fn data_for(z: &Zone, now: i64, settings: Value, msgs: bool) -> DashboardData {
    let day = z.start_of_day_ms(now);
    let h = 3_600_000;
    let dates: Vec<String> = (0..14).map(|i| {
        let l = z.local(day + i as i64 * 86_400_000);
        format!("{:04}-{:02}-{:02}", l.year, l.month, l.day)
    }).collect();
    let mut d = DashboardData::default();
    d.settings = Settings::from_value(&settings);
    d.weather = Weather::from_value(&json!({
        "current": { "temperature_2m": 66.6, "apparent_temperature": 64.0, "wind_speed_10m": 3.0,
                     "relative_humidity_2m": 40.0, "weather_code": 1 },
        "daily": { "time": dates, "weather_code": [1, 2, 3],
                   "temperature_2m_max": [70.0, 71.0, 72.0], "temperature_2m_min": [50.0, 51.0, 52.0],
                   "uv_index_max": [2.0, 3.0, 4.0] }
    }));
    let mut cache = EventsCache::default();
    cache.version = 11;
    cache.events = vec![ev("Morning Brief", day + 7 * h), ev("Bin Day", day)];
    d.events = cache;
    if msgs {
        // G6b: the pool comes from the payload doc (`assembleCompList` keeps `origin:
        // "custom"` entries only), not the legacy flat text list.
        let texts = [
            "Small steps, taken daily, become the road you travel.",
            "The kitchen table is where the week gets planned.",
            "A tidy desk is a rumour, but a tidy inbox is a decision.",
        ];
        d.messages.raw_compliments = json!({
            "total": texts.len(),
            "messages": texts.iter().map(|t| json!({ "text": t, "origin": "custom" })).collect::<Vec<_>>(),
        });
        // the loader fills the flat list alongside the doc (data/model.rs); keep both
        d.messages.compliment_texts = texts.iter().map(|t| t.to_string()).collect();
    }
    d
}

fn settings(extra: Value) -> Value {
    let mut v = json!({ "timezone": "America/Chicago", "clock24": true, "profile": "balanced",
                        "complimentSeconds": 3, "complimentFadeMs": 300 });
    if let (Some(a), Some(b)) = (v.as_object_mut(), extra.as_object()) {
        for (k, x) in b { a.insert(k.clone(), x.clone()); }
    }
    v
}

/// Week rows in the built calendar: the `div.weekrow#id[ri]` boxes whose owner path ends at
/// the row (a cell's owner carries the same prefix plus its own segments).
fn week_rows(sc: &Scene) -> usize {
    let mut owners: Vec<String> = sc.items.iter()
        .filter_map(|i| i.owner.clone())
        .filter(|o| o.contains("#calscroll"))
        .filter(|o| o.rfind("div.weekrow").is_some_and(|i| !o[i..].contains('>')))
        .collect();
    owners.sort();
    owners.dedup();
    owners.len()
}

#[test]
fn weeks_setting_changes_the_number_of_week_rows() {
    let Some(mut src) = live() else { return };
    let z = Zone::load_named("America/Chicago");
    let now = 1_790_000_000_000i64;
    // weeksAbove/weeksBelow are the 1.5.26 keys (config-defaults.js:27-28): above + 1 + below rows.
    let small = data_for(&z, now, settings(json!({ "weeksAbove": 0, "weeksBelow": 2 })), false);
    let big = data_for(&z, now, settings(json!({ "weeksAbove": 2, "weeksBelow": 4 })), false);
    let (s1, _) = src.build(&small, now);
    let (s2, _) = src.build(&big, now);
    let (n1, n2) = (week_rows(&s1), week_rows(&s2));
    eprintln!("week rows: {n1} vs {n2}");
    assert_eq!(n1, 3, "weeksAbove 0 + current + weeksBelow 2 = 3 week rows");
    assert_eq!(n2, 7, "weeksAbove 2 + current + weeksBelow 4 = 7 week rows");
    // The clamps (control-navigation.js:26-27) hold a hostile setting to 0..=6 / 2..=16.
    let s = Settings::from_value(&json!({ "weeksAbove": 99, "weeksBelow": 99 }));
    assert_eq!(s.calendar_weeks(), (6, 16));
}

#[test]
fn show_seconds_changes_the_clock_text_and_the_tick_cadence() {
    let z = Zone::load_named("America/Chicago");
    let t = 1_790_000_007_000i64; // a whole second
    let (hm, ss, ap) = regions::clock_runs(&z, t, true, true);
    assert_eq!(hm.len(), 5, "HH:MM without the suffix: {hm}");
    assert_eq!(ss.len(), 2, "the seconds run is a 2-digit sup (clock.js:43)");
    assert_eq!(ap, "", "24 h: the .ap run is empty (clock.js:43-49)");
    let (hm_off, ss_off, ap_off) = regions::clock_runs(&z, t, true, false);
    assert_eq!((hm_off.as_str(), ss_off.as_str(), ap_off.as_str()), (hm.as_str(), "", ""), "off: the seconds run is empty");
    let (hm12, ss12, ap12) = regions::clock_runs(&z, t, false, true);
    assert!(hm12.len() <= 5 && !hm12.contains(['A', 'P']), "12 h: the hm run is digits only: {hm12}");
    assert!(ss12.len() == 2 && (ap12 == "AM" || ap12 == "PM"), "12 h: {hm12} + {ss12} + {ap12} — AM/PM is its OWN span.ap run");

    if live().is_none() { return }
    let ticks = |show: bool| -> usize {
        let mut src = live().expect("live");
        let st = settings(json!({ "showSeconds": show }));
        let zc = z.clone();
        let n = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&n);
        let loader: Loader = Arc::new(move || { c.fetch_add(1, Ordering::SeqCst); data_for(&zc, t, st.clone(), false) });
        let mut h = FakeHost { t: 0, rects: vec![], presented: 0 };
        let _ = run(&mut h, &RunOpts { port: Some(1), seconds: Some(10_000), scene: None, png: None, messages: None }, &mut src, Some(loader));
        // one present per clock tick (plus the two full-frame builds), so the cadence shows up here
        h.presented
    };
    let (on, off) = (ticks(true), ticks(false));
    eprintln!("frames over 10 s: showSeconds on={on} off={off}");
    assert!(on >= 10, "showSeconds on ticks every second: {on} frames in 10 s");
    assert!(off <= 3, "showSeconds off ticks once a minute: {off} frames in 10 s");
    assert!(on > off + 6, "the cadence difference is the point: {on} vs {off}");
}

#[test]
fn messages_rotate_at_the_interval_with_the_fade_inside_the_lane() {
    let Some(mut src) = live() else { return };
    let z = Zone::load_named("America/Chicago");
    let t = 1_790_000_000_000i64;
    let d = data_for(&z, t, settings(json!({ "showSeconds": false })), true);
    let (sc, _) = src.build(&d, t);
    let tier = "xl";
    let lane = msglane::Lane::detect_scene(&sc, tier).expect("#comptext items in the built scene");
    let zc = z.clone();
    let loader: Loader = Arc::new(move || data_for(&zc, t, settings(json!({ "showSeconds": false })), true));
    let mut h = FakeHost { t: 0, rects: vec![], presented: 0 };
    let sum = run(&mut h, &RunOpts { port: Some(1), seconds: Some(10_000), scene: None, png: None, messages: None }, &mut src, Some(loader));

    eprintln!("swaps={} frames={} rects={}", sum.msg_swaps, sum.frames, h.rects.len());
    assert!(sum.msg_swaps >= 1, "a rotation inside the 10 s run: {}", sum.msg_swaps);
    assert!(sum.frames > sum.clock_ticks + 2, "fade frames are presented: {} vs {} ticks", sum.frames, sum.clock_ticks);
    // Every damage rect is either the clock column or inside the lane: the fade never leaks.
    let inside = |r: &[i32; 4], b: [f32; 4]| {
        r[0] >= b[0] as i32 && r[1] >= b[1] as i32 && r[2] <= b[2].ceil() as i32 && r[3] <= b[3].ceil() as i32
    };
    let mut lane_hits = 0;
    for r in &h.rects {
        if *r == [0, 0, 1920, 1080] { continue; } // the two full-frame builds
        assert!(inside(r, lane.rect) || r[0] >= 1540, "damage outside the lane/clock: {r:?}");
        if inside(r, lane.rect) { lane_hits += 1; }
    }
    assert!(lane_hits > 0, "fade frames damaged the lane: {:?}", &h.rects[..h.rects.len().min(4)]);
    // The dwell is the 1.5.26 minimum (>=3 s) plus the extra-word steps; a short message stays at it.
    let s = Settings::from_value(&settings(json!({})));
    assert_eq!(msglane::delay_ms("short and sweet", &s), 3_000);
    let long = "word ".repeat(30);
    assert_eq!(msglane::delay_ms(&long, &s), 9_000, "30 words: 3 s + ceil(20/8)*2 s");
}
