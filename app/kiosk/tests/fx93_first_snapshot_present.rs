//! FX93 — the FIRST data snapshot must reach the glass, and a seconds-less clock must still present
//! its minute.
//!
//! Why this file exists: the F2b/FX49-era loop tests proved "a frame happened" by looking for a
//! present in a window of virtual time, and the frame they found was always the clock tick's own
//! once-a-second repaint — a repaint the tick made whether or not it had moved a pixel. That made
//! every one of those gates a hostage of the tick: an idle loop that (correctly) presents nothing
//! reads as "no frame happened", and an optimisation of the tick's damage turned into ten red
//! suites. This file pins the thing those gates were standing in for, directly and without a tick:
//! **when a data snapshot is adopted, the dashboard it produces is presented**, with `showSeconds`
//! on and off, on a clock that RUNS (as the panel's does).
//!
//! It is the guard FX91 shipped without: the FX91 commit's own gates all ran with a pinned wall
//! clock, where the tick's damage is the only present in the loop.
//!
//! For each case it checks
//! 1. a frame is presented at/after the snapshot that COVERS the calendar port (the data paint is
//!    not swallowed);
//! 2. that frame's calendar-port pixels are no longer the boot build's (the events are on the
//!    glass, not merely in the scene);
//! 3. the calendar sits at `calendar_home_top` — the current week's top at the viewport top — and
//!    the loop's own scroll report agrees;
//! 4. the presented pixels equal what a boot that HAD the data paints in that port (the same
//!    pixels, not merely different ones).
//!
//! The third case is the other half: with `showSeconds` OFF the loop wakes once a MINUTE, so the
//! minute rollover is the only thing that can put the new `HH:MM` on the glass. A tick that damages
//! "only what moved" must still present the digit box there.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{EventsCache, Health, HealthWarning};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, LiveScene, Loader, RunOpts, SceneSource, actions, regions, run};
use dashgo_kiosk::scene_build::data_from_payload;
use dashgo_kiosk::time::tz::Zone;
use serde_json::{json, Value};
use tiny_skia::Pixmap;

/// The device panel's tier (`SCENE source=live 1920x1080` on the kiosk log).
const VP: (u32, u32) = (1920, 1080);
/// Mon 2026-11-16 09:12 local — a weekday, no night dim, deterministic pins.
const T0: i64 = 1_794_841_920_000;
/// The snapshot lands here (virtual ms after boot): after a few clock ticks, as on the device.
const FIRST_AT: u64 = 2_500;

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}

fn state_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("dgfx93-{tag}-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()));
    std::fs::create_dir_all(&d).expect("tmp dir");
    unsafe { std::env::set_var("DASHGO_KIOSK_STATE_DIR", &d) }
    d
}

/// The LIVE builder — the same scene source the device runs.
fn live() -> LiveScene {
    LiveScene::load(VP, &fix("")).expect("the live scene source")
}

/// Deterministic data WITH an event on the visible week: the shipped wx/aqi payload, one stale
/// calendar issue and one degraded health warning.
fn data(show_seconds: bool) -> DashboardData {
    let mut payload: Value = serde_json::from_slice(&std::fs::read(fix("payload/dash.json")).expect("payload")).expect("json");
    payload["pin"] = json!([2026, 11, 16, 9, 12, 0]);
    payload["events"] = json!([]);
    let mut d = data_from_payload(&payload);
    d.theme = "basic".into();
    d.settings.profile = "lite".into();
    d.settings.show_seconds = show_seconds;
    d.settings.raw = json!({ "timezone": "America/Chicago", "profile": "lite", "pauseWhileOpen": false, "showSeconds": show_seconds });
    let z = Zone::load_named("America/Chicago");
    let start = z.utc_from_local_pick(2026, 11, 16, 9, 0, 0, false);
    d.events = EventsCache::from_value(&json!({ "version": 11, "issues": ["Family"], "events": [
        { "start": start, "end": start + 1_800_000, "title": "Standup", "uid": "uid-standup",
          "cal": { "name": "Test", "color": "#8ab4d4", "owner": "test" } },
    ] }));
    d.health = Health { warnings: vec![HealthWarning {
        key: "calendars".into(), level: "degraded".into(), message: "Calendars are slow".into(),
    }], raw: Value::Null };
    d
}

