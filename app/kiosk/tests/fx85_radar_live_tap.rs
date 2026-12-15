//! FX85 — the device walk's RADAR bug, part two: the overlay OPENS, yet the owner reports "the
//! radar still does not open" and a device measurement taken AFTER the open shows 0 px changed.
//!
//! What the device log shows (`~/dashboard/logs/openbox-session.log`, one session):
//! * the three presses DO reach the table — `TAP x=1730 y=682 … owner=…section#weather[1]>div#wxnow[0]>div.big[1]`
//!   at t=34919/35130/35341 ms — and a debug build logs `act TripleTap -> Radar`, `open_after=true`;
//! * every press AFTER that leaves no `TAP` line at all: the open surface owns it (`Seam::press`,
//!   `input_route.rs:130-153`) and `overlay::on_tap` (`overlay.rs:364-376`) swallows a press inside
//!   the full-viewport panel without closing, so a repeated triple is silently inert.
//!
//! Two real defects made that read as "nothing happened":
//! 1. the LITE radar's composites land off the loop, but `open_at` cleared `busy` before the first
//!    one existed, so the overlay painted an EMPTY stage (a flat `#0d161f` rectangle, no
//!    `#radarbusy` pill) for the seconds the panel needs — the operator's "does not open";
//! 2. the radar's own backdrop never dismissed it: `radar-overlay.js:225` binds the ROOT
//!    (`bindTap(#radarfull, closeRadar)`), but the native panel is the whole viewport, so the
//!    slot's "outside the panel" rule can never fire and the press was swallowed (0 px on glass).
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use dashgo_kiosk::data::model::EventsCache;
use dashgo_kiosk::data::{radar, DashboardData};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::overlay::OverlaySlot;
use dashgo_kiosk::kiosk::{radar_route, run, Host, LiveScene, Loader, RunOpts, SceneSource};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::data_from_payload;
use serde_json::{json, Value};
use tiny_skia::Pixmap;

const VP: (u32, u32) = (1920, 1080);
const T0: i64 = 1_781_050_400_000;

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn fonts() -> Option<String> {
    match std::env::var("DASHGO_KIOSK_FONTS") {
        Ok(d) => Some(d),
        Err(_) => {
            eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
            None
        }
    }
}

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}

fn state_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("dgfx85-{tag}-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()));
    std::fs::create_dir_all(&d).expect("tmp dir");
    unsafe { std::env::set_var("DASHGO_KIOSK_STATE_DIR", &d) }
    d
}

/// The owner's settings, as read off the device (`profile`, `sidebarWidth`, `rowHeight`, the
/// weather typography/detail mode, 24 h clock with seconds) — the geometry the panel really paints.
fn device_settings() -> Value {
    json!({
        "timezone": "America/Chicago", "profile": "lite", "pauseWhileOpen": false,
        "sidebarWidth": 380, "rowHeight": 245, "fontPreset": "default",
        "weatherTextFont": "readable", "weatherTextSize": -1, "weatherTextWeight": 800,
        "weatherIconStyle": "playful", "weatherDetailMode": "expanded", "showUV": true, "showAQI": true,
        "agendaDays": 14, "weeksAbove": 2, "weeksBelow": 10, "firstDayOfWeek": 0,
        "maxEventsPerCell": 6, "clock24": true, "showSeconds": true,
        "calendarTextSize": 0, "calendarTextWeight": 700
    })
}

fn dev_data() -> DashboardData {
    let mut p: Value = serde_json::from_slice(&std::fs::read(fix("payload/dash.json")).expect("payload")).expect("json");
    p["pin"] = json!([2026, 10, 19, 12, 0, 0]);
    let mut d = data_from_payload(&p);
    d.theme = "basic".into();
    d.settings.profile = "lite".into();
    d.settings.raw = device_settings();
    d.events = EventsCache::default();
    d
}

fn built(d: &DashboardData) -> Scene {
    let mut src = LiveScene::load(VP, &fix("")).expect("live scene");
    src.build(d, T0).0
}

