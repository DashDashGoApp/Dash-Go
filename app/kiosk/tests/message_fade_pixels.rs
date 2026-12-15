//! P2.1 pixel gate: the message fade's cached-lane painter must leave the SAME presented pixels as
//! the uncached `Replay::repaint` path, for every step of every mode, at both device viewports.
//!
//! The reference is the shipped path (driver evaluates the tweens, `repaint` paints the clipped
//! damage). The candidate is `FadePainter` (per-fade lane background + per-step paint of the live
//! animated items). Each step's digest covers EXACTLY the rect the loop presents, so an equal digest
//! is equal screen pixels; the whole framebuffer is compared as well, so a stray pixel outside the
//! rect (which a later repaint would smear in) fails too.
//!
//! Non-vacuity: the fade really ran (>= 20 steps at the 750 ms default and 33 ms pacing), the
//! candidate reports a live cache (no silent fallback to `repaint`), and a mode whose stepped values
//! repeat presents fewer times than it steps (the dedupe lever) while its pixels still match.
use std::path::Path;
use std::sync::Arc;

use dashgo_kiosk::anim::{AnimDriver, FadeConfig, FadeMode, ManualClock, MessageFade};
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::msgfade_layer::FadePainter;
use dashgo_kiosk::kiosk::msglane::Lane;
use dashgo_kiosk::kiosk::{LiveScene, SceneSource};
use dashgo_kiosk::render::{load_faces, Item, Replay, Scene};
use dashgo_kiosk::visual::feed_calendar::sb_fit;
use tiny_skia::Pixmap;

const T0: i64 = 1_781_000_000_000;
/// The device's lite pacing (`anim::message::LITE_STEP_MS`).
const STEP_MS: i64 = 33;

fn fonts() -> Option<String> {
    match std::env::var("DASHGO_KIOSK_FONTS") {
        Ok(f) => Some(f),
        Err(_) => {
            eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
            None
        }
    }
}

/// A built dashboard and its live lane at one viewport (the S5 captures hide `#comptext`), with a
/// real message already on the lane — the live boot shape: the out leg fades REAL ink away and the
/// in leg fades the next message in, so a cache that forgot to exclude the outgoing text shows.
fn lane_scene(w: u32, h: u32, r: &mut Replay) -> Option<(Scene, Lane)> {
    let fixtures = std::env::var("DASHGO_KIOSK_FIXTURES").map(std::path::PathBuf::from)
        .unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual"));
    let mut src = LiveScene::load((w, h), &fixtures).expect("live scene source");
    let (sc, _) = src.build(&DashboardData::default(), T0);
    let tier = sb_fit(w as f64, h as f64);
    let l = Lane::detect_scene(&sc, &tier).expect("the builder produces the compliment lane");
    let shown = l.items_plan(r, "First message the lane is showing", false, 1.0);
    let mut base = sc;
    for (&i, it) in l.idxs.iter().zip(shown) { base = base.replace_item(i, it); }
    Some((base, l))
}

/// FNV-1a over a rect's pixels (the bytes the loop presents).
fn digest(pm: &Pixmap, r: [i32; 4]) -> u64 {
    let stride = pm.width() as usize * 4;
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for y in r[1]..r[3] {
        let o = y as usize * stride + r[0] as usize * 4;
        for &b in &pm.data()[o..o + (r[2] - r[0]) as usize * 4] {
            h ^= b as u64;
            h = h.wrapping_mul(0x1000_0000_01b3);
        }
    }
    h
}

fn whole(pm: &Pixmap) -> u64 { digest(pm, [0, 0, pm.width() as i32, pm.height() as i32]) }

/// Union of overlapping damage rects (the rule `kiosk::fgeom::merge` applies to a fade step).
fn merge(mut v: Vec<[i32; 4]>) -> Vec<[i32; 4]> {
    let touch = |a: [i32; 4], b: [i32; 4]| a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3];
    loop {
        let mut hit = false;
        'outer: for i in 0..v.len() {
            for j in i + 1..v.len() {
                if touch(v[i], v[j]) {
                    let (a, b) = (v[i], v[j]);
                    v[i] = [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])];
                    v.swap_remove(j);
                    hit = true;
                    break 'outer;
                }
            }
        }
        if !hit { return v; }
    }
}

