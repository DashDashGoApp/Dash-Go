#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX64 — the Q54 "box lever" for the scrolled `Show hourly` step, its attribution, and its gate.
//!
//! Q54 measured the step's `us_box` at 41.6 ms of a 63.3 ms device step and guessed at the cause
//! ("a coalescing lever must separate paint-damage from present windows before arguing area"). This
//! file answers it with numbers instead: every fill a box item issues is timed under a ROLE and its
//! two irreducible-looking costs are counted separately (`render::boxstat`) — blended pixels, and
//! the pixels the AA coverage raster had to allocate, clear and scan. A ROLE whose mask px dwarfs
//! its blend px is not painting ink, it is paying for a window.
//!
//! The bench prints both arms (lever off = the pre-FX64 fill, lever on = the shipped fill) over the
//! same 8-step walk at both shipping viewports, and the `FX41` prefix is what `scripts/device-ab.sh`
//! greps, so the same binary is the device A/B.
//!
//! The gate is the FX27c invariant plus the FX64 question: at both viewports, every arm's PORT is
//! byte-identical to a fresh FULL paint, and the two lever arms are byte-identical to each other
//! over the WHOLE frame, step for step. Non-vacuity is a number: the ON arm must skip fills and
//! mask fewer pixels than the OFF arm on the same steps.
use std::collections::BTreeMap;
use std::time::Instant;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::overlay::{self, OverlaySlot};
use dashgo_kiosk::kiosk::{layers, regions, surfpaint, wxpop};
use dashgo_kiosk::render::{boxstat, diff_damage, load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;

/// The crate root the fixtures are read from: `DASHGO_KIOSK_ROOT` on a device, else this crate.
fn root() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").to_string()))
}
fn vis(rel: &str) -> std::path::PathBuf {
    root().join("fixtures/visual").join(rel)
}
fn json(p: &std::path::PathBuf) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}
fn int(r: [f32; 4]) -> [i32; 4] {
    [r[0].floor() as i32, r[1].floor() as i32, r[2].ceil() as i32, r[3].ceil() as i32]
}

fn chrome_for(capture: &str) -> CalChrome {
    let fs = FeedScene::load(vis(capture).to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] }
}

/// One forecast day with 24 synthetic hourly rows — the expanded `Show hourly` list.
fn wx_data(hours: usize) -> DashboardData {
    let time: Vec<String> = (0..hours).map(|h| format!("2026-11-25T{:02}:00", h % 24)).collect();
    let mut w = serde_json::Map::new();
    w.insert("time".into(), serde_json::json!(["2026-11-25"]));
    w.insert("weather_code".into(), serde_json::json!([61]));
    w.insert("temperature_2m_max".into(), serde_json::json!([44.6]));
    w.insert("temperature_2m_min".into(), serde_json::json!([31.2]));
    w.insert("apparent_temperature_max".into(), serde_json::json!([38.0]));
    w.insert("precipitation_probability_max".into(), serde_json::json!([60.0]));
    w.insert("precipitation_sum".into(), serde_json::json!([3.0]));
    w.insert("wind_speed_10m_max".into(), serde_json::json!([12.4]));
    w.insert("uv_index_max".into(), serde_json::json!([4.0]));
    w.insert("sunrise".into(), serde_json::json!(["2026-11-25T06:52"]));
    w.insert("sunset".into(), serde_json::json!(["2026-11-25T16:31"]));
    let mut d = DashboardData::default();
    d.settings.raw = serde_json::json!({ "timezone": "America/Chicago" });
    d.weather.raw = serde_json::json!({
        "daily": w,
        "hourly": {
            "time": time,
            "weather_code": vec![61; hours],
            "temperature_2m": (0..hours).map(|h| 40.0 + (h % 9) as f64).collect::<Vec<f64>>(),
            "precipitation_probability": vec![35.0; hours],
        },
    });
    d
}

struct Rig {
    scene: Scene,
    regs: Vec<regions::Region>,
    lyr: layers::Layers,
    slot: OverlaySlot,
    body: [i32; 4],
}

