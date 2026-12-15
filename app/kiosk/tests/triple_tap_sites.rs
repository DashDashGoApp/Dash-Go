//! FX21 — the three 1.5.26 `bindTripleTap` sites driven through the LIVE frame loop
//! (`kiosk::run` + the live builder + a `FakeHost`), with the input a real touchscreen
//! produces: XI2 `TouchBegin` → 1-3 `TouchUpdate` moves of 2-6 px → `TouchEnd`, ~150-250 ms
//! between taps (the panel's own finger jitter, not a synthetic dead-centre press).
//!
//! The three sites (`boot.js:79-81`, `health-warning-actions.js:123`):
//! * the moon disc (`#sun > span.moon > svg`) → `openCtrl` (the Dashboard Control console);
//! * `#wxnow` → `openRadar`;
//! * the footer `#stale` pill → the health-warning silence popup.
//!
//! Each test first proves the SAME point is inert on ONE tap (so a passing triple is the
//! recogniser counting, never "a press redraws the frame"), then feeds the triple.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{EventsCache, Health, HealthWarning};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture, TapRouter};
use dashgo_kiosk::kiosk::{Host, LiveScene, Loader, RunOpts, SceneSource, regions, run};
use dashgo_kiosk::render::Scene;
use dashgo_kiosk::scene_build::data_from_payload;
use serde_json::{json, Value};
use tiny_skia::Pixmap;

/// The device panel's tier: `SCENE source=live 1920x1080` on the kiosk log.
const VP: (u32, u32) = (1920, 1080);
/// Midday wall clock (2026-06-08T17:33Z): no night dim, no burn-in shift, deterministic pin.
const T0: i64 = 1_781_050_400_000;
/// The rotator/msgopts state dir is process-global; so is the live scene's font cache.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}

fn state_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("dgfx21-{tag}-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()));
    std::fs::create_dir_all(&d).expect("tmp dir");
    unsafe { std::env::set_var("DASHGO_KIOSK_STATE_DIR", &d) }
    d
}

/// The live builder — the SAME scene source the device runs.
fn live() -> LiveScene {
    LiveScene::load(VP, &fix("")).expect("the live scene source")
}

// ---- the dashboard the taps run on ----------------------------------------------------------

/// `favicon`-free, deterministic data: the shipped wx/aqi payload, a couple of events on the
/// pinned day, ONE stale-calendar issue (so `#stale.show` paints) and ONE degraded health
/// warning (so the pill's triple has a popup to open).
fn data() -> DashboardData {
    let z = dashgo_kiosk::time::tz::Zone::load_named("America/Chicago");
    let mut payload: Value = serde_json::from_slice(&std::fs::read(fix("payload/dash.json")).expect("payload")).expect("json");
    payload["pin"] = json!([2026, 10, 19, 12, 0, 0]);
    payload["events"] = json!([]);
    let mut d = data_from_payload(&payload);
    d.theme = "basic".into();
    d.settings.profile = "lite".into();
    d.settings.raw = json!({ "timezone": "America/Chicago", "profile": "lite", "pauseWhileOpen": false });
    let start = z.utc_from_local_pick(2026, 11, 19, 9, 0, 0, false);
    d.events = EventsCache::from_value(&json!({ "version": 11, "issues": ["Family"], "events": [
        { "start": start, "end": start + 1_800_000, "title": "Standup", "uid": "uid-standup",
          "cal": { "name": "Test", "color": "#8ab4d4", "owner": "test" } },
    ] }));
    d.health = Health { warnings: vec![HealthWarning {
        key: "calendars".into(), level: "degraded".into(), message: "Calendars are slow".into(),
    }], raw: Value::Null };
    d
}