/// The fade's step times: the driver's own wake grid, exactly what the frame loop follows.
fn steps(drv: &mut AnimDriver, clk: &ManualClock, end: i64) -> Vec<i64> {
    let mut out = vec![];
    while let Some(t) = drv.next_wake() {
        if t > end { break; }
        clk.set(t);
        out.push(t);
        if t == end { break; }
    }
    out
}

fn begin(base: &Scene, idxs: &[usize], next: &[Arc<Item>], cfg: FadeConfig) -> (ManualClock, AnimDriver) {
    let clk = ManualClock::new(T0);
    let mut drv = AnimDriver::new(STEP_MS, clk.time_fn());
    MessageFade::new(cfg, idxs.to_vec(), next.to_vec()).begin(&mut drv, base, T0);
    (clk, drv)
}

/// The shipped path: driver eval + `repaint` of the clipped damage. One entry per step that has
/// damage: (lane pixels, whole framebuffer, presented rect).
fn reference(r: &mut Replay, base: &Scene, idxs: &[usize], next: &[Arc<Item>], cfg: FadeConfig, lane: &Lane) -> Vec<(u64, u64, [i32; 4])> {
    let (clk, mut drv) = begin(base, idxs, next, cfg);
    let times = steps(&mut drv, &clk, T0 + 2 * cfg.fade_ms.max(1));
    r.paint(base);
    let mut out = vec![];
    for t in times {
        clk.set(t);
        let (v, d) = drv.paint_frame(base);
        let dmg = merge(d.into_iter().filter_map(|x| lane.clip(x)).collect());
        if dmg.is_empty() { continue; }
        r.repaint(&v, &dmg);
        out.push((digest(&r.pm, dmg[0]), whole(&r.pm), dmg[0]));
    }
    out
}

/// The candidate: the same driver sequence through `FadePainter` (lane cache + repeat-step dedupe).
/// One entry per step: (lane pixels, whole framebuffer, presented rect, or None when the step
/// repeated the previous one's values and was neither painted nor presented).
fn candidate(r: &mut Replay, base: &Scene, idxs: &[usize], next: &[Arc<Item>], cfg: FadeConfig, lane: &Lane, lane_rect: [i32; 4]) -> (Vec<(u64, u64, Option<[i32; 4]>)>, bool, u64) {
    let (clk, mut drv) = begin(base, idxs, next, cfg);
    let times = steps(&mut drv, &clk, T0 + 2 * cfg.fade_ms.max(1));
    r.paint(base);
    let mut fp = FadePainter::new().with_ink(true);
    let mut out = vec![];
    for t in times {
        clk.set(t);
        let dmg = fp.paint(r, &mut drv, base, Some(lane));
        out.push((digest(&r.pm, lane_rect), whole(&r.pm), dmg.map(|d| d[0])));
    }
    (out, fp.cached(), fp.ink_hits())
}

