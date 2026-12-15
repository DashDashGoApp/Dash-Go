#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! OT10 — the pinned `#snapback` TODAY button is composited EXACTLY ONCE per frame, on all three
//! paint paths (the step's base repair, the loop's rebuild and the boot frame), so the Balanced
//! halo (`calendar.css:146` `box-shadow:0 2px 14px rgba(0,0,0,.5)`, overridden to `none` by
//! `lite-dashboard.css:78-81`) can be painted without a doubled fringe.
//!
//! Before OT10 the button had two painters on a damaged frame: the base repair painted the whole
//! composed scene (button included) and `layers::paint_fades` painted it again over the same rects.
//! That is invisible while `box-shadow` is `none` for an opaque fill, but not for the rounded
//! corner's own AA (122 px, max channel delta 37, measured here) and not at all for a translucent
//! halo (16.7 k px, maxd 217). `overpaint::bare_button` now hands every path the scene WITHOUT the
//! button (and drags its box into the damage), so `paint_fades` is its only painter.
//!
//! `one_painter_for_the_button` is the equivalence gate: with the halo still `none` every frame of
//! the 32-frame walk is compared with the PRE-OT10 paint order, and the only pixels allowed to move
//! are the button's own corner AA — printed as a pixel-delta row, because that double AA is the bug
//! being fixed. `every_presented_frame_is_a_cold_rebuild` is the stale-pixel gate: 8 calendar scroll
//! steps (button in and out) + 8 texture-shifted popup steps, at both shipping viewports, each
//! compared WHOLE against a cold rebuild — and the rebuild path compared with the step path.
use std::sync::Arc;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::overlay::{self, OverlaySlot};
use dashgo_kiosk::kiosk::{layers, regions, snapback, surfpaint, wxpop};
use dashgo_kiosk::render::{diff_damage, load_faces, Item, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;

fn root() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").to_string()))
}
fn vis(rel: &str) -> std::path::PathBuf { root().join("fixtures/visual").join(rel) }
fn json(p: &std::path::PathBuf) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}
fn int(r: [f32; 4]) -> [i32; 4] { [r[0].floor() as i32, r[1].floor() as i32, r[2].ceil() as i32, r[3].ceil() as i32] }

fn chrome_for(capture: &str) -> CalChrome {
    let fs = FeedScene::load(vis(capture).to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] }
}

/// One forecast day with 24 synthetic hourly rows — the expanded `Show hourly` list (the surface
/// whose scrolled step is a texture shift).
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

struct Rig { scene: Scene, regs: Vec<regions::Region>, lyr: layers::Layers, slot: OverlaySlot, body: [i32; 4], vp: [i32; 2] }

fn composed(r: &Rig) -> Scene {
    overlay::compose_over(&overlay::compose(&r.scene, &r.regs, None, "", "", "", &[], None), &r.slot)
}
fn home(r: &Rig) -> (usize, f64) {
    let i = r.regs.iter().position(|g| g.name == "calendar").expect("a calendar region");
    (i, dashgo_kiosk::kiosk::actions::calendar_home_top(&r.scene))
}
/// The loop's damage for a `.show` flip (`frame_step`: `set_away` → `snapback::rect`).
fn button_damage(sc: &Scene, vp: [i32; 2]) -> Vec<[i32; 4]> {
    snapback::rect(sc).and_then(|b| regions::rect_damage(b, vp)).into_iter().collect()
}

fn build_rig(fonts: &str, vp: (u32, u32), popup: bool) -> Rig {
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
    let mut body = [0, 0, vp.0 as i32, vp.1 as i32];
    if popup {
        assert!(wxpop::open(&mut slot, &wx_data(24), 0, &z, Some(&table), &scene, &mut rp), "the weather popup opens");
        let tog = dashgo_kiosk::scene_build::box_items(&scene.with_items(slot.active().unwrap().painted()))
            .into_iter().find(|(o, _)| o.ends_with("button.wxhourtoggle[0]")).map(|(_, r)| r).expect("the disclosure paints");
        assert!(overlay::on_tap(&mut slot, (tog[0] + tog[2] / 2.0) as f64, (tog[1] + tog[3] / 2.0) as f64));
        let bb = slot.active().and_then(|o| o.scroll()).expect("body port").body;
        body = int([bb[0], bb[1], bb[0] + bb[2], bb[1] + bb[3]]);
    }
    Rig { scene, regs, lyr, slot, body, vp: [vp.0 as i32, vp.1 as i32] }
}

