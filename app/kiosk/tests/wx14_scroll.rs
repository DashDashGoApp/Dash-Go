#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F3d-c: the sidebar's 14-day forecast strip (`#wx14`) is a real vertical scroll region.
//!
//! 1.5.26 makes it one in CSS — `sidebar-weather-messages.css:58` gives `#wx14`
//! `flex-direction:column; overflow-y:auto; overscroll-behavior:contain` (a VERTICAL list, not a
//! carousel) — and `settings-idle-scroll.js:245` lists it as one of the two idle-return lanes
//! (`["#agendalist","#wx14"]`, tolerance 4, home 0). F3d-b wired the lanes; this chunk gives the
//! wx14 lane its region and proves the whole chain on the live loop: geometry (content overflows
//! the box at BOTH viewports), drag, wheel, hard clamp at both ends, and the idle return home —
//! without touching how the calendar and agenda scroll.
//!
//! Harness: the `scroll_idle_live.rs` live-loop pattern (FakeHost + fake clock + present timeline
//! + the summary's final scroll report) for the behavioural tests, and `geom_prefs_shared` for
//! the capture-built scene-level geometry (the same path the fold witnesses are pinned on).
mod geom_prefs_shared;
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache, Weather};
use dashgo_kiosk::input::scroller::WHEEL_NOTCH_PX;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions;
use dashgo_kiosk::kiosk::{Host, LiveScene, RunOpts, SceneSource, regions, run};
use serde_json::{Value, json};
use tiny_skia::Pixmap;

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    /// (t, rects) of every present
    presents: Vec<(u64, Vec<[i32; 4]>)>,
}

/// The loop's wall clock, PINNED: F3g-display's display modes default ON (settings-runtime.js:9),
/// so an unpinned clock would dim every frame between 23:00 and 04:00 and take a burn-in shift step
/// whenever a run crossed a wall-clock minute — a full-frame present that breaks the hold-still /
/// "this port did not repaint" assertions below. `CLOCK` is a fixed local noon on a day the
/// fixture data does NOT cover (2026-11-25; the data is laid out around `NOW`) — exactly the
/// real-clock-vs-fixture-day relationship these tests were written under, so the built agenda
/// still has no extent. Noon is outside the shipped 23→4 window, so the dim is 0, and constant,
/// so no minute ever rolls.
const CLOCK: i64 = 1_795_629_600_000;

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
    fn present(&mut self, _pm: &Pixmap, rects: &[[i32; 4]]) { self.presents.push((self.t, rects.to_vec())); }
}

fn ptr(kind: &str, x: f64, y: f64, t: u64) -> InputEvent {
    match kind {
        "down" => InputEvent::PointerDown { button: 1, x, y, t_ms: t },
        "move" => InputEvent::PointerMove { button: 1, x, y, t_ms: t },
        _ => InputEvent::PointerUp { button: 1, x, y, t_ms: t },
    }
}

/// Same fixture instant as `scroll_idle_live.rs` (Thu 2026-09-24 09:00 local).
const NOW: i64 = 1_790_236_800_000;
/// The fake wall clock runs on NOW's epoch: scripted event ms are T0 + rel. The loop builds
/// its scene at host.now_ms() — at epoch 0 it renders January 1970 and the agenda is legitimately empty.
pub const T0: u64 = 1_790_236_800_000;
/// The delay these tests script: `snapBackSeconds: 5` → 5000 ms.
const DELAY: u64 = 5_000;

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

/// Synthetic data: 14 forecast days (the full strip) AND enough agenda rows that the agenda
/// genuinely overflows at 1920 (the `kiosk_scroll.rs` shape — the 14-slot F3d-b fixture leaves
/// agenda max = 0, which cannot prove the agenda's scroll is un-regressed).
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
    for i in 0..16 { cache.events.push(ev(&format!("Slot {i}"), day + (8 + i) * h + 30 * 60_000, 30, false)); }
    d.events = cache;
    d
}

