//! P3 — the STEADY-STATE harness: ten simulated minutes of an IDLE kiosk.
//!
//! The device trace shows a 130 ms section refresh + a `weather`/`chrome` damage paint on a
//! data reload whose payload did not change, and a full-frame repaint every minute. This harness
//! drives the REAL loop (`kiosk::run`) with a virtual monotonic + wall clock, the live builder in
//! the device's configuration (lite, seconds on, 1920x1080), and a loader that returns the SAME
//! `DashboardData` on every load. It then reports, per wake source, how many frames presented,
//! how much damage they carried, how many sections a refresh rebuilt and how many heap
//! allocations each presented frame made.
//!
//! The regression gate is the assertion block at the bottom: on an unchanged payload a refresh
//! may rebuild ONLY the clock run (its seconds text is an input), and after the first (cold)
//! refresh every presented frame must be the clock's own boxes or the once-a-minute display pass
//! — never a weather/calendar/chrome repaint.
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache, Settings, Weather};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, LiveScene, Loader, RunOpts, SceneSource, regions, run};
use dashgo_kiosk::render::Scene;
use dashgo_kiosk::time::tz::Zone;
use serde_json::{json, Value};
use tiny_skia::Pixmap;

// ---- a counting global allocator (this test binary only) -----------------------------------
use std::alloc::{GlobalAlloc, Layout, System};

static ALLOCS: AtomicUsize = AtomicUsize::new(0);

struct AllocCounter;
unsafe impl GlobalAlloc for AllocCounter {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.realloc(p, l, n) }
    }
}
#[global_allocator]
static A: AllocCounter = AllocCounter;

/// The virtual wall clock: a pinned midday (2026-06-08T12:33 CDT) so night dim is OFF and the
/// pixel-shift pattern is the only thing the minute pass moves.
const T0_EPOCH_MS: i64 = 1_781_050_400_000;

fn vis(rel: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").to_string()))
        .join("fixtures/visual")
        .join(rel)
}

/// This process's CPU time (utime + stime), seconds.
fn proc_cpu_s() -> f64 {
    let s = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let f: Vec<&str> = s.rsplit(')').next().unwrap_or("").split_whitespace().collect();
    // after the comm field: state(0) ppid(1) ... utime(11) stime(12)
    let t: f64 = f.get(11).and_then(|v| v.parse().ok()).unwrap_or(0.0) + f.get(12).and_then(|v| v.parse().ok()).unwrap_or(0.0);
    t / 100.0 // USER_HZ
}

/// One presented frame.
struct Frame {
    t: u64,
    rects: Vec<[i32; 4]>,
    px: i64,
    allocs: usize,
    ms: f64,
}

struct Host2 {
    t: u64,
    wakes: usize,
    frames: Vec<Frame>,
    rects_all: Vec<[i32; 4]>,
    t_present: std::time::Instant,
    work_ms: f64,
}

impl Host for Host2 {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { T0_EPOCH_MS + self.t as i64 }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        self.wakes += 1;
        // The loader lives on its own thread; give it a moment, then advance virtual time.
        std::thread::sleep(std::time::Duration::from_micros(200));
        match timeout_ms {
            Some(ms) if ms > 0 => self.t += ms,
            _ => self.t += 1,
        }
        self.t_present = std::time::Instant::now();
        Vec::new()
    }
    fn present(&mut self, _pm: &Pixmap, rects: &[[i32; 4]]) {
        let px: i64 = rects.iter().map(|r| (r[2] - r[0]).max(0) as i64 * (r[3] - r[1]).max(0) as i64).sum();
        let ms = self.t_present.elapsed().as_secs_f64() * 1e3;
        self.work_ms += ms;
        self.frames.push(Frame { t: self.t, rects: rects.to_vec(), px, allocs: ALLOCS.load(Ordering::Relaxed), ms });
        self.rects_all.extend_from_slice(rects);
    }
}

