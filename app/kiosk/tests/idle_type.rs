//! F3e1 — the typed `IdleType` for `snapBackSeconds` (D41).
//!
//! (a) The JS-exact coercion table for `dashboardScrollReturnDelay()`
//!     (`settings-idle-scroll.js:28-31`, default `config-defaults.js:37`), asserted through
//!     `IdleType::from_raw` / `IdleType::from_settings` and their `IdleReturn::delay_ms` mirror;
//! (b) the live-loop proof that the typed value reaches the lane: a settings payload with
//!     `snapBackSeconds: 2` returns home ~2 s after the last movement, and a junk payload must
//!     NOT return before 35 s. The harness is the minimal FakeHost/run pattern of
//!     `scroll_idle_live.rs` (fake clock, present timeline as the pixel-level fact).
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::idletype::IdleType;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache, Settings, Weather};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions;
use dashgo_kiosk::kiosk::idle_return::IdleReturn;
use dashgo_kiosk::kiosk::{Host, LiveScene, RunOpts, SceneSource, regions, run};
use serde_json::{Value, json};
use tiny_skia::Pixmap;

// ---------------------------------------------------------------------------
// (a) the coercion table: Number.isFinite(Number(s)) && Number(s) > 0 ? s : 35,
//     then Math.max(1, …) * 1000  (settings-idle-scroll.js:29-30)
// ---------------------------------------------------------------------------

fn delay(v: Value) -> f64 {
    IdleType::from_raw(&json!({ "snapBackSeconds": v })).return_delay_ms
}

#[test]
fn coercion_table_is_js_exact() {
    // The shipped default and everything the `:35` branch catches (config-defaults.js:37).
    assert_eq!(IdleType::from_raw(&json!({})).return_delay_ms, 35_000.0, "missing key");
    assert_eq!(IdleType::from_raw(&json!(null)).return_delay_ms, 35_000.0, "no settings payload");
    assert_eq!(delay(json!(null)), 35_000.0, "explicit null");
    assert_eq!(delay(json!("banana")), 35_000.0, "NaN junk");
    assert_eq!(delay(json!("")), 35_000.0, "an empty string is no value");
    // FX75 (Q20): an explicit 0 is SNAP-BACK OFF, not the 35 s default.
    assert_eq!(delay(json!(0)), 0.0, "0 = off");
    assert_eq!(delay(json!("0")), 0.0, "the string \"0\" is the same setting");
    assert_eq!(delay(json!(-4)), 35_000.0, "a negative is invalid -> 35");
    assert_eq!(delay(json!(-0.5)), 35_000.0, "even a small negative");
    assert_eq!(delay(json!([35])), 35_000.0, "an array is not a number here");
    assert_eq!(delay(json!({"s": 2})), 35_000.0, "an object is not a number here");
    // JS `+\"Infinity\"`/Rust parse give a non-finite f64 — isFinite rejects it (:29).
    assert_eq!(delay(json!("Infinity")), 35_000.0, "not finite -> 35");
    assert_eq!(delay(json!("infinity")), 35_000.0, "same, lowercase");
    assert_eq!(delay(json!("NaN")), 35_000.0, "the string NaN");
    // Accepted numbers pass through max(1, s) * 1000 (:30).
    assert_eq!(delay(json!(1)), 1_000.0, "1 -> 1000");
    assert_eq!(delay(json!(2.5)), 2_500.0, "2.5 -> 2500");
    assert_eq!(delay(json!(35)), 35_000.0, "the explicit default value");
    assert_eq!(delay(json!(0.5)), 1_000.0, "max(1, 0.5) floors to 1000");
    // Numeric strings coerce through Number() just like the JS line.
    assert_eq!(delay(json!("35")), 35_000.0, "numeric string 35 coerces");
    assert_eq!(delay(json!("2")), 2_000.0, "numeric string 2 coerces");
    assert_eq!(delay(json!(" 9.5 ")), 9_500.0, "padded numeric string");
    // Booleans are not a duration: an invalid setting keeps the default (FX75/Q20 tightened the
    // old `Number(true)=1 s` reading — only numbers and numeric strings count).
    assert_eq!(delay(json!(true)), 35_000.0, "a bool is invalid");
    assert_eq!(delay(json!(false)), 35_000.0, "a bool is invalid");
}

