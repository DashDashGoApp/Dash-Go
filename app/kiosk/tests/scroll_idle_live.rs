//! F3d-b — the IDLE auto-return on the LIVE frame loop (fake clock, real paint).
//!
//! The rule under test is 1.5.26 `app/ui/js/settings-idle-scroll.js`, quoted at each assert:
//! * delay `dashboardScrollReturnDelay()` = `max(1, snapBackSeconds>0 ? snapBackSeconds : 35) *
//!   1000` (:28-31);
//! * arm `state.idleTimer = setTimeout(()=>startReturn(false), delay)` (:133-134), re-armed by
//!   every scroll event (:169-176 → `reconcile` :149-157);
//! * cancel `dashboardScrollReturnCancel(state,"idleTimer")` on the input path (:65, :179-181);
//! * `atHome()` tolerance 8 px (calendar, :52 + :227) — an area at home never arms (:132) and is
//!   never returned (:106);
//! * the return is the IDLE branch `startReturn(false)` → `scrollTo({top:home,behavior:"smooth"})`
//!   (:120), i.e. WebKit ≤200 ms ease-in-out, NOT the manual `returnNow()` (:202) path.
//!
//! Everything is asserted through the loop's own outputs: the present timeline (a scroll paints
//! the region rect, so "nothing moved" and "it animated" are pixel-level facts) and the summary's
//! final scroll offsets. The F3d-a button is asserted on gold pixels in its own box: the return
//! must hide it by itself.
use std::sync::Arc;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache, Weather};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions;
use dashgo_kiosk::kiosk::idle_return::IdleReturn;
use dashgo_kiosk::kiosk::{Host, LiveScene, RunOpts, SceneSource, regions, run};
use serde_json::{Value, json};
use tiny_skia::Pixmap;

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    /// (t, rects) of every present
    presents: Vec<(u64, Vec<[i32; 4]>)>,
    /// (t, gold-pixel count inside `probe`) of every present
    gold: Vec<(u64, u32)>,
    probe: [u32; 4],
    /// FX49: when the loader's one answer may arrive (see `Hold`).
    hold: Arc<Hold>,
}

/// FX49 — the loader's answer is NOT ordered against this fake clock.
///
/// `wait_input` advances a whole deadline (100-1000 ms of VIRTUAL time) per 300 us of real time,
/// so a worker thread that loses the scheduler race pins its snapshot arbitrarily far up the
/// timeline. Every window in this file is arithmetic over virtual time, so the snapshot's landing
/// frame has to be a fact of the script, not of the machine: the host holds the clock at `at`
/// (0 = the first wake: the dashboard is settled before any input) until the answer exists.
struct Hold {
    at: u64,
    release: std::sync::atomic::AtomicBool,
    answered: std::sync::atomic::AtomicBool,
}

impl Hold {
    fn new(at: u64) -> Arc<Hold> {
        Arc::new(Hold { at, release: std::sync::atomic::AtomicBool::new(false), answered: std::sync::atomic::AtomicBool::new(false) })
    }
    /// Called with the deadline the loop is about to wait for: once that wake reaches `at`, let the
    /// loader answer and do not step past it until it has (bounded, so a broken loader fails the
    /// test instead of hanging it).
    fn settle(&self, limit: u64) {
        use std::sync::atomic::Ordering;
        if self.answered.load(Ordering::Acquire) || limit < self.at { return; }
        self.release.store(true, Ordering::Release);
        let wall = std::time::Instant::now();
        while !self.answered.load(Ordering::Acquire) {
            if wall.elapsed() > std::time::Duration::from_secs(20) { panic!("the loader never answered"); }
            std::thread::sleep(std::time::Duration::from_micros(200));
        }
    }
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
        self.hold.settle(limit); // FX49: no virtual time passes a snapshot that has not answered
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

/// Thu 2026-09-24 09:00 local — the grid's `weeksAbove` puts the current week on row 2, so the
/// home offset is a nonzero row distance (`snapback_button.rs` proves the same fixture fact).
const NOW: i64 = 1_790_236_800_000;
/// The delay these tests script: `snapBackSeconds: 5` → 5000 ms (:28-31).
const DELAY: u64 = 5_000;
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
    cache.events = vec![
        ev("Morning Brief", day + 7 * h, 45, false),
        ev("Bin Day", day, 0, true),
        ev("Tomorrow Standup", day + 24 * h + 9 * h, 30, false),
    ];
    for i in 0..14 { cache.events.push(ev(&format!("Slot {i}"), day + (8 + i) * h + 30 * 60_000, 30, false)); }
    d.events = cache;
    d
}

