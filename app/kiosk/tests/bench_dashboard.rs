#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! S6a — the dev device speed check for the REAL dashboard build: how long does it take to
//! `scene_build::build_dashboard` the whole main dashboard from the synthetic V3 payload, and to
//! paint it (full frame / clock-only damage / a 40 px calendar scroll step)?
//!
//! Why: on a data refresh the kiosk must rebuild the scene and repaint inside one frame budget on a
//! Pi Zero 2 W (A53). This bench answers "can the Pi rebuild on data refresh, or do we need
//! incremental rebuilds?" with device numbers, not rig numbers.
//!
//! Built as a release TEST BINARY and copied to the dev device, like `tests/bench_cal_autofit.rs`:
//!   cargo test --release --target aarch64-unknown-linux-musl --test bench_dashboard --no-run
//! and it is a no-op in the rig suite unless `DASHGO_BENCH=1`.
//!
//! Env: DASHGO_BENCH=1 (required), DASHGO_KIOSK_ROOT (fixtures dir; defaults to the crate dir),
//! DASHGO_KIOSK_FONTS (required), DASHGO_BENCH_RUNS (default 20).
//! Inputs are the sanitized fixtures only — no household data, no network, read-only.
//!
//! Timed units (N runs each, p50/p95/max ms):
//!   build        build_dashboard on a warm Replay (the production shape: one process, reused caches)
//!   full paint   a full-frame Replay::paint of the built scene
//!   clock        Replay::repaint of the clock region only (what the frame loop damages per tick)
//!   clock bld    the same-tick rebuild (the clock text is a build input) — pair with `clock`
//!   scroll40     Replay::repaint of the calendar port from the 40 px-scrolled scene
//!   scroll40 bld the scroll rebuild itself (scroll offset is a build input too)
//! Peak RSS (VmHWM) is printed at the end. Damage regions are printed as evidence.
use std::path::PathBuf;
use std::time::Instant;

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, Clock, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

/// The two production viewports. the dev device's own screen is 1920x1080 (lite profile); 1024x600 is the
/// compact/balanced viewport, measured so the numbers are comparable with every other kiosk bench.
const VIEWS: [(&str, u32, u32, &str); 2] = [
    ("1920x1080", 1920, 1080, "lite"),
    ("1024x600", 1024, 600, "balanced"),
];

fn root() -> PathBuf {
    PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").to_string()))
}

fn vis(rel: &str) -> PathBuf { root().join("fixtures/visual").join(rel) }

fn json(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

fn n_runs() -> usize {
    std::env::var("DASHGO_BENCH_RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(20)
}

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p).round() as usize]
}

fn report(vp: &str, name: &str, mut v: Vec<f64>) {
    let (p50, p95, max) = (pct(&mut v, 0.5), pct(&mut v, 0.95), pct(&mut v, 1.0));
    println!("DASHBENCH {vp:<9} {name:<10} n={:<3} p50 {p50:8.2} ms  p95 {p95:8.2} ms  max {max:8.2} ms", v.len());
}

/// VmHWM/VmRSS of this process (peak RSS is what matters on a 420 MB device).
fn mem() -> (String, String) {
    let (mut hwm, mut rss) = ("?".to_string(), "?".to_string());
    if let Ok(st) = std::fs::read_to_string("/proc/self/status") {
        for l in st.lines() {
            if let Some(v) = l.strip_prefix("VmHWM:") { hwm = v.trim().to_string(); }
            if let Some(v) = l.strip_prefix("VmRSS:") { rss = v.trim().to_string(); }
        }
    }
    (hwm, rss)
}

/// The measured app-shell seam (same derivation as tests/scene_dashboard.rs): `#calwrap` and the
/// scroll port under `#calhead`, read from the captured dashboard scene of the same viewport.
fn chrome_for(capture: &str) -> CalChrome {
    let p = vis(capture);
    let fs = FeedScene::load(p.to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] }
}

fn shift(c: &CalChrome, dy: f64) -> CalChrome {
    CalChrome { wrap: c.wrap, port: c.port, head_h: c.head_h, snapback: c.snapback, row0_top: c.row0_top + dy }
}