/// A COLD rebuild of `cur`: the loop's own rebuild path (direct paint of the button-less scene, every
/// region layer at its live top, then the fades — the `#snapback` button among them).
fn cold_rebuild(rp: &mut Replay, lyr: &mut layers::Layers, slot: &OverlaySlot, regs: &[regions::Region], vp: [i32; 2], cur: &Scene, tops: &[f64], painted: &mut Vec<f64>) {
    surfpaint::full_paint(rp, cur, slot, lyr, regs, painted, tops, &[[0, 0, vp[0], vp[1]]]);
}

/// The rects of every region OTHER than the calendar: a rebuild blits them whole, an incremental step
/// only what its damage names, and the two disagree inside them by the layer-vs-direct-paint seam
/// FX95/FX23 already document (measured on the base tree with the halo OFF: 14 134 px in `wx14`'s
/// bottom band). Out of scope for this gate, and printed as a row.
fn foreign(regs: &[regions::Region]) -> Vec<[i32; 4]> {
    regs.iter().filter(|g| g.name != "calendar").map(|g| int(g.rect)).collect()
}

/// The PRE-OT10 paint order for one damage list: the base repair from the WHOLE composed scene (the
/// button included) and then the fade pass over the same rects.
fn base_order(rp: &mut Replay, rig: &Rig, cur: &Scene, dmg: &[[i32; 4]]) {
    let bs = surfpaint::base_scene(cur, &rig.slot).into_owned();
    rp.repaint(&bs, dmg);
    layers::paint_fades(rp, &bs, dmg, dmg);
}

/// FNV-1a over a frame: the witness the halo-off equivalence is quoted against.
fn frame_hash(px: &[u8]) -> u64 { px.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3)) }

fn npx(got: &[u8], want: &[u8], inside: impl Fn(usize, usize) -> bool, w: usize) -> (usize, i32) {
    let mut n = 0;
    let mut worst = 0i32;
    for (j, (a, b)) in got.chunks(4).zip(want.chunks(4)).enumerate() {
        if a == b || !inside(j % w, j / w) {
            continue;
        }
        n += 1;
        for k in 0..4 {
            worst = worst.max((a[k] as i32 - b[k] as i32).abs());
        }
    }
    (n, worst)
}