#[test]
fn every_fade_step_presents_the_same_pixels_as_the_uncached_path() {
    let Some(fdir) = fonts() else { return };
    let faces = load_faces(&fdir);
    for (w, h) in [(1920u32, 1080u32), (1024, 600)] {
        let mut r = Replay::new(faces.clone());
        let Some((base, lane)) = lane_scene(w, h, &mut r) else { return };
        let next = lane.items_plan(&mut r, "Second message for the pixel gate", false, 1.0);
        assert_eq!(next.len(), lane.idxs.len(), "{w}x{h}: one replacement item per lane line");
        let lane_rect = lane.clip([0, 0, w as i32, h as i32]).expect("the lane is on screen");
        for (name, cfg) in [
            ("opacity lite", FadeConfig { fade_ms: 750, lite: true, mode: FadeMode::Opacity }),
            ("color", FadeConfig { fade_ms: 750, lite: true, mode: FadeMode::Color }),
            ("color-stepped", FadeConfig { fade_ms: 750, lite: true, mode: FadeMode::ColorStepped }),
        ] {
            let want = reference(&mut r, &base, &lane.idxs, &next, cfg, &lane);
            let (got, cached, ink) = candidate(&mut r, &base, &lane.idxs, &next, cfg, &lane, lane_rect);
            assert!(cached, "{w}x{h} {name}: the lane cache engaged (not a silent repaint fallback)");
            assert!(want.len() >= 20, "{w}x{h} {name}: only {} presented steps at the 750 ms default", want.len());
            assert_eq!(got.len(), want.len(), "{w}x{h} {name}: step count");
            let presented = got.iter().filter(|q| q.2.is_some()).count();
            assert!(presented > 1, "{w}x{h} {name}: the candidate presented {presented} steps");
            // FX103: every step but a leg's first paints from the ink map (the pixels are pinned below)
            assert!(ink as usize + 3 >= presented, "{w}x{h} {name}: only {ink} of {presented} steps took the ink map");
            for (i, (a, b)) in want.iter().zip(&got).enumerate() {
                assert_eq!(a.0, b.0, "{w}x{h} {name}: presented pixels differ at step {i}");
                assert_eq!(a.1, b.1, "{w}x{h} {name}: framebuffer differs at step {i}");
                if let Some(d) = b.2 { assert_eq!(a.2, d, "{w}x{h} {name}: presented rect at step {i}"); }
            }
            assert!(want.iter().all(|q| q.2 == lane_rect), "{w}x{h} {name}: a fade step's damage is exactly the lane rect {lane_rect:?}");
            if name == "color-stepped" {
                assert!(presented < want.len(), "{w}x{h} {name}: repeated stepped values are not presented twice ({presented} of {})", want.len());
            }
        }
    }
}

// ---- microbench (rig only): what one fade step costs, before and after, and why. `--ignored`.
// `history` = how many rotations already happened in the process: `MessageFade` queues
// `Fill::Forwards` tweens that (before P2.1) were never reaped, so the loop's 1001st fade step
// re-evaluated EVERY rotation so far — the growth the 1 h P2.0 sample shows as a spike per rotation.

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p).round() as usize]
}

fn time_steps(r: &mut Replay, base: &Scene, lane: &Lane, next: &[Arc<Item>], history: usize, cached: bool, ink: bool) -> (Vec<f64>, Vec<f64>) {
    let cfg = FadeConfig { fade_ms: 750, lite: true, mode: FadeMode::Opacity };
    let clk = ManualClock::new(T0);
    let mut drv = AnimDriver::new(STEP_MS, clk.time_fn());
    let mut fp = FadePainter::new().with_ink(ink);
    let mut t = T0;
    for _ in 0..history {
        MessageFade::new(cfg, lane.idxs.clone(), next.to_vec()).begin(&mut drv, base, t);
        t += 20_000;
    }
    MessageFade::new(cfg, lane.idxs.clone(), next.to_vec()).begin(&mut drv, base, t);
    clk.set(t);
    let times: Vec<i64> = {
        let mut v = vec![];
        while let Some(n) = drv.next_wake() { if n > t + 1_500 { break; } clk.set(n); v.push(n); }
        v
    };
    r.paint(base);
    let (mut ev, mut pa) = (vec![], vec![]);
    for n in times {
        clk.set(n);
        let t0 = std::time::Instant::now();
        let (v, d) = drv.paint_frame(base);
        ev.push(t0.elapsed().as_secs_f64() * 1e3);
        let dmg = merge(d.into_iter().filter_map(|x| lane.clip(x)).collect());
        if dmg.is_empty() { continue; }
        let t1 = std::time::Instant::now();
        let idxs = lane.idxs.clone();
        let start = drv.tweens().first().map_or(0, |t| t.start_ms + t.delay_ms);
        if cached { fp.paint_variant(r, &v, &dmg, Some(lane), &idxs, start, base); } else { r.repaint(&v, &dmg); }
        pa.push(t1.elapsed().as_secs_f64() * 1e3);
    }
    (ev, pa)
}

