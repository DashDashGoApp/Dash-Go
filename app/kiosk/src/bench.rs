//! Benchmarks against the real X display: `bench-e2e` (T1(d) gate: update() + present(rects) +
//! X round trip on the live server) and `bench-fade` (A09 message fade: per-frame cost of the
//! damage-limited fade frames, plus the measured present budget that feeds the lite step count).
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use dashgo_kiosk::anim::{AnimDriver, FadeConfig, ManualClock, MessageFade};
use dashgo_kiosk::render::{load_faces, Item, Replay, Scene};
use dashgo_kiosk::x11;
use serde_json::Value;

fn fonts_dir() -> String {
    // Device layout default: $HOME/dashboard/ui/fonts (see src/main.rs fonts_dir).
    std::env::var("DASHGO_KIOSK_FONTS")
        .or_else(|_| std::env::var("HOME").map(|h| format!("{h}/dashboard/ui/fonts")))
        .unwrap_or_else(|_| "ui/fonts".into())
}

// ---- bench-e2e: the T1(d) gate end-to-end — update() + present(rects) + X round-trip on the live
// server, window kept unmapped so the running kiosk is untouched. Fixture surgery mirrors
// tests/bench.rs: an overlay is the main page plus the fixture's zp[0] >= 95 items; the clock tick
// bumps the top-right clock text.

fn with_overlay(base: &Value, scene: &Value) -> Value {
    let mut n = base.clone();
    let top: Vec<Value> = scene["items"].as_array().unwrap().iter()
        .filter(|it| it["zp"].as_array().and_then(|a| a.first()).and_then(|v| v.as_i64()).unwrap_or(0) >= 95)
        .cloned().collect();
    n["items"].as_array_mut().unwrap().extend(top);
    n
}

fn tick_text(dl: &Value, area: [f32; 4]) -> Value {
    let mut n = dl.clone();
    for it in n["items"].as_array_mut().unwrap() {
        if it["k"] != "t" { continue; }
        let g = it["g"].as_array().unwrap();
        if g.is_empty() || !g.iter().all(|g| { let (x, y) = (g[1].as_f64().unwrap() as f32, g[2].as_f64().unwrap() as f32);
            x >= area[0] && y >= area[1] && x <= area[2] && y <= area[3] }) { continue; }
        let mut chars = String::new();
        for g in it["g"].as_array_mut().unwrap() {
            let c = g[0].as_str().unwrap().chars().next().unwrap();
            let c2 = if c.is_ascii_digit() { (b'0' + (c as u8 - b'0' + 1) % 10) as char } else if c.is_ascii_uppercase() { (b'A' + (c as u8 - b'A' + 1) % 26) as char } else { c };
            g[0] = Value::String(c2.to_string());
            chars.push(c2);
        }
        it["s"] = Value::String(chars);
        return n;
    }
    panic!("no text item inside {area:?}");
}

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p).round() as usize]
}

type Sample = (f64, f64, usize); // (total ms, update ms, damage rects)

fn row(name: &str, s: &[Sample]) {
    let (mut tot, mut up, mut pr, mut nr) = (vec![], vec![], vec![], vec![]);
    for (t, u, n) in s { tot.push(*t); up.push(*u); pr.push(t - u); nr.push(*n as f64); }
    println!("E2E {name:<15} n={n:<3} rects~{rects:<1.0}  total p50 {t50:>7.2} p95 {t95:>7.2} max {tmax:>7.2}  |  update p50 {u50:>6.2} p95 {u95:>6.2}  |  present+sync p50 {p50:>6.2} p95 {p95:>6.2}",
        name = name, n = s.len(), rects = pct(&mut nr, 0.5),
        t50 = pct(&mut tot, 0.5), t95 = pct(&mut tot, 0.95), tmax = pct(&mut tot, 1.0),
        u50 = pct(&mut up, 0.5), u95 = pct(&mut up, 0.95), p50 = pct(&mut pr, 0.5), p95 = pct(&mut pr, 0.95));
}