// ---- the frame recorder ---------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Snap {
    t: u64,
    /// One digest per probe rect, in the order the host was built with.
    probe: Vec<u64>,
}

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    snaps: Vec<Snap>,
    rects: Vec<[i32; 4]>,
    /// FX49: raised the moment the loader's answer EXISTS (the worker thread's `send` is what the
    /// loop polls for). `wait_input` below refuses to step virtual time past it.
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
        self.settle(); // FX49: no virtual time passes until the fetch this loop started has answered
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
    /// FX49: hold the virtual clock at the fetch this loop started.
    ///
    /// The loop builds its first scene from `DashboardData::default()` and repaints when the
    /// worker's snapshot lands (frame.rs module doc). Real time does not order that against the
    /// fake clock: `wait_input` advances a whole deadline (100-1000 ms of VIRTUAL time) per 100 us
    /// of real time, so a worker that loses the scheduler race pins its answer arbitrarily far up
    /// the timeline — on two busy cores the first snapshot arrived AFTER t=300, making the
    /// "before" frame the empty boot scaffold (t=0) instead of the painted dashboard, and the
    /// one-tap-inert gate then compared two different scenes (`#wxnow` moved, `left: 1`). The loop
    /// itself is right; this host simply outran it. So virtual time may not pass while an answer
    /// is outstanding. Bounded, so a loader that never answers fails the test, not the suite.
    fn settle(&self) {
        if self.fetched.load(Ordering::Acquire) { return; }
        let wall = std::time::Instant::now();
        while !self.fetched.load(Ordering::Acquire) {
            if wall.elapsed() > std::time::Duration::from_secs(20) {
                panic!("the loader never answered: there is no data snapshot to settle on");
            }
            std::thread::sleep(std::time::Duration::from_micros(200));
        }
    }
}

fn drive(d: DashboardData, q: Vec<(u64, InputEvent)>, rects: Vec<[i32; 4]>, secs: u64) -> Vec<Snap> {
    drive_after(d, q, rects, secs, None)
}

/// `delay` = how long the loader takes (WALL time) to answer — the device's HTTP latency. The
/// loop starts it on its own thread before the first wait, so the answer's real arrival is not
/// something the test may assume; the host's `fetched` flag is what makes it deterministic.
fn drive_after(d: DashboardData, q: Vec<(u64, InputEvent)>, rects: Vec<[i32; 4]>, secs: u64, delay: Option<std::time::Duration>) -> Vec<Snap> {
    let fetched = Arc::new(AtomicBool::new(false));
    let mut h = FakeHost { t: 0, queue: q, snaps: Vec::new(), rects, fetched: fetched.clone() };
    let mut src = live();
    let loader: Loader = Arc::new(move || {
        if let Some(dl) = delay { std::thread::sleep(dl); }
        let d = d.clone();
        fetched.store(true, Ordering::Release);
        d
    });
    let opts = RunOpts { port: None, seconds: Some(secs), scene: None, png: None, messages: None };
    let _ = run(&mut h, &opts, &mut src, Some(loader));
    h.snaps
}

/// The last frame in `[from,to)` — never the t=0 boot scaffold: the loop builds once with EMPTY
/// data and repaints on the first snapshot (frame.rs module doc), so a comparison that reaches
/// back to t=0 would compare the empty scaffold with the dashboard (FX49).
fn last_settled(snaps: &[Snap], from: u64, to: u64) -> Snap {
    let s = last_in(snaps, from, to).clone();
    assert!(s.t > 0, "the last frame in [{from},{to}) is the t=0 boot scaffold: the first data snapshot never landed");
    s
}

fn last_in(snaps: &[Snap], from: u64, to: u64) -> &Snap {
    snaps.iter().rev().find(|s| s.t >= from && s.t < to).unwrap_or_else(|| {
        panic!("no frame presented in [{from},{to}); presented: {:?}", snaps.iter().map(|s| s.t).collect::<Vec<_>>())
    })
}

/// How many probe rects moved between two frames.
fn moved(a: &Snap, b: &Snap) -> usize {
    a.probe.iter().zip(&b.probe).filter(|(x, y)| x != y).count()
}