fn settings(snap: Value) -> Value {
    json!({ "timezone": "America/Chicago", "clock24": true, "snapBackSeconds": snap })
}

/// The button items' union rect (the gold probe), same rule as `snapback_button.rs`.
fn btn_rect(sc: &dashgo_kiosk::render::Scene) -> [f64; 4] {
    let b: Vec<_> = sc.items.iter().map(|it| it.as_ref())
        .filter(|it| it.owner.as_deref().is_some_and(|o| o.contains("button.show#snapback"))).collect();
    assert!(!b.is_empty(), "the built scene must carry the pinned snapback button");
    let mut r = [b[0].bbox[0] as f64, b[0].bbox[1] as f64, b[0].bbox[2] as f64, b[0].bbox[3] as f64];
    for it in &b { r = [r[0].min(it.bbox[0] as f64), r[1].min(it.bbox[1] as f64), r[2].max(it.bbox[2] as f64), r[3].max(it.bbox[3] as f64)]; }
    r
}

/// The scripted drag away, NOT released (the caller adds the `up`, or holds the finger). The
/// release velocity is ZERO: the last two samples (700 +250, 800 −250) are the only ones inside
/// the 150 ms momentum window, so `compute_velocity` sums to 0 and no fling starts. Net travel
/// −750 px → the calendar ends 750 px BELOW home (away by the 8 px rule, near by the
/// `cullVh * 1.5` far rule → the smooth branch of :120).
fn drag_away() -> Vec<(u64, InputEvent)> {
    vec![
        (500, ptr("down", 300.0, 900.0, 500)),
        (550, ptr("move", 300.0, 650.0, 550)),
        (600, ptr("move", 300.0, 400.0, 600)),
        (640, ptr("move", 300.0, 150.0, 640)),
        (700, ptr("move", 300.0, 400.0, 700)),
        (800, ptr("move", 300.0, 150.0, 800)),
    ]
}

fn release(v: Vec<(u64, InputEvent)>) -> Vec<(u64, InputEvent)> {
    let mut v = v;
    v.push((RELEASE, ptr("up", 300.0, 150.0, RELEASE)));
    v
}

fn drive(script: Vec<(u64, InputEvent)>, settings: &Value, seconds: u64, probe: [f64; 4]) -> (FakeHost, dashgo_kiosk::kiosk::Summary) {
    drive_arriving(script, settings, seconds, probe, 0)
}

/// `at` = the virtual instant the loader's snapshot may land (`0` = the first wake, so the
/// dashboard is settled before the script starts; `Hold`).
fn drive_arriving(script: Vec<(u64, InputEvent)>, settings: &Value, seconds: u64, probe: [f64; 4], at: u64) -> (FakeHost, dashgo_kiosk::kiosk::Summary) {
    use dashgo_kiosk::time::tz::Zone;
    let z = Zone::load_named("America/Chicago");
    let mut src = live().expect("live scene");
    let hold = Hold::new(at);
    let mut h = FakeHost { t: 0, queue: script, presents: vec![], gold: vec![], hold: hold.clone(),
        probe: [probe[0].floor() as u32, probe[1].floor() as u32, probe[2].ceil() as u32, probe[3].ceil() as u32] };
    let opts = RunOpts { port: None, seconds: Some(seconds), scene: None, png: None, messages: None };
    let z2 = z.clone();
    let cfg = settings.clone();
    let sum = run(&mut h, &opts, &mut src, Some(std::sync::Arc::new(move || {
        use std::sync::atomic::Ordering;
        let wall = std::time::Instant::now();
        while !hold.release.load(Ordering::Acquire) {
            if wall.elapsed() > std::time::Duration::from_secs(20) { panic!("the test never released the loader"); }
            std::thread::sleep(std::time::Duration::from_micros(200));
        }
        let d = live_data(&z2, NOW, &cfg);
        hold.answered.store(true, Ordering::Release);
        d
    })));
    (h, sum)
}