fn composed(rig: &Rig) -> Scene {
    overlay::compose_over(&overlay::compose(&rig.scene, &rig.regs, None, "", "", "", &[], None), &rig.slot)
}
/// THE reference frame: a full paint of the composed scene, in one shipped call.
fn full_ref(rp: &mut Replay, rig: &Rig) -> Scene {
    let c = composed(rig);
    rp.paint(&c);
    if let Some(o) = rig.slot.active() {
        if let Some(sb) = o.scroll() {
            o.paint_rec().note(o.items(), sb.offset);
        }
    }
    c
}
fn port_rows(rp: &Replay, body: [i32; 4]) -> Vec<u8> {
    let (w, x0, x1) = (rp.pm.width() as usize, body[0].max(0) as usize, body[2].min(rp.pm.width() as i32) as usize);
    let mut v = Vec::with_capacity((x1 - x0) * (body[3] - body[1]) as usize * 4);
    for y in body[1]..body[3] {
        let o = (y as usize * w + x0) * 4;
        v.extend_from_slice(&rp.pm.data()[o..o + (x1 - x0) * 4]);
    }
    v
}

fn open_hourly(fonts: &str, vp: (u32, u32)) -> Option<(Replay, Rig)> {
    let label = format!("{}x{}", vp.0, vp.1);
    let z = Zone::load_named("America/Chicago");
    let payload = json(&vis("payload/dash.json"));
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let table = StyleTable::load(&vis(&format!("styles_{label}.json"))).expect("S2 style table");
    let chrome = chrome_for(&format!("scenes/dash_{label}.json"));
    let mut rp = Replay::new(load_faces(fonts));
    let scene = build_dashboard(&data, &seam, (vp.0 as f64, vp.1 as f64), "lite", &clock, &z, &chrome, &table, &mut rp).scene;
    let regs = regions::detect_scene(&scene, &[]);
    let lyr = layers::build(&scene, &regs, &mut rp);
    let mut slot = OverlaySlot::new();
    assert!(wxpop::open(&mut slot, &wx_data(24), 0, &z, Some(&table), &scene, &mut rp), "the weather popup opens");
    let tog = dashgo_kiosk::scene_build::box_items(&scene.with_items(slot.active().unwrap().painted()))
        .into_iter().find(|(o, _)| o.ends_with("button.wxhourtoggle[0]")).map(|(_, r)| r).expect("the disclosure paints");
    assert!(overlay::on_tap(&mut slot, (tog[0] + tog[2] / 2.0) as f64, (tog[1] + tog[3] / 2.0) as f64), "the disclosure takes the tap");
    assert_eq!(slot.active().and_then(|o| o.active_view()), Some(1), "the expanded view is up");
    let bb = slot.active().and_then(|o| o.scroll()).expect("body port").body;
    let body = int([bb[0], bb[1], bb[0] + bb[2], bb[1] + bb[3]]);
    Some((rp, Rig { scene, regs, lyr, slot, body }))
}

/// One step, exactly as the loop runs it (`frame_step::step` then `surfpaint::step_paint`).
fn step(rp: &mut Replay, rig: &mut Rig, p: &mut Vec<f64>, prev: &Scene, cur: &Scene, shift: bool) -> Vec<[i32; 4]> {
    let tops: Vec<f64> = rig.regs.iter().map(|g| g.scroller.top()).collect();
    rp.shift = None;
    let mut dmg = Vec::new();
    if shift {
        let pinned = overlay::pinned_rects(&rig.scene);
        if let Some(d) = overlay::shift_step(rp, &rig.slot, &pinned) { dmg.extend(d); }
    }
    dmg.extend(diff_damage(prev, cur));
    surfpaint::step_paint(rp, cur, &rig.slot, &mut rig.lyr, &rig.regs, p, dmg, &tops)
}

fn npx_all(a: &[u8], b: &[u8]) -> usize { a.chunks(4).zip(b.chunks(4)).filter(|(x, y)| x != y).count() }

/// `boxstat::R_SKIPPED` as a usize, for indexing the role arrays.
const SKIPPED: usize = boxstat::R_SKIPPED as usize;