/// The frame the loop was SHOWING at `t`: the NEWEST present at or before it. Presents paint into
/// one persistent pixmap, so that frame IS the glass at `t` — and when the loop has nothing to
/// paint it presents nothing and the glass simply stays.
///
/// FX93: this replaces the window scan these gates used to make (`last_in(snaps, 400, 1800)`). That
/// scan demanded a frame inside the window, and the only frame it could ever find there was the
/// clock tick's once-a-second repaint — a repaint the tick only performed because it damaged the
/// digit box whether or not it had moved. The assertion was never about the tick: it is "the frame
/// the event starts from is still the pre-event one".
fn glass(snaps: &[Snap], t: u64) -> &Snap {
    snaps.iter().rev().find(|s| s.t <= t).unwrap_or_else(|| {
        panic!("no frame presented at or before {t}; presented: {:?}", snaps.iter().map(|s| s.t).collect::<Vec<_>>())
    })
}

/// FX49: the "one tap is inert" gate, with the frames in the failure text (a load-sensitive flake
/// has to say WHICH probe moved and at what virtual time).
fn assert_inert(failure: &str, before: &Snap, base: &Snap) {
    assert_eq!(moved(before, base), 0, "{failure} (before t={} {:?}, base t={} {:?})", before.t, before.probe, base.t, base.probe);
}

// ---- synthetic touch -------------------------------------------------------------------------

/// One finger tap: `TouchBegin`, 1-3 `TouchUpdate` moves of 2-6 px (the panel's noise), then
/// `TouchEnd` where the finger actually lifted. Returns the release time.
fn tap(q: &mut Vec<(u64, InputEvent)>, t: u64, id: u32, p: (f64, f64), jitter: &[(f64, f64)]) -> u64 {
    q.push((t, InputEvent::TouchBegin { id, x: p.0, y: p.1, t_ms: t }));
    let mut at = t;
    for (dx, dy) in jitter {
        at += 18;
        q.push((at, InputEvent::TouchUpdate { id, x: p.0 + dx, y: p.1 + dy, t_ms: at }));
    }
    at += 30;
    let (rx, ry) = jitter.last().map(|(dx, dy)| (p.0 + dx, p.1 + dy)).unwrap_or(p);
    q.push((at, InputEvent::TouchEnd { id, x: rx, y: ry, t_ms: at }));
    at
}

/// `n` taps on `pts` — each with its own jitter — `gap` ms between one release and the next
/// press. Returns the last release time.
fn taps(q: &mut Vec<(u64, InputEvent)>, t0: u64, id0: u32, pts: &[(f64, f64)], jitter: &[&[(f64, f64)]], gap: u64) -> u64 {
    let mut t = t0;
    for (i, p) in pts.iter().enumerate() {
        t = tap(q, t, id0 + i as u32, *p, jitter.get(i).copied().unwrap_or(&[]));
        if i + 1 < pts.len() { t += gap; }
    }
    t
}

// ---- geometry, read off the built scene (never a literal pixel) ------------------------------

fn centre(r: [f32; 4]) -> (f64, f64) { ((r[0] + r[2]) as f64 / 2.0, (r[1] + r[3]) as f64 / 2.0) }

/// The painted box (`[x0, y0, x1, y1]`) of the FIRST item whose owner key CONTAINS `needle` — a
/// box or an SVG item (the moon disc is `Kind::Svg`; `box_items` would not see it), and for an
/// element the first match is the element's own box in paint order.
fn box_of(sc: &Scene, needle: &str) -> [f32; 4] {
    sc.items.iter().find(|it| it.owner.as_deref().is_some_and(|o| o.contains(needle))).map(|it| it.bbox)
        .unwrap_or_else(|| panic!("the built scene paints no `{needle}`"))
}

struct Sites {
    /// Three points on the moon DISC, each hit-testing to the moon (`#sun > .moon > svg`).
    moon: Vec<(f64, f64)>,
    /// Three points on DIFFERENT children of `#wxnow` (the element `bindTripleTap` binds).
    wx: Vec<(f64, f64)>,
    /// Three points on the `#stale` pill (its box and its two painted lines).
    stale: Vec<(f64, f64)>,
    /// The probe rects the assertions compare: every one is OUTSIDE the clock's rect (a tick
    /// alone cannot move one) and outside the rotating message lane (a rotation cannot either).
    probes: Vec<[i32; 4]>,
}