/// A present whose rects overlap `port` means that region's pixels were repainted: a scroll, a
/// return animation, or the F3d-a flip (the button lives inside the calendar wrap).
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
/// The gold-pixel count of the GLASS at `t`: the newest present at or before it. The loop only ever
/// skips a present when its frame damage is empty (`kiosk::frame`), so with nothing dirty the panel
/// keeps showing the last frame — that frame IS the state at `t`.
///
/// FX91: these samples used to scan a WINDOW (`max` / `all` over the presents inside it), which only
/// worked because the clock tick repainted the digit box every second whether or not it had moved.
/// FX91 damages only the run whose TEXT moved, and this host deliberately PINS the wall clock (a
/// running one crosses a wall-clock minute and takes a burn-in shift step — a full-frame present the
/// hold-still assertions below must not see), so an idle loop now presents nothing between events and
/// the window scan found no sample. Reading the glass at an instant is what those assertions meant.
fn gold_at(h: &FakeHost, t: u64) -> u32 {
    h.gold.iter().rev().find(|(at, _)| *at <= t).unwrap_or_else(|| panic!(
        "no frame presented at or before {t}; presented: {:?}", h.presents.iter().map(|(t, _)| *t).collect::<Vec<_>>())).1
}

/// Geometry every test measures from the scene itself: home target, the two scroll ports, the
/// button box.
struct Geom { home: f64, cal: [f32; 4], agenda: [f32; 4], btn: [f64; 4] }
fn geom() -> Geom {
    use dashgo_kiosk::time::tz::Zone;
    let mut src = live().expect("live scene");
    let z = Zone::load_named("America/Chicago");
    let (sc, _) = src.build(&live_data(&z, NOW, &settings(json!(5))), NOW);
    let regs = regions::detect_scene(&sc, &[]);
    let port = |n: &str| regs.iter().find(|g| g.name == n).expect("region").rect;
    Geom { home: actions::calendar_home_top(&sc), cal: port("calendar"), agenda: port("agenda"), btn: btn_rect(&sc) }
}

/// (a) Away, and the fake clock advances `snapBackSeconds`−1 s: NOTHING moves. One second more:
/// the calendar is back at `calendar_home_top` (±1 px), animated (the JS smooth, not a jump),
/// and the F3d-a button hid itself.
#[test]
fn returns_home_one_delay_after_the_last_movement() {
    let g = geom();
    assert!(g.home > 8.0, "fixture must not open at row 0 (home {})", g.home);
    let (h, sum) = drive(release(drag_away()), &settings(json!(5)), 8_000, g.btn);
    let fire = RELEASE + DELAY; // arm at the release pump (850) + 5000 ms
    let late = movers(&h, g.cal, RELEASE + 50, fire - 1);
    assert!(late.is_empty(), "the calendar must NOT move before the deadline: painted at {late:?} in [{} ,{}]", RELEASE + 50, fire - 1);
    let moved = movers(&h, g.cal, fire, fire + 400);
    assert!(!moved.is_empty(), "the calendar must repaint from the deadline {fire} on");
    assert!(moved[0] <= fire + 40, "the return started at {}, expected within 2 frames of the deadline {fire}", moved[0]);
    assert!(moved.len() >= 8, "the idle return must ANIMATE ({} region presents in the JS smooth's ≤200 ms, need ≥ 8)", moved.len());
    assert!(*moved.last().unwrap() <= fire + 300, "return finished at {} — later than the JS smooth (≤200 ms) + margin", moved.last().unwrap());
    assert!((top(&sum, "calendar") - g.home).abs() <= 1.0, "final calendar top {} != home {}", top(&sum, "calendar"), g.home);
    // The button: shown while away, hidden again by the return's own flip (F3d-a owns it).
    assert!(gold_at(&h, fire - 100) > 200, "the button must be visible while away (gold {} at t={})", gold_at(&h, fire - 100), fire - 100);
    assert_eq!(gold_at(&h, 7_900), 0, "the return must hide the button by itself (still {} gold px at t=7900)", gold_at(&h, 7_900));
}