/// Integer bounds of every item whose owner key contains `needle` (the clock's own damage region).
fn owner_rect(sc: &Scene, needle: &str) -> [i32; 4] {
    let mut u = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for it in sc.items.iter().filter(|i| i.owner.as_deref().is_some_and(|o| o.contains(needle))) {
        let b = it.bbox;
        u = [u[0].min(b[0]), u[1].min(b[1]), u[2].max(b[2]), u[3].max(b[3])];
    }
    assert!(u[0] < u[2] && u[1] < u[3], "no painted item under {needle}");
    [u[0].floor() as i32, u[1].floor() as i32, u[2].ceil() as i32, u[3].ceil() as i32]
}

#[allow(clippy::too_many_arguments)]
fn build(data: &dashgo_kiosk::data::DashboardData, seam: &DashScene, vw: u32, vh: u32, profile: &str,
         clock: &Clock, z: &Zone, chrome: &CalChrome, table: &StyleTable, rp: &mut Replay) -> Scene {
    build_dashboard(data, seam, (vw as f64, vh as f64), profile, clock, z, chrome, table, rp).scene
}

#[test]
#[ignore]
fn dashboard_build_and_paint() {
    if std::env::var("DASHGO_BENCH").is_err() {
        println!("bench skipped (set DASHGO_BENCH=1; this is the dev device timing binary)");
        return;
    }
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    let runs = n_runs();
    let z = Zone::load_named("America/Chicago");
    let payload = json(&vis("payload/dash.json"));
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    // Clock-only change: one minute later is enough to restyle the same runs.
    let clock2 = Clock { date: clock.date.clone(), time: seam.clock(false).time.clone(), ..Default::default() };

    for (label, vw, vh, profile) in VIEWS {
        let table = StyleTable::load(&vis(&format!("styles_{label}.json"))).expect("S2 style table");
        let chrome = chrome_for(&format!("scenes/dash_{label}.json"));
        let mut rp = Replay::new(load_faces(&fonts));

        // Cold first build (fresh process shape): printed, not part of the p50 table.
        let t = Instant::now();
        let first = build(&data, &seam, vw, vh, profile, &clock, &z, &chrome, &table, &mut rp);
        println!("DASHBENCH {label:<9} build cold {:.2} ms (first build, cold caches)", t.elapsed().as_secs_f64() * 1e3);

        // 1) build_dashboard, warm Replay (the data-refresh shape).
        let mut v = vec![];
        let mut scene = first;
        for _ in 0..runs {
            let t = Instant::now();
            scene = build(&data, &seam, vw, vh, profile, &clock, &z, &chrome, &table, &mut rp);
            v.push(t.elapsed().as_secs_f64() * 1e3);
        }
        report(label, "build", v);

        // 2) full-frame paint of the built scene (every glyph/box repainted; caches warm).
        rp.paint(&scene);
        let mut v = vec![];
        for _ in 0..runs {
            let t = Instant::now();
            std::hint::black_box(rp.paint(&scene));
            v.push(t.elapsed().as_secs_f64() * 1e3);
        }
        report(label, "full paint", v);

        // 3) clock-only repaint: the damage region the kiosk loop hands to `repaint` is the clock's
        //    own box (every item under `#clock`); the frame it paints into is the base scene.
        let clock_dmg = owner_rect(&scene, "#clock");
        let mut v = vec![];
        for _ in 0..runs {
            let t = Instant::now();
            rp.repaint(&scene, &[clock_dmg]);
            v.push(t.elapsed().as_secs_f64() * 1e3);
        }
        report(label, "clock", v);
        // FX91: the damage the loop actually hands over on a seconds-only tick — the seconds box
        // alone (the digit box only repaints when its text moves). Pair with `clock` above: the
        // difference is what the tick stopped rastering every second.
        if let Some(c) = dashgo_kiosk::kiosk::regions::Clock::detect_scene(&scene) {
            let sec_dmg = c.tick_damage_runs(false, true, false, [vw as i32, vh as i32]);
            let mut v = vec![];
            for _ in 0..runs {
                let t = Instant::now();
                rp.repaint(&scene, &sec_dmg);
                v.push(t.elapsed().as_secs_f64() * 1e3);
            }
            report(label, "clock sec", v);
            println!("DASHBENCH {label:<9} clock damage: digit+seconds {:?} | seconds-only {:?}", clock_dmg, sec_dmg);
        }
        // The same step in production also rebuilds the scene (the clock text is an input), so the
        // rebuild is reported next to the repaint: that pair is the real clock-tick cost.
        let mut v = vec![];
        for _ in 0..runs {
            let t = Instant::now();
            std::hint::black_box(build(&data, &seam, vw, vh, profile, &clock2, &z, &chrome, &table, &mut rp));
            v.push(t.elapsed().as_secs_f64() * 1e3);
        }
        report(label, "clock bld", v);

        // 4) calendar-region repaint after a 40 px scroll step: `#calwrap`'s scroll port, the region
        //    the shell damages for a drag/tick translate. Painted from the SCROLLED scene so the
        //    numbers include the moved chips' glyph runs (their text runs are cache-keyed by owner,
        //    so a scroll re-shapes nothing).
        let scrolled = build(&data, &seam, vw, vh, profile, &clock, &z, &shift(&chrome, 40.0), &table, &mut rp);
        let port = [chrome.port[0].floor() as i32, chrome.port[1].floor() as i32,
                    (chrome.port[0] + chrome.port[2]).ceil() as i32, (chrome.port[1] + chrome.port[3]).ceil() as i32];
        let mut v = vec![];
        for _ in 0..runs {
            let t = Instant::now();
            rp.repaint(&scrolled, &[port]);
            v.push(t.elapsed().as_secs_f64() * 1e3);
            let t = Instant::now();
            rp.repaint(&scene, &[port]);
            v.push(t.elapsed().as_secs_f64() * 1e3);
        }
        report(label, "scroll40", v);
        println!("DASHBENCH {label:<9} damage regions: clock {:?} calendar {:?}", clock_dmg, port);
        // The 40 px rebuild itself is the other half of a scroll step (scroll is a rebuild input).
        let mut v = vec![];
        for _ in 0..runs {
            let t = Instant::now();
            std::hint::black_box(build(&data, &seam, vw, vh, profile, &clock, &z, &shift(&chrome, 40.0), &table, &mut rp));
            v.push(t.elapsed().as_secs_f64() * 1e3);
        }
        report(label, "scroll40 bld", v);

        // 5) F2a scroll layers: the content layer is built once per scene build, and a scroll
        //    frame is a row memcpy of the visible slice + a present of the region rect only
        //    (nothing is re-rasterized). `layers` = the build; `scroll lay` = one such frame.
        let regs = dashgo_kiosk::kiosk::regions::detect_scene(&scene, &[]);
        let mut v = vec![];
        for _ in 0..runs.min(5) {
            let t = Instant::now();
            let l = std::hint::black_box(dashgo_kiosk::kiosk::layers::build(&scene, &regs, &mut rp));
            v.push(t.elapsed().as_secs_f64() * 1e3);
            std::hint::black_box(&l);
        }
        report(label, "layers", v);
        let mut lyr = dashgo_kiosk::kiosk::layers::build(&scene, &regs, &mut rp);
        dashgo_kiosk::kiosk::layers::report("bench", &lyr);
        let mut painted: Vec<f64> = regs.iter().map(|g| g.scroller.top()).collect();
        let mut v = vec![];
        for i in 0..runs.max(60) {
            // walk the first region's scroll top down its content and back, one step per frame
            let top = if (i / 20) % 2 == 0 { (i % 20) as f64 * 24.0 } else { (20 - i % 20) as f64 * 24.0 };
            let mut tops: Vec<f64> = regs.iter().map(|g| g.scroller.top()).collect();
            if !tops.is_empty() { tops[0] = top.min(regs[0].scroller.max()); }
            let t = Instant::now();
            let dmg = dashgo_kiosk::kiosk::layers::paint_damage(&mut rp, &scene, &mut lyr, &regs, &mut painted, Vec::new(), &tops, None);
            std::hint::black_box(&dmg);
            v.push(t.elapsed().as_secs_f64() * 1e3);
        }
        report(label, "scroll lay", v);
    }

    let (hwm, rss) = mem();
    println!("DASHBENCH peak RSS VmHWM {hwm}  now VmRSS {rss}");
}