/// Up to `n` points inside `mark` whose HIT leaf keys all differ — the owner's real finger
/// landing on different children of one bound element.
fn distinct_points(sc: &Scene, mark: &str, n: usize) -> Vec<((f64, f64), String)> {
    let mut out: Vec<((f64, f64), String)> = Vec::new();
    for it in sc.items.iter() {
        let Some(owner) = it.owner.as_deref() else { continue };
        if !owner.contains(mark) { continue; }
        let (x, y) = centre(it.bbox);
        let Some(hit) = regions::hit(sc, x, y) else { continue };
        if !hit.contains(mark) || out.iter().any(|(_, k)| *k == hit) { continue; }
        out.push(((x, y), hit));
        if out.len() == n { break; }
    }
    out
}

fn sites(sc: &Scene) -> Sites {
    let moon_box = box_of(sc, "span.moon[0]>svg");
    // Three landings on one 84 px disc: dead centre and two off-centre points a finger reaches.
    let (mx, my) = centre(moon_box);
    let (w, h) = ((moon_box[2] - moon_box[0]) as f64, (moon_box[3] - moon_box[1]) as f64);
    let moon: Vec<(f64, f64)> = [(0.0, 0.0), (0.18, -0.12), (-0.16, 0.14)]
        .iter().map(|(fx, fy)| (mx + fx * w, my + fy * h)).collect();
    for p in &moon {
        let hit = regions::hit(sc, p.0, p.1).unwrap_or_default();
        assert!(hit.contains("span.moon[0]"), "moon point {p:?} hits `{hit}`");
    }
    let wx: Vec<(f64, f64)> = distinct_points(sc, "div#wxnow", 3).into_iter().map(|(p, _)| p).collect();
    assert_eq!(wx.len(), 3, "the built `#wxnow` paints three distinct children: {wx:?}");
    let stale_box = box_of(sc, "button.show#stale[2]");
    let (sx, sy) = centre(stale_box);
    let stale: Vec<(f64, f64)> = [(sx, sy), (sx - (stale_box[2] - stale_box[0]) as f64 * 0.3, sy), (sx + 8.0, sy - 3.0)].to_vec();
    for p in &stale {
        let hit = regions::hit(sc, p.0, p.1).unwrap_or_default();
        assert!(hit.contains("stale"), "stale point {p:?} hits `{hit}`");
    }
    let rect = |b: [f32; 4]| [b[0] as i32 + 2, b[1] as i32 + 2, b[2] as i32 - 2, b[3] as i32 - 2];
    let probes = vec![
        rect(moon_box),
        rect(box_of(sc, "#wxnow[0]")),
        rect(box_of(sc, "#calwrap[0]")),
        rect(box_of(sc, "#agenda[0]")),
    ];
    Sites { moon, wx, stale, probes }
}

/// The scene the loop itself will paint (built the same way, from the same data).
fn built(d: &DashboardData) -> Scene {
    let mut src = live();
    let (sc, _) = src.build(d, T0);
    sc
}

fn site(tag: &str) -> (Sites, DashboardData) {
    let d = data();
    let sc = built(&d);
    let s = sites(&sc);
    // Non-vacuity: the live build really paints all three bound elements.
    assert!(s.moon.len() == 3 && s.wx.len() == 3 && s.stale.len() == 3, "{tag}: {s:?}", s = (s.moon.len(), s.wx.len(), s.stale.len()));
    (s, d)
}

