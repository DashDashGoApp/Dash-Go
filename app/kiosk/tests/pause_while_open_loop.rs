//! F27b-2 — `pauseWhileOpen` THROUGH THE REAL LOOP: what 1.5.26 holds while a surface is up, and
//! what it deliberately keeps running.
//!
//! 1.5.26 semantics (all cited):
//! * `tickClock` returns at its FIRST line while paused (`clock.js:25-26`) — only the clock TEXT is
//!   held. The once-a-minute pass is a SEPARATE 60 s interval (`boot.js:105-125`:
//!   `applyNightDim(); updateStale(); applyPixelShift(); checkTheme()` plus the day rollover's
//!   `renderCalendar(); renderAgenda();`) and it is deferred ONLY for the chalkboard
//!   (`deferDashboardWork("minute-visuals", …)`, `map-interactive.js:20-32`) — under every other
//!   surface night dim, pixel shift and the day rollover keep running.
//! * the rotation re-polls every 5 s while held (`messages-rotation.js:18-19`) and re-arms nothing
//!   on open/close; `resumeUiAfterOverlay` (`map-interactive.js:49-54`) touches the clock and the
//!   deferred work only. The 3 s re-arm (`messages-core.js:273`) belongs to the message long-press
//!   pause, NOT to closing an overlay.
//! * `openScrim` → `pauseUiAnimations` (`popup-overlays.js:182`) → `pauseComplimentMotion`
//!   (`messages-core.js:248-252`): a fade in flight is settled at once, and the swap's own paused
//!   branch (`messages-rotation.js:35-44`) states the intent — discard the pick, keep the previous
//!   text visible, re-poll 5 s.
//!
//! Harness: the real `kiosk::run` over a `LiveScene` build with a fake host (the wall clock follows
//! the virtual one), presses injected through `Host::wait_input` — the loop's own input path. The
//! operator in the host decides WHEN something happens, so every test asserts relations between
//! measured frames, never against a guessed fetch latency. All payloads are synthetic (privacy).
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{Messages, Settings};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::msglane::{self, Lane};
use dashgo_kiosk::kiosk::overlay::compose;
use dashgo_kiosk::kiosk::regions::{self, Clock};
use dashgo_kiosk::kiosk::rotator::lane_multiplier;
use dashgo_kiosk::kiosk::{Host, LiveScene, Loader, RunOpts, SceneSource, run};
use dashgo_kiosk::render::{Replay, Scene, load_faces};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed_calendar::sb_fit;
use serde_json::json;
use tiny_skia::Pixmap;

/// 2026-06-10T00:13:20Z — the pinned wall clock. It is mid-morning/evening in the device zone (no
/// night dim either way), and the loop's first minute tick (60 000 ms of monotonic time) crosses a
/// wall minute, which is all the (a) gates need.
const T0: i64 = 1_781_050_400_000;
const VP: [i32; 2] = [1920, 1080];

/// The first epoch on a whole minute (>= `from`) at which the LOCAL DAY has changed — i.e. some
/// instant within one minute after the next local midnight. Derived from the zone the loop itself
/// uses (`Zone::load_default`), so the rollover test never guesses a DST offset.
fn next_day_start(z: &Zone, from: i64) -> i64 {
    let day = |t: i64| { let l = z.local(t); (l.year, l.month, l.day) };
    let d0 = day(from);
    let mut t = from;
    loop {
        t += 60_000;
        if day(t) != d0 { return t; }
    }
}

/// `DASHGO_KIOSK_STATE_DIR` and the message-options global are process-wide: one run at a time.
static SERIAL: Mutex<()> = Mutex::new(());
fn serial() -> MutexGuard<'static, ()> { SERIAL.lock().unwrap_or_else(|e| e.into_inner()) }

fn fonts() -> Option<String> {
    match std::env::var("DASHGO_KIOSK_FONTS") {
        Ok(f) => Some(f),
        Err(_) => { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)"); None }
    }
}

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "dgrun-f27b2-{tag}-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()));
    std::fs::create_dir_all(&d).expect("tmp dir");
    d
}