fn box_of(sc: &Scene, needle: &str) -> [f32; 4] {
    sc.items.iter().find(|it| it.owner.as_deref().is_some_and(|o| o.contains(needle))).map(|it| it.bbox)
        .unwrap_or_else(|| panic!("the built scene paints no `{needle}`"))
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
            for c in 0..3 { h ^= d[o + c] as u64; h = h.wrapping_mul(0x0000_0100_0000_01b3); }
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
            if wall.elapsed() > std::time::Duration::from_secs(30) { panic!("the loader never answered"); }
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

fn last_in(snaps: &[Snap], from: u64, to: u64) -> &Snap {
    snaps.iter().rev().find(|s| s.t >= from && s.t < to)
        .unwrap_or_else(|| panic!("no frame presented in [{from},{to}); presented: {:?}", snaps.iter().map(|s| s.t).collect::<Vec<_>>()))
}

fn moved(a: &Snap, b: &Snap) -> usize { a.probe.iter().zip(&b.probe).filter(|(x, y)| x != y).count() }

/// One finger tap: press, a jitter move, release (the panel's own noise).
fn tap(q: &mut Vec<(u64, InputEvent)>, t: u64, id: u32, p: (f64, f64), hold: u64) -> u64 {
    q.push((t, InputEvent::TouchBegin { id, x: p.0, y: p.1, t_ms: t }));
    let at = t + 12;
    q.push((at, InputEvent::TouchUpdate { id, x: p.0 + 2.0, y: p.1 - 2.0, t_ms: at }));
    let end = at + hold;
    q.push((end, InputEvent::TouchEnd { id, x: p.0 + 2.0, y: p.1 - 2.0, t_ms: end }));
    end
}

/// 1. The radar opens with NO picture yet: the panel must say it is loading, not paint a blank
///    stage. RED before FX85: `open_at` cleared `busy` unconditionally, so the final paint had no
///    `#radarbusy` pill and the owner saw an empty rectangle for seconds. Since D52 the kiosk's one
///    radar is the BASE radar, so the property is asserted on it: with no control server no tile can
///    land, and the pill stays up (`has_picture()` false).
#[test]
fn the_radar_says_it_is_loading_until_its_first_picture() {
    let _g = serial();
    let Some(dir) = fonts() else { return };
    radar::use_port(None); // no control server: no tile can be fetched
    let mut rp = Replay::new(load_faces(&dir));
    let mut slot = OverlaySlot::new();
    assert!(radar_route::open(&mut slot, (VP.0 as f64, VP.1 as f64), "balanced", false, &mut rp), "the radar opens");
    let o = slot.active().expect("the radar surface is open");
    let owners: Vec<&str> = o.items().iter().filter_map(|i| i.owner.as_deref()).collect();
    assert!(!slot.radar.as_ref().expect("run").has_picture(), "no tile landed with no server");
    assert!(owners.iter().any(|k| k.contains("#radarbusy")),
        "with no picture yet the stage must paint `#radarbusy`, not a blank stage; owners: {owners:?}");
}

/// 2. The device proof, in-process: the walk's triple on the weather block opens the radar, and a
///    BACKDROP press on the stage (150,600 — outside every control) closes it, returning the frame
///    to the pre-tap one. RED before FX85: the press was swallowed and the liar frame stayed.
#[test]
fn a_backdrop_press_closes_the_open_radar() {
    let _g = serial();
    let Some(_dir) = fonts() else { return };
    let _state = state_dir("backdrop");
    let d = dev_data();
    let sc = built(&d);
    let block = box_of(&sc, "div#wxnow[0]");
    let cal = box_of(&sc, "#calwrap[0]");
    let (cx, cy) = (((block[0] + block[2]) / 2.0) as f64, ((block[1] + block[3]) / 2.0) as f64);
    assert!(cx > block[0] as f64 && cx < block[2] as f64 && cy > block[1] as f64 && cy < block[3] as f64,
        "the walk's press is inside the LIVE #wxnow box {block:?}");
    let rects = vec![[cal[0] as i32 + 2, cal[1] as i32 + 2, cal[2] as i32 - 2, cal[3] as i32 - 2]];
    let mut q = Vec::new();
    // the walk's cadence: three presses inside the block, 0.12 s apart
    let mut t = 900;
    for i in 0..3 { t = tap(&mut q, t, 31 + i, (cx, cy), 60) + 60; }
    // the operator's backdrop press: stage, no control there
    let (bd, backdrop) = (2_400, (150.0, 600.0));
    let _ = tap(&mut q, bd, 41, backdrop, 60);
    let snaps = drive(d, q, rects, bd + 1_200);
    let pre = last_in(&snaps, 900, 1_200).clone();
    let open = last_in(&snaps, 1_200, bd).clone();
    // FX91: the LAST frame at or after the press — the settled glass. This used to demand a frame
    // at `bd + 200`, which only the clock tick's once-a-second digit-box repaint supplied; FX91
    // damages only the run whose text moved, so an idle loop with a pinned wall clock presents
    // nothing on its own. Sampling the newest frame after the press keeps the assertion exactly as
    // strong: a press the open radar swallowed leaves the radar's frame last, which cannot equal
    // `pre`.
    let after = snaps.iter().rev().find(|s| s.t >= bd).cloned().unwrap_or_else(|| panic!(
        "no frame after the backdrop press: the open radar swallowed it (presented: {:?})",
        snaps.iter().map(|s| s.t).collect::<Vec<_>>()));
    assert!(moved(&pre, &open) >= 1, "three presses on `#wxnow` open the radar ({} probes moved)", moved(&pre, &open));
    assert_eq!(moved(&pre, &after), 0,
        "a press on the radar's own backdrop closes it and the frame returns to the pre-tap one ({pre:?} vs {after:?})");
}