#[test]
fn a_moon_triple_opens_the_dashboard_console() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("moon");
    let (s, d) = site("moon");
    let jitter: [&[(f64, f64)]; 3] = [&[(3.0, -2.0), (5.0, -4.0)], &[(-4.0, 3.0), (-6.0, 2.0), (-2.0, 6.0)], &[(2.0, 3.0)]];
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    let _ = taps(&mut q, 300, 21, &s.moon[..1], &jitter[..1], 0); // one tap, inert
    let last = taps(&mut q, 1_800, 31, &s.moon, &jitter, 200);
    let snaps = drive(d, q, s.probes.clone(), last + 1_400);
    let before = last_settled(&snaps, 0, 300);
    let base = glass(&snaps, 1_800).clone();
    assert_inert("one tap on the moon is inert", &before, &base);
    let after = snaps.last().cloned().expect("a frame");
    assert!(after.t >= last, "a frame was presented for the triple (t={} < the last release {last})", after.t);
    assert!(moved(&base, &after) >= 2, "a triple tap on the moon opens Dashboard Control ({} of {} probe digests moved: before {base:?} after {after:?})", moved(&base, &after), base.probe.len());
}

/// FX49 — the load-sensitive flake as a DETERMINISTIC gate. Under load the first data snapshot
/// can arrive late on its worker thread; the loop's virtual clock used to race past t=300 while it
/// was still in flight, so `before` was the empty t=0 boot scaffold and the one-tap-inert gate
/// compared it with the painted dashboard (`#wxnow` moved, 1 of 4 probes). A loader that takes
/// 1.5 s of WALL time to answer — the device's own HTTP latency, held still — reproduces that race
/// on every run instead of one in three.
#[test]
fn a_slow_first_snapshot_still_leaves_the_one_tap_inert() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("slowfetch");
    let (s, d) = site("slowfetch");
    let jitter: [&[(f64, f64)]; 3] = [&[(3.0, -2.0), (5.0, -4.0)], &[(-4.0, 3.0), (-6.0, 2.0), (2.0, 6.0)], &[(2.0, 3.0)]];
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    let _ = taps(&mut q, 300, 91, &s.moon[..1], &jitter[..1], 0); // one tap while the fetch is in flight
    let snaps = drive_after(d, q, s.probes.clone(), 1_600, Some(std::time::Duration::from_millis(1_500)));
    let before = last_settled(&snaps, 0, 300);
    let base = glass(&snaps, 1_600).clone();
    assert_inert("one tap on the moon is inert while the first snapshot is still in flight", &before, &base);
}

#[test]
fn a_wxnow_triple_opens_the_radar() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("wx");
    let (s, d) = site("wx");
    let jitter: [&[(f64, f64)]; 3] = [&[(4.0, 2.0)], &[(-3.0, -5.0), (-6.0, -2.0)], &[(2.0, -3.0), (5.0, -5.0)]];
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    let _ = taps(&mut q, 300, 41, &s.wx[..1], &jitter[..1], 0); // one tap, inert
    let last = taps(&mut q, 1_800, 51, &s.wx, &jitter, 200);
    let snaps = drive(d, q, s.probes.clone(), last + 1_400);
    let before = last_settled(&snaps, 0, 300);
    let base = glass(&snaps, 1_800).clone();
    assert_inert("one tap on #wxnow is inert", &before, &base);
    let after = snaps.last().cloned().expect("a frame");
    assert!(after.t >= last, "a frame was presented for the triple (t={} < the last release {last})", after.t);
    assert!(moved(&base, &after) >= 2, "a triple tap on #wxnow opens the radar ({} probe digests moved: before {base:?} after {after:?})", moved(&base, &after));
}

#[test]
fn a_stale_pill_triple_opens_the_health_silence_popup() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("stale");
    let (s, d) = site("stale");
    let jitter: [&[(f64, f64)]; 3] = [&[(2.0, 2.0), (4.0, 4.0)], &[(-3.0, -2.0)], &[(3.0, -2.0), (5.0, 1.0)]];
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    let _ = taps(&mut q, 300, 61, &s.stale[..1], &jitter[..1], 0); // one tap, inert
    let last = taps(&mut q, 1_800, 71, &s.stale, &jitter, 200);
    let snaps = drive(d, q, s.probes.clone(), last + 1_400);
    let before = last_settled(&snaps, 0, 300);
    let base = glass(&snaps, 1_800).clone();
    assert_inert("one tap on the footer pill is inert", &before, &base);
    let after = snaps.last().cloned().expect("a frame");
    assert!(after.t >= last, "a frame was presented for the triple (t={} < the last release {last})", after.t);
    assert!(moved(&base, &after) >= 1, "a triple tap on the footer pill opens the health popup ({} probe digests moved: before {base:?} after {after:?})", moved(&base, &after));
}