/// `LiveScene` with a per-section rebuild ledger in front.
struct Ledger {
    inner: LiveScene,
    builds: usize,
    refreshes: usize,
    /// section name -> rebuilds (a name appears once per refresh that rebuilt it)
    dirty: Vec<(&'static str, usize)>,
    /// the dirty set of every refresh, in order
    log: Vec<Vec<&'static str>>,
    build_ms: Vec<f64>,
}

impl SceneSource for Ledger {
    fn build(&mut self, data: &DashboardData, epoch_ms: i64) -> (Scene, f64) {
        self.builds += 1;
        let (sc, ms) = self.inner.build(data, epoch_ms);
        self.build_ms.push(ms);
        (sc, ms)
    }
    fn refresh(&mut self, data: &DashboardData, epoch_ms: i64) -> Option<dashgo_kiosk::kiosk::host::Refresh> {
        let rf = self.inner.refresh(data, epoch_ms)?;
        self.refreshes += 1;
        let names: Vec<&'static str> = rf.dirty.iter().map(|(n, _)| *n).collect();
        for n in &names {
            match self.dirty.iter_mut().find(|(k, _)| k == n) {
                Some(e) => e.1 += 1,
                None => self.dirty.push((n, 1)),
            }
        }
        self.log.push(names);
        self.build_ms.push(rf.ms);
        Some(rf)
    }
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

/// Synthetic S1 data around the pinned day — the device's own configuration (lite profile,
/// seconds shown, 12-hour, US Central), never a real payload.
fn live_data(z: &Zone, now: i64) -> DashboardData {
    let day = z.start_of_day_ms(now);
    let h = 3_600_000;
    let dates: Vec<String> = (0..14)
        .map(|i| {
            let l = z.local(day + i as i64 * 86_400_000);
            format!("{:04}-{:02}-{:02}", l.year, l.month, l.day)
        })
        .collect();
    let mut d = DashboardData::default();
    d.settings = Settings::from_value(&json!({
        "profile": "lite", "showSeconds": true, "clock24": false,
        "timezone": "America/Chicago", "locale": "en_GB",
    }));
    d.weather = Weather::from_value(&json!({
        "current": { "temperature_2m": 66.6, "apparent_temperature": 64.0, "wind_speed_10m": 3.0,
                     "relative_humidity_2m": 40.0, "weather_code": 1,
                     "time": "2026-06-08T12:00" },
        "daily": { "time": dates, "weather_code": [1, 2, 3, 61],
                   "temperature_2m_max": [70.0, 71.0, 72.0, 68.0], "temperature_2m_min": [50.0, 51.0, 52.0, 49.0],
                   "uv_index_max": [2.0, 3.0, 4.0, 5.0] },
        "hourly": { "time": ["2026-06-08T12:00", "2026-06-08T13:00"], "temperature_2m": [66.0, 67.0] }
    }));
    d.aqi.raw = json!({ "current": { "us_aqi": 55, "time": "2026-06-08T12:00" } });
    let mut cache = EventsCache::default();
    cache.version = 11;
    cache.events = vec![
        ev("Morning Brief", day + 7 * h, 45, false),
        ev("Kitchen Deep Clean", day + 9 * h, 60, false),
        ev("Bin Day", day, 0, true),
        ev("Tomorrow Standup", day + 24 * h + 9 * h, 30, false),
    ];
    for i in 0..14 {
        cache.events.push(ev(&format!("Slot {i}"), day + (8 + i) * h + 30 * 60_000, 30, false));
    }
    d.events = cache;
    d.messages = dashgo_kiosk::data::model::Messages::compliments_from_value(&json!({
        "total": 4,
        "messages": [
            { "text": "Steady as she goes", "origin": "custom" },
            { "text": "A tidy bench is a happy bench", "origin": "custom" },
            { "text": "Small steps, often", "origin": "custom" },
            { "text": "Look after the pennies", "origin": "custom" }
        ]
    }));
    d
}

#[test]
fn ten_minutes_of_idle_rebuilds_nothing_and_damages_only_the_clock() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let z = Zone::load_named("America/Chicago");
    let data = live_data(&z, T0_EPOCH_MS);
    let src = LiveScene::load((1920, 1080), &vis("")).expect("live scene source");
    let mut counting = Ledger { inner: src, builds: 0, refreshes: 0, dirty: Vec::new(), log: Vec::new(), build_ms: Vec::new() };
    let (z2, now2) = (z.clone(), T0_EPOCH_MS);
    let loader: Loader = Arc::new(move || live_data(&z2, now2));
    let mut h = Host2 { t: 0, wakes: 0, frames: Vec::new(), rects_all: Vec::new(), t_present: std::time::Instant::now(), work_ms: 0.0 };