/// Round-trip barrier: flush, then the reply of a tiny request queued after every put — by the
/// time it arrives the server has processed all preceding presents (x11rb has no Connection::sync).
fn xsync(conn: &impl x11rb::connection::Connection) {
    use x11rb::protocol::xproto::get_input_focus;
    conn.flush().unwrap();
    get_input_focus(conn).unwrap().reply().unwrap();
}

fn mem() -> (String, String) {
    let mut m = ("?".to_string(), "?".to_string());
    if let Ok(st) = std::fs::read_to_string("/proc/self/status") {
        for l in st.lines() {
            if let Some(v) = l.strip_prefix("VmHWM:") { m.0 = v.trim().to_string(); }
            if let Some(v) = l.strip_prefix("VmRSS:") { m.1 = v.trim().to_string(); }
        }
    }
    m
}

pub fn bench_e2e(fdir: &str, n_arg: Option<&String>) {
    let n = n_arg.and_then(|a| a.parse().ok())
        .unwrap_or_else(|| std::env::var("DASHGO_KIOSK_BENCH_N").ok().and_then(|v| v.parse().ok()).unwrap_or(30))
        .max(30); // the gate needs at least 30 iterations per path
    let dir = Path::new(fdir);
    let load = |n: &str| -> Value { serde_json::from_slice(&std::fs::read(dir.join(format!("{n}.json"))).expect("fixture")).expect("json") };
    let main = load("main");
    let clock = tick_text(&main, [1540.0, 60.0, 1920.0, 140.0]);
    let (day, menu, osk) = (with_overlay(&main, &load("day")), with_overlay(&main, &load("menu")), with_overlay(&main, &load("osk")));
    let sc = |v: &Value| Scene::from_json(v);
    let (m, cl, d, me, os) = (sc(&main), sc(&clock), sc(&day), sc(&menu), sc(&osk));

    let t_setup = Instant::now();
    let mut r = Replay::new(load_faces(&fonts_dir()));
    r.set_paint_stats(true); // FX41 (R6): this bench prints the µs attribution, which is opt-in now
    r.paint(&m);
    let mut x = x11::open_x11(false); // the window stays UNMAPPED: the live kiosk keeps the screen
    x11::shm_attach(&mut x);
    for ov in [&d, &me, &os] { r.prewarm(ov); }
    eprintln!("setup+prewarm: {} ms", t_setup.elapsed().as_millis());

    let mut run = |from: &Scene, to: &Scene, s: &mut Vec<Sample>| {
        let t0 = Instant::now();
        let rects = r.update(from, to);
        let t1 = Instant::now();
        let nrects = rects.len();
        for rc in &rects { x11::present(&mut x, &r.pm, rc[0], rc[1], rc[2], rc[3]); }
        xsync(&x.conn); // round trip: the server has seen every put when this returns
        let t2 = Instant::now();
        let up = t1.duration_since(t0).as_secs_f64() * 1e3;
        s.push((t2.duration_since(t0).as_secs_f64() * 1e3, up, nrects));
    };

    let paths: [(&str, &Scene, &Scene); 8] = [
        ("clock tick", &m, &cl), ("clock revert", &cl, &m),
        ("day open", &m, &d), ("day close", &d, &m),
        ("launcher open", &m, &me), ("launcher close", &me, &m),
        ("keyboard open", &m, &os), ("keyboard close", &os, &m),
    ];
    let mut samples: Vec<Vec<Sample>> = vec![vec![]; paths.len()];
    let mut sink = vec![]; // warmup: font/glyph caches, X connection, SHM pages all hot
    for _ in 0..3 { for (_, a, b) in paths.iter() { run(a, b, &mut sink); } }
    for _ in 0..n { for (i, (_, a, b)) in paths.iter().enumerate() { run(a, b, &mut samples[i]); } }

    // whole-frame present on its own (the dim-everything worst case the popups pay)
    let (fw, fh) = (r.pm.width() as i32, r.pm.height() as i32);
    let mut full = vec![];
    for k in 0..13 {
        let t0 = Instant::now();
        x11::present(&mut x, &r.pm, 0, 0, fw, fh);
        xsync(&x.conn);
        if k >= 3 { full.push(t0.elapsed().as_secs_f64() * 1e3); }
    }
    let (mut f50, mut f95) = (full.clone(), full.clone());
    println!("E2E {name:<15} n={n:<3} rects=1    total p50 {p50:>7.2} p95 {p95:>7.2} max {pmax:>7.2}",
        name = "full present", n = full.len(), p50 = pct(&mut f50, 0.5), p95 = pct(&mut f95, 0.95), pmax = pct(&mut full, 1.0));
    for (name, _, _) in paths.iter() { row(name, &samples[paths.iter().position(|p| p.0 == *name).unwrap()]); }
    let (hwm, rss) = mem();
    println!("MEM VmHWM {hwm}  VmRSS {rss}");
}