#[test]
fn every_settings_shape_agrees_on_the_delay() {
    for v in [json!(2), json!(0), json!("banana"), json!(true), json!(null)] {
        let raw = json!({ "snapBackSeconds": v });
        let a = IdleType::from_raw(&raw).return_delay_ms;
        let b = IdleType::from_settings(&Settings::from_value(&raw)).return_delay_ms;
        let c = IdleReturn::delay_ms(&raw);
        assert_eq!(b, a, "from_settings agrees with from_raw for {v}");
        assert_eq!(c, a, "the delay_ms mirror agrees for {v}");
    }
    // An empty Settings section (the boot payload) is the default.
    assert_eq!(IdleType::from_settings(&DashboardData::default().settings).return_delay_ms, 35_000.0);
}

/// `pump` feeds `IdleCtl.cfg_seconds` as `return_delay_ms / 1000` and `IdleCtl::arm` recomputes
/// `return_delay_ms(cfg_seconds)` (`scroll_idle.rs:125`). That hop must reproduce the SAME f64
/// delay, or the absolute arm deadline could differ by an ulp and shift a return one frame.
/// Swept exhaustively over the delay's realistic image (whole and half seconds to a day).
#[test]
fn cfg_seconds_handoff_is_bit_exact() {
    use dashgo_kiosk::layout::scroll_policy::return_delay_ms;
    let mut s = 1.0f64;
    while s <= 86_400.0 {
        let d = return_delay_ms(s);
        assert_eq!(return_delay_ms(d / 1000.0), d, "seconds {s}: delay {d} ms round-trips");
        assert_eq!(IdleType::from_raw(&json!({ "snapBackSeconds": s })).return_delay_ms, d);
        s += 0.5;
    }
    for big in [1e5f64, 1e9, 1e12] {
        let d = return_delay_ms(big);
        assert_eq!(return_delay_ms(d / 1000.0), d, "huge delay {d} still round-trips");
    }
}

// ---------------------------------------------------------------------------
// (b) the live loop: the typed value drives the real arm/fire timing
// ---------------------------------------------------------------------------

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    /// (t, rects) of every present — the same pixel-level fact `scroll_idle_live.rs` uses.
    presents: Vec<(u64, Vec<[i32; 4]>)>,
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
    fn present(&mut self, _pm: &Pixmap, rects: &[[i32; 4]]) {
        self.presents.push((self.t, rects.to_vec()));
    }
}

/// Thu 2026-09-24 09:00 local — the same grid fixture as `scroll_idle_live.rs` (weeksAbove puts
/// the current week off row 0, so the calendar's home offset is > 8 px and it can be away).
const NOW: i64 = 1_790_236_800_000;
/// The end of the scripted drag: the arm instant (`set_suspended(false)` → `reconcile` → `arm`).
const RELEASE: u64 = 850;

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

fn live_data(z: &dashgo_kiosk::time::tz::Zone, now: i64, settings: &Value) -> DashboardData {
    let day = z.start_of_day_ms(now);
    let h = 3_600_000;
    let dates: Vec<String> = (0..14).map(|i| {
        let l = z.local(day + i as i64 * 86_400_000);
        format!("{:04}-{:02}-{:02}", l.year, l.month, l.day)
    }).collect();
    let mut d = DashboardData::default();
    d.settings.raw = settings.clone();
    d.weather = Weather::from_value(&json!({
        "current": { "temperature_2m": 66.6, "apparent_temperature": 64.0, "wind_speed_10m": 3.0,
                     "relative_humidity_2m": 40.0, "weather_code": 1 },
        "daily": { "time": dates, "weather_code": [1, 2, 3],
                   "temperature_2m_max": [70.0, 71.0, 72.0], "temperature_2m_min": [50.0, 51.0, 52.0],
                   "uv_index_max": [2.0, 3.0, 4.0] }
    }));
    let mut cache = EventsCache::default();
    cache.version = 11;
    cache.events = vec![ev("Morning Brief", day + 7 * h, 45, false), ev("Bin Day", day, 0, true)];
    for i in 0..14 { cache.events.push(ev(&format!("Slot {i}"), day + (8 + i) * h + 30 * 60_000, 30, false)); }
    d.events = cache;
    d
}

fn settings(snap: Value) -> Value {
    json!({ "timezone": "America/Chicago", "clock24": true, "snapBackSeconds": snap })
}

fn ptr(kind: &str, x: f64, y: f64, t: u64) -> InputEvent {
    match kind {
        "down" => InputEvent::PointerDown { button: 1, x, y, t_ms: t },
        "move" => InputEvent::PointerMove { button: 1, x, y, t_ms: t },
        _ => InputEvent::PointerUp { button: 1, x, y, t_ms: t },
    }
}