/// Synthetic dashboard: `texts` are the only compliments; the refresh intervals are an hour out, so
/// inside a run only the loop's own work can present.
fn data(texts: &[&str], dwell_s: u64, fade_ms: u64, show_secs: bool, pause: bool) -> DashboardData {
    let mut d = DashboardData::default();
    let mut m = Messages::compliments_from_value(&json!({
        "total": texts.len(),
        "messages": texts.iter().map(|t| json!({ "text": t, "origin": "custom" })).collect::<Vec<_>>(),
    }));
    m.raw_message_cache = json!({ "items": [] });
    d.messages = m;
    d.settings = Settings::from_value(&json!({
        "complimentSeconds": dwell_s,
        "complimentMaxSeconds": dwell_s,
        "complimentFadeMs": fade_ms,
        "complimentProfile": "balanced",
        "showSeconds": show_secs,
        "clock24": true,
        "refreshCalMinutes": 600,
        "refreshWxMinutes": 600,
    }));
    d.events.raw = json!({ "events": [] });
    d.pause_while_open = pause;
    d
}

/// One presented frame: when, what rects, whether it was the whole page, and the pixels of the
/// two boxes every assertion is about.
struct Pres {
    t: u64,
    rects: Vec<[i32; 4]>,
    full: bool,
    clock_px: Vec<u8>,
    lane_px: Vec<u8>,
    /// the message the options popup would describe at this present
    shown: String,
}

type Q = Vec<(u64, InputEvent)>;

struct FakeHost {
    t: u64,
    base_epoch: i64,
    q: Q,
    pres: Vec<Pres>,
    clock: [i32; 4],
    lane: [i32; 4],
    /// the next time the operator wants a look-in (it can be far past the loop's own deadline)
    att: Option<u64>,
    /// the operator: called at every frame boundary; returns when it next wants to run
    hook: Option<Box<dyn FnMut(u64, &mut Q) -> Option<u64>>>,
}

fn copy_box(pm: &Pixmap, r: [i32; 4]) -> Vec<u8> {
    let w = pm.width() as usize;
    let (bw, bh) = ((r[2] - r[0]) as usize, (r[3] - r[1]) as usize);
    let mut out = Vec::with_capacity(bw * bh * 4);
    for y in r[1]..r[3] {
        let o = (y as usize * w + r[0] as usize) * 4;
        out.extend_from_slice(&pm.data()[o..o + bw * 4]);
    }
    out
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { self.base_epoch + self.t as i64 }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let mut limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        if let Some(a) = self.att { limit = limit.min(a.max(self.t + 1)); }
        let mut out = Vec::new();
        loop {
            if let Some(h) = self.hook.as_mut() {
                self.att = h(self.t, &mut self.q);
                if let Some(a) = self.att { limit = limit.min(a.max(self.t + 1)); }
            }
            while self.q.first().is_some_and(|(t, _)| *t <= self.t) {
                out.push(self.q.remove(0).1);
            }
            match self.q.first().map(|(t, _)| *t) {
                Some(at) if at <= limit => { self.t = at; }
                _ => break,
            }
        }
        if out.is_empty() {
            std::thread::sleep(std::time::Duration::from_micros(200)); // let the fetch thread run
            if limit != u64::MAX { self.t = limit; }
        }
        out
    }
    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        let full = rects.iter().any(|r| r[2] - r[0] >= 1900 && r[3] - r[1] >= 1060);
        self.pres.push(Pres {
            t: self.t,
            rects: rects.to_vec(),
            full,
            clock_px: copy_box(pm, self.clock),
            lane_px: copy_box(pm, self.lane),
            shown: dashgo_kiosk::kiosk::msgopts::shown("").text,
        });
    }
}

fn press(q: &mut Q, t: u64, x: f64, y: f64) {
    q.push((t, InputEvent::PointerDown { button: 1, x, y, t_ms: t }));
    q.push((t + 30, InputEvent::PointerUp { button: 1, x, y, t_ms: t + 30 }));
}

fn centre(r: [f32; 4]) -> (f64, f64) { ((r[0] + r[2]) as f64 / 2.0, (r[1] + r[3]) as f64 / 2.0) }

/// The built dashboard's boxes the tests press: the lane's launcher button (`#cblaunch`, which
/// opens the app launcher — `boot.js:83`) and the clock/lane boxes the assertions read.
struct Geom {
    sc: Scene,
    lane: Lane,
    clock: Clock,
    launch: [f32; 4],
    clock_box: [i32; 4],
    lane_box: [i32; 4],
}

fn geometry(d: &DashboardData) -> Geom {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual");
    let mut src = LiveScene::load((1920, 1080), &fixtures).expect("live scene source");
    let (sc, _) = src.build(d, T0);
    let lane = Lane::detect_scene(&sc, &sb_fit(1920.0, 1080.0)).expect("the builder paints the lane");
    let clock = Clock::detect_scene(&sc).expect("the builder paints the clock");
    let launch = sc.items.iter()
        .find(|i| i.owner.as_deref().is_some_and(|o| o.contains("button.cb-launch#cblaunch")))
        .map(|i| i.bbox).expect("the lane paints #cblaunch");
    let cr = regions::rect_damage(clock.rect, VP).expect("the clock box on screen");
    let lane_box = [lane.rect[0].floor() as i32 - 2, lane.rect[1].floor() as i32 - 2,
                    lane.rect[2].ceil() as i32 + 2, lane.rect[3].ceil() as i32 + 2];
    Geom {
        sc, lane, clock, launch,
        clock_box: [cr[0] - 1, cr[1] - 1, cr[2] + 1, cr[3] + 1],
        lane_box,
    }
}

/// Scene source that never refreshes sectionwise (so a day rollover takes the FULL rebuild path)
/// and records the wall clock of every build.
struct Counting { inner: LiveScene, epochs: Arc<Mutex<Vec<i64>>> }

impl SceneSource for Counting {
    fn build(&mut self, d: &DashboardData, epoch: i64) -> (Scene, f64) {
        self.epochs.lock().unwrap().push(epoch);
        self.inner.build(d, epoch)
    }
    fn refresh(&mut self, _d: &DashboardData, _e: i64) -> Option<dashgo_kiosk::kiosk::host::Refresh> { None }
    fn styles(&self) -> Option<&dashgo_kiosk::visual::styles::StyleTable> { self.inner.styles() }
}

fn drive(tag: &str, d: &DashboardData, t0: i64, run_ms: u64, hook: Box<dyn FnMut(u64, &mut Q) -> Option<u64>>)
    -> (FakeHost, dashgo_kiosk::kiosk::summary::Summary, Arc<Mutex<Vec<i64>>>) {
    let dir = tmpdir(tag);
    unsafe { std::env::set_var("DASHGO_KIOSK_STATE_DIR", &dir) };
    dashgo_kiosk::kiosk::msgopts::forget(); // the options global outlives one run
    let g = geometry(d);
    let mut h = FakeHost {
        t: 0, base_epoch: t0, q: Vec::new(), pres: Vec::new(),
        clock: g.clock_box, lane: g.lane_box, att: None, hook: Some(hook),
    };
    let epochs = Arc::new(Mutex::new(Vec::new()));
    let mut src = Counting {
        inner: LiveScene::load((1920, 1080), &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual"))
            .expect("live scene source"),
        epochs: epochs.clone(),
    };
    let dd = d.clone();
    let loader: Loader = Arc::new(move || dd.clone());
    let opts = RunOpts { port: None, seconds: Some(run_ms), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut src, Some(loader));
    (h, sum, epochs)
}

/// Does this present repaint part of `b` without being a whole-page paint (a whole-page paint is
/// the once-a-minute dim/shift pass, which 1.5.26 keeps running under a surface)?
fn touches(p: &Pres, b: [i32; 4]) -> bool {
    !p.full && p.rects.iter().any(|r| r[0] <= b[2] && b[0] <= r[2] && r[1] <= b[3] && b[1] <= r[3])
}

/// The lane repainted, and not by a whole-page paint.
fn lane_touch(p: &Pres, b: [i32; 4]) -> bool {
    !p.full && p.rects.iter().any(|r| r[0] >= b[0] && r[1] >= b[1] && r[2] <= b[2] && r[3] <= b[3])
}

/// The launcher's opener and a press outside its panel, as the operator would make them.
fn open_launcher(now: u64, q: &mut Q, launch: [f32; 4]) {
    let (x, y) = centre(launch);
    press(q, now + 40, x, y);
}
fn close_surface(now: u64, q: &mut Q) { press(q, now + 40, 4.0, 4.0); }

/// Every rotation the run made: the frame where the options popup's item CHANGED (a pick), with
/// the text it changed to. "" (nothing picked yet, or a discarded pick) is not a rotation.
fn picks(h: &FakeHost) -> Vec<(u64, String)> {
    let mut out = Vec::new();
    let mut last = String::new();
    for p in &h.pres {
        if p.shown != last {
            if !p.shown.is_empty() { out.push((p.t, p.shown.clone())); }
            last = p.shown.clone();
        }
    }
    out
}

fn times(h: &FakeHost) -> Vec<(u64, bool)> { h.pres.iter().map(|p| (p.t, p.full)).collect() }

/// `None` when the two pixel blocks are equal, else a one-line difference.
fn px_diff(a: &[u8], b: &[u8]) -> Option<String> {
    if a == b { return None; }
    let at = a.iter().zip(b).position(|(x, y)| x != y).unwrap_or(0);
    let n = a.iter().zip(b).filter(|(x, y)| x != y).count();
    Some(format!("{n} of {} bytes differ, first at byte {at}", a.len()))
}

/// The pixels `epoch`'s clock text paints into the clock box, sampled at `box - off` (the frame the
/// host is handed is translated by the burn-in offset, `display_modes::Modes::present`).
fn clock_paint(g: &Geom, epoch: i64, fdir: &str, off: (i32, i32)) -> Vec<u8> {
    let z = Zone::load_default();
    let (text, secs, ap) = regions::clock_runs(&z, epoch, true, false);
    let mut rp = Replay::new(load_faces(fdir));
    let sc = compose(&g.sc, &[], Some(&g.clock), &text, &secs, &ap, &[], None);
    rp.paint(&sc);
    let b = g.clock_box;
    copy_box(&rp.pm, [b[0] - off.0, b[1] - off.1, b[2] - off.0, b[3] - off.1])
}

/// The pixels the lane paints for `text`, from the same planner + composer the loop uses.
fn lane_paint(g: &Geom, text: &str, mult: f64, fdir: &str) -> Vec<u8> {
    let mut rp = Replay::new(load_faces(fdir));
    let items = g.lane.items_plan(&mut rp, text, false, mult);
    let sc = compose(&g.sc, &[], None, "", "", "", &items, Some(&g.lane));
    rp.paint(&sc);
    copy_box(&rp.pm, g.lane_box)
}

// ───────────────────────────────────────────── (a) the clock ───────────────────────────────────

/// 1.5.26 holds the clock TEXT (`clock.js:25-26`) but NOT the once-a-minute pass (`boot.js:105-125`),
/// which is deferred only for the chalkboard (`map-interactive.js:20-32`). Bug at 1f271ba: pushing
/// `next_clock` past every second of the hold also swallowed the minute's dim/shift repaint.
#[test]
fn a_minute_boundary_while_a_surface_is_open_still_runs_the_dim_shift_pass() {
    let _g = serial();
    let Some(fdir) = fonts() else { return };
    let d = data(&["Message one", "Message two"], 600, 0, false, true);
    let launch = geometry(&d).launch;
    let (mut opened, mut closed) = (false, false);
    let hook = Box::new(move |now: u64, q: &mut Q| -> Option<u64> {
        if !opened {
            if now < 2_000 { return Some(2_000); }
            open_launcher(now, q, launch);
            opened = true;
        }
        if !closed {
            if now < 70_300 { return Some(70_300); }
            close_surface(now, q);
            closed = true;
        }
        None
    });
    let (h, _sum, _) = drive("minute", &d, T0, 76_000, hook);
    let g = geometry(&d);
    assert!(h.pres.iter().any(|p| p.full && (2_040..3_000).contains(&p.t)),
        "the launcher never opened; frames: {:?}", times(&h));
    // 1. the clock TEXT is held: nothing repaints the clock box while the surface is open
    let hits: Vec<u64> = h.pres.iter().filter(|p| p.t > 2_100 && p.t < 70_300 && touches(p, g.clock_box)).map(|p| p.t).collect();
    assert!(hits.is_empty(), "the clock repainted under the open surface at {hits:?}");
    // 2. the once-a-minute pass still runs: the 60 s tick repaints the WHOLE page (the dim/shift
    //    composite, `boot.js:122`) while the clock text stays held. The scrim of the open surface
    //    covers every pixel, so the damage is the observable — mutation M1 pins that this pass is
    //    what produces it.
    let around: Vec<(u64, bool)> = h.pres.iter().filter(|p| (59_000..70_000).contains(&p.t)).map(|p| (p.t, p.full)).collect();
    assert!(around.iter().any(|(t, full)| *full && (59_900..=60_500).contains(t)),
        "no dim/shift pass at the 60 s boundary while the surface was open; frames then: {around:?}");
}

/// The day rollover (`boot.js:110-121`: renderCalendar/renderAgenda) is NOT held either.
#[test]
fn a_day_rollover_while_a_surface_is_open_still_rebuilds_the_dashboard() {
    let _g = serial();
    let Some(fdir) = fonts() else { return };
    let d = data(&["Message one", "Message two"], 600, 0, false, true);
    let launch = geometry(&d).launch;
    let z = Zone::load_default();
    let mid = next_day_start(&z, T0); // within a minute after the next local midnight
    let base = mid - 120_000; // t = 120 s is a whole minute just past that midnight
    let (mut opened, mut closed) = (false, false);
    let hook = Box::new(move |now: u64, q: &mut Q| -> Option<u64> {
        if !opened {
            if now < 30_000 { return Some(30_000); }
            open_launcher(now, q, launch);
            opened = true;
        }
        if !closed {
            if now < 180_000 { return Some(180_000); }
            close_surface(now, q);
            closed = true;
        }
        None
    });
    let (h, sum, epochs) = drive("rollover", &d, base, 190_000, hook);
    assert!(h.pres.iter().any(|p| p.full && (30_040..31_000).contains(&p.t)),
        "the launcher never opened; frames: {:?}", times(&h));
    let e = epochs.lock().unwrap().clone();
    assert!(e.contains(&mid), "the midnight rollover did not rebuild while the surface was open: builds at {e:?} (midnight {mid}) frames {:?}", times(&h));
    assert_eq!(sum.rebuilds, e.len(), "every build is counted: {e:?}");
}

/// `resumeUiAfterOverlay` → `clockResyncTimer()` is ONE tick (`map-interactive.js:49-54`): the held
/// text becomes current on the closing frame and nothing repaints it again before the next minute.
#[test]
fn closing_the_surface_resyncs_the_clock_text_exactly_once() {
    let _g = serial();
    let Some(fdir) = fonts() else { return };
    let d = data(&["Message one", "Message two"], 600, 0, false, true);
    let g = geometry(&d);
    let launch = g.launch;
    let (mut opened, mut closed) = (false, false);
    let hook = Box::new(move |now: u64, q: &mut Q| -> Option<u64> {
        if !opened {
            if now < 3_000 { return Some(3_000); }
            open_launcher(now, q, launch);
            opened = true;
        }
        if !closed {
            if now < 45_000 { return Some(45_000); }
            close_surface(now, q);
            closed = true;
        }
        None
    });
    let (h, _sum, _) = drive("resync", &d, T0, 50_000, hook);
    // the wall clock crossed 12:34 while the text was held at 12:33
    let held = clock_paint(&g, T0, &fdir, (0, 0));
    // the resync tick is the first pass of the new minute, so it also steps the burn-in pattern
    // (`applyPixelShift`, `boot.js:122`) — the closing frame is presented shifted by (1,0).
    let current = clock_paint(&g, T0 + 45_040, &fdir, (1, 0));
    assert!(px_diff(&held, &current).is_some(), "premise: the minute flips while the text is held");
    let start = h.pres.first().expect("the startup frame");
    if let Some(d) = px_diff(&start.clock_px, &held) { panic!("premise: the dashboard painted 12:33 at startup: {d}"); }
    let before: Vec<u64> = h.pres.iter().filter(|p| p.t > 100 && p.t < 45_000 && touches(p, g.clock_box)).map(|p| p.t).collect();
    assert!(before.is_empty(), "the clock repainted while the surface was open at {before:?}");
    let after = h.pres.iter().find(|p| p.t >= 45_000).expect("the closing frame");
    if let Some(d) = px_diff(&after.clock_px, &current) { panic!("the closing frame did not resync the clock text: {d}"); }
    let extra: Vec<u64> = h.pres.iter().filter(|p| p.t > after.t && touches(p, g.clock_box)).map(|p| p.t).collect();
    assert!(extra.is_empty(), "the clock repainted again before the next minute: {extra:?}");
}

// ─────────────────────────────────────────── (b)+(c) the rotation ─────────────────────────────

/// `rotateCompliment` while paused re-polls 5 s (`messages-rotation.js:18-19`); closing an overlay
/// re-arms NOTHING (`map-interactive.js:49-54`). Bug at 1f271ba: every held frame re-armed the
/// rotation 3 s out (`messages-core.js:273` — the message LONG-PRESS pause's rule, not this one).
#[test]
fn a_rotation_due_while_open_waits_for_the_five_second_repoll() {
    let _g = serial();
    let Some(fdir) = fonts() else { return };
    let d = data(&["Message one", "Message two"], 6, 300, false, true);
    let launch = geometry(&d).launch;
    let (mut opened, mut closed) = (false, false);
    let hook = Box::new(move |now: u64, q: &mut Q| -> Option<u64> {
        if !opened {
            if now < 9_000 { return Some(9_000); }
            open_launcher(now, q, launch);
            opened = true;
        }
        if !closed {
            if now < 18_000 { return Some(18_000); }
            close_surface(now, q);
            closed = true;
        }
        None
    });
    let (h, _sum, _) = drive("repoll", &d, T0, 28_000, hook);
    let p = picks(&h);
    assert!(p.len() >= 2, "the run must rotate before and after the hold: {p:?} frames {:?}", times(&h));
    let first = p[0].0;
    assert!(first < 9_000, "the first rotation lands before the surface opens: {p:?}");
    let under: Vec<&(u64, String)> = p.iter().filter(|(t, _)| (9_100..=18_070).contains(t)).collect();
    assert!(under.is_empty(), "a rotation ran under the open surface: {under:?}");
    let after = p.iter().find(|(t, _)| *t > 18_070).expect("no rotation after the close");
    // The re-poll lattice: the first pick's dwell deadline, then every 5 s — so the gap from the
    // first pick is `dwell + 5 s * k`. A frame of lag (<= 100 ms) is allowed on either end.
    let dwell = msglane::dwell_ms(&p[0].1, &d.settings, first as i64, false) as i64;
    let gap = after.0 as i64 - first as i64 - dwell;
    let m = gap.rem_euclid(5_000);
    assert!(m <= 150 || m >= 4_850,
        "the rotation after the close must sit on the 5 s re-poll lattice (pick 1 + dwell + 5 s*n, \
         n = {}); it is {gap} ms past the first dwell — {} ms after close+3 s — picks {p:?}",
        gap.div_euclid(5_000), after.0 as i64 - (18_070 + 3_000));
}

/// `pauseWhileOpen: false` (`config-runtime.js:73-87`, key list `:83`) turns the whole hold off:
/// the clock keeps ticking and the rotation keeps rotating under the surface.
#[test]
fn pause_while_open_false_lets_the_clock_and_the_rotation_run_under_the_surface() {
    let _g = serial();
    let Some(fdir) = fonts() else { return };
    let d = data(&["Message one", "Message two"], 6, 300, true, false);
    let g = geometry(&d);
    let launch = g.launch;
    let (mut opened, mut closed) = (false, false);
    let hook = Box::new(move |now: u64, q: &mut Q| -> Option<u64> {
        if !opened {
            if now < 4_000 { return Some(4_000); }
            open_launcher(now, q, launch);
            opened = true;
        }
        if !closed {
            if now < 14_000 { return Some(14_000); }
            close_surface(now, q);
            closed = true;
        }
        None
    });
    let (h, _sum, _) = drive("off", &d, T0, 16_000, hook);
    let ticks: Vec<u64> = h.pres.iter().filter(|p| p.t > 4_100 && p.t < 14_000 && touches(p, g.clock_box)).map(|p| p.t).collect();
    assert!(ticks.len() >= 2, "with the setting off the clock ticks under the surface; frames: {:?}", times(&h));
    let p = picks(&h);
    let under: Vec<&(u64, String)> = p.iter().filter(|(t, _)| (4_100..=14_070).contains(t)).collect();
    assert!(!under.is_empty(), "with the setting off the rotation keeps rotating under the surface: {p:?}");
}

/// The ON mirror of the test above, with the SECONDS shown: `tickClock` returns at its first line
/// (`clock.js:25-26`), so no clock damage is presented while the surface is up. Without this case
/// the hold is unobservable: with the seconds hidden the text only changes at the minute, which
/// always rides the whole-page dim/shift present that `touches` (rightly) ignores.
#[test]
fn with_the_seconds_shown_the_held_clock_presents_nothing_under_the_surface() {
    let _g = serial();
    let Some(_fdir) = fonts() else { return };
    let d = data(&["Message one", "Message two"], 600, 0, true, true);
    let g = geometry(&d);
    let launch = g.launch;
    let (mut opened, mut closed) = (false, false);
    let hook = Box::new(move |now: u64, q: &mut Q| -> Option<u64> {
        if !opened {
            if now < 4_000 { return Some(4_000); }
            open_launcher(now, q, launch);
            opened = true;
        }
        if !closed {
            if now < 14_000 { return Some(14_000); }
            close_surface(now, q);
            closed = true;
        }
        None
    });
    let (h, _sum, _) = drive("on-secs", &d, T0, 16_000, hook);
    let before: Vec<u64> = h.pres.iter().filter(|p| p.t > 1_000 && p.t < 4_000 && touches(p, g.clock_box)).map(|p| p.t).collect();
    assert!(before.len() >= 2, "premise: the seconds tick before the surface opens; frames: {:?}", times(&h));
    let ticks: Vec<u64> = h.pres.iter().filter(|p| p.t > 4_100 && p.t < 14_000 && touches(p, g.clock_box)).map(|p| p.t).collect();
    assert!(ticks.is_empty(), "the held clock presented under the surface at {ticks:?}");
    let after: Vec<u64> = h.pres.iter().filter(|p| p.t >= 14_000 && touches(p, g.clock_box)).map(|p| p.t).collect();
    assert!(!after.is_empty(), "the clock ticks again after the close; frames: {:?}", times(&h));
}

// ───────────────────────────────────────────── (d) the fade ───────────────────────────────────

/// With `dwell_s` = 12 and `fade_ms` = 3000 pick #1 lands at ~12.1 s (out 12.1-15.1, swap 15.1, in
/// to 18.1) and pick #2 at ~24.1 s (out 24.1-27.1). Opening during an OUT leg must DISCARD the
/// pick: the old text stays (`messages-rotation.js:35-44`, `messages-core.js:248-252`).
#[test]
fn a_surface_opened_during_the_out_leg_keeps_the_old_message() {
    let _g = serial();
    let Some(fdir) = fonts() else { return };
    let d = data(&["Message one", "Message two"], 12, 3_000, false, true);
    let g = geometry(&d);
    let launch = g.launch;
    let (mut opened, mut closed) = (false, false);
    let hook = Box::new(move |now: u64, q: &mut Q| -> Option<u64> {
        if !opened {
            if now < 25_500 { return Some(25_500); }
            open_launcher(now, q, launch);
            opened = true;
        }
        if !closed {
            if now < 31_000 { return Some(31_000); }
            close_surface(now, q);
            closed = true;
        }
        None
    });
    let (h, sum, _) = drive("fade-out", &d, T0, 33_000, hook);
    let p = picks(&h);
    assert!(p.len() >= 2, "two rotations before the hold: {p:?}");
    let old = p[0].1.clone();
    assert_ne!(p[1].1, old, "the picks alternate: {p:?}");
    let mid: Vec<u64> = h.pres.iter().filter(|x| x.t > 25_600 && x.t < 31_000 && lane_touch(x, g.lane_box)).map(|x| x.t).collect();
    assert!(mid.is_empty(), "the interrupted fade kept painting the lane at {mid:?}");
    assert_eq!(sum.msg_swaps, 2, "no third pick: the discarded one must not re-arm a swap");
    let last = h.pres.last().expect("a frame");
    assert_eq!(last.shown, old, "the popup must describe the text on screen, not the discarded pick");
    let want = lane_paint(&g, &old, lane_multiplier(&d.settings), &fdir);
    if let Some(d) = px_diff(&last.lane_px, &want) {
        panic!("after the close the lane must show the OLD message {old:?}: {d}");
    }
}

/// The IN leg (the text already swapped): the NEW text becomes fully visible at once and the fade
/// stops — `pauseComplimentMotion` clears it (`messages-core.js:248-252`).
#[test]
fn a_surface_opened_during_the_in_leg_stops_the_fade_and_shows_the_new_message() {
    let _g = serial();
    let Some(fdir) = fonts() else { return };
    let d = data(&["Message one", "Message two"], 12, 3_000, false, true);
    let g = geometry(&d);
    let launch = g.launch;
    let (mut opened, mut closed) = (false, false);
    let hook = Box::new(move |now: u64, q: &mut Q| -> Option<u64> {
        if !opened {
            if now < 27_600 { return Some(27_600); }
            open_launcher(now, q, launch);
            opened = true;
        }
        if !closed {
            if now < 31_000 { return Some(31_000); }
            close_surface(now, q);
            closed = true;
        }
        None
    });
    let (h, _sum, _) = drive("fade-in", &d, T0, 33_000, hook);
    let p = picks(&h);
    assert!(p.len() >= 2, "two rotations before the hold: {p:?}");
    let new = p[1].1.clone();
    assert_ne!(p[0].1, new, "the picks alternate: {p:?}");
    let mid: Vec<u64> = h.pres.iter().filter(|x| x.t > 27_700 && x.t < 31_000 && lane_touch(x, g.lane_box)).map(|x| x.t).collect();
    assert!(mid.is_empty(), "the fade kept stepping the lane after the surface opened at 27.6 s: {mid:?}");
    let last = h.pres.last().expect("a frame");
    assert_eq!(last.shown, new, "the popup describes the text on screen: {new:?}");
    let want = lane_paint(&g, &new, lane_multiplier(&d.settings), &fdir);
    if let Some(d) = px_diff(&last.lane_px, &want) {
        panic!("after the close the lane must show the NEW message {new:?}: {d}");
    }
}

// ────────────────────────────────────────── (e) Skip once ─────────────────────────────────────

/// `Skip once` = `closeScrim(); forceNextCompliment()` (`messages-options.js:142-143`): the swap
/// lands on the CLOSING frame, not at the dwell deadline.
#[test]
fn skip_once_from_the_message_popup_swaps_on_the_closing_frame() {
    let _g = serial();
    let Some(fdir) = fonts() else { return };
    let d = data(&["Message one", "Message two"], 600, 0, false, true);
    let g = geometry(&d);
    let at = {
        let (x0, y0, x1, y1) = (g.lane.rect[0] as f64, g.lane.rect[1] as f64,
                               g.lane.rect[2] as f64, g.lane.rect[3] as f64);
        (x0 + (x1 - x0) * 0.7, y0 + (y1 - y0) * 0.5)
    };
    let (mut tapped, mut skipped) = (false, false);
    let skip_at = Arc::new(Mutex::new(0u64));
    let sa = skip_at.clone();
    let hook = Box::new(move |now: u64, q: &mut Q| -> Option<u64> {
        if !tapped {
            if now < 1_000 { return Some(1_000); }
            for i in 0..3u64 { press(q, now + 40 + i * 100, at.0, at.1); } // the lane's triple tap
            tapped = true;
            return Some(1_600);
        }
        if !skipped {
            if now < 1_600 { return Some(1_600); }
            // `Skip once` = `forceNextCompliment()` (`messages-options.js:142-143`) + the popup's
            // `closeScrim()`. The popup's own button press is swallowed by the slot before the
            // action table sees it (a separate F5 wiring gap, reported as a residual), so the two
            // halves are driven directly: the force, then a press outside the panel.
            dashgo_kiosk::kiosk::msgopts::request_skip();
            press(q, now + 100, 4.0, 4.0);
            *sa.lock().unwrap() = now + 100;
            skipped = true;
        }
        None
    });
    let (h, _sum, _) = drive("skip", &d, T0, 6_000, hook);
    assert!(h.pres.iter().any(|p| p.full && (1_200..2_000).contains(&p.t)),
        "the triple tap did not open the popup; frames: {:?}", times(&h));
    let skip_at = *skip_at.lock().unwrap();
    assert!(skip_at > 0, "the operator never pressed Skip");
    let p = picks(&h);
    assert_eq!(p.len(), 1, "the popup's Skip makes exactly one pick: {p:?}");
    assert!(p[0].0 >= skip_at && p[0].0 <= skip_at + 60,
        "the swap must land on the closing frame ({skip_at} ms); it landed at {} ms", p[0].0);
}