// ---- bench-fade: the A09 compliment fade (T1 chunk 3b) — per-frame cost of the message fade on
// the live server (unmapped window, same procedure as bench-e2e), and the measured region
// present+sync cost that feeds the lite step-count formula N (owner decision: native measurement,
// not the web default 190 ms). Each frame is the real path: driver evaluates the tweens, Replay
// repaints only the damage rects, present sends exactly those rects, and we barrier on the X
// round trip.

fn msg_raw(dl: &Value) -> usize {
    dl["items"].as_array().unwrap().iter().enumerate()
        .filter(|(_, it)| it["k"] == "t" && it["fs"].as_f64().unwrap_or(0.0) >= 40.0
            && it["g"].as_array().is_some_and(|g| !g.is_empty()
                && g.iter().all(|r| (560.0..=1010.0).contains(&r[2].as_f64().unwrap()))))
        .max_by(|(_, a), (_, b)| a["fs"].as_f64().unwrap().partial_cmp(&b["fs"].as_f64().unwrap()).unwrap())
        .unwrap().0
}
fn scene_idx(sc: &Scene, dl: &Value, raw: usize) -> usize {
    let h = Scene::from_json(&serde_json::json!({"items": [&dl["items"][raw]]})).items[0].hash;
    sc.items.iter().position(|it| it.hash == h).expect("item present")
}
fn swap_variant(dl: &Value, idx: usize) -> Value {
    let mut n = dl.clone();
    let items = n["items"].as_array_mut().unwrap();
    for g in items[idx]["g"].as_array_mut().unwrap() { g[0] = Value::String("Q".to_string()); }
    items[idx]["s"] = Value::String("Q".repeat(items[idx]["g"].as_array().unwrap().len()));
    n
}

/// One out-leg → swap → in-leg cycle at `fade_ms`, sampled every step_ms; samples carry
/// (update=driver-eval, repaint=raster, present=X put + round trip) in ms plus the damage rects.
#[allow(clippy::too_many_arguments)]
fn fade_cycle(r: &mut Replay, x: &mut x11::X11, drv: &mut AnimDriver, clk: &ManualClock,
    base: &Scene, idx: usize, next: &[Arc<Item>], cfg: &FadeConfig, step: i64,
    out: &mut Vec<(f64, f64, f64, usize)>, area_out: &mut Vec<f64>) {
    drv.clear();
    r.paint(base); // put the framebuffer in the from-state (untimed setup)
    let mut fade = MessageFade::new(*cfg, vec![idx], next.to_vec());
    fade.begin(drv, base, 0);
    let frames = 2 * cfg.fade_ms / step + 2;
    for f in 0..=frames {
        let t = f * step;
        clk.set(t);
        let t0 = Instant::now();
        let (scene, rects) = drv.paint_frame(base); // tween eval + scene patch
        let t1 = Instant::now();
        r.repaint(&scene, &rects); // exact partial repaint into the framebuffer
        let t2 = Instant::now();
        for rc in &rects { x11::present(x, &r.pm, rc[0], rc[1], rc[2], rc[3]); }
        xsync(&x.conn);
        let t3 = Instant::now();
        out.push((
            t1.duration_since(t0).as_secs_f64() * 1e3,
            t2.duration_since(t1).as_secs_f64() * 1e3,
            t3.duration_since(t2).as_secs_f64() * 1e3,
            rects.len()));
        area_out.push(rects.iter().map(|rc| ((rc[2] - rc[0]) * (rc[3] - rc[1])) as f64).sum());
    }
}

