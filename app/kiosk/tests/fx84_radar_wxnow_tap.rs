//! FX84-1 — the device walk's RADAR bug: three taps across the SIDEBAR WEATHER BLOCK
//! (`div#wxnow`, `boot.js:81 bindTripleTap(wxPanel, openRadar, 650)`) never opened the radar on the
//! owner's panel, while the SAME recogniser worked on `.moon` and the message lane.
//!
//! The walk's landings were 170 px apart — inside `#wxnow`'s own box, but far outside the bare 24 px
//! `moveTol`. `tap.js:60-64` sizes the cluster radius from `elm.getBoundingClientRect()` (the
//! element's diagonal), so three presses anywhere on the block cluster. This gate presses the
//! panel's REAL landings through `kiosk::run` and requires the radar overlay on the glass.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::EventsCache;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, LiveScene, Loader, RunOpts, SceneSource, regions, run};
use dashgo_kiosk::render::Scene;
use dashgo_kiosk::scene_build::data_from_payload;
use serde_json::{json, Value};
use tiny_skia::Pixmap;

const VP: (u32, u32) = (1920, 1080);
const T0: i64 = 1_781_050_400_000;

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> { SERIAL.lock().unwrap_or_else(|e| e.into_inner()) }

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

fn state_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("dgfx84-{tag}-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()));
    std::fs::create_dir_all(&d).expect("tmp dir");
    unsafe { std::env::set_var("DASHGO_KIOSK_STATE_DIR", &d) }
    d
}

fn payload() -> Value {
    let mut p: Value = serde_json::from_slice(&std::fs::read(fix("payload/dash.json")).expect("payload")).expect("json");
    p["pin"] = json!([2026, 10, 19, 12, 0, 0]);
    p["events"] = json!([]);
    p
}

fn data() -> DashboardData { from_payload(payload()) }

/// The same dashboard with NO weather payload: the sidebar block is then at its CONTENT height
/// (108 px, `sidebar_wx::wxnow_box`) instead of the 175 px the committed capture shows — the state
/// the device walk's landings straddled. Nothing else about the page moves.
fn data_without_weather() -> DashboardData {
    let mut p = payload();
    p["wx"] = Value::Null;
    p["aqi"] = Value::Null;
    from_payload(p)
}

fn from_payload(p: Value) -> DashboardData {
    let mut d = data_from_payload(&p);
    d.theme = "basic".into();
    d.settings.profile = "lite".into();
    d.settings.raw = json!({ "timezone": "America/Chicago", "profile": "lite", "pauseWhileOpen": false });
    d.events = EventsCache::default();
    d
}

#[derive(Clone, Debug)]
struct Snap { t: u64, probe: Vec<u64> }

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    snaps: Vec<Snap>,
    rects: Vec<[i32; 4]>,
    fetched: Arc<AtomicBool>,
}