/// THE gate: three arms of the same 8-step walk (incl. the fractional step), at both viewports.
///
/// * every arm's PORT is byte-identical to a fresh full paint (the FX27c invariant, strict `np == 0`);
/// * the FX64 arm is byte-identical to the pre-FX64 fill over the WHOLE frame, step for step — the
///   lever may not move a pixel outside the port either;
/// * non-vacuity: the ON arm issues fewer fills (skips) and rasters a smaller coverage mask.
#[test]
fn fx64_box_lever_is_byte_identical() {
    let Some(fonts) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        println!("fx64: no DASHGO_KIOSK_FONTS, skipped");
        return;
    };
    let steps = [24.0f32, 24.0, -24.0, 24.0, -24.0, -24.0, 12.5, 24.0];
    let mut checked = 0;
    let (mut mask_off, mut mask_on) = (0u64, 0u64);
    for vp in [(1920u32, 1080u32), (1024, 600)] {
        let (mut rp, mut rig) = open_hourly(&fonts, vp).expect("popup");
        rp.set_paint_stats(true);
        let arms: [(&str, bool, bool); 3] = [
            ("no-lever", false, true),
            ("shift+fx64-off", true, false),
            ("shift+fx64-on", true, true),
        ];
        let mut frames: Vec<Vec<Vec<u8>>> = Vec::new();
        let mut masks: Vec<u64> = Vec::new();
        for &(name, shift, lever) in &arms {
            overlay::set_glyph_cull(Some(true));
            boxstat::set_lever(Some(lever));
            rig.slot.scroll_by(-1e6);
            let mut p: Vec<f64> = rig.regs.iter().map(|g| g.scroller.top()).collect();
            let mut prev = full_ref(&mut rp, &rig);
            let (mut shots, mut msum) = (Vec::new(), 0u64);
            for (i, d) in steps.iter().enumerate() {
                if !rig.slot.scroll_by(*d) { continue }
                let cur = composed(&rig);
                boxstat::take(); // clear this step's attribution
                let dmg = step(&mut rp, &mut rig, &mut p, &prev, &cur, shift);
                let got_port = port_rows(&rp, rig.body);
                let got_frame = rp.pm.data().to_vec();
                let want = { full_ref(&mut rp, &rig); port_rows(&rp, rig.body) };
                let np = npx_all(&got_port, &want);
                assert!(np == 0, "{vp:?} {name} step {i} ({d:+.1} px): {np} port px differ from a full paint");
                let (_, cnt, _, mask, wins, _) = boxstat::take();
                msum += mask.iter().sum::<u64>();
                if name == "shift+fx64-on" {
                    assert!(cnt[SKIPPED] > 0, "{vp:?} step {i}: the lever skipped no fill");
                    assert!(wins.len() > 0, "{vp:?} step {i}: the step painted no window");
                }
                let area: i64 = dmg.iter().map(|r| (r[2] - r[0]).max(0) as i64 * (r[3] - r[1]).max(0) as i64).sum();
                println!("FX41 FX64 {vp:?} {name:<15} step {i} ({d:+.1} px) damage {} rect(s) {area} px | fills {} skipped {} | mask px {}",
                    dmg.len(), cnt.iter().sum::<u64>(), cnt[SKIPPED], mask.iter().sum::<u64>());
                shots.push(got_frame);
                prev = cur;
                checked += 1;
            }
            frames.push(shots);
            masks.push(msum);
        }
        // The FX64 arm against the pre-FX64 fill, WHOLE frame, step for step.
        for (i, (a, b)) in frames[1].iter().zip(&frames[2]).enumerate() {
            let n = npx_all(a, b);
            if n != 0 {
                let w = vp.0 as usize;
                let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
                for (k, (p, q)) in a.chunks(4).zip(b.chunks(4)).enumerate() {
                    if p != q {
                        let (x, y) = (k % w, k / w);
                        x0 = x0.min(x); y0 = y0.min(y); x1 = x1.max(x); y1 = y1.max(y);
                        if n < 6 { println!("FX41 FX64 diff px ({x},{y}) off {:?} on {:?}", p, q); }
                    }
                }
                println!("FX41 FX64 {vp:?} step {i}: {n} px differ, bbox rows {y0}..{y1} cols {x0}..{x1}");
            }
            assert_eq!(n, 0, "{vp:?} step {i}: the FX64 fill and the pre-FX64 fill differ by {n} px");
        }
        // Non-vacuity: fewer coverage-mask pixels on the lever arm, over the same steps.
        mask_off += masks[1];
        mask_on += masks[2];
        assert!(masks[2] < masks[1], "{vp:?}: FX64 masked {} px, off {} px — the lever did nothing", masks[2], masks[1]);
        let n = npx_all(&frames[0][0], &frames[1][0]);
        println!("FX41 FX64 {vp:?}: no-lever vs lever frame delta {n} px (outside the port, pre-existing)");
        boxstat::set_lever(None);
        overlay::set_glyph_cull(None);
    }
    println!("FX41 FX64 gate: {checked} steps x 3 arms x 2 viewports, port byte-identical to a full paint, FX64 arm frame-identical to the pre-FX64 fill; coverage-mask px OFF {mask_off} ON {mask_on} ({:.1}% fewer)",
        100.0 * (mask_off - mask_on) as f64 / mask_off.max(1) as f64);
}