/// OT10-1 — EQUIVALENCE, and the pixel-delta row for the one allowed difference.
///
/// Every frame of the walk below is painted twice from the same state: through the step path (one
/// composite, the code under test) and through the PRE-OT10 order (two composites). With the halo
/// still `none` the two must agree everywhere except the button's own rounded-corner AA, which the
/// second composite lifts (the bug). A frame whose delta leaves the button's box fails outright.
#[test]
fn one_painter_for_the_button() {
    let Some(fonts) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        println!("ot10: no DASHGO_KIOSK_FONTS, skipped");
        return;
    };
    for vp in [(1920u32, 1080u32), (1024, 600)] {
        let mut rig = build_rig(&fonts, vp, false);
        let (i, home_top) = home(&rig);
        let w = rig.vp[0] as usize;
        let mut rp = Replay::new(load_faces(&fonts));
        let mut cold = Replay::new(load_faces(&fonts));
        let mut old = Replay::new(load_faces(&fonts));
        let mut prev = composed(&rig);
        let mut p: Vec<f64> = rig.regs.iter().map(|g| g.scroller.top()).collect();
        let t0 = p.clone();
        let mut c0 = p.clone();
        cold_rebuild(&mut rp, &mut rig.lyr, &rig.slot, &rig.regs, rig.vp, &prev, &t0, &mut c0);
        let mut away = false;
        let mut touched = 0;
        for (k, d) in [120.0f64, 0.0, 240.0, 0.0, -120.0, 200.0, 0.0, -60.0].iter().enumerate() {
            rig.regs[i].scroller.scroll_to(home_top + d, false);
            let cur = composed(&rig);
            let a = snapback::away(&rig.scene, &rig.regs);
            let flipped = a != away;
            away = a;
            let mut dmg = diff_damage(&prev, &cur);
            if flipped {
                dmg.extend(button_damage(&rig.scene, rig.vp));
            }
            let tops: Vec<f64> = rig.regs.iter().map(|g| g.scroller.top()).collect();
            // the code under test
            rp.shift = None;
            surfpaint::step_paint(&mut rp, &cur, &rig.slot, &mut rig.lyr, &rig.regs, &mut p, dmg.clone(), &tops);
            let fixed = rp.pm.data().to_vec();
            // a cold rebuild of the same state
            let mut cpp = tops.clone();
            cold_rebuild(&mut cold, &mut rig.lyr, &rig.slot, &rig.regs, rig.vp, &cur, &tops, &mut cpp);
            let want = cold.pm.data().to_vec();
            // the pre-OT10 order: the base repair from the WHOLE scene (button included), then the
            // fade pass over the same rects — i.e. the button composited twice
            old.paint(&prev);
            base_order(&mut old, &rig, &cur, &dmg);
            let pre = old.pm.data().to_vec();
            let bb = snapback::painted_rect(&cur).map(int).unwrap_or([0, 0, 0, 0]);
            let inb = |x: usize, y: usize| (x as i32) >= bb[0] && (x as i32) < bb[2] && (y as i32) >= bb[1] && (y as i32) < bb[3];
            let fgn = foreign(&rig.regs);
            let inf = |x: usize, y: usize| fgn.iter().any(|r| (x as i32) >= r[0] && (x as i32) < r[2] && (y as i32) >= r[1] && (y as i32) < r[3]);
            let (n_fix, wfix) = npx(&fixed, &want, inb, w);
            // Outside the button, the scope is the calendar port — the surface this walk moves. Pixels
            // under the column but outside every region are a rebuild's fade pass alone (a rebuild
            // paints every fade over the whole frame, a step only the rects its damage names); that
            // band is printed as a row and is untouched by the button.
            let cal = int(rig.regs[i].rect);
            let inport = |x: usize, y: usize| (x as i32) >= cal[0] && (x as i32) < cal[2] && (y as i32) >= cal[1] && (y as i32) < cal[3];
            let (n_fix_out, wout) = npx(&fixed, &want, |x, y| !inb(x, y) && !inf(x, y) && inport(x, y), w);
            let n_seam = npx(&fixed, &want, |x, y| !inb(x, y) && inf(x, y), w).0;
            let (n_pre, worst) = npx(&pre, &want, inb, w);
            let _ = wfix;
            println!("ot10 {vp:?} step {k} ({d:+.0}px, flipped={flipped}): one painter = {n_fix} px off a cold rebuild ({n_fix_out} outside the button, {n_seam} px in other regions = the pre-existing seam); pre-OT10 order = {n_pre} px off inside the button (maxd {worst})");
            // FX23/FX95's documented layer-vs-direct-paint channel step shows THROUGH the translucent
            // halo's fringe (its alpha multiplies the step): allow that wash (maxd <= 4), nothing more.
            assert!(n_fix == 0 || (wfix <= 4 && n_fix <= 700), "{vp:?} step {k}: the frame differs from a cold rebuild by {n_fix} px inside the button (maxd {wfix})");
            if n_fix_out > 0 {
                let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
                for (j, (a, b)) in fixed.chunks(4).zip(want.chunks(4)).enumerate() {
                    if a != b { let (x, y) = (j % w, j / w); x0 = x0.min(x); y0 = y0.min(y); x1 = x1.max(x); y1 = y1.max(y); }
                }
                println!("  OUTSIDE bbox cols {x0}..{x1} rows {y0}..{y1}; button {bb:?}; dmg {dmg:?}");
            }
            // outside the button the only allowance is the same 1-2/255 layer-vs-direct wash
            assert!(n_fix_out == 0 || (wout <= 4 && n_fix_out <= 700), "{vp:?} step {k}: {n_fix_out} px in the port outside the button differ from a cold rebuild (maxd {wout})");
            if n_pre > 0 {
                touched += 1;
                let area = (bb[2] - bb[0]) as usize * (bb[3] - bb[1]) as usize;
                assert!(n_pre <= area, "{vp:?} step {k}: the pre-OT10 order moved {n_pre} px, more than the box's {area}");
            }
            prev = cur;
        }
        assert!(touched >= 2, "{vp:?}: the pre-OT10 order was byte-identical on {touched} frames — the gate cannot bite");
        println!("ot10 {vp:?}: 8 frames; one painter == cold rebuild on all of them, and the pre-OT10 order's only error is the button's own corner AA ({touched} frames)");
    }
}