// ---- the frame recorder ------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Snap {
    t: u64,
    /// The present's own damage rects.
    rects: Vec<[i32; 4]>,
    /// FNV-1a over the calendar port's pixels at present time (the glass, not the scene).
    port: u64,
}

struct FakeHost {
    t: u64,
    base: i64,
    snaps: Vec<Snap>,
    port: [i32; 4],
    /// Raised when virtual time reaches `FIRST_AT`: the loader may answer from then on.
    open: Arc<AtomicBool>,
}

fn fold(d: &[u8], w: usize, r: [i32; 4]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let (x0, y0) = (r[0].max(0) as usize, r[1].max(0) as usize);
    let (x1, y1) = ((r[2].max(0) as usize).min(w), r[3].max(0) as usize);
    for y in y0..y1 {
        for x in (x0..x1).step_by(2) {
            let o = (y * w + x) * 4;
            for c in 0..3 { h ^= d[o + c] as u64; h = h.wrapping_mul(0x0000_0100_0000_01b3); }
        }
    }
    h
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    /// A REAL wall clock: the loop's clock text moves every second, exactly as on the panel.
    fn epoch_ms(&self) -> i64 { self.base + self.t as i64 }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        // The loader runs on its own thread; a little wall time lets it answer between wakes.
        std::thread::sleep(std::time::Duration::from_micros(200));
        if limit != u64::MAX { self.t = limit; }
        if self.t >= FIRST_AT { self.open.store(true, Ordering::Release); }
        Vec::new()
    }

    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        let port = fold(pm.data(), pm.width() as usize, self.port);
        self.snaps.push(Snap { t: self.t, rects: rects.to_vec(), port });
    }
}

fn drive(d: DashboardData, base: i64, run_ms: u64, port: [i32; 4], seed: bool) -> (Vec<Snap>, dashgo_kiosk::kiosk::Summary) {
    let open = Arc::new(AtomicBool::new(seed));
    let mut h = FakeHost { t: 0, base, snaps: Vec::new(), port, open: open.clone() };
    let mut src = live();
    let loader: Loader = Arc::new(move || {
        let wall = std::time::Instant::now();
        while !open.load(Ordering::Acquire) {
            if wall.elapsed() > std::time::Duration::from_secs(30) { panic!("the test never opened the fetch"); }
            std::thread::sleep(std::time::Duration::from_micros(200));
        }
        d.clone()
    });
    let opts = RunOpts { port: None, seconds: Some(run_ms), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut src, Some(loader));
    (h.snaps, sum)
}

/// The calendar port (`regions::detect_scene`) of the scene the loop paints — the block the events
/// and the week's rows live in.
fn port_of(d: &DashboardData) -> [i32; 4] {
    let mut src = live();
    let (sc, _) = src.build(d, T0);
    let g = regions::detect_scene(&sc, &[]).into_iter().find(|g| g.name == "calendar").expect("a calendar region");
    [g.rect[0] as i32 + 2, g.rect[1] as i32 + 2, g.rect[2] as i32 - 2, g.rect[3] as i32 - 2]
}

/// The clock's digit box on the glass (`Clock::detect_scene` of the scene the loop paints).
fn digit_of(d: &DashboardData, at: i64) -> [i32; 4] {
    let mut src = live();
    let (sc, _) = src.build(d, at);
    let c = regions::Clock::detect_scene(&sc).expect("the built clock item");
    [c.rect[0].floor() as i32, c.rect[1].floor() as i32, c.rect[2].ceil() as i32, c.rect[3].ceil() as i32]
}

fn covers(r: &[i32; 4], box_: [i32; 4]) -> bool {
    r[0] <= box_[0] && r[1] <= box_[1] && r[2] >= box_[2] && r[3] >= box_[3]
}

fn top(sum: &dashgo_kiosk::kiosk::Summary, name: &str) -> f64 {
    sum.scrolls.iter().find(|(n, _, _)| *n == name).expect("scroll report").1
}

fn home_of(d: &DashboardData) -> f64 {
    let mut src = live();
    let (sc, _) = src.build(d, T0);
    actions::calendar_home_top(&sc)
}

fn frames(snaps: &[Snap]) -> Vec<(u64, usize)> {
    snaps.iter().map(|s| (s.t, s.rects.len())).collect()
}

