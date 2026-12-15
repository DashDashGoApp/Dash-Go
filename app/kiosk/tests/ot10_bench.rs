#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! OT10 bench (headless): the cost of a calendar scroll step and of a `.show` flip, i.e. the frames
//! the Balanced `#snapback` halo rides. `DASHGO_BENCH=1 cargo test --release --test ot10_bench --
//! --ignored --nocapture`. Compiles against the BASE tree as well (it uses only `snapback::rect` +
//! `regions::rect_damage`), so the same binary measures base and head.
use dashgo_kiosk::kiosk::overlay::{self, OverlaySlot};
use dashgo_kiosk::kiosk::{actions, layers, regions, snapback, surfpaint};
use dashgo_kiosk::render::{diff_damage, load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use std::time::Instant;

fn vis(rel: &str) -> std::path::PathBuf {
    let root = std::env::var("DASHGO_KIOSK_ROOT").unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").to_string());
    std::path::PathBuf::from(root).join("fixtures/visual").join(rel)
}
fn json(p: &std::path::PathBuf) -> serde_json::Value { serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap() }

struct Rig { scene: Scene, regs: Vec<regions::Region>, lyr: layers::Layers, slot: OverlaySlot, vp: [i32; 2] }

fn build(fonts: &str, vp: (u32, u32)) -> (Replay, Rig) {
    let label = format!("{}x{}", vp.0, vp.1);
    let payload = json(&vis("payload/dash.json"));
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let table = StyleTable::load(&vis(&format!("styles_{label}.json"))).unwrap();
    let fs = FeedScene::load(vis(&format!("scenes/dash_{label}.json")).to_str().unwrap());
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).unwrap();
    let chrome = CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    let mut rp = Replay::new(load_faces(fonts));
    let scene = build_dashboard(&data, &seam, (vp.0 as f64, vp.1 as f64), "lite", &clock, &Zone::load_named("America/Chicago"), &chrome, &table, &mut rp).scene;
    let regs = regions::detect_scene(&scene, &[]);
    let lyr = layers::build(&scene, &regs, &mut rp);
    let slot = OverlaySlot::new();
    (rp, Rig { scene, regs, lyr, slot, vp: [vp.0 as i32, vp.1 as i32] })
}

fn q(v: &mut Vec<f64>, p: f64) -> f64 { v.sort_by(|a, b| a.partial_cmp(b).unwrap()); v[(((v.len() - 1) as f64) * p).round() as usize] }

#[test]
#[ignore = "OT10 bench: needs DASHGO_BENCH=1 + DASHGO_KIOSK_FONTS"]
fn calendar_step_and_flip() {
    if std::env::var("DASHGO_BENCH").is_err() { println!("ot10 bench skipped (set DASHGO_BENCH=1)"); return }
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let rounds: usize = std::env::var("DASHGO_BENCH_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(4);
    let iters: usize = std::env::var("DASHGO_BENCH_RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(20);
    let vp = (1920u32, 1080u32);
    let (mut rp, mut rig) = build(&fonts, vp);
    let i = rig.regs.iter().position(|g| g.name == "calendar").expect("calendar region");
    let home = actions::calendar_home_top(&rig.scene);
    let mut step_us: Vec<f64> = Vec::new();
    let mut flip_us: Vec<f64> = Vec::new();
    let mut prev = rig.scene.clone();
    let mut p: Vec<f64> = rig.regs.iter().map(|g| g.scroller.top()).collect();
    let mut away = false;
    for r in 0..rounds {
        // (1) a calendar scroll step: away/home alternating, the loop's own damage + paint
        for k in 0..iters {
            let d = if k % 2 == 0 { 24.0 } else { -24.0 };
            let top = rig.regs[i].scroller.top() + d;
            rig.regs[i].scroller.scroll_to(top, false);
            let cur = overlay::compose(&rig.scene, &rig.regs, None, "", "", "", &[], None);
            let t0 = Instant::now();
            let mut dmg = diff_damage(&prev, &cur);
            if snapback::away(&rig.scene, &rig.regs) != away {
                away = !away;
                dmg.extend(snapback::rect(&rig.scene).and_then(|b0| regions::rect_damage(b0, rig.vp)));
            }
            let tops: Vec<f64> = rig.regs.iter().map(|g| g.scroller.top()).collect();
            rp.shift = None;
            surfpaint::step_paint(&mut rp, &cur, &rig.slot, &mut rig.lyr, &rig.regs, &mut p, dmg, &tops);
            step_us.push(t0.elapsed().as_secs_f64() * 1e3);
            prev = cur;
        }
        // (2) a `.show` flip: the button appears/disappears (its own damage + paint)
        for k in 0..iters {
            let top = if k % 2 == 0 { home + 120.0 } else { home };
            rig.regs[i].scroller.scroll_to(top, false);
            let cur = overlay::compose(&rig.scene, &rig.regs, None, "", "", "", &[], None);
            let t0 = Instant::now();
            let mut dmg = diff_damage(&prev, &cur);
            if snapback::away(&rig.scene, &rig.regs) != away {
                away = !away;
                dmg.extend(snapback::rect(&rig.scene).and_then(|b0| regions::rect_damage(b0, rig.vp)));
            }
            let tops: Vec<f64> = rig.regs.iter().map(|g| g.scroller.top()).collect();
            rp.shift = None;
            surfpaint::step_paint(&mut rp, &cur, &rig.slot, &mut rig.lyr, &rig.regs, &mut p, dmg, &tops);
            flip_us.push(t0.elapsed().as_secs_f64() * 1e3);
            prev = cur;
        }
        println!("round {r} done");
    }
    for (name, v) in [("calendar step", &mut step_us), ("show flip", &mut flip_us)] {
        let (p50, p95) = (q(v, 0.5), q(v, 0.95));
        println!("OT10-BENCH {name:<14} n={} p50 {p50:.3} ms  p95 {p95:.3} ms  min {:.3} max {:.3}", v.len(), v[0], v[v.len() - 1]);
    }
}