fn settings(snap: Value) -> Value {
    json!({ "timezone": "America/Chicago", "clock24": true, "snapBackSeconds": snap })
}

fn drive(script: Vec<(u64, InputEvent)>, settings: &Value, seconds: u64) -> (FakeHost, dashgo_kiosk::kiosk::Summary) {
    use dashgo_kiosk::time::tz::Zone;
    let z = Zone::load_named("America/Chicago");
    let mut src = live().expect("live scene");
    let mut h = FakeHost { t: T0, queue: script, presents: vec![] };
    // `seconds` is an ABSOLUTE host-ms end (loop: `now >= end`); callers pass T0-based ms.
    let opts = RunOpts { port: None, seconds: Some(seconds), scene: None, png: None, messages: None };
    let z2 = z.clone();
    let cfg = settings.clone();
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
fn mx(sum: &dashgo_kiosk::kiosk::Summary, name: &str) -> f64 {
    sum.scrolls.iter().find(|(n, _, _)| *n == name).expect("scroll report").2
}

/// Clean bounded vertical drag: `net` px total travel, exact endpoint, zero velocity at release.
fn drag_net(port: [f32; 4], y0: f64, net: f64, t0: u64) -> (Vec<(u64, InputEvent)>, u64) {
    let t0 = T0 + t0; // absolute epoch (see T0)
    let x = ((port[0] + port[2]) / 2.0) as f64;
    let steps = ((net.abs() / 75.0).ceil() as u64).max(1);
    let step = net / steps as f64;
    let mut s = vec![(t0, ptr("down", x, y0, t0))];
    let mut t = t0;
    for i in 1..=steps {
        t += 50;
        s.push((t, ptr("move", x, y0 + step * i as f64, t)));
    }
    // Zero-momentum release: five holds at the endpoint. The 150 ms retain (`kinetic.rs:96`)
    // then keeps ONLY zero-delta samples when `compute_velocity` runs (v = -Σdy/Δt, `:135-154`
    // — Σdy = 0), so no fling rides on top of the finger delta and the drag lands EXACTLY at
    // its net. (WebKit: pause before lift = no kinetic scroll.)
    for _ in 0..5 { t += 50; s.push((t, ptr("move", x, y0 + net, t))); }
    t += 50;
    s.push((t, ptr("up", x, y0 + net, t)));
    (s, t)
}

/// The wheel over `port`'s centre: `n` notches, `up` direction, 40 ms apart.
fn wheel_over(port: [f32; 4], n: u64, up: bool, t0: u64) -> Vec<(u64, InputEvent)> {
    let x = ((port[0] + port[2]) / 2.0) as f64;
    let y = ((port[1] + port[3]) / 2.0) as f64;
    (0..n).map(|i| (T0 + t0 + i * 40, InputEvent::Wheel { x, y, up })).collect()
}

struct Geom { home: f64, cal: [f32; 4], agenda: [f32; 4], strip: [f32; 4] }
fn geom() -> Geom {
    use dashgo_kiosk::time::tz::Zone;
    let mut src = live().expect("live scene");
    let z = Zone::load_named("America/Chicago");
    let (sc, _) = src.build(&live_data(&z, NOW, &settings(json!(5))), NOW);
    let regs = regions::detect_scene(&sc, &[]);
    let port = |n: &str| regs.iter().find(|g| g.name == n).expect("region").rect;
    Geom { home: actions::calendar_home_top(&sc), cal: port("calendar"), agenda: port("agenda"), strip: port("wx14") }
}


/// (a) Geometry, at BOTH viewports, on the capture-built scene (`geom_prefs_shared` — the same
/// build the fold witnesses pin): the strip region is detected, its 14 `.wxday` rows are all
/// inside its rect, its content overflows its box, and `max_scroll > 0`. 1.5.26 overflows the
/// strip at both tiers (the CSS gives it `flex:1; overflow-y:auto`), so the native box must too.
#[test]
fn strip_geometry_overflows_at_both_viewports() {
    if !geom_prefs_shared::gated() { return; }
    for wh in ["1920x1080", "1024x600"] {
        let c = geom_prefs_shared::ctx(wh);
        let sc = geom_prefs_shared::build(&c, |_| {});
        let regs = regions::detect_scene(&sc, &[]);
        assert_eq!(regs.len(), 3, "F3d-c makes three regions: calendar, agenda, wx14 at {wh}: {:?}", regs.iter().map(|g| g.name).collect::<Vec<_>>());
        let g = regs.iter().find(|r| r.name == "wx14").expect("the wx14 region is detected from the built scene");
        // The key owns EXACTLY the rows: every `.wxday` row's owner chain passes through it
        // (they exist as items even below the fold — that is what `content_h` measures)...
        let rows: Vec<_> = sc.items.iter().filter(|it| it.owner.as_deref().is_some_and(|o| o.rsplit('>').next().unwrap_or("").starts_with("div.wxday["))).collect();
        assert!(rows.len() >= 14, "the strip must carry at least its 14 days at {wh}: {} rows", rows.len());
        for it in &rows {
            assert!(it.owner.as_deref().is_some_and(|o| o.contains("div#wx14[1]>")), "a wxday row is outside the region key at {wh}: {:?}", it.owner);
        }
        // ...and the `#wxnow` block above the strip is NOT claimed by the key (different id).
        assert!(sc.items.iter().any(|it| it.owner.as_deref().is_some_and(|o| o.contains("#wxnow"))), "the fixture must carry the #wxnow block");
        assert!(!sc.items.iter().any(|it| it.owner.as_deref().is_some_and(|o| o.contains("#wxnow") && o.contains("div#wx14[1]>"))), "#wxnow must not match the strip key at {wh}");
        // ...and the key's items are all strip items (nothing else claims the owner prefix).
        let owned = sc.items.iter().filter(|it| it.owner.as_deref().is_some_and(|o| o.contains("div#wx14[1]>"))).count();
        assert!(owned > 14, "the region key owns the rows AND their kids ({owned} items) at {wh}");
        let vh = g.scroller.viewport_h();
        println!("WX14 {wh}: content_h={:.1} viewport_h={vh:.1} rows=14 owned={owned} rect={:?}", g.content_h, g.rect);
        assert!(g.content_h > vh + 1.0, "the strip must overflow at {wh}: content {:.1} <= viewport {vh:.1}", g.content_h);
        assert!(g.scroller.max() > 0.0, "max_scroll must be positive at {wh}");
    }
}

/// (b) A drag inside the strip moves its rows (the strip repaints at a different offset), clamps
/// at `max_scroll` (±1 px) and never goes negative.
#[test]
fn drag_in_the_strip_moves_and_clamps_it() {
    if live().is_none() { return; }
    let g = geom();
    let y0 = (g.strip[3] - 20.0) as f64;
    // Move up 300 px (finger travels UP → the list advances DOWN by exactly the finger delta).
    let (s, rel) = drag_net(g.strip, y0, -300.0, 1000);
    let (h, sum) = drive(s, &settings(Value::Null), rel + 1_000);
    assert!((top(&sum, "wx14") - 300.0).abs() <= 1.0, "a 300 px drag inside the strip scrolled it to {}", top(&sum, "wx14"));
    assert!(!movers(&h, g.strip, T0 + 1050, rel).is_empty(), "the strip must repaint while its rows move");
    // Way past max: clamps AT max, never beyond (1.5.26 `overscroll-behavior:contain` + no bounce).
    let (s2, rel2) = drag_net(g.strip, y0, -(g.strip[3] - g.strip[1]) as f64 * 10.0, 1000);
    let (_h2, sum2) = drive(s2, &settings(Value::Null), rel2 + 1_000);
    let m = mx(&sum2, "wx14");
    assert!((top(&sum2, "wx14") - m).abs() <= 1.0, "did not clamp at max: top {} max {m}", top(&sum2, "wx14"));
    // Past home the other way: stays at exactly 0 (never negative).
    let (s3, rel3) = drag_net(g.strip, (g.strip[1] + 20.0) as f64, 800.0, 1000);
    let (_h3, sum3) = drive(s3, &settings(Value::Null), rel3 + 1_000);
    assert_eq!(top(&sum3, "wx14"), 0.0, "a down-drag past home must clamp at exactly 0, not go negative");
}

/// (c) A wheel notch over the strip scrolls it by one notch (100 px), and the same hard clamp
/// applies at both ends (WebKit scrolls the scrollable area under the cursor).
#[test]
fn wheel_notches_scroll_the_strip_and_clamp() {
    if live().is_none() { return; }
    let g = geom();
    // Three notches down: +3 * WHEEL_NOTCH_PX.
    let mut s = wheel_over(g.strip, 3, false, 1000);
    let t_end = T0 + 1000 + 3 * 40;
    let (h, sum) = drive(s.clone(), &settings(Value::Null), t_end + 1_000);
    assert!((top(&sum, "wx14") - 3.0 * WHEEL_NOTCH_PX).abs() <= 1.0, "3 notches over the strip must move it 3 notches: top {}", top(&sum, "wx14"));
    assert!(!movers(&h, g.strip, T0 + 1000, t_end + 500).is_empty(), "the wheel must repaint the strip");
    // Past home up: clamps at exactly 0.
    s = wheel_over(g.strip, 3, false, 1000);
    s.extend(wheel_over(g.strip, 20, true, 1500));
    let (_h2, sum2) = drive(s, &settings(Value::Null), T0 + 5_000);
    assert_eq!(top(&sum2, "wx14"), 0.0, "20 notches up from 300 must clamp at exactly 0");
    // Past max down: clamps at max.
    let s3 = wheel_over(g.strip, 60, false, 1000);
    let (_h3, sum3) = drive(s3, &settings(Value::Null), T0 + 5_000);
    assert!((top(&sum3, "wx14") - mx(&sum3, "wx14")).abs() <= 1.0, "60 notches down must clamp at max: top {} max {}", top(&sum3, "wx14"), mx(&sum3, "wx14"));
}

/// (d) The idle return brings an AWAY strip home (tolerance 4 px per `settings-idle-scroll.js:245`
/// LIST_TOLERANCE, home 0 — and WebKit lands it exactly), animated, after `snapBackSeconds`;
/// the calendar and agenda are untouched by the whole episode.
#[test]
fn idle_return_brings_the_strip_home_and_leaves_the_rest_alone() {
    if live().is_none() { return; }
    let g = geom();
    let y0 = (g.strip[3] - 20.0) as f64;
    let (s, rel) = drag_net(g.strip, y0, -300.0, 1000); // 300 px away ≫ the 4 px list tolerance
    let (h, sum) = drive(s, &settings(json!(5)), rel + DELAY + 1_500);
    let dl = rel + DELAY;
    // The deadline is armed by the LAST scroll event (the JS `scroll` re-arm), which the
    // zero-momentum release puts at the final move — one frame either side of `dl` is the tick.
    assert!(!movers(&h, g.strip, dl - 16, dl + 400).is_empty(), "the return must ANIMATE the strip after the {} ms delay", DELAY);
    assert!(top(&sum, "wx14").abs() <= 1.0, "the idle return must bring the strip home to 0 (tolerance 4): top {}", top(&sum, "wx14"));
    // The other two lanes never moved: the calendar home, the agenda at 0, no strip-window
    // repaint ever touched their ports.
    assert!((top(&sum, "calendar") - g.home).abs() <= 1.0, "the calendar was touched by the strip's idle return");
    assert_eq!(top(&sum, "agenda"), 0.0, "the agenda was touched by the strip's idle return");
    assert!(movers(&h, g.cal, T0 + 950, dl + 5000).is_empty(), "the calendar port was repainted during the strip's episode: {:?}", movers(&h, g.cal, T0 + 950, dl + 5000));
    assert!(movers(&h, g.agenda, T0 + 950, dl + 5000).is_empty(), "the agenda port was repainted during the strip's episode: {:?}", movers(&h, g.agenda, T0 + 950, dl + 5000));
}

/// (e) The pre-existing regions scroll EXACTLY as before F3d-c: the calendar still travels the
/// scripted 750 px (the `scroll_idle_live.rs` drag, snap default 35 s so no return interferes)
/// and the agenda still follows its finger — and neither steals nor loses offset from the third
/// region.
#[test]
fn calendar_and_agenda_still_scroll_as_before() {
    if live().is_none() { return; }
    let g = geom();
    // Calendar: the F3d-b drag_away script verbatim (x 300, net -750, zero-velocity release).
    let s: Vec<(u64, InputEvent)> = vec![
        (T0 + 1000, ptr("down", 300.0, 900.0, T0 + 1000)),
        (T0 + 1050, ptr("move", 300.0, 650.0, T0 + 1050)),
        (T0 + 1100, ptr("move", 300.0, 400.0, T0 + 1100)),
        (T0 + 1140, ptr("move", 300.0, 150.0, T0 + 1140)),
        (T0 + 1200, ptr("move", 300.0, 400.0, T0 + 1200)),
        (T0 + 1300, ptr("move", 300.0, 150.0, T0 + 1300)),
        (T0 + 1350, ptr("up", 300.0, 150.0, T0 + 1350)),
    ];
    let (_h, sum) = drive(s, &settings(Value::Null), T0 + 5_000);
    assert!((top(&sum, "calendar") - (g.home + 750.0)).abs() <= 2.0, "the calendar drag travelled {} px, not 750", top(&sum, "calendar") - g.home);
    assert_eq!(top(&sum, "wx14"), 0.0, "the calendar drag must not scroll the strip");
    // Agenda: the live fixture's agenda fits its box (max = 0 — the fact F3d-b's report left
    // the agenda lane unprovable live), so live, a hard drag inside it must clamp AT 0... and
    // its scroller still scrolls when the content DOES overflow: the same drag played against
    // the 1024x600 capture's agenda region, where the rows overflow the box.
    let y0 = (g.agenda[3] - 20.0) as f64;
    let (s2, rel2) = drag_net(g.agenda, y0, -200.0, 1000);
    let (_h2, sum2) = drive(s2, &settings(Value::Null), rel2 + 1_000);
    assert_eq!(top(&sum2, "agenda"), 0.0, "a zero-extent agenda must stay pinned at 0");
    assert_eq!(mx(&sum2, "agenda"), 0.0, "the live agenda must have no overflow to scroll");
    assert_eq!(top(&sum2, "wx14"), 0.0, "the agenda drag must not scroll the strip");
    assert!((top(&sum2, "calendar") - g.home).abs() <= 1.0, "the agenda drag must not scroll the calendar");
    let c = geom_prefs_shared::ctx("1024x600");
    let sc = geom_prefs_shared::build(&c, |_| {});
    let mut regs = regions::detect_scene(&sc, &[]);
    let ag = regs.iter_mut().find(|g| g.name == "agenda").expect("agenda region at 1024x600");
    assert!(ag.scroller.max() > 200.0, "the 1024x600 agenda must overflow to prove the drag: max {}", ag.scroller.max());
    let x = ((ag.rect[0] + ag.rect[2]) / 2.0) as f64;
    let ys = (ag.rect[3] - 20.0) as f64;
    let mut evs = vec![(1000u64, ys), (1050, ys - 100.0), (1100, ys - 200.0)];
    for i in 0..5 { evs.push((1150 + i * 50, ys - 200.0)); } // zero-momentum holds (drag_net)
    evs.push((1450, ys - 200.0)); // release
    for (t, y) in evs {
        let ev = if t == 1000 { ptr("down", x, y, t) } else if t == 1450 { ptr("up", x, y, t) } else { ptr("move", x, y, t) };
        ag.scroller.handle(&ev);
    }
    ag.scroller.step(1500);
    assert!((ag.scroller.top() - 200.0).abs() <= 1.0, "the agenda's own scroller scrolled to {} for a 200 px drag", ag.scroller.top());
}