/// FX64 device bench: the same binary, both arms interleaved, both viewports, 3 rounds x 20 steps,
/// the step split the way FX27c measured it — compose | paint_damage | surface — plus the box fill
/// attribution per ROLE (`boxstat`) and per WINDOW. `DASHGO_BENCH=1 cargo test --release
/// --test fx64_box_lever -- --ignored --nocapture`.
#[test]
#[ignore = "FX64 device bench: needs DASHGO_BENCH=1 + DASHGO_KIOSK_FONTS"]
fn fx64_box_bench() {
    if std::env::var("DASHGO_BENCH").is_err() {
        println!("fx64 bench skipped (set DASHGO_BENCH=1)");
        return;
    }
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let rounds: usize = std::env::var("DASHGO_BENCH_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(3);
    let steps: usize = std::env::var("DASHGO_BENCH_RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(20);
    let vps: Vec<(u32, u32)> = match std::env::var("DASHGO_BENCH_VP").ok().as_deref() {
        Some("1920") => vec![(1920, 1080)],
        Some("1024") => vec![(1024, 600)],
        _ => vec![(1920, 1080), (1024, 600)],
    };
    let q = |v: &mut Vec<f64>, p: f64| { v.sort_by(|a, b| a.partial_cmp(b).unwrap()); v[((v.len() as f64 - 1.0) * p).round() as usize] };
    for vp in vps {
        let (mut rp, mut rig) = open_hourly(&fonts, vp).expect("popup");
        rp.set_paint_stats(true);
        let port = rig.body;
        rig.slot.scroll_by(-1e6);
        let names = ["fx64-off", "fx64-on"];
        let mut tot: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
        let mut boxus: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
        let mut surf: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
        let mut us: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
        // per arm: [us, fills, blend px, mask px] per role
        let mut roles = [[[0u64; 4]; boxstat::N]; 2];
        let mut wins: [BTreeMap<[i32; 4], (u64, u64, u64)>; 2] = [BTreeMap::new(), BTreeMap::new()];
        let mut sumst = [[0usize; 3]; 2];
        let mut occn = [0u64; 2];
        let mut boxn = [0u64; 2];
        let mut boxtot = [0u64; 2];
        let mut brole = [[[0u64; 4]; boxstat::N]; 2]; // the BASE pass alone
        let mut bbase = [[0u64; 2]; 2];
        let mut nsteps = 0usize;
        for r in 0..rounds {
            full_ref(&mut rp, &rig);
            for i in 0..steps {
                let dy = if i % 2 == 0 { 24.0 } else { -24.0 };
                for arm in 0..2 {
                    overlay::set_glyph_cull(Some(true));
                    boxstat::set_lever(Some(arm == 1));
                    let t0 = Instant::now();
                    rig.slot.scroll_by(dy);
                    let c = composed(&rig);
                    let t1 = Instant::now();
                    let pin = overlay::pinned_rects(&rig.scene);
                    let mut dmg = Vec::new();
                    if let Some(d) = overlay::shift_step(&mut rp, &rig.slot, &pin) { dmg.extend(d); }
                    if dmg.is_empty() { dmg.push(port); }
                    let tops: Vec<f64> = rig.regs.iter().map(|g| g.scroller.top()).collect();
                    let mut painted: Vec<f64> = tops.clone();
                    let bs = surfpaint::base_scene(&c, &rig.slot);
                    let st0: Vec<usize> = ["us_box", "us_blur", "us_text"].iter().map(|k| rp.stats.get(*k).copied().unwrap_or(0)).collect();
                    boxstat::take(); // clear: this step's attribution only
                    // the loop's own sequence (surfpaint::step_paint), split so the phases can be timed
                    let occ = surfpaint::occluded(&dmg, &rig.slot);
                    let d = layers::paint_damage(&mut rp, &bs, &mut rig.lyr, &rig.regs, &mut painted, dmg, &tops, None);
                    let t2 = Instant::now();
                    let (bu, bc, bp, bm, _, bb) = boxstat::take(); // the BASE pass (damage + region blits)
                    boxstat::clear_cut();
                    overlay::repaint_over(&mut rp, &c, &rig.slot, &d);
                    occn[arm] += occ.len() as u64;
                    for (i, k) in ["us_box", "us_blur", "us_text"].iter().enumerate() {
                        sumst[arm][i] += rp.stats.get(k).copied().unwrap_or(0) - st0[i];
                    }
                    let t3 = Instant::now();
                    let (rus, cnt, px, mask, wl, bxs) = boxstat::take();
                    boxn[arm] += bxs.n;
                    boxtot[arm] += bxs.us;
                    for k in 0..boxstat::N {
                        brole[arm][k][0] += bu[k];
                        brole[arm][k][1] += bc[k];
                        brole[arm][k][2] += bp[k];
                        brole[arm][k][3] += bm[k];
                    }
                    bbase[arm][0] += bb.n;
                    bbase[arm][1] += bb.us;
                    for k in 0..boxstat::N {
                        roles[arm][k][0] += rus[k];
                        roles[arm][k][1] += cnt[k];
                        roles[arm][k][2] += px[k];
                        roles[arm][k][3] += mask[k];
                    }
                    for w in wl {
                        let e = wins[arm].entry(w.d).or_default();
                        e.0 += 1; e.1 += w.us; e.2 += w.us_box;
                    }
                    tot[arm].push(t3.duration_since(t0).as_secs_f64() * 1e3);
                    us[arm].push((t2 - t1).as_secs_f64() * 1e3);
                    surf[arm].push(t3.duration_since(t2).as_secs_f64() * 1e3);
                    boxus[arm].push(rus.iter().sum::<u64>() as f64 / 1e3);
                    if r == 0 && i == 0 && arm == 0 {
                        println!("FX41 FX64 vp {vp:?} port {port:?} damage {} rect(s) {:?}", d.len(), d);
                        nsteps = 1;
                    }
                }
            }
            nsteps = steps;
        }
        for arm in 0..2 {
            let (p50, p95) = (q(&mut tot[arm], 0.5), q(&mut tot[arm], 0.95));
            println!("FX41 FX64 {vp:?} {:<8} step p50 {p50:6.2} ms p95 {p95:6.2} ms | damage {:.2} surface {:.2} (box fill {:.2})",
                names[arm], q(&mut us[arm], 0.5), q(&mut surf[arm], 0.5), q(&mut boxus[arm], 0.5));
            let n = (nsteps * rounds).max(1) as u64;
            let rsum: u64 = roles[arm].iter().map(|r| r[0]).sum();
            println!("FX41 FX64 {vp:?} {:<8} stats/step us_box {:.0} us_blur {:.0} us_text {:.0} | paint_box {:.0} over {} boxes ({:.2} us/box), roles {:.0}, unattributed {:.0}",
                names[arm], sumst[arm][0] as f64 / n as f64, sumst[arm][1] as f64 / n as f64, sumst[arm][2] as f64 / n as f64,
                boxtot[arm] as f64 / n as f64, boxn[arm] as f64 / n as f64, boxtot[arm] as f64 / boxn[arm].max(1) as f64,
                rsum as f64 / n as f64, boxtot[arm].saturating_sub(rsum) as f64 / n as f64);
            println!("FX41 FX64 {vp:?} {:<8} base pass: paint_box {:.0} over {} boxes, roles {:.0} (bg_rrect {:.0} ring {:.0} shadow_flat {:.0}) cut {} rect(s)/step",
                names[arm], bbase[arm][1] as f64 / n as f64, bbase[arm][0] as f64 / n as f64,
                brole[arm].iter().map(|r| r[0]).sum::<u64>() as f64 / n as f64,
                brole[arm][boxstat::R_BG_RAD as usize][0] as f64 / n as f64,
                brole[arm][boxstat::R_RING as usize][0] as f64 / n as f64,
                brole[arm][boxstat::R_SHADOW as usize][0] as f64 / n as f64, occn[arm] as f64 / n as f64);
            for k in 0..boxstat::N {
                let [x, c, b, m] = roles[arm][k];
                if c == 0 { continue }
                println!("FX41 FX64 {vp:?} {:<8} role {:<12} fills {:5}/step us {:6.0}/step blend {:7.0} px/step mask {:7.0} px/step",
                    names[arm], boxstat::NAMES[k], c / n, x as f64 / n as f64, b as f64 / n as f64, m as f64 / n as f64);
            }
            let mut wv: Vec<_> = wins[arm].iter().map(|(d, v)| (*d, *v)).collect();
            wv.sort_by_key(|(_, v)| std::cmp::Reverse(v.2));
            for (d, (c, u, bx)) in wv.iter().take(8) {
                let area = (d[2] - d[0]).max(0) as i64 * (d[3] - d[1]).max(0) as i64;
                println!("FX41 FX64 {vp:?} {:<8} window {:?} {area} px | {:5.1} windows/step us {:6.1}/step box us {:6.1}/step",
                    names[arm], d, *c as f64 / n as f64, *u as f64 / n as f64, *bx as f64 / n as f64);
            }
        }
        boxstat::set_lever(None);
        overlay::set_glyph_cull(None);
    }
}