/// The scripted drag away + release: zero release velocity (the last two samples cancel inside
/// the 150 ms momentum window), net −750 px — away by the 8 px rule, near by the far rule.
fn drag_release() -> Vec<(u64, InputEvent)> {
    vec![
        (500, ptr("down", 300.0, 900.0, 500)),
        (550, ptr("move", 300.0, 650.0, 550)),
        (600, ptr("move", 300.0, 400.0, 600)),
        (640, ptr("move", 300.0, 150.0, 640)),
        (700, ptr("move", 300.0, 400.0, 700)),
        (800, ptr("move", 300.0, 150.0, 800)),
        (RELEASE, ptr("up", 300.0, 150.0, RELEASE)),
    ]
}

fn drive(script: Vec<(u64, InputEvent)>, cfg: &Value, seconds: u64) -> (FakeHost, dashgo_kiosk::kiosk::Summary) {
    use dashgo_kiosk::time::tz::Zone;
    let z = Zone::load_named("America/Chicago");
    let mut src = live().expect("live scene");
    let mut h = FakeHost { t: 0, queue: script, presents: vec![] };
    let opts = RunOpts { port: None, seconds: Some(seconds), scene: None, png: None, messages: None };
    let z2 = z.clone();
    let cfg = cfg.clone();
    let sum = run(&mut h, &opts, &mut src, Some(std::sync::Arc::new(move || live_data(&z2, NOW, &cfg))));
    (h, sum)
}

fn covers(port: [f32; 4], r: &[i32; 4]) -> bool {
    r[0] < port[2] as i32 && r[2] > port[0] as i32 && r[1] < port[3] as i32 && r[3] > port[1] as i32
}
fn movers(h: &FakeHost, port: [f32; 4], a: u64, b: u64) -> Vec<u64> {
    let mut v: Vec<u64> = h.presents.iter().filter(|(t, rs)| *t >= a && *t <= b && rs.iter().any(|r| covers(port, r))).map(|(t, _)| *t).collect();
    v.sort_unstable();
    v
}
fn top(sum: &dashgo_kiosk::kiosk::Summary, name: &str) -> f64 {
    sum.scrolls.iter().find(|(n, _, _)| *n == name).expect("scroll report").1
}

/// The calendar port + home offset, measured from the scene itself (as `scroll_idle_live.rs`).
fn cal_port() -> ([f32; 4], f64) {
    use dashgo_kiosk::time::tz::Zone;
    let mut src = live().expect("live scene");
    let z = Zone::load_named("America/Chicago");
    let (sc, _) = src.build(&live_data(&z, NOW, &settings(json!(2))), NOW);
    let regs = regions::detect_scene(&sc, &[]);
    let port = regs.iter().find(|g| g.name == "calendar").expect("region").rect;
    (port, actions::calendar_home_top(&sc))
}

/// The typed value reaches the lane: `snapBackSeconds: 2` arms at the release pump and the
/// calendar repaints NOTHING until release + 2000 ms, then animates home (deadline :133-134).
#[test]
fn typed_two_second_delay_fires_the_live_lane() {
    let (port, home) = cal_port();
    assert!(home > 8.0, "fixture must not open at row 0 (home {home})");
    let (h, sum) = drive(drag_release(), &settings(json!(2)), 5_000);
    let fire = RELEASE + 2_000;
    let late = movers(&h, port, RELEASE + 50, fire - 1);
    assert!(late.is_empty(), "a 2 s typed delay must not fire early: painted at {late:?} in [{}, {}]", RELEASE + 50, fire - 1);
    let moved = movers(&h, port, fire, fire + 400);
    assert!(!moved.is_empty(), "the 2 s deadline must fire: nothing repainted after {fire}");
    assert!(moved[0] <= fire + 40, "the return started at {}, expected within 2 frames of {fire}", moved[0]);
    assert!((top(&sum, "calendar") - home).abs() <= 1.0, "final calendar top {} != home {}", top(&sum, "calendar"), home);
}

/// A junk payload resolves to 35 s through `IdleType` (not 0 and not a crash): 35 s of fake-clock
/// idle move NOTHING, and by the end of the run the calendar is home (fired at release + 35000).
#[test]
fn junk_payload_waits_the_full_35s_in_the_live_lane() {
    let (port, home) = cal_port();
    let (h, sum) = drive(drag_release(), &settings(json!("banana")), 37_000);
    let late = movers(&h, port, RELEASE + 50, RELEASE + 35_000 - 1);
    assert!(late.is_empty(), "junk must wait the full 35 s: painted at {late:?} before {}", RELEASE + 35_000);
    assert!((top(&sum, "calendar") - home).abs() <= 1.0, "after 35 s the calendar is back home: top {} vs {}", top(&sum, "calendar"), home);
}