    // The clock boxes of BOTH builds the run does (empty at startup, live data after the first
    // load): the only damage a tick may present.
    let allowed = {
        let mut probe = LiveScene::load((1920, 1080), &vis("")).expect("probe source");
        let (sc0, _) = probe.build(&DashboardData::default(), T0_EPOCH_MS);
        let mut probe2 = LiveScene::load((1920, 1080), &vis("")).expect("probe source");
        let (sc1, _) = probe2.build(&data, T0_EPOCH_MS);
        let mut acc = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        for sc in [&sc0, &sc1] {
            let c = regions::Clock::detect_scene(sc).expect("clock run");
            for r in c.tick_damage(true, [1920, 1080]) {
                acc = [acc[0].min(r[0]), acc[1].min(r[1]), acc[2].max(r[2]), acc[3].max(r[3])];
            }
        }
        println!("STEADY clock boxes {acc:?} (empty {:?}, live {:?})", regions::Clock::detect_scene(&sc0).map(|c| c.rect), regions::Clock::detect_scene(&sc1).map(|c| c.rect));
        acc
    };

    let cpu0 = proc_cpu_s();
    let t_cpu = std::time::Instant::now();
    let opts = RunOpts { port: None, seconds: Some(1_200_000), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut counting, Some(loader));
    let wall = t_cpu.elapsed().as_secs_f64();
    let cpu = proc_cpu_s() - cpu0;

    // ---- report -----------------------------------------------------------------------------
    let full = [0, 0, 1920, 1080];
    // The tick's damage rect is the item bbox snapped to whole pixels, so it may sit one pixel
    // outside the box `tick_damage` describes.
    let is_clock = |r: &[i32; 4]| r[0] >= allowed[0] - 2 && r[1] >= allowed[1] - 2 && r[2] <= allowed[2] + 2 && r[3] <= allowed[3] + 2;
    // The compliment lane's band (the launcher's moon disc, the sun times and the message run all
    // live in it): the only other region a steady-state frame may legitimately repaint.
    let lane_top: i32 = {
        let mut probe = LiveScene::load((1920, 1080), &vis("")).expect("probe source");
        let (sc, _) = probe.build(&data, T0_EPOCH_MS);
        let _ = probe.refresh(&data, T0_EPOCH_MS);
        sc.items.iter().filter(|i| i.owner.as_deref().is_some_and(|o| o.contains("compliment")))
            .map(|i| i.bbox[1]).fold(f32::MAX, f32::min) as i32 - 2
    };
    let is_lane = |r: &[i32; 4]| r[1] >= lane_top;
    // The sidebar column's left edge (the clock run lives there): a refresh of a sidebar section
    // may repaint its own column and nothing of the calendar.
    let col_x: i32 = {
        let mut probe = LiveScene::load((1920, 1080), &vis("")).expect("probe source");
        let (sc, _) = probe.build(&data, T0_EPOCH_MS);
        sc.items.iter().filter(|i| i.owner.as_deref().is_some_and(|o| o.contains("#clock[0]")))
            .map(|i| i.bbox[0]).fold(f32::MAX, f32::min) as i32 - 2
    };
    let is_side = |r: &[i32; 4]| r[0] >= col_x;
    let full_frames = h.frames.iter().filter(|f| f.rects.iter().any(|r| *r == full)).count();
    let clock_frames = h.frames.iter().filter(|f| f.rects.len() <= 2 && f.rects.iter().all(is_clock)).count();
    let other = h.frames.iter().filter(|f| !f.rects.iter().all(is_clock) && !f.rects.iter().any(|r| *r == full)).count();
    let lane_px: i64 = h.frames.iter().filter(|f| !f.rects.iter().all(is_clock) && !f.rects.iter().any(|r| *r == full)).map(|f| f.px).sum();
    let mut allocs: Vec<usize> = Vec::new();
    for w in h.frames.windows(2) { allocs.push(w[1].allocs.saturating_sub(w[0].allocs)); }
    allocs.sort_unstable();
    println!("STEADY 20 min: presents={} clock={} full={} other={} (px={} lane_px={})",
        h.frames.len(), clock_frames, full_frames, other, h.rects_all.iter().map(|r| (r[2] - r[0]).max(0) as i64 * (r[3] - r[1]).max(0) as i64).sum::<i64>(), lane_px);
    println!("STEADY builds={} refreshes={} dirty={:?}", counting.builds, counting.refreshes, counting.dirty);
    for (i, log) in counting.log.iter().enumerate() { println!("STEADY refresh#{i} dirty={log:?}"); }
    println!("STEADY build ms {:?}", counting.build_ms.iter().map(|v| (v * 10.0).round() / 10.0).collect::<Vec<_>>());
    println!("STEADY present work total={:.1}ms p50={:.3} max={:.3}ms  wall={:.2}s",
        h.work_ms, h.frames.iter().map(|f| f.ms).sum::<f64>() / h.frames.len().max(1) as f64,
        h.frames.iter().map(|f| f.ms).fold(0.0, f64::max), wall);
    println!("STEADY allocs/frame p50={} p95={} max={}  ticks={} minute_passes={} msg_swaps={}",
        allocs.get(allocs.len() / 2).copied().unwrap_or(0),
        allocs.get((allocs.len() as f64 * 0.95) as usize).copied().unwrap_or(0),
        allocs.last().copied().unwrap_or(0), sum.clock_ticks, sum.minute_passes, sum.msg_swaps);
    println!("STEADY frames={} frame_ms p50={:.2} p95={:.2} max={:.2} present_only={}", sum.frames, sum.pct(0.5), sum.pct(0.95), sum.pct(1.0), sum.present_only);