fn case(show_seconds: bool, tag: &str) {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir(tag);
    let d = data(show_seconds);
    let port = port_of(&d);
    let (snaps, sum) = drive(d.clone(), T0, FIRST_AT + 2_000, port, false);

    // (0) non-vacuity: the boot frame is on the glass and the loop kept running while the fetch was
    //     in flight (with `showSeconds` on that cadence is visible as once-a-second presents).
    let boot = snaps.first().expect("the boot frame is presented").clone();
    assert_eq!(boot.t, 0, "{tag}: the first present is the boot frame");
    if show_seconds {
        let ticks: Vec<u64> = snaps.iter().map(|s| s.t).filter(|t| *t % 1_000 == 0 && *t > 0 && *t <= FIRST_AT).collect();
        assert!(ticks.len() >= 2, "{tag}: the clock ticked while the fetch was in flight (presents {ticks:?})");
    }

    // (1) the data paint reached the glass: a present at/after the snapshot that covers the port.
    let landed: Vec<u64> = snaps.iter().filter(|s| s.t >= FIRST_AT && s.rects.iter().any(|r| covers(r, port))).map(|s| s.t).collect();
    assert!(!landed.is_empty(),
        "{tag}: the first data snapshot was never PRESENTED — no frame at/after {FIRST_AT}ms covers the calendar port {port:?} \
         (presented: {:?})", frames(&snaps));

    // (2) and it is not the boot frame's pixels: the events are ON THE GLASS.
    let after = snaps.last().expect("a final frame");
    assert_ne!(after.port, boot.port,
        "{tag}: the calendar on the glass is still the empty boot build (port digest unchanged, frames {:?})", frames(&snaps));

    // (3) the re-anchor: the grid opens on the current week and the loop's own report says so.
    let home = home_of(&d);
    assert!((top(&sum, "calendar") - home).abs() <= 1.0, "{tag}: the calendar top {} is not the current week's top {home}", top(&sum, "calendar"));

    // (4) the pixels are the ones a boot that HAD the data paints: the reference run answers the
    //     fetch immediately, so its first data frame is the expected glass.
    let (ref_snaps, _) = drive(d, T0, 600, port, true);
    let want = ref_snaps.iter().rev().find(|s| s.t >= 100).unwrap_or_else(|| panic!("{tag}: the reference run presented no data frame")).port;
    assert_eq!(after.port, want, "{tag}: the frame after the first snapshot differs from the frame a boot with that data paints");
}

/// `showSeconds` ON — the device's setting.
#[test]
fn the_first_data_snapshot_is_presented_with_seconds_on() {
    case(true, "secs");
}

/// `showSeconds` OFF (the compact tier): the data paint must not depend on a 1 Hz present at all.
#[test]
fn the_first_data_snapshot_is_presented_with_seconds_off() {
    case(false, "nosecs");
}

/// `showSeconds` OFF and a minute boundary in the run: the loop wakes once a MINUTE, and that wake
/// is the only thing that can put the new `HH:MM` on the glass.
#[test]
fn a_seconds_less_clock_still_presents_the_minute_rollover() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("minute");
    let z = Zone::load_named("America/Chicago");
    // Five seconds before a minute boundary: the loop must cross it inside the run.
    let base = T0 + (55 - z.local(T0).sec as i64) * 1_000;
    let d = data(false);
    let (snaps, sum) = drive(d.clone(), base, 70_000, port_of(&d), true);
    let boundary = 5_000; // the first whole minute after the boot frame
    assert!(sum.clock_ticks >= 1, "the loop ticked (clock_ticks {})", sum.clock_ticks);
    // The rollover is presented, and the damage names the digit box (a full-frame present from the
    // minute's pixel-shift pass covers it too).
    let digit = digit_of(&d, base + boundary as i64);
    let hit = snaps.iter().find(|s| s.t >= boundary && s.rects.iter().any(|r| covers(r, digit) || covers(r, [0, 0, VP.0 as i32, VP.1 as i32])));
    assert!(hit.is_some(), "the minute rollover presented no frame covering the digit box {digit:?} (presented: {:?})", frames(&snaps));
    // And nothing presented a second-by-second tick in between: with seconds hidden the only wake
    // is the minute (this is the cadence FX91's damage rule must not disturb).
    let inside: Vec<u64> = snaps.iter().map(|s| s.t).filter(|t| *t > FIRST_AT && *t < boundary).collect();
    assert!(inside.is_empty(), "a seconds-less clock repainted inside the minute (presents {inside:?}, frames {:?})", frames(&snaps));
}