fn stat(name: &str, v: &[f64]) {
    let (mut a, mut b, mut c) = (v.to_vec(), v.to_vec(), v.to_vec());
    println!("FADE {name:<24} p50 {:>7.2} p95 {:>7.2} max {:>7.2} (ms)", pct(&mut a, 0.5), pct(&mut b, 0.95), pct(&mut c, 1.0));
}

pub fn bench_fade(fdir: &str, n_arg: Option<&String>) {
    let n = n_arg.and_then(|a| a.parse().ok())
        .unwrap_or_else(|| std::env::var("DASHGO_KIOSK_BENCH_N").ok().and_then(|v| v.parse().ok()).unwrap_or(10))
        .max(6);
    let dir = Path::new(fdir);
    let load = |n: &str| -> Value { serde_json::from_slice(&std::fs::read(dir.join(format!("{n}.json"))).expect("fixture")).expect("json") };
    let main_dl = load("main");
    let raw = msg_raw(&main_dl);
    let swapped = swap_variant(&main_dl, raw);
    let (base, swap) = (Scene::from_json(&main_dl), Scene::from_json(&swapped));
    let idx = scene_idx(&base, &main_dl, raw);
    let next = vec![swap.items[idx].clone()];

    let step: i64 = 16;
    let fade_ms: i64 = 750;
    let t_setup = Instant::now();
    let mut r = Replay::new(load_faces(&fonts_dir()));
    r.set_paint_stats(true); // FX41 (R6): this bench prints the µs attribution, which is opt-in now
    r.paint(&base);
    let mut x = x11::open_x11(false); // the window stays UNMAPPED: the live kiosk keeps the screen
    x11::shm_attach(&mut x);
    r.prewarm(&swap);
    let clk = ManualClock::new(0);
    let mut drv = AnimDriver::new(step, clk.time_fn());
    eprintln!("setup+prewarm: {} ms  message item #{raw} (scene {idx}), damage follows its bbox", t_setup.elapsed().as_millis());

    // bootstrap (untimed): lite lane must not use the web default budget — measure the native
    // region present+sync first and derive N from it (owner decision)
    let mut boot: Vec<(f64, f64, f64, usize)> = vec![];
    let mut boot_area = vec![];
    for _ in 0..3 {
        fade_cycle(&mut r, &mut x, &mut drv, &clk, &base, idx, &next,
            &FadeConfig { fade_ms, lite: false, ..Default::default() }, step, &mut boot, &mut boot_area);
    }
    let mut pres: Vec<f64> = boot.iter().map(|s| s.2).collect();
    let budget = pct(&mut pres, 0.5);
    let lite_cfg = FadeConfig { fade_ms, lite: true, ..Default::default() };
    println!("PRESENT fade-frame region present+sync p50 {budget:.2} ms; lite N for {fade_ms} ms = {} (D28)", lite_cfg.step_count());

    let mut smooth: Vec<(f64, f64, f64, usize)> = vec![];
    let mut lite: Vec<(f64, f64, f64, usize)> = vec![];
    let (mut lane_area_smooth, mut lane_area_lite) = (vec![], vec![]);
    for _ in 0..n {
        fade_cycle(&mut r, &mut x, &mut drv, &clk, &base, idx, &next, &FadeConfig { fade_ms, ..Default::default() }, step, &mut smooth, &mut lane_area_smooth);
        fade_cycle(&mut r, &mut x, &mut drv, &clk, &base, idx, &next, &lite_cfg, step, &mut lite, &mut lane_area_lite);
    }
    for (name, s, mut area) in [("non-lite ease-in-out", &smooth, lane_area_smooth), ("lite steps", &lite, lane_area_lite)] {
        let upd: Vec<f64> = s.iter().map(|q| q.0).collect();
        let rep: Vec<f64> = s.iter().map(|q| q.1).collect();
        let pre: Vec<f64> = s.iter().map(|q| q.2).collect();
        let tot: Vec<f64> = s.iter().map(|q| q.0 + q.1 + q.2).collect();
        let rects = s.iter().map(|q| q.3).max().unwrap();
        println!("FADE {name:<24} frames={} rects={rects} damage~{:.0} px²", s.len(), pct(&mut area, 0.5));
        stat(&format!("{name} update"), &upd);
        stat(&format!("{name} repaint"), &rep);
        stat(&format!("{name} present+sync"), &pre);
        stat(&format!("{name} TOTAL"), &tot);
    }
    let (hwm, rss) = mem();
    println!("MEM VmHWM {hwm}  VmRSS {rss}");
}