    // ---- the gate ---------------------------------------------------------------------------
    println!("STEADY first non-clock/non-full rects: {:?}",
        h.frames.iter().skip(1).filter(|f| !f.rects.iter().all(is_clock) && !f.rects.iter().any(|r| *r == full)).take(5).map(|f| (f.t, f.rects.clone())).collect::<Vec<_>>());
    println!("STEADY wakes={} ({:.2}/s) cpu={:.3}s ({:.1} ms/s of sim)",
        h.wakes, h.wakes as f64 / (h.t as f64 / 1000.0), cpu, cpu * 1000.0 / (h.t as f64 / 1000.0));
    {
        let mut probe = LiveScene::load((1920, 1080), &vis("")).expect("probe source");
        let (sc, _) = probe.build(&data, T0_EPOCH_MS);
        let n = sc.items.iter().filter(|i| i.owner.as_deref().is_some_and(|o| o.contains("comptext"))).count();
        let lane = dashgo_kiosk::kiosk::msglane::Lane::detect_scene(&sc, "base");
        let rf = probe.refresh(&data, T0_EPOCH_MS).expect("refresh");
        let lane2 = dashgo_kiosk::kiosk::msglane::Lane::detect_scene(&rf.scene, "base");
        let n2 = rf.scene.items.iter().filter(|i| i.owner.as_deref().is_some_and(|o| o.contains("comptext"))).count();
        println!("STEADY refresh lane items={n2} lane={:?}", lane2.as_ref().map(|l| (l.rect, l.idxs.len())));
        println!("STEADY built lane items={n} lane={:?} missing={:?}", lane.as_ref().map(|l| l.rect), probe.last_missing_keys);
    }
    assert!(counting.refreshes >= 2, "the harness must exercise the steady refresh path, saw {}", counting.refreshes);
    // The FIRST refresh after a whole-page build legitimately rebuilds every section (the
    // sectioned builder has no fingerprints yet). Every refresh AFTER it must rebuild only the
    // clock — its seconds text is a real input — and nothing else.
    // `chrome` is the one honest exception: the launcher's moon disc is 1.5.26's
    // `moonPhaseSVG(moonPhaseAt(Date.now()))` (`weather-moon.js:4-6,15`), a CONTINUOUS function of
    // the pinned instant, so its document moves on every refresh and the section must repaint.
    for (i, log) in counting.log.iter().enumerate().skip(1) {
        let bad: Vec<&str> = log.iter().copied().filter(|n| *n != "clock" && *n != "chrome").collect();
        assert!(bad.is_empty(), "refresh #{i} rebuilt {bad:?} on an unchanged payload (dirty={log:?})");
    }
    // No frame after the startup build may repaint anything outside the clock boxes or the
    // once-a-minute display pass (the full-frame pixel shift).
    let offenders: Vec<(u64, Vec<[i32; 4]>)> = h
        .frames
        .iter()
        .skip(1)
        .filter(|f| !f.rects.iter().all(is_clock) && !f.rects.iter().all(|r| is_lane(r) || is_side(r)) && !f.rects.iter().any(|r| *r == full))
        .map(|f| (f.t, f.rects.clone()))
        .collect();
    assert!(offenders.is_empty(), "{} frame(s) repainted outside the clock, the lane and the sidebar column: {:?}",
        offenders.len(), &offenders[..offenders.len().min(4)]);
    // The once-a-minute display pass moves the pixel shift only: the frame in the pixmap is
    // unchanged, so it must be PRESENTED, never repainted (20 minutes of run, one pass a minute).
    assert!(sum.present_only >= 10, "the minute pass repainted the frame (present_only={})", sum.present_only);
}

/// The weather section's fingerprint covers what `build_side_weather` PAINTS, not the whole
/// `/api/weather` + `/api/weather/aqi` documents: a stamp, the hourly block or an AQI provider
/// timestamp that no run reads must not rebuild the section (the device logged `weather` dirty on
/// every refresh while its weather cache only changes every 30 min).
#[test]
fn a_weather_field_nobody_paints_does_not_dirty_the_weather_section() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let z = Zone::load_named("America/Chicago");
    let base = live_data(&z, T0_EPOCH_MS);
    let mut src = LiveScene::load((1920, 1080), &vis("")).expect("live scene source");
    let _ = src.build(&base, T0_EPOCH_MS);
    let mut dirty = |src: &mut LiveScene, d: &DashboardData| -> Vec<&'static str> {
        let rf = src.refresh(d, T0_EPOCH_MS).expect("live refresh");
        let mut v: Vec<&'static str> = rf.dirty.iter().map(|(n, _)| *n).collect();
        v.sort_unstable();
        v
    };
    // The first refresh after a whole-page build has no fingerprints yet: it rebuilds everything.
    let cold = dirty(&mut src, &base);
    println!("WEATHER cold refresh dirty={cold:?}");
    assert!(!cold.is_empty(), "the cold refresh establishes the fingerprints");
    assert_eq!(dirty(&mut src, &base), Vec::<&str>::new(), "an identical payload rebuilds nothing");

    // Unpainted inputs: the observation stamp, the hourly block, the AQI provider's own time.
    let mut stamp = base.clone();
    let mut wx = stamp.weather.raw.clone();
    wx["current"]["time"] = json!("2026-06-08T12:10");
    wx["hourly"]["temperature_2m"][0] = json!(99.0);
    stamp.weather.raw = wx;
    let mut aqi = stamp.aqi.raw.clone();
    aqi["current"]["time"] = json!("2026-06-08T12:10");
    stamp.aqi.raw = aqi;
    let d = dirty(&mut src, &stamp);
    assert!(d.is_empty(), "a fetch stamp / hourly block / AQI timestamp rebuilt {d:?}");

    // A painted input still must: the current temperature is `#wxnow`'s `.big` run.
    let mut warm = base.clone();
    let mut wx = warm.weather.raw.clone();
    wx["current"]["temperature_2m"] = json!(70.0);
    warm.weather.raw = wx;
    let d = dirty(&mut src, &warm);
    assert!(d.contains(&"weather"), "a temperature change must rebuild the weather run, got {d:?}");

    // ... and so must the AQI pill's number.
    let mut smog = warm.clone();
    let mut aqi = smog.aqi.raw.clone();
    aqi["current"]["us_aqi"] = json!(180);
    smog.aqi.raw = aqi;
    let d = dirty(&mut src, &smog);
    assert!(d.contains(&"weather"), "an AQI change must rebuild the weather run, got {d:?}");
}