/// (a2) FX49: a snapshot that lands while the finger is going DOWN must not drop the gesture.
/// 1.5.26 `calendar-grid-rows.js:156-161`: "a gesture that arrived during this rebuild owns the
/// position now ... so the correct action is to leave its live offset alone instead of writing a
/// captured one back over the viewer's finger". Before the fix `restore_home` wrote the captured
/// home offset anyway, and `Scroller::scroll_to` clears `drag`/`active_touch`/`fling` — so the
/// press was dropped and the four moves after it scrolled nothing (the calendar froze for the rest
/// of the gesture). Load-sensitive in the wild: the snapshot's landing frame is the loader's WALL
/// time, and when it fell in the 500..550 ms press-to-first-move gap this test's sibling (b) failed
/// 4/24 runs under 2-core load; `Hold` makes that frame part of the script instead.
#[test]
fn a_snapshot_landing_on_the_press_does_not_drop_the_drag() {
    let g = geom();
    let (h, sum) = drive_arriving(release(drag_away()), &settings(json!(5)), 8_000, g.btn, 500);
    let fire = RELEASE + DELAY;
    let dragged = movers(&h, g.cal, 550, fire - 1);
    assert!(!dragged.is_empty(), "the gesture that was live when the snapshot landed must still scroll the calendar: {:?}",
        h.presents.iter().map(|(t, rs)| (*t, rs.to_vec())).collect::<Vec<_>>());
    // The rest of the flow is unharmed: it is away, so the idle return runs and lands on home.
    let moved = movers(&h, g.cal, fire, fire + 400);
    assert!(!moved.is_empty(), "the idle return still runs after the snapshot landed on the press: nothing at {fire} in {:?}",
        h.presents.iter().map(|(t, rs)| (*t, rs.to_vec())).collect::<Vec<_>>());
    assert!((top(&sum, "calendar") - g.home).abs() <= 1.0, "final calendar top {} != home {}", top(&sum, "calendar"), g.home);
}

/// (b) Input at `delay − 1 ms` cancels the timer (:65): the calendar stays exactly where the
/// finger left it for ANOTHER full delay after the finger lifts, then returns.
#[test]
fn input_at_delay_minus_one_ms_cancels_and_rearms() {
    let g = geom();
    let mut s = release(drag_away());
    // A press INSIDE the calendar port 1 ms before the deadline, then HELD still for 2 s (longer
    // than the tap's `hold_max` 1200 ms, tap.rs:39, so no tap action fires).
    let press = RELEASE + DELAY - 1;
    s.push((press, ptr("down", 300.0, 700.0, press)));
    let lift = press + 2_000;
    s.push((lift, ptr("up", 300.0, 700.0, lift)));
    let (h, sum) = drive(s, &settings(json!(5)), lift + DELAY + 2_000, g.btn);
    let dead = movers(&h, g.cal, RELEASE + 50, lift + DELAY - 10);
    assert!(dead.is_empty(), "a press at delay-1ms must cancel: painted at {dead:?} — the timer of the 850 ms release (or of the press itself) fired before the re-armed deadline {}", lift + DELAY);
    let moved = movers(&h, g.cal, lift + DELAY, lift + DELAY + 400);
    assert!(!moved.is_empty(), "the release must re-arm: nothing returned after the new deadline {}", lift + DELAY);
    assert!(moved[0] <= lift + DELAY + 40, "the re-armed return started at {}, expected within 2 frames of {}", moved[0], lift + DELAY);
    assert!((top(&sum, "calendar") - g.home).abs() <= 1.0, "final calendar top {} != home {}", top(&sum, "calendar"), g.home);
}