// ---- bench-spin: the T1(e) gate — chore-wheel spin frames (AnimDriver paint_frame + exact
// repaint + present(rects) + X round trip) on the live server, window unmapped as always. The
// whole suite (B07 rotate transition + drift/pointer/pulse loops, then the revert + result pop)
// runs through the real controller; the timed window is every frame of the 2450 ms spin.

pub fn bench_spin(fdir: &str, runs_arg: Option<&String>) {
    use dashgo_kiosk::anim::{ChoreWheelSpin, SpinPhase, spin_backdrop_from, spin_backdrop_rect, wheel_groups, SPIN_MS, SPIN_STEP_MS};
    let runs = runs_arg.and_then(|a| a.parse().ok())
        .unwrap_or_else(|| std::env::var("DASHGO_KIOSK_BENCH_N").ok().and_then(|v| v.parse().ok()).unwrap_or(10))
        .max(10); // the gate needs >= 10 full spins
    let (count, winner) = (std::env::var("DASHGO_SPIN_COUNT").ok().and_then(|v| v.parse().ok()).unwrap_or(8usize),
                           std::env::var("DASHGO_SPIN_WINNER").ok().and_then(|v| v.parse().ok()).unwrap_or(3usize));
    let dir = Path::new(fdir);
    let dl: Value = serde_json::from_slice(&std::fs::read(dir.join("chores.json")).expect("fixtures/chores.json")).expect("json");
    let base = Scene::from_json(&dl);
    let (g, geom) = wheel_groups(&dl, &base).expect("the chore wheel must be present in the fixture");

    let mut r = Replay::new(load_faces(&fonts_dir()));
    r.set_paint_stats(true); // FX41 (R6): this bench prints the µs attribution, which is opt-in now
    r.paint(&base);
    let mut x = x11::open_x11(false); // UNMAPPED window: the live kiosk keeps the screen
    x11::shm_attach(&mut x);
    r.prewarm(&base); // glyph/run/group-layer caches resident before any timing
    // T1(e) chunk 4b: cache the static backdrop under the wheel (the modal box's gradient, blurred
    // shadow and text) over the spin's worst-case disc, so a spin frame region = backdrop copy +
    // group blits + after-items instead of re-rasterizing everything under the wheel every frame.
    r.set_backdrop(&base, spin_backdrop_rect(&base, &g, &geom), spin_backdrop_from(&g));
    let (fw, fh) = (r.pm.width() as i32, r.pm.height() as i32);

    // (total, update, present) ms per spin frame; damage px² and rect counts alongside.
    // repaint time = total - update - present (same accounting split as bench-fade's stat rows).
    let (mut tot, mut up, mut rp, mut pre, mut dmg, mut nrect): (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) =
        (vec![], vec![], vec![], vec![], vec![], vec![]);
    let mut frames = 0usize;
    for run in 0..runs {
        let mut cw = ChoreWheelSpin::new(g, geom);
        let clk = ManualClock::new(0);
        let mut drv = AnimDriver::new(SPIN_STEP_MS, clk.time_fn()); // D29: the spin is paced at 30 fps
        cw.begin(&mut drv, 0, count, winner, false);
        r.paint(&base); // reset the framebuffer to the spin's starting pixels (untimed)
        x11::present(&mut x, &r.pm, 0, 0, fw, fh);
        xsync(&x.conn);
        let mut t = 0i64;
        loop {
            clk.set(t);
            if t == cw.spin_end() { cw.complete(&mut drv, t); } // B11 starts on the exact end tick
            let t0 = Instant::now();
            let (scene, rects) = drv.paint_frame(&base);
            let t1 = Instant::now();
            r.repaint(&scene, &rects); // exact partial repaint into the framebuffer
            let t2 = Instant::now();
            for rc in &rects { x11::present(&mut x, &r.pm, rc[0], rc[1], rc[2], rc[3]); }
            xsync(&x.conn);
            let t3 = Instant::now();
            if run > 0 && t <= SPIN_MS { // run 0 is the warmup; only spin frames are timed
                let px: i64 = rects.iter().map(|rc| (rc[2] - rc[0]).max(0) as i64 * (rc[3] - rc[1]).max(0) as i64).sum();
                tot.push(t3.duration_since(t0).as_secs_f64() * 1e3);
                up.push(t1.duration_since(t0).as_secs_f64() * 1e3);
                rp.push(t2.duration_since(t1).as_secs_f64() * 1e3);
                pre.push(t3.duration_since(t2).as_secs_f64() * 1e3);
                dmg.push(px as f64);
                nrect.push(rects.len() as f64);
                frames += 1;
            }
            match drv.next_wake() {
                Some(n) => t = n,
                None => { assert_eq!(cw.phase(), SpinPhase::Complete, "loop stopped before the wheel settled"); break; }
            }
        }
    }
    println!("SPIN chores {count}-chore winner#{winner} runs={runs} (1 warmup + {} timed) spin-frames={frames} ({} per spin, {SPIN_MS} ms @ {SPIN_STEP_MS} ms grid, D29 30 fps)", runs - 1, frames / (runs - 1));
    println!("SPIN update+repaint+present+sync  p50 {:>6.2} p95 {:>6.2} max {:>6.2} ms", pct(&mut tot.clone(), 0.5), pct(&mut tot.clone(), 0.95), pct(&mut tot, 1.0));
    println!("SPIN update (driver eval)        p50 {:>6.2} p95 {:>6.2} ms", pct(&mut up.clone(), 0.5), pct(&mut up, 0.95));
    println!("SPIN repaint (region paint+blit) p50 {:>6.2} p95 {:>6.2} ms", pct(&mut rp.clone(), 0.5), pct(&mut rp, 0.95));
    println!("SPIN present+sync                p50 {:>6.2} p95 {:>6.2} ms", pct(&mut pre.clone(), 0.5), pct(&mut pre, 0.95));
    println!("SPIN damage px² p50 {:.0} p95 {:.0} max {:.0}   rects p50 {:.0} max {:.0}",
        pct(&mut dmg.clone(), 0.5), pct(&mut dmg.clone(), 0.95), pct(&mut dmg, 1.0), pct(&mut nrect.clone(), 0.5), pct(&mut nrect, 1.0));
    let bget = |k: &str| r.stats.get(k).copied().unwrap_or(0);
    println!("SPIN backdrop: {builds} build, {rebuilds} rebuild, {hits} region copy-hits",
        builds = bget("backdrop_build"), rebuilds = bget("backdrop_rebuild"), hits = bget("backdrop_hit"));
    let mut st: Vec<_> = r.stats.iter().filter(|(k, _)| k.starts_with("us_") || k.starts_with("bd_") || k.starts_with("blit_") || **k == "bgi_unhandled").collect();
    st.sort();
    println!("SPIN stats (µs accumulated): {st:?}");
    let (hwm, rss) = mem();
    println!("MEM VmHWM {hwm}  VmRSS {rss}");
}