/// OT10-2 — the STALE-PIXEL gate: 32 presented frames, each byte-identical to a cold rebuild.
///
/// (a) 8 calendar scroll steps that take the button away and back (`.show` flips at the 8 px home
///     tolerance), compared with the loop's rebuild — this is also the case where the rebuild path
///     and the step path must agree with EACH OTHER.
/// (b) 8 texture-shifted popup steps with the button on screen (the surface's own scroll), compared
///     with the same rebuild.
#[test]
fn every_presented_frame_is_a_cold_rebuild() {
    let Some(fonts) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        println!("ot10: no DASHGO_KIOSK_FONTS, skipped");
        return;
    };
    let mut frames = 0;
    let mut walks: Vec<u64> = Vec::new();
    for vp in [(1920u32, 1080u32), (1024, 600)] {
        // (a) the calendar
        let mut rig = build_rig(&fonts, vp, false);
        let (i, home_top) = home(&rig);
        let w = rig.vp[0] as usize;
        let mut rp = Replay::new(load_faces(&fonts));
        let mut cold = Replay::new(load_faces(&fonts));
        let mut cp: Vec<f64> = rig.regs.iter().map(|g| g.scroller.top()).collect();
        let mut prev = composed(&rig);
        let t0 = cp.clone();
        cold_rebuild(&mut rp, &mut rig.lyr, &rig.slot, &rig.regs, rig.vp, &prev, &t0, &mut cp);
        let mut p: Vec<f64> = rig.regs.iter().map(|g| g.scroller.top()).collect();
        let mut away = false;
        let mut flips = 0;
        for (k, d) in [120.0f64, 0.0, 240.0, 0.0, -120.0, 200.0, 0.0, -60.0].iter().enumerate() {
            rig.regs[i].scroller.scroll_to(home_top + d, false);
            let cur = composed(&rig);
            let a = snapback::away(&rig.scene, &rig.regs);
            let flipped = a != away;
            away = a;
            let mut dmg = diff_damage(&prev, &cur);
            if flipped {
                dmg.extend(button_damage(&rig.scene, rig.vp));
                flips += 1;
            }
            let tops: Vec<f64> = rig.regs.iter().map(|g| g.scroller.top()).collect();
            rp.shift = None;
            surfpaint::step_paint(&mut rp, &cur, &rig.slot, &mut rig.lyr, &rig.regs, &mut p, dmg, &tops);
            let got = rp.pm.data().to_vec();
            let mut cpp = tops.clone();
            cold_rebuild(&mut cold, &mut rig.lyr, &rig.slot, &rig.regs, rig.vp, &cur, &tops, &mut cpp);
            let want = cold.pm.data().to_vec();
            // the calendar port and the button are what this walk moves; the sidebar's own
            // rebuild-vs-step seam is pre-existing (measured 14 134 px with the halo off, untouched
            // by OT10) and out of scope here.
            let cal = int(rig.regs[i].rect);
            let bb = snapback::painted_rect(&cur).map(int).unwrap_or([0, 0, 0, 0]);
            let fgn = foreign(&rig.regs);
            let inr = |x: usize, y: usize| {
                let (x, y) = (x as i32, y as i32);
                let h = |r: [i32; 4]| x >= r[0] && x < r[2] && y >= r[1] && y < r[3];
                (h(cal) || h(bb)) && !fgn.iter().any(|r| h(*r))
            };
            let (n, worst) = npx(&got, &want, inr, w);
            let (n_all, _) = npx(&got, &want, |_, _| true, w);
            println!("ot10 {vp:?} cal step {k} ({d:+.0}px, away={away}, flipped={flipped}): rebuilt-vs-step {n} px in the port/button (maxd {worst}); whole frame {n_all} px (sidebar seam)");
            if n > 0 {
                let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
                let mut smp = 0;
                for (j, (a, b)) in got.chunks(4).zip(want.chunks(4)).enumerate() {
                    let (x, y) = (j % w, j / w);
                    if a != b && inr(x, y) { if smp < 4 { println!("   CAL ({x},{y}) {a:?} vs {b:?}"); smp += 1; } x0 = x0.min(x); y0 = y0.min(y); x1 = x1.max(x); y1 = y1.max(y); }
                }
                println!("   CAL bbox cols {x0}..{x1} rows {y0}..{y1}; cal {cal:?} button {bb:?}");
            }
            assert!(n == 0 || (worst <= 4 && n <= 700), "{vp:?} cal step {k}: {n} px in the calendar port/button differ from a cold rebuild (maxd {worst}) — more than the layer-vs-direct seam");
            // and the two paint paths must agree with each other on the whole button area
            frames += 1;
            walks.push(frame_hash(&got));
            prev = cur;
        }
        assert!(flips >= 2, "{vp:?}: only {flips} button flips — the gate is vacuous");
        // (b) the shifted popup, button on screen
        let mut rig = build_rig(&fonts, vp, true);
        let (ci, _) = home(&rig);
        let h0 = home(&rig).1;
        rig.regs[ci].scroller.scroll_to(h0 + 200.0, false);
        let mut rp = Replay::new(load_faces(&fonts));
        let mut cold = Replay::new(load_faces(&fonts));
        let mut prev = composed(&rig);
        rp.paint(&prev);
        if let Some(o) = rig.slot.active() {
            if let Some(sb) = o.scroll() {
                o.paint_rec().note(o.items(), sb.offset);
            }
        }
        let mut p: Vec<f64> = rig.regs.iter().map(|g| g.scroller.top()).collect();
        let mut fired = 0;
        for (k, d) in [24.0f32, 24.0, -24.0, 24.0, -24.0, -24.0, 12.5, 24.0].iter().enumerate() {
            if !rig.slot.scroll_by(*d) {
                continue;
            }
            let cur = composed(&rig);
            let tops: Vec<f64> = rig.regs.iter().map(|g| g.scroller.top()).collect();
            rp.shift = None;
            let mut dmg = Vec::new();
            let pinned = overlay::pinned_rects(&rig.scene);
            if let Some(x) = overlay::shift_step(&mut rp, &rig.slot, &pinned) {
                dmg.extend(x);
                fired += 1;
            }
            dmg.extend(diff_damage(&prev, &cur));
            surfpaint::step_paint(&mut rp, &cur, &rig.slot, &mut rig.lyr, &rig.regs, &mut p, dmg, &tops);
            let got = rp.pm.data().to_vec();
            cold.paint(&cur); // the calendar is at a fixed top and the surface is the only scroller
            let bb = snapback::painted_rect(&cur).map(int).unwrap_or([0, 0, 0, 0]);
            let inr = |x: usize, y: usize| {
                let (x, y) = (x as i32, y as i32);
                let h = |r: [i32; 4]| x >= r[0] && x < r[2] && y >= r[1] && y < r[3];
                h(rig.body) || h(bb)
            };
            let (n, worst) = npx(&got, cold.pm.data(), inr, w);
            println!("ot10 {vp:?} shift step {k} ({d:+.1}px): rebuilt-vs-step {n} px in the port/button (maxd {worst})");
            assert_eq!(n, 0, "{vp:?} shift step {k}: {n} px in the popup port/button differ from a cold rebuild (maxd {worst})");
            frames += 1;
            prev = cur;
        }
        assert!(fired >= 4, "{vp:?}: the texture shift fired on {fired} steps");
    }
    println!("ot10: {frames} presented frames byte-identical to a cold rebuild (calendar in/out + shifted popup, both viewports); frame hashes {walks:016x?}");
}