/// (c) `snapBackSeconds` unset / junk / negative resolves to the 35 s default — the NUMBER, and a
/// live run that proves the loop waits the full 35 s. FX75 (Q20) moved the explicit 0 out of this
/// family: 0 is snap-back off (see the next test).
#[test]
fn junk_or_missing_snap_seconds_is_the_35s_default() {
    assert_eq!(IdleReturn::delay_ms(&json!({})), 35_000.0, "unset");
    assert_eq!(IdleReturn::delay_ms(&json!({ "snapBackSeconds": "banana" })), 35_000.0, "NaN → 35 (:30)");
    assert_eq!(IdleReturn::delay_ms(&json!({ "snapBackSeconds": null })), 35_000.0, "null");
    assert_eq!(IdleReturn::delay_ms(&json!({ "snapBackSeconds": "" })), 35_000.0, "empty string");
    assert_eq!(IdleReturn::delay_ms(&json!({ "snapBackSeconds": -4 })), 35_000.0, "a negative fails the >0 test (:29) → 35");
    assert_eq!(IdleReturn::delay_ms(&json!({ "snapBackSeconds": 0.5 })), 1_000.0, "max(1, 0.5) (:30)");
    assert_eq!(IdleReturn::delay_ms(&json!({ "snapBackSeconds": "9.5" })), 9_500.0, "a numeric string coerces");
    // and through the live loop: junk → 35 s, so 6 s of idle moves nothing and ~35 s returns home
    let g = geom();
    let (h, sum) = drive(release(drag_away()), &settings(json!("banana")), 37_000, g.btn);
    let late = movers(&h, g.cal, RELEASE + 50, RELEASE + 35_000 - 1);
    assert!(late.is_empty(), "junk settings must wait the full 35 s: painted at {late:?} before {}", RELEASE + 35_000);
    assert!((top(&sum, "calendar") - g.home).abs() <= 1.0, "after 35 s the calendar is back home: top {} vs {}", top(&sum, "calendar"), g.home);
}

/// FX75 (Q20): `snapBackSeconds: 0` means SNAP-BACK OFF. A live run far past the 35 s default
/// paints nothing in the calendar's rect, the calendar stays away, the TODAY button stays visible
/// (away is still tracked), and the manual button path is unaffected.
#[test]
fn snap_seconds_zero_disables_the_idle_return() {
    assert_eq!(IdleReturn::delay_ms(&json!({ "snapBackSeconds": 0 })), 0.0, "0 = off, not 35 s");
    assert_eq!(IdleReturn::delay_ms(&json!({ "snapBackSeconds": "0" })), 0.0, "the string 0 too");
    let g = geom();
    let (h, sum) = drive(release(drag_away()), &settings(json!(0)), 90_000, g.btn);
    let moved = movers(&h, g.cal, RELEASE + 50, 89_500);
    assert!(moved.is_empty(), "snap-back off must never auto-return: the calendar repainted at {moved:?}");
    let away = (top(&sum, "calendar") - g.home).abs();
    assert!(away > 100.0, "the calendar must stay where the drag left it: top {} vs home {} ({away} px)", top(&sum, "calendar"), g.home);
    assert!(gold_at(&h, 60_000) > 0, "the TODAY button still shows while the list is away (gold {} at t=60000)", gold_at(&h, 60_000));
    assert!(gold_at(&h, 89_500) > 0, "and it is still up at the end of the run (gold {} at t=89500)", gold_at(&h, 89_500));
}