fn fold(d: &[u8], w: usize, step: usize, r: [i32; 4]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let x0 = r[0].max(0) as usize;
    let y0 = r[1].max(0) as usize;
    let x1 = (r[2].max(0) as usize).min(w);
    let y1 = r[3].max(0) as usize;
    let mut y = y0;
    while y < y1 {
        let mut x = x0;
        while x < x1 {
            let o = (y * w + x) * 4;
            for c in 0..3 {
                h ^= d[o + c] as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            x += step;
        }
        y += step;
    }
    h
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { T0 }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        self.settle();
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        match self.queue.first().map(|(t, _)| *t) {
            Some(at) if at <= limit => self.t = self.t.max(at),
            _ => {
                std::thread::sleep(std::time::Duration::from_micros(100));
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

    fn present(&mut self, pm: &Pixmap, _rects: &[[i32; 4]]) {
        let d = pm.data();
        let w = pm.width() as usize;
        let probe = self.rects.iter().map(|r| fold(d, w, 2, *r)).collect();
        self.snaps.push(Snap { t: self.t, probe });
    }
}

impl FakeHost {
    fn settle(&self) {
        if self.fetched.load(Ordering::Acquire) { return; }
        let wall = std::time::Instant::now();
        while !self.fetched.load(Ordering::Acquire) {
            if wall.elapsed() > std::time::Duration::from_secs(30) {
                panic!("the loader never answered");
            }
            std::thread::sleep(std::time::Duration::from_micros(200));
        }
    }
}

fn drive(d: DashboardData, q: Vec<(u64, InputEvent)>, rects: Vec<[i32; 4]>, secs: u64) -> Vec<Snap> {
    let fetched = Arc::new(AtomicBool::new(false));
    let mut h = FakeHost { t: 0, queue: q, snaps: Vec::new(), rects, fetched: fetched.clone() };
    let mut src = LiveScene::load(VP, &fix("")).expect("live scene");
    let loader: Loader = Arc::new(move || {
        let d = d.clone();
        fetched.store(true, Ordering::Release);
        d
    });
    let opts = RunOpts { port: None, seconds: Some(secs), scene: None, png: None, messages: None };
    let _ = run(&mut h, &opts, &mut src, Some(loader));
    h.snaps
}

/// FX91: the frame the loop was SHOWING at `t` — the newest present at or before it (every present
/// lands in one persistent pixmap). The one-tap-inert gate used to scan the window `[400,1800)`,
/// which only ever held a frame because the clock tick repainted the digit box every second; FX91
/// damages only the run whose text moved, so an idle loop with a pinned wall clock presents nothing
/// between the events. See `tests/triple_tap_sites.rs::glass` for the same reading.
fn glass(snaps: &[Snap], t: u64) -> &Snap {
    snaps.iter().rev().find(|s| s.t <= t)
        .unwrap_or_else(|| panic!("no frame presented at or before {t}; presented: {:?}", snaps.iter().map(|s| s.t).collect::<Vec<_>>()))
}

/// FX49: the one-tap-inert gate, with the frames in the failure text.
fn assert_inert(failure: &str, before: &Snap, base: &Snap) {
    assert_eq!(moved(before, base), 0, "{failure} (before t={} {:?}, base t={} {:?})", before.t, before.probe, base.t, base.probe);
}

fn moved(a: &Snap, b: &Snap) -> usize { a.probe.iter().zip(&b.probe).filter(|(x, y)| x != y).count() }

/// One finger tap: press, 2-3 jitter moves, release (`triple_tap_sites`' panel noise).
fn tap(q: &mut Vec<(u64, InputEvent)>, t: u64, id: u32, p: (f64, f64), jitter: &[(f64, f64)], hold: u64) -> u64 {
    q.push((t, InputEvent::TouchBegin { id, x: p.0, y: p.1, t_ms: t }));
    let mut at = t;
    for (dx, dy) in jitter {
        at += 12;
        q.push((at, InputEvent::TouchUpdate { id, x: p.0 + dx, y: p.1 + dy, t_ms: at }));
    }
    at += hold;
    let (rx, ry) = jitter.last().map(|(dx, dy)| (p.0 + dx, p.1 + dy)).unwrap_or(p);
    q.push((at, InputEvent::TouchEnd { id, x: rx, y: ry, t_ms: at }));
    at
}

fn box_of(sc: &Scene, needle: &str) -> [f32; 4] {
    sc.items.iter().find(|it| it.owner.as_deref().is_some_and(|o| o.contains(needle))).map(|it| it.bbox)
        .unwrap_or_else(|| panic!("the built scene paints no `{needle}`"))
}

fn built(d: &DashboardData) -> Scene {
    let mut src = LiveScene::load(VP, &fix("")).expect("live scene");
    src.build(d, T0).0
}

/// The walk's landings, replayed through `kiosk::run` on `d`'s scene. The landings are checked
/// against the block's LIVE box — the geometry the panel actually paints, never the capture's rect
/// (`fixtures/visual/scenes/dash_1920x1080.json` pins `#wxnow` at 380x175 for ITS payload).
fn drive_landings(d: DashboardData, tag: &str) {
    let _dir = state_dir(tag);
    let sc = built(&d);
    let block = box_of(&sc, "div#wxnow[0]");
    let landings = [(1730.0, 682.0), (1560.0, 700.0), (1730.0, 682.0)];
    for p in landings {
        assert!(p.0 > block[0] as f64 && p.0 < block[2] as f64 && p.1 > block[1] as f64 && p.1 < block[3] as f64,
            "{tag}: landing {p:?} is inside the LIVE #wxnow box {block:?}");
    }
    let rects = vec![
        [block[0] as i32 + 2, block[1] as i32 + 2, block[2] as i32 - 2, block[3] as i32 - 2],
        {
            let c = box_of(&sc, "#calwrap[0]");
            [c[0] as i32 + 2, c[1] as i32 + 2, c[2] as i32 - 2, c[3] as i32 - 2]
        },
    ];
    let jitter: [&[(f64, f64)]; 3] = [&[(3.0, -2.0)], &[(-4.0, 3.0), (-2.0, 6.0)], &[(2.0, 3.0), (5.0, -5.0)]];
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    // ONE tap first: inert, so a passing triple is the recogniser counting.
    let _ = tap(&mut q, 300, 11, landings[0], jitter[0], 40); // one tap, inert
    // The walk's own cadence: 0.12 s and 0.07 s between the taps.
    let mut t = 1_800;
    let mut id = 21;
    for (i, p) in landings.iter().enumerate() {
        t = tap(&mut q, t, id + i as u32, *p, jitter[i], 40);
        if i + 1 < landings.len() { t += [120, 70][i]; }
    }
    let last = t;
    let snaps = drive(d, q, rects, last + 1_400);
    let before = glass(&snaps, 300).clone();
    assert!(before.t > 0, "{tag}: the first data snapshot never landed");
    let base = glass(&snaps, 1_800).clone();
    assert_inert(&format!("{tag}: one tap on the weather block is inert"), &before, &base);
    let after = snaps.last().cloned().expect("a frame");
    assert!(after.t >= last, "{tag}: a frame was presented for the triple");
    assert!(moved(&base, &after) >= 1,
        "{tag}: three taps inside the #wxnow block open the radar ({} of {} probes moved)",
        moved(&base, &after), base.probe.len());
}

#[test]
fn the_device_landings_on_the_weather_block_open_the_radar() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    drive_landings(data(), "wxland");
}

/// THE DEVICE BUG, as a deterministic case. With no weather payload the block paints at its
/// CONTENT height, so its own box ends between the walk's two landings while the forecast list's
/// container — a LATER sibling, painted over the rounding overlap — starts there. Hit-testing the
/// leaf item rebound the recogniser on every press and the radar never opened; binding on the
/// block's live box keeps all three presses on one surface.
#[test]
fn landings_inside_a_short_weather_block_still_open_the_radar() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let d = data_without_weather();
    let sc = built(&d);
    let block = box_of(&sc, "div#wxnow[0]");
    assert!(block[3] < 720.0, "the empty block is at its content height ({block:?})");
    // The premise: the leaf hit at the walk's second landing is NOT the block any more.
    let leaf = regions::hit(&sc, 1560.0, 700.0).unwrap_or_default();
    assert!(!leaf.contains("div#wxnow"), "the second landing's leaf hit is outside the block: `{leaf}`");
    drive_landings(d, "wxshort");
}