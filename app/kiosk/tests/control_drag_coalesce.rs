#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX25 LIVE-LOOP gate — a Dashboard Control DRAG pays ONE console rebuild per presented frame.
//!
//! Owner report: "Dashboard Control feels slow overall" — a touch drag down a Control page lurched
//! instead of following the finger. Root cause: every move event rebuilt the whole console
//! (`Session::scroll_by` → `rebuild_control`) and re-opened the slot (`OverlaySlot::open` bumps the
//! generation), while a frame costs longer than the panel's move rate — so each wait batch carried
//! SEVERAL moves and paid that build once per move before it presented anything.
//!
//! The chalkboard had already solved the same shape (FX15): a move parks the build
//! (`chalk_route::chalk_move`), the frame step flushes it once (`app_input::drag_flush` →
//! `chalk_route::flush_drag`), and the slot's items are swapped in place (`OverlaySlot::swap_content`,
//! generation untouched). FX25 mirrors it for the body port: `dragscroll::motion` only moves
//! `scrollTop` (`Session::scroll_apply`) and parks; `dragscroll::flush` runs the one rebuild.
//!
//! The gates are structural (a test box is not the device):
//! 1. a burst of N moves delivered in ONE wait batch presents exactly one frame — at the SAME host
//!    time the batch arrived (the loop wakes on input and presents in that iteration, so the 16 ms
//!    scroll pace adds nothing between an input event and its present) — and that frame is
//!    byte-identical to the one the same moves produce one-per-frame: the deltas are applied
//!    INCREMENTALLY, in order, so clamping at either end lands on the same offset;
//! 2. the same burst costs exactly ONE console build, and the slot's generation never moves;
//! 3. a Control page tap still rebuilds once and still paints exactly what the console's own builder
//!    paints (pixel-equal), so coalescing never changed what a tap puts on the glass;
//! 4. a page switch made after a scroll is ONE build too (the carried `scrollTop` is clamped against
//!    the target page's own height instead of costing a second build to discover it).
//!
//! `DASHGO_BENCH=1` also runs the cost table (`fx25_drag_batch_cost`), which prices one batch's
//! moves both ways and the loop's tail, so the rig and the device report the same columns.
use std::sync::{Mutex, MutexGuard};

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::data::idletype::IdleType;
use dashgo_kiosk::data::model::Settings;
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::idle_return::IdleReturn;
use dashgo_kiosk::kiosk::input_route::Seam;
use dashgo_kiosk::kiosk::{frame_step, overlay, regions, run, Host, RunOpts, StaticScene};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::time::tz::Zone;
use tiny_skia::Pixmap;

const VP: (f64, f64) = (1920.0, 1080.0);
/// A pinned wall clock: midday (2026-06-08T17:33Z), so nothing this gate paints depends on the hour.
const T0: i64 = 1_781_050_400_000;
const NOW: i64 = 1_797_000_000_000;

/// The loop's app/keyboard state is process-global; one case at a time.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn replay() -> Option<Replay> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(Replay::new(load_faces(&dir)))
}

/// The crate dir the fixtures are read from: the checkout on the rig, `DASHGO_KIOSK_ROOT` on the
/// device (a copy of `fixtures/visual/…` under the scratch dir — see FX22's profile harness).
fn root() -> String {
    std::env::var("DASHGO_KIOSK_ROOT").unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").to_string())
}

fn scene_path() -> String {
    format!("{}/fixtures/visual/scenes/dash_1920x1080.json", root())
}

fn capture() -> Scene {
    let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(scene_path()).expect("capture")).expect("json");
    Scene::from_json(&raw)
}

// ---- the console's own geometry, from the SAME builder the loop runs -------------------------

/// The console's painted tab boxes (`tag`, rect).
fn tab_hits(s: &Session) -> Vec<(String, [f64; 4])> {
    s.control_build.as_ref().map(|b| b.hits.iter().filter(|h| h.tag.starts_with("tab:")).map(|h| (h.tag.clone(), h.rect)).collect()).unwrap_or_default()
}

fn centre(r: [f64; 4]) -> (f64, f64) {
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

fn max_scroll(s: &Session) -> f64 {
    s.control_build.as_ref().map(|b| b.max_scroll()).unwrap_or(0.0)
}

/// A mounted console on the page the tests drag: the tab with the MOST overflow (the shape the
/// owner reported — a page far longer than its port).
struct Mounted {
    s: Session,
    ov: overlay::OverlaySlot,
    page: [f64; 4],
    tab: String,
}

fn mount(rp: &mut Replay) -> Mounted {
    // Which tab overflows the most, measured on throwaway sessions (a tap changes the page).
    let mut best = (String::new(), 0.0f64);
    for (tag, r) in tab_hits(&Session::open_control_at("dashboard-control", Some(1), VP, "full", Fresh::default(), NOW, rp).expect("console")) {
        let mut probe = Session::open_control_at("dashboard-control", Some(1), VP, "full", Fresh::default(), NOW, rp).expect("console");
        let (x, y) = centre(r);
        probe.tap(x, y, NOW, rp);
        if max_scroll(&probe) > best.1 {
            best = (tag, max_scroll(&probe));
        }
    }
    assert!(best.1 > 200.0, "no Control page overflows its port: there is nothing to drag");

    let mut s = Session::open_control_at("dashboard-control", Some(1), VP, "full", Fresh::default(), NOW, rp).expect("console");
    let r = tab_hits(&s).into_iter().find(|(t, _)| *t == best.0).expect("the dragging tab paints").1;
    let (x, y) = centre(r);
    s.tap(x, y, NOW, rp);
    let page = s.control_build.as_ref().map(|b| b.page).expect("the console painted a page port");
    let mut ov = overlay::OverlaySlot::new();
    ov.open(s.overlay());
    Mounted { s, ov, page, tab: best.0 }
}

/// The item identity of a session's painted list: two sessions with the same list paint the same
/// frame, whatever path they took to get there.
fn shape(s: &Session) -> Vec<u64> {
    s.items.iter().map(|i| i.hash).collect()
}

// ---- the loop's host, recording what it PRESENTED --------------------------------------------

/// One presented frame: when, the whole pixmap's digest, the page band's digest, and the damage.
#[derive(Clone, Debug)]
struct Snap {
    t: u64,
    full: u64,
    body: u64,
    rects: Vec<[i32; 4]>,
}

struct SnapHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    snaps: Vec<Snap>,
    /// The console's page port, from the same builder the loop runs — the band a tap must paint.
    page: [f64; 4],
}

impl Host for SnapHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { T0 + self.t as i64 }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        match self.queue.first().map(|(t, _)| *t) {
            Some(at) if at <= limit => self.t = self.t.max(at),
            _ => {
                std::thread::sleep(std::time::Duration::from_micros(200));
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
        self.snaps.push(Snap { t: self.t, full: digest(pm), body: body_digest(pm, self.page), rects: rects.to_vec() });
    }
}

fn digest(pm: &Pixmap) -> u64 {
    let d = pm.data();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for i in (0..d.len()).step_by(7) {
        h ^= d[i] as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Digest of the console's PAGE band (inside the port the builder reports, never a hard-coded
/// window): what a tap must paint.
fn body_digest(pm: &Pixmap, page: [f64; 4]) -> u64 {
    let d = pm.data();
    let w = pm.width() as usize;
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let (x0, x1) = (page[0].max(0.0) as usize, (page[0] + page[2]) as usize);
    let (y0, y1) = (page[1].max(0.0) as usize, (page[1] + page[3]) as usize);
    for y in (y0..y1).step_by(3) {
        for x in (x0..x1).step_by(3) {
            let o = (y * w + x) * 4;
            for c in 0..3 {
                h ^= d[o + c] as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    h
}

/// The pinned moon triple-tap (`bindTripleTap(moonButton, openCtrl, 650)`) — the loop's way in.
/// The moon is a painted `<svg>`, so its box is read off the scene's items (not `box_items`, which
/// lists `Box` kinds only).
fn moon_centre() -> (f64, f64) {
    let sc = capture();
    let it = sc.items.iter().find(|i| i.owner.as_deref().is_some_and(|o| o.ends_with("span.moon[0]>svg[0]"))).expect("the capture paints the moon");
    let [x0, y0, x1, y1] = it.bbox;
    ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0)
}

fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, InputEvent::PointerDown { button: 1, x, y, t_ms: t }));
    q.push((t + 60, InputEvent::PointerUp { button: 1, x, y, t_ms: t + 60 }));
}

fn drive(mut q: Vec<(u64, InputEvent)>, secs: u64, page: [f64; 4]) -> Vec<Snap> {
    q.sort_by_key(|(t, _)| *t);
    let mut h = SnapHost { t: 0, queue: q, snaps: Vec::new(), page };
    let mut src = StaticScene::load(&scene_path()).expect("captured dashboard scene");
    let opts = RunOpts { port: Some(1), seconds: Some(secs), scene: None, png: None, messages: None };
    let _ = run(&mut h, &opts, &mut src, None);
    h.snaps
}

/// A drag of `n` moves of `step` px each, `every` ms apart (`every = 0` = ONE wait batch).
fn drag_events(page: [f64; 4], n: usize, step: f64, every: u64, t0: u64) -> Vec<(u64, InputEvent)> {
    let x = page[0] + page[2] / 2.0;
    let y0 = page[1] + page[3] - 60.0;
    let mut q = vec![(t0, InputEvent::TouchBegin { id: 7, x, y: y0, t_ms: t0 })];
    for i in 1..=n {
        let at = t0 + every * i as u64;
        q.push((at, InputEvent::TouchUpdate { id: 7, x, y: y0 - step * i as f64, t_ms: at }));
    }
    q
}

fn upto(snaps: &[Snap], t: u64) -> Vec<Snap> {
    snaps.iter().filter(|s| s.t < t).cloned().collect()
}

fn last(snaps: &[Snap]) -> Snap {
    snaps.last().cloned().unwrap_or_else(|| panic!("the loop presented nothing"))
}

// =============================================================================================
// 1. one batch of moves = one present, and the same final frame as one move per frame
// =============================================================================================

#[test]
fn a_burst_of_moves_is_one_present_and_the_same_final_frame_as_one_per_frame() {
    let _g = serial();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let m = mount(&mut rp);
    let (tx, ty) = centre(tab_hits(&m.s).into_iter().find(|(t, _)| *t == m.tab).expect("the dragging tab paints").1);
    let (mx, my) = moon_centre();
    const N: usize = 8;
    const T_DRAG: u64 = 2000;

    // ONE wait batch: every move carries the same timestamp, so `wait_input` hands the loop all of
    // them at once — what the device does when a frame costs longer than the panel's move rate.
    let mut burst = Vec::new();
    for i in 0..3u64 { press(&mut burst, 100 + i * 180, mx, my); }
    press(&mut burst, 1500, tx, ty);
    burst.extend(drag_events(m.page, N, 12.0, 0, T_DRAG));
    let one = drive(burst, 2600, m.page);

    // The same moves, one per wait batch.
    let mut spread = Vec::new();
    for i in 0..3u64 { press(&mut spread, 100 + i * 180, mx, my); }
    press(&mut spread, 1500, tx, ty);
    spread.extend(drag_events(m.page, N, 12.0, 40, T_DRAG));
    let many = drive(spread, 2600 + 40 * N as u64, m.page);

    let before = last(&upto(&one, T_DRAG));
    let burst_frames: Vec<&Snap> = one.iter().filter(|s| s.t == T_DRAG).collect();
    assert_eq!(burst_frames.len(), 1, "a wait batch of {N} moves must present ONE frame, got {}", burst_frames.len());
    assert_ne!(burst_frames[0].full, before.full, "the drag must actually move the page");
    let area: i64 = burst_frames[0].rects.iter().map(|r| (r[2] - r[0]) as i64 * (r[3] - r[1]) as i64).sum();
    assert!(area < 1920 * 1080, "and repaint the damage only, never the whole frame: {:?}", burst_frames[0].rects);

    // The move-per-frame run presents a frame per move and ends on the same pixels.
    assert_eq!(many.iter().filter(|s| s.t >= T_DRAG).count(), N, "one frame per move when each arrives alone");
    assert_eq!(last(&one).full, last(&many).full, "coalescing must not change the final frame: byte-identical");
    // FX96 item 7: the page now carries a scrollbar thumb, a SECOND scroller inside the same frame
    // that travels at `(port_h - h) / range` px per scrolled px rather than 1:1. A coalesced burst
    // and a move-per-frame run therefore reach the same scroll through different intermediate
    // offsets, and the union's edge can quantise one pixel apart while the PRESENTED PIXELS are
    // byte-identical (the assertion above). A repaint band that is 1 px larger is not a behaviour
    // change; a pixel difference would be.
    let (a, b) = (last(&one).rects.clone(), last(&many).rects.clone());
    assert_eq!(a.len(), b.len(), "the damage must name the same regions: {a:?} vs {b:?}");
    for (r1, r2) in a.iter().zip(&b) {
        for i in 0..4 {
            assert!((r1[i] - r2[i]).abs() <= 1, "damage edge {i} moved more than 1 px: {r1:?} vs {r2:?}");
        }
    }
}

// =============================================================================================
// 2. one batch of moves = ONE console build, and the same state as per-event scrolling
// =============================================================================================

#[test]
fn a_wait_batch_of_moves_costs_one_console_build_and_lands_where_per_event_scrolling_does() {
    let _g = serial();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let m = mount(&mut rp);
    let sc = capture();
    let zone = Zone::load_default();
    let cfg = IdleType::from_settings(&Settings::default());
    let mut regs: Vec<regions::Region> = Vec::new();
    let mut idle = IdleReturn::new(&sc, &regs);
    let mut data = DashboardData::default();
    let mut app = Some(m.s);
    let mut ov = m.ov;
    let mut away = false;
    let painted: Vec<f64> = Vec::new();
    let mut damage: Vec<[i32; 4]> = Vec::new();

    // The press ARMS the body drag (nothing is built); every move after it only moves `scrollTop`.
    let x = m.page[0] + m.page[2] / 2.0;
    let y0 = m.page[1] + m.page[3] - 60.0;
    let begin = InputEvent::TouchBegin { id: 7, x, y: y0, t_ms: 1 };
    Seam { ov: &mut ov, app: &mut app, d: &mut data, scene: &sc, zone: &zone, table: None, vp: VP, rp: &mut rp, port: None }
        .press(&begin, x, y0, 1, &mut damage);

    let before = app.as_ref().expect("console").builds;
    let stamp = ov.stamp();
    const N: usize = 8;
    for i in 1..=N {
        let ev = InputEvent::TouchUpdate { id: 7, x, y: y0 - 12.0 * i as f64, t_ms: 1 + i as u64 };
        let mut seam = Seam { ov: &mut ov, app: &mut app, d: &mut data, scene: &sc, zone: &zone, table: None, vp: VP, rp: &mut rp, port: None };
        assert!(seam.motion(&ev, 1 + i as u64, &mut damage), "the body drag owns the move");
    }
    assert_eq!(app.as_ref().expect("console").builds, before, "a move must NOT build the console");

    // The frame step's flush: ONE build for the batch, in place, generation untouched.
    let st = frame_step::step(frame_step::Step {
        now: 10, regs: &mut regs, scene: &sc, idle: &mut idle, cfg: &cfg, suspended: false,
        painted: &painted, vp: [1920, 1080], away: &mut away, app: &mut app, ov: &mut ov,
        rp: &mut rp, now_ms: 10, table: None,
    });
    let s = match app.as_mut() {
        Some(s) => s,
        None => panic!("dbg: step dropped the app; ov_open={} st={:?}", ov.is_open(), (st.recompose, &st.damage)),
    };
    assert_eq!(s.builds, before + 1, "the batch is ONE rebuild");
    assert_eq!(ov.stamp(), stamp, "a drag step is not a new surface: the generation never moves");
    assert!(st.recompose, "the frame must recompose to paint the new offset");
    let parked = (s.control.as_ref().expect("console").scroll, shape(s));

    // The per-event path still exists (a wheel notch, a test seek): the SAME deltas one build at a
    // time must land on the same offset and the same display list.
    let m2 = mount(&mut rp);
    let mut s2 = m2.s;
    for _ in 0..N { assert!(s2.scroll_by(12.0, &mut rp), "the page keeps moving"); }
    assert_eq!(s2.control.as_ref().expect("console").scroll, parked.0, "incremental application lands exactly where per-event scrolling did");
    assert_eq!(shape(&s2), parked.1, "…and paints exactly the same display list");
}

// =============================================================================================
// 4. a page switch after a scroll is ONE build (and lands on the offset the old path produced)
// =============================================================================================

#[test]
fn a_page_switch_after_a_scroll_is_one_build_and_the_same_clamped_offset() {
    let _g = serial();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let m = mount(&mut rp);
    let mut s = m.s;
    let (short_tag, short) = tab_hits(&s).into_iter().find(|(t, _)| t != &m.tab).expect("another tab paints");
    let (sx, sy) = centre(short);
    // Visit it once so the console knows that page's height, then come back and scroll the long one.
    s.tap(sx, sy, NOW, &mut rp);
    let short_max = max_scroll(&s);
    let (back_tag, back) = tab_hits(&s).into_iter().find(|(t, _)| *t == m.tab).expect("the long page tab paints");
    let (bx, by) = centre(back);
    s.tap(bx, by, NOW, &mut rp);
    assert_eq!(back_tag, m.tab);
    assert!(s.scroll_by(180.0, &mut rp), "the long page scrolls past the short one's height ({short_max})");

    // The switch: ONE console build, and the carried offset clamped to the target page exactly as
    // the old build-then-clamp path produced (`min(carried, the page's own max)`).
    let b = s.builds;
    s.tap(sx, sy, NOW, &mut rp);
    assert_eq!(s.builds, b + 1, "a page switch must build the console ONCE, not once per clamp");
    let want = 180.0f64.min(short_max);
    assert!((s.control.as_ref().expect("console").scroll - want).abs() < 0.01,
        "the offset must be clamped to the page being shown: want {want}, got {}", s.control.as_ref().expect("console").scroll);
    let _ = short_tag;
}

#[test]
fn a_control_page_tap_rebuilds_once_and_presents_the_console_its_builder_painted() {
    let _g = serial();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let sc = capture();

    // Direct: a tab press is ONE build; re-pressing the page it is already on is none.
    let mut probe = Session::open_control_at("dashboard-control", Some(1), VP, "full", Fresh::default(), NOW, &mut rp).expect("the console mounts");
    let display = tab_hits(&probe).into_iter().find(|(t, _)| t == "tab:display").expect("the Display tab paints").1;
    let (dx, dy) = centre(display);
    let b0 = probe.builds;
    probe.tap(dx, dy, NOW, &mut rp);
    assert_eq!(probe.builds, b0 + 1, "a page switch is ONE console build");
    let b1 = probe.builds;
    probe.tap(dx, dy, NOW, &mut rp);
    assert_eq!(probe.builds, b1, "re-pressing the active tab changes nothing, so it must not build");

    // The loop: the same tab press must present exactly the frame that console's list paints.
    let page = probe.control_build.as_ref().map(|b| b.page).expect("the Display page port");
    let (mx, my) = moon_centre();
    let mut q = Vec::new();
    for i in 0..3u64 { press(&mut q, 100 + i * 180, mx, my); }
    press(&mut q, 1500, dx, dy);
    let snaps = drive(q, 2200, page);
    let tapped = last(&snaps.iter().filter(|s| s.t >= 1560).cloned().collect::<Vec<_>>());

    let regs = regions::detect_scene(&sc, &[]);
    let base = overlay::compose(&sc, &regs, None, "", "", "", &[], None);
    let mut slot = overlay::OverlaySlot::new();
    slot.open(probe.overlay());
    rp.paint(&overlay::compose_over(&base, &slot));
    assert_eq!(tapped.body, body_digest(&rp.pm, page), "the presented frame must be the console's own build, pixel for pixel");
}

// =============================================================================================
// 5. the COST of a wait batch's moves: one build vs one build per move (rig, and on the device)
// =============================================================================================

/// Rows copied out of the frame pixmap for the damage rects — what a present costs the CPU
/// (X11 MIT-SHM is one `PutImage` per rect; this is the copy part).
fn present(pm: &Pixmap, rects: &[[i32; 4]], buf: &mut Vec<u8>) -> f64 {
    let t = std::time::Instant::now();
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let mut n = 0usize;
    for r in rects {
        let (x0, y0, x1, y1) = (r[0].max(0), r[1].max(0), r[2].min(w), r[3].min(h));
        if x1 <= x0 || y1 <= y0 { continue }
        let row = (x1 - x0) as usize * 4;
        for y in y0..y1 {
            let o = (y * w) as usize * 4 + x0 as usize * 4;
            buf[n..n + row].copy_from_slice(&pm.data()[o..o + row]);
            n += row;
        }
    }
    std::hint::black_box(buf.get(n).copied().unwrap_or(0));
    t.elapsed().as_secs_f64() * 1e3
}

/// `DASHGO_BENCH=1` + kiosk fonts: what one wait batch of moves costs, applied the FX25 way (the
/// scroll only, ONE build) and the old way (`scroll_by` per move, a build each). The tail (compose,
/// diff damage, raster, present) is the same work in both columns.
#[test]
#[ignore = "FX25 cost bench: rig/device timing, needs DASHGO_BENCH=1"]
fn fx25_drag_batch_cost() {
    let _g = serial();
    if std::env::var("DASHGO_BENCH").is_err() {
        println!("bench skipped (set DASHGO_BENCH=1; this is the timing binary)");
        return;
    }
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let runs: usize = std::env::var("DASHGO_BENCH_RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(10);
    let m = mount(&mut rp);
    let mut s = m.s;
    let mut ov = m.ov;
    let sc = capture();
    let regs = regions::detect_scene(&sc, &[]);
    let comp = overlay::compose(&sc, &regs, None, "", "", "", &[], None);
    let mut buf = vec![0u8; 1920 * 1080 * 4];
    // The frame BEFORE the batch: the page at its top (what the surface shows when the drag starts).
    let base = {
        let mut sl = overlay::OverlaySlot::new();
        sl.open(s.overlay());
        overlay::compose_over(&comp, &sl)
    };
    println!("FX25 control drag page={} (1920x1080, ms)", m.tab);
    println!("{:<4} {:>10} {:>10} {:>10} {:>10} {:>10} {:>10} {:>8}", "n", "old bld", "new bld", "compose", "diff", "raster", "present", "damage");
    for n in [1usize, 2, 4, 8, 16] {
        let (mut old_b, mut new_b) = (f64::MAX, f64::MAX);
        let (mut c_cmp, mut c_diff, mut c_rast, mut c_pres) = (f64::MAX, f64::MAX, f64::MAX, f64::MAX);
        let mut area = 0i64;
        for _ in 0..runs {
            // A fixed start every run: no drift, so both columns measure the same batch.
            if let Some(c) = s.control.as_mut() { c.scroll = 0.0; }
            // OLD: a build per move (what `dragscroll::motion` did before FX25).
            let t = std::time::Instant::now();
            for _ in 0..n {
                if !s.scroll_by(12.0, &mut rp) { break }
            }
            old_b = old_b.min(t.elapsed().as_secs_f64() * 1e3);
            // NEW: the scroll state only, then ONE build for the batch.
            if let Some(c) = s.control.as_mut() { c.scroll = 0.0; }
            let t = std::time::Instant::now();
            for _ in 0..n { s.scroll_apply(12.0); }
            ov.drag_park();
            dashgo_kiosk::kiosk::dragscroll::flush(&mut ov, &mut s, &mut rp);
            new_b = new_b.min(t.elapsed().as_secs_f64() * 1e3);
            // The loop's tail: the same work whichever way the state got here.
            let t = std::time::Instant::now();
            let composed = overlay::compose_over(&comp, &ov);
            c_cmp = c_cmp.min(t.elapsed().as_secs_f64() * 1e3);
            let t = std::time::Instant::now();
            let dmg = dashgo_kiosk::render::diff_damage(&base, &composed);
            c_diff = c_diff.min(t.elapsed().as_secs_f64() * 1e3);
            area = dmg.iter().map(|r| (r[2] - r[0]) as i64 * (r[3] - r[1]) as i64).sum();
            let t = std::time::Instant::now();
            rp.repaint(&composed, &dmg);
            c_rast = c_rast.min(t.elapsed().as_secs_f64() * 1e3);
            c_pres = c_pres.min(present(&rp.pm, &dmg, &mut buf));
            std::hint::black_box(&dmg);
        }
        println!("{n:<4} {old_b:>10.2} {new_b:>10.2} {c_cmp:>10.2} {c_diff:>10.2} {c_rast:>10.2} {c_pres:>10.2} {area:>8}");
    }
}