/// (d) An area already at home never arms and never moves (:132 `!refreshAway()`, :106), and the
/// other area is untouched: with no input at all, neither port repaints and both offsets are
/// exactly the boot state.
#[test]
fn an_area_at_home_does_not_move_or_disturb_the_other() {
    let g = geom();
    let (h, sum) = drive(vec![], &settings(json!(2)), 6_000, g.btn);
    let after = 1_500; // past the startup build + first DATA arrival
    for (port, name) in [(g.cal, "calendar"), (g.agenda, "agenda")] {
        let moved = movers(&h, port, after, 5_900);
        assert!(moved.is_empty(), "{name} was at home and must not arm or move, but repainted at {moved:?}");
    }
    assert!((top(&sum, "calendar") - g.home).abs() <= 1.0, "calendar stays at home: {} vs {}", top(&sum, "calendar"), g.home);
    assert_eq!(top(&sum, "agenda"), 0.0, "the agenda list stays at its home offset 0");
    assert_eq!(gold_at(&h, 5_900), 0, "nothing away means the button never paints");
}

/// (e) A live gesture is never interrupted: with the finger DOWN the timer must not fire, however
/// many delays pass; the release re-arms it and the return follows one delay later.
#[test]
fn a_held_gesture_defers_the_return() {
    let g = geom();
    let mut s = drag_away(); // the finger stays DOWN after the last move
    let lift = 13_000; // 2.4 delays of idle with a finger on the glass
    s.push((lift, ptr("up", 300.0, 150.0, lift)));
    let (h, sum) = drive(s, &settings(json!(5)), lift + DELAY + 2_000, g.btn);
    let dead = movers(&h, g.cal, 800 + 50, lift - 10);
    assert!(dead.is_empty(), "the timer must not fire while the finger is down: painted at {dead:?}");
    let moved = movers(&h, g.cal, lift + DELAY, lift + DELAY + 400);
    assert!(!moved.is_empty(), "the release must re-arm the timer (nothing returned after {})", lift + DELAY);
    assert!((top(&sum, "calendar") - g.home).abs() <= 1.0, "final calendar top {} != home {}", top(&sum, "calendar"), g.home);
}

/// (f) A WHEEL notch 1 ms before the deadline cancels and re-arms WITHOUT a drag being involved
/// (:65 via the wheel listener at :179-181). This is the only path that `on_event` uniquely owns:
/// a pointer press is also covered by the gesture `suspended` rule, so a no-op `on_event` still
/// passes (b) — measured. Here nothing is held, so the cancel can only come from the event.
#[test]
fn a_wheel_before_the_deadline_cancels_and_rearms() {
    let g = geom();
    let mut s = release(drag_away());
    let wheel = RELEASE + DELAY - 1;
    // F3d-c made Wheel carry its point; wherever it lands, this F3d-b test owns the cancel +
    // re-arm (wx14_scroll.rs proves the wheel MOVES the region under the cursor).
    // Point deliberately in no region (below the calendar port, left of the sidebar): this test
    // owns the CANCEL path, so the notch must not scroll anything — that is wx14_scroll's job.
    s.push((wheel, InputEvent::Wheel { x: 100.0, y: 970.0, up: false }));
    let (h, sum) = drive(s, &settings(json!(5)), wheel + DELAY + 2_000, g.btn);
    let dead: Vec<u64> = movers(&h, g.cal, RELEASE + 50, wheel + DELAY - 10);
    assert!(dead.is_empty(), "a wheel at delay-1ms must cancel the armed timer (:65): painted at {dead:?}, before the re-armed deadline {}", wheel + DELAY);
    let moved = movers(&h, g.cal, wheel + DELAY, wheel + DELAY + 400);
    assert!(!moved.is_empty(), "the wheel path must RE-ARM: nothing returned after {}", wheel + DELAY);
    assert!(moved[0] <= wheel + DELAY + 40, "the re-armed return started at {}, expected within 2 frames of {}", moved[0], wheel + DELAY);
    assert!((top(&sum, "calendar") - g.home).abs() <= 1.0, "final calendar top {} != home {}", top(&sum, "calendar"), g.home);
}