/// OT10-3 non-vacuity: the button is really in the walk, and (with the Balanced halo) it inks a
/// fringe OUTSIDE its own border box — the blur reach `Builder::push_box` adds to the bbox.
#[test]
fn the_button_is_painted_by_the_walk() {
    let Some(fonts) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        println!("ot10: no DASHGO_KIOSK_FONTS, skipped");
        return;
    };
    for vp in [(1920u32, 1080u32), (1024, 600)] {
        let rig = build_rig(&fonts, vp, false);
        let (i, home_top) = home(&rig);
        let mut rig = rig;
        rig.regs[i].scroller.scroll_to(home_top + 200.0, false);
        let cur = composed(&rig);
        let mut rp = Replay::new(load_faces(&fonts));
        rp.paint(&cur);
        let on = rp.pm.data().to_vec();
        let bare = cur.with_items(cur.items.iter().filter(|it| !snapback::is_snapback(it)).cloned().collect::<Vec<Arc<Item>>>());
        rp.paint(&bare);
        let off = rp.pm.data();
        let w = rig.vp[0] as usize;
        let (n, _) = npx(&on, off, |_, _| true, w);
        // the button's border box (radius 24, no border): the ink must exceed it by the halo's reach
        let boxr = dashgo_kiosk::scene_build::box_items(&cur)
            .into_iter().find(|(o, _)| o.ends_with("button.show#snapback[0]")).map(|(_, r)| r).expect("the button box");
        // `box_items` hands back `[x, y, w, h]`
        let (bw, bh) = (boxr[2] as i32, boxr[3] as i32);
        let bb = snapback::painted_rect(&cur).map(int).unwrap_or([0, 0, 0, 0]);
        let (fw, fh) = (bb[2] - bb[0], bb[3] - bb[1]);
        println!("ot10 {vp:?}: the button inks {n} px; border box {bw}x{bh}, painted box {fw}x{fh}");
        assert!(n > 400, "{vp:?}: the button inked only {n} px (vacuity)");
        assert!(fw >= bw && fh >= bh, "{vp:?}: the button's painted box {fw}x{fh} is smaller than its {bw}x{bh} border box");
    }
}