/// A triple spaced PAST the site's gap (`bindTripleTap`'s 650/700 ms) is not a triple: the
/// three presses are three separate single taps and nothing opens.
#[test]
fn taps_spaced_past_the_gap_open_nothing() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("slow");
    let (s, d) = site("slow");
    let jitter: [&[(f64, f64)]; 3] = [&[(3.0, -2.0)], &[(-4.0, 3.0)], &[(2.0, 3.0)]];
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    let last = taps(&mut q, 1_200, 81, &s.moon, &jitter, 900);
    let snaps = drive(d, q, s.probes.clone(), last + 1_400);
    let base = last_settled(&snaps, 0, 1_200);
    // Not a triple, so nothing opens: no frame after the first press carries a new picture, and the
    // glass at the end of the run is still the pre-tap dashboard.
    let after = glass(&snaps, last + 1_400);
    assert_inert("three taps 900 ms apart are not a triple", &base, after);
}

/// The recogniser level of the same three sites: the bound key a triple clusters on, the gesture
/// that fires, and the row it resolves to. FX21's defect showed here first — the moon's machine
/// was sized 0x0 (its `span.moon` paints no item of its own, only the `<svg>` child), so the third
/// press fell outside the bare 24 px `moveTol` and no gesture ever fired.
#[test]
fn every_triple_site_binds_its_element_and_resolves() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let d = data();
    let sc = built(&d);
    let s = sites(&sc);
    let today = Date::new(2026, 6, 8); // `T0` in the device zone
    // The fourth binding (`messages-options.js:212`, `gap:800,moveTol:32` on `#compliment`): three
    // presses on the lane's OWN surfaces (`#comptext` lines, the lane box), never on the three
    // elements it ignores (`#sun`, `#stale`, `.cb-launch`).
    let mut lane: Vec<(f64, f64)> = distinct_points(&sc, "#compliment[1]", 8).into_iter()
        .filter(|(_, k)| !k.contains("#sun") && !k.contains("stale") && !k.contains("cblaunch"))
        .map(|(p, _)| p).take(3).collect();
    // The lane's message text is the only one of its own surfaces left once `#sun`, `#stale` and
    // the launcher are excluded (both are ignored by `shouldIgnoreStart`); its lines can be a
    // single run, so repeat the first point rather than drop the audit.
    while !lane.is_empty() && lane.len() < 3 { lane.push(lane[0]); }
    for (pts, want_key, want) in [
        (&s.moon, "span.moon[0]", Action::Control),
        (&s.wx, "div#wxnow[0]", Action::Radar),
        (&s.stale, "button.show#stale[2]", Action::HealthWarning),
        (&lane, "section.has-app-launcher#compliment[1]", Action::MessageOptions),
    ] {
        if pts.len() < 3 {
            eprintln!("SKIP `{want_key}`: the scene paints fewer than three distinct children");
            continue;
        }
        let mut r = TapRouter::new();
        let mut got = Vec::new();
        for (i, p) in pts.iter().enumerate() {
            let t = 1_000 + i as u64 * 200;
            got.extend(r.feed(&InputEvent::TouchBegin { id: 5, x: p.0, y: p.1, t_ms: t }, &sc, &[]));
            got.extend(r.feed(&InputEvent::TouchEnd { id: 5, x: p.0 + 3.0, y: p.1 - 2.0, t_ms: t + 60 }, &sc, &[]));
        }
        assert_eq!(got.len(), 1, "exactly one gesture over `{want_key}`, got {got:?}");
        let (key, g) = &got[0];
        assert!(key.ends_with(want_key), "the triple clusters on the BOUND element (`{want_key}`), got `{key}`");
        assert_eq!(*g, TapGesture::TripleTap, "`{want_key}`");
        assert_eq!(actions::resolve(&sc, today, key, *g), Some(want), "`{want_key}` row");
    }
}