/// What one rotation costs OUTSIDE the fade (the picker + the lane's lite-fit planner + the
/// rotation document): the rest of a spike. Recorded so a residual gap is attributed, not assumed.
#[test]
#[ignore]
fn rotation_pick_microbench() {
    use dashgo_kiosk::data::model::Messages;
    use dashgo_kiosk::kiosk::rotator::Rotator;
    let Some(fdir) = fonts() else { return };
    let mut r = Replay::new(load_faces(&fdir));
    let Some((_base, lane)) = lane_scene(1920, 1080, &mut r) else { return };
    let texts: Vec<String> = (0..24).map(|i| format!("Message number {i} with a few words on it")).collect();
    let mut d = DashboardData::default();
    let mut m = Messages::compliments_from_value(&serde_json::json!({
        "total": texts.len(),
        "messages": texts.iter().map(|t| serde_json::json!({"text": t, "origin": "custom"})).collect::<Vec<_>>(),
    }));
    m.raw_message_cache = serde_json::json!({ "items": [] });
    d.messages = m;
    d.settings = dashgo_kiosk::data::model::Settings::from_value(&serde_json::json!({"complimentSeconds": 18}));
    let dir = std::env::temp_dir().join(format!("dgrun-p21-rot-{}", std::process::id()));
    let mut rt = Rotator::with_dir(T0, dir);
    let mut v = vec![];
    for i in 0..20 {
        let t = T0 + i * 20_000;
        let t0 = std::time::Instant::now();
        let _ = rt.rotate(&mut r, &lane, &d, t, false, t);
        v.push(t0.elapsed().as_secs_f64() * 1e3);
    }
    println!("FADEBENCH 1920x1080 rotation pick+plan p50 {:.2} p95 {:.2} ms", pct(&mut v.clone(), 0.5), pct(&mut v, 0.95));
}

#[test]
#[ignore]
fn fade_step_microbench() {
    let Some(fdir) = fonts() else { return };
    let faces = load_faces(&fdir);
    for (w, h) in [(1920u32, 1080u32), (1024, 600)] {
        let mut r = Replay::new(faces.clone());
        let Some((base, lane)) = lane_scene(w, h, &mut r) else { return };
        let next = lane.items_plan(&mut r, "Second message for the microbench", false, 1.0);
        let lr = lane.clip([0, 0, w as i32, h as i32]).unwrap();
        let (pw, ph) = ((lr[2] - lr[0] + 16) as u64, (lr[3] - lr[1] + 16) as u64);
        println!("FADEBENCH {w}x{h} lane rect {lr:?} -> cached region {pw}x{ph} = {} kB per layer", pw * ph * 4 / 1024);
        if std::env::var("DASHGO_KIOSK_BENCH_X").is_ok() {
            // the present half, on the real X server with an UNMAPPED window (the bench prefix
            // does the same: the live kiosk keeps the screen). `DASHGO_KIOSK_BENCH_X=1`.
            let lr = lane.clip([0, 0, w as i32, h as i32]).unwrap();
            let mut x = dashgo_kiosk::x11::open_x11(false);
            dashgo_kiosk::x11::shm_attach(&mut x);
            use x11rb::connection::Connection;
            let mut v = vec![];
            for _ in 0..20 {
                let t0 = std::time::Instant::now();
                dashgo_kiosk::x11::present(&mut x, &r.pm, lr[0], lr[1], lr[2], lr[3]);
                x.conn.flush().unwrap();
                let _ = x11rb::protocol::xproto::get_input_focus(&x.conn).unwrap().reply();
                v.push(t0.elapsed().as_secs_f64() * 1e3);
            }
            println!("FADEBENCH {w}x{h} present+sync of the lane rect p50 {:.2} p95 {:.2} ms", pct(&mut v.clone(), 0.5), pct(&mut v, 0.95));
        }
        for history in [0usize, 60, 180] {
            for (cached, ink) in [(false, false), (true, false), (true, true)] {
                let (mut ev, mut pa) = time_steps(&mut r, &base, &lane, &next, history, cached, ink);
                println!("FADEBENCH {w}x{h} history={history:<3} path={:<7} steps={:<3} eval p50 {:>6.3} p95 {:>6.3} | paint p50 {:>6.3} p95 {:>6.3} ms",
                    match (cached, ink) { (false, _) => "repaint", (true, false) => "cached", _ => "ink" }, pa.len(),
                    pct(&mut ev.clone(), 0.5), pct(&mut ev, 0.95), pct(&mut pa.clone(), 0.5), pct(&mut pa, 0.95));
            }
        }
    }
}