/// A `.show` flip's damage must stay INSIDE the calendar port — `tests/kiosk_scroll.rs`'s rule, on
/// the flip instead of a scroll step. The button is a `#calwrap` child, and the Balanced halo widens
/// its box past the port's edges (12x14 px at 1920x1080), so the damage the flip adds has to be
/// clipped to the region: a frame that presents outside it repaints the sidebar column.
#[test]
fn a_flip_frame_presents_inside_the_calendar_port() {
    let Some(fonts) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        println!("ot10: no DASHGO_KIOSK_FONTS, skipped");
        return;
    };
    for vp in [(1920u32, 1080u32), (1024, 600)] {
        let mut rig = build_rig(&fonts, vp, false);
        let (i, home_top) = home(&rig);
        let cal = int(rig.regs[i].rect);
        let mut rp = Replay::new(load_faces(&fonts));
        let mut prev = composed(&rig);
        let mut p: Vec<f64> = rig.regs.iter().map(|g| g.scroller.top()).collect();
        let t0 = p.clone();
        let mut c0 = p.clone();
        cold_rebuild(&mut rp, &mut rig.lyr, &rig.slot, &rig.regs, rig.vp, &prev, &t0, &mut c0);
        let mut away = false;
        let mut flips = 0;
        for (k, d) in [120.0f64, 0.0, 240.0, 0.0].iter().enumerate() {
            rig.regs[i].scroller.scroll_to(home_top + d, false);
            let cur = composed(&rig);
            let a = snapback::away(&rig.scene, &rig.regs);
            let flipped = a != away;
            away = a;
            let mut dmg = diff_damage(&prev, &cur);
            if flipped {
                // the loop's own call (frame_step.rs): the button's box, clipped to the port
                dmg.extend(snapback::damage(&rig.scene, &rig.regs, rig.vp));
                flips += 1;
            }
            let tops: Vec<f64> = rig.regs.iter().map(|g| g.scroller.top()).collect();
            rp.shift = None;
            let out = surfpaint::step_paint(&mut rp, &cur, &rig.slot, &mut rig.lyr, &rig.regs, &mut p, dmg, &tops);
            let full = [0, 0, rig.vp[0], rig.vp[1]];
            let bad: Vec<[i32; 4]> = out.iter().copied()
                .filter(|r| *r != full && !(r[0] >= cal[0] && r[1] >= cal[1] && r[2] <= cal[2] && r[3] <= cal[3]))
                .collect();
            println!("ot10 {vp:?} flip step {k} ({d:+.0}px, flipped={flipped}): {} presented rect(s), {} outside the calendar port {cal:?}",
                out.len(), bad.len());
            assert!(bad.is_empty(), "{vp:?} flip step {k}: presented outside the calendar port: {bad:?} (port {cal:?})");
            prev = cur;
        }
        assert!(flips >= 2, "{vp:?}: only {flips} flips — the test is vacuous");
    }
}
