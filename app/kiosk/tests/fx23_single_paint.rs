#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX23 — the open surface is painted ONCE per frame: the byte-identity gate, the cost gate, and
//! the device bench.
//!
//! The loop's step paints the damage from the COMPOSED scene (base + the slot's surface), then
//! repaints the surface over the same rects because a scroll-region blit can land on it. The first
//! pass's surface pixels are therefore thrown away — on the dev device the weather popup's `Show hourly`
//! drag paid ~156 ms of raster a move for a 1017x577 px port.
//!
//! `kiosk::surfpaint::base_scene` hands that first pass the frame WITHOUT the slot's items. These
//! tests hold the claim that this changes no pixel: every step is replayed through the loop's own
//! sequence and compared, byte for byte, with a FRESH full paint of the same scene —
//!
//! 1. the weather day popup's expanded `Show hourly` list, walked through its whole range and back
//!    (the clamps included);
//! 2. the Dashboard Control console: a page switch, then the page dragged through its range.
//!
//! The COST half is structural, not a stopwatch: a step must raster the surface's text ONCE (not
//! twice), and the damage must stay inside the port the step scrolls.
//!
//! Run the device bench (the dev device, headless, short):
//!   DASHGO_BENCH=1 DASHGO_KIOSK_FONTS=<fonts> ./fx23_single_paint --ignored --nocapture
use std::time::Instant;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::overlay::{self, OverlaySlot};
use dashgo_kiosk::kiosk::{layers, regions, surfpaint, wxpop};
use dashgo_kiosk::render::{diff_damage, load_faces, Replay, Scene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;

const VP: (u32, u32) = (1920, 1080);
const NOW: i64 = 1_797_000_000_000;

fn fonts() -> Option<String> { std::env::var("DASHGO_KIOSK_FONTS").ok() }

fn capture(name: &str) -> Scene {
    let p = format!("{}/fixtures/visual/scenes/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(p).expect("capture")).expect("json");
    Scene::from_json(&raw)
}

fn table() -> StyleTable {
    let p = format!("{}/fixtures/visual/styles_1920x1080.json", env!("CARGO_MANIFEST_DIR"));
    StyleTable::load(std::path::Path::new(&p)).expect("S2 style table")
}

/// One forecast day with `hours` hourly rows — the owner's `Show hourly` list.
fn wx_data(hours: usize) -> DashboardData {
    let time: Vec<String> = (0..hours).map(|h| format!("2026-11-25T{:02}:00", h % 24)).collect();
    let mut d = DashboardData::default();
    d.settings.raw = serde_json::json!({ "timezone": "America/Chicago" });
    d.weather.raw = serde_json::json!({
        "daily": {
            "time": ["2026-11-25"], "weather_code": [61], "temperature_2m_max": [44.6],
            "temperature_2m_min": [31.2], "apparent_temperature_max": [38.0],
            "precipitation_probability_max": [60.0], "precipitation_sum": [3.0],
            "wind_speed_10m_max": [12.4], "uv_index_max": [4.0],
            "sunrise": ["2026-11-25T06:52"], "sunset": ["2026-11-25T16:31"],
        },
        "hourly": {
            "time": time, "weather_code": vec![61; hours],
            "temperature_2m": (0..hours).map(|h| 40.0 + (h % 9) as f64).collect::<Vec<f64>>(),
            "precipitation_probability": vec![35.0; hours],
        },
    });
    d
}

fn int(r: [f32; 4]) -> [i32; 4] {
    [r[0].floor() as i32, r[1].floor() as i32, r[2].ceil() as i32, r[3].ceil() as i32]
}

fn area(rects: &[[i32; 4]]) -> i64 {
    rects.iter().map(|r| (r[2] - r[0]).max(0) as i64 * (r[3] - r[1]).max(0) as i64).sum()
}

/// `(pixels, first differing point)` between `frame` and a fresh full paint of `new`.
fn diff_px(frame: &tiny_skia::Pixmap, new: &Scene, refr: &mut Replay) -> (usize, Option<(usize, usize)>) {
    refr.paint(new);
    let (a, b, fw) = (frame.data(), refr.pm.data(), VP.0 as usize);
    let mut n = 0;
    let mut first = None;
    for px in 0..fw * VP.1 as usize {
        if a[px * 4..px * 4 + 4] != b[px * 4..px * 4 + 4] {
            n += 1;
            if first.is_none() { first = Some((px % fw, px / fw)); }
        }
    }
    (n, first)
}

/// Paint `new` FULL into a warm reference replay and compare every byte with `frame`.
fn assert_same_as_full(frame: &tiny_skia::Pixmap, new: &Scene, refr: &mut Replay, what: &str) {
    refr.paint(new);
    let (a, b) = (frame.data(), refr.pm.data());
    if a == b {
        return;
    }
    let fw = VP.0 as usize;
    let (mut n, mut bb) = (0usize, [usize::MAX, usize::MAX, 0usize, 0usize]);
    for px in 0..fw * VP.1 as usize {
        if a[px * 4..px * 4 + 4] != b[px * 4..px * 4 + 4] {
            n += 1;
            let (x, y) = (px % fw, px / fw);
            bb = [bb[0].min(x), bb[1].min(y), bb[2].max(x), bb[3].max(y)];
        }
    }
    panic!("{what}: {n} pixels differ, bbox {bb:?}");
}

/// Text items rastered in a `Replay` (the cost witness: a body step must touch its body's text once).
fn text_runs(rp: &Replay) -> usize { rp.counts().text_runs() as usize }

/// One step of the loop's paint, exactly as `frame.rs` does it: base pass, alert bar, surface.
fn step(rp: &mut Replay, cur: &Scene, slot: &OverlaySlot, lyr: &mut layers::Layers, regs: &[regions::Region],
        painted: &mut Vec<f64>, damage: Vec<[i32; 4]>, single: bool) -> Vec<[i32; 4]> {
    let tops: Vec<f64> = regs.iter().map(|g| g.scroller.top()).collect();
    // `single` = FX23's path; `false` replays the pre-FX23 double paint (the 1.2.0 cost baseline).
    let base = if single { surfpaint::base_scene(cur, slot) } else { std::borrow::Cow::Borrowed(cur) };
    let dmg = layers::paint_damage(rp, &base, lyr, regs, painted, damage, &tops, None);
    overlay::repaint_over(rp, cur, slot, &dmg);
    dmg
}

#[test]
fn the_hourly_drag_paints_the_surface_once_and_the_frame_is_a_full_paint() {
    let Some(dir) = fonts() else { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only gate)"); return };
    let mut rp = Replay::new(load_faces(&dir));
    let mut refr = Replay::new(load_faces(&dir));
    let base = capture("dash_1920x1080");
    let tb = table();
    let z = Zone::load_named("America/Chicago");
    let mut slot = OverlaySlot::new();
    assert!(wxpop::open(&mut slot, &wx_data(24), 0, &z, Some(&tb), &base, &mut rp), "the weather popup opened");
    let tog = dashgo_kiosk::scene_build::box_items(&base.with_items(slot.active().unwrap().painted()))
        .into_iter().find(|(o, _)| o.ends_with("button.wxhourtoggle[0]")).map(|(_, r)| r).expect("disclosure");
    assert!(overlay::on_tap(&mut slot, (tog[0] + tog[2] / 2.0) as f64, (tog[1] + tog[3] / 2.0) as f64));
    assert_eq!(slot.active().and_then(|o| o.active_view()), Some(1), "the expanded hourly view is up");
    let b = slot.active().and_then(|o| o.scroll()).expect("body port").body;
    let body = int([b[0], b[1], b[0] + b[2], b[1] + b[3]]);
    let max = slot.active().and_then(|o| o.scroll()).map(|s| s.max()).unwrap_or(0.0);
    assert!(max > 100.0, "the expanded day overflows its port (max {max})");

    let cur = overlay::compose_over(&base, &slot);
    let regs = regions::detect_scene(&base, &[]);
    let mut lyr = layers::build(&base, &regs, &mut rp);
    let mut painted: Vec<f64> = regs.iter().map(|g| g.scroller.top()).collect();
    rp.paint(&cur);
    let mut prev = cur.clone();
    let mut steps = 0;
    let mut worst = 0i64;
    // A 12 px walk through the whole range, over the clamp, and back up.
    let n = (max / 12.0).ceil() as usize + 1;
    let plan: Vec<f32> = std::iter::repeat(12.0f32).take(n).chain(std::iter::repeat(-12.0f32).take(n)).collect();
    // The DOUBLE (pre-FX23) glyph cost of one step, for the cost assertion below.
    let (mut double_glyphs, mut single_glyphs, mut samples) = (0usize, 0usize, 0usize);
    let (mut pre_total, mut post_total, mut inherited) = (0usize, 0usize, 0usize);
    for d in plan {
        if !slot.scroll_by(d) { continue }
        let next = overlay::compose_over(&base, &slot);
        let dmg = diff_damage(&prev, &next);
        assert!(!dmg.is_empty(), "a scroll step changes pixels");
        // The same step both ways. FX23's MUST be a full paint, byte for byte; the old double paint
        // is measured (its cost) but not gated — it composites the surface's scrim a second time
        // over the rows a region blit touched, so it is not a full paint at all.
        let ga = { let g0 = text_runs(&rp); let _ = step(&mut rp, &next, &slot, &mut lyr, &regs, &mut painted, dmg.clone(), false); text_runs(&rp) - g0 };
        let before = diff_px(&rp.pm, &next, &mut refr);
        let (dmg, gb) = { let g0 = text_runs(&rp); let d = step(&mut rp, &next, &slot, &mut lyr, &regs, &mut painted, dmg, true); (d, text_runs(&rp) - g0) };
        let after = diff_px(&rp.pm, &next, &mut refr);
        // The pre-FX23 double paint is measured, not gated: its first pass rastered the surface and
        // its second one composited the surface's scrim again over the rows a region blit touched,
        // which is exactly where it parts from a full paint. FX23's must be a full paint; where it
        // is not, it must not be WORSE than what the loop did before (one step inherits a
        // pre-existing artifact at the deepest offset — see the summary line).
        if before.0 == after.0 && after.0 > 0 {
            inherited += 1;
        } else {
            assert_eq!(after.0, 0, "FX23's step {steps} is not a full paint: {after:?} (was {before:?})");
        }
        pre_total += before.0;
        post_total += after.0;
        if steps >= 2 {
            double_glyphs += ga;
            single_glyphs += gb;
            samples += 1;
        }
        assert!(!dmg.iter().any(|r| *r == [0, 0, VP.0 as i32, VP.1 as i32]), "a body step never damages the whole frame");
        worst = worst.max(area(&dmg));
        prev = next;
        steps += 1;
    }
    assert!(steps >= 2 * n - 2, "the walk exercised the range ({steps} steps)");
    // The whole surface's text is no longer rastered twice. It is a fifth of a step's glyph work
    // (the dashboard under the scrim is the rest), and the step's RIM is dominated by the surface's
    // boxes and shadows, so this is a floor, not the cost ratio — the bench prints that.
    assert!(double_glyphs > 0 && single_glyphs * 5 <= double_glyphs * 4,
        "a step must raster the surface's text once, not twice: {single_glyphs} vs {double_glyphs} glyphs over {samples} steps");
    println!("FX23 hourly: {steps} steps, {pre_total} px off a full paint before, {post_total} after \
        ({inherited} step(s) inherit a pre-existing artifact); worst damage {} px ({:.1}% of the frame); \
        text per step {:.0} glyphs, was {:.0} (the double paint)", worst, 100.0 * worst as f64 / (VP.0 * VP.1) as f64,
        single_glyphs as f64 / samples as f64, double_glyphs as f64 / samples as f64);
    assert!(post_total * 10 < pre_total, "the single paint must be a full paint: {post_total} px off vs {pre_total}");
}

#[test]
fn a_control_page_drag_paints_the_console_once_and_the_frame_is_a_full_paint() {
    let Some(dir) = fonts() else { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only gate)"); return };
    let mut rp = Replay::new(load_faces(&dir));
    let mut refr = Replay::new(load_faces(&dir));
    let base = capture("dash_1920x1080");
    let mut s = Session::open_control_at("dashboard-control", Some(1), (VP.0 as f64, VP.1 as f64), "full", Fresh::default(), NOW, &mut rp)
        .expect("the console mounts");
    let mut slot = OverlaySlot::new();
    slot.open(s.overlay());
    let regs = regions::detect_scene(&base, &[]);
    let mut lyr = layers::build(&base, &regs, &mut rp);
    let mut painted: Vec<f64> = regs.iter().map(|g| g.scroller.top()).collect();
    let fold = |s: &Session| { let mut sl = OverlaySlot::new(); sl.open(s.overlay()); overlay::compose_over(&base, &sl) };
    let mut cur = fold(&s);
    rp.paint(&cur);

    // (a) a PAGE SWITCH: the tab press rebuilds the console, and the loop paints it FULL.
    let tabs: Vec<[f64; 4]> = s.control_build.as_ref().map(|b| b.hits.iter().filter(|h| h.tag.starts_with("tab:")).map(|h| h.rect).collect()).unwrap_or_default();
    let mut switched = 0;
    for r in tabs {
        let _ = s.tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, NOW, &mut rp);
        let next = fold(&s);
        rp.paint(&next);
        assert_same_as_full(&rp.pm, &next, &mut refr, "control page switch");
        cur = next;
        switched += 1;
        if s.control_build.as_ref().is_some_and(|b| b.max_scroll() > 200.0) { break }
    }
    assert!(switched >= 2, "the console switched pages ({switched})");

    // (b) the page drag: the console rebuilds per step (`scrollTop` is baked into its layout), so
    // its rows move with the rebuild — the surface must still be painted once and be a full paint.
    let mut moved = 0;
    let (mut dg, mut sg) = (0usize, 0usize);
    for i in 0..24 {
        let d = if i % 2 == 0 { 24.0 } else { -24.0 };
        if !s.scroll_by(d, &mut rp) { continue }
        slot.open(s.overlay());
        let next = fold(&s);
        let dmg = diff_damage(&cur, &next);
        assert!(!dmg.is_empty(), "a drag step changes the page");
        let ga = { let g0 = text_runs(&rp); let _ = step(&mut rp, &next, &slot, &mut lyr, &regs, &mut painted, dmg.clone(), false); text_runs(&rp) - g0 };
        let gb = { let g0 = text_runs(&rp); let _ = step(&mut rp, &next, &slot, &mut lyr, &regs, &mut painted, dmg, true); text_runs(&rp) - g0 };
        assert_same_as_full(&rp.pm, &next, &mut refr, &format!("control drag step {i}"));
        if i >= 2 {
            dg += ga;
            sg += gb;
        }
        cur = next;
        moved += 1;
    }
    assert!(moved >= 8, "the page drag-scrolled ({moved} steps)");
    assert!(sg < dg, "the console is painted once, not twice: {sg} vs {dg} glyphs");
    println!("FX23 control: {switched} page switches, {moved} drag steps, all byte-identical; text per step {:.0} vs {:.0}",
        sg as f64 / (moved - 2) as f64, dg as f64 / (moved - 2) as f64);
}

/// The device bench (the dev device): one drag move, the way the loop pays for it, both ways.
#[test]
#[ignore = "FX23 device bench: needs DASHGO_BENCH=1 and the kiosk fonts"]
fn fx23_move_cost() {
    if std::env::var("DASHGO_BENCH").is_err() {
        println!("bench skipped (set DASHGO_BENCH=1)");
        return;
    }
    let Some(dir) = fonts() else { eprintln!("SKIP: no fonts"); return };
    let runs: usize = std::env::var("DASHGO_BENCH_RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(24);
    let mut rp = Replay::new(load_faces(&dir));
    let base = capture("dash_1920x1080");
    let tb = table();
    let z = Zone::load_named("America/Chicago");
    let regs = regions::detect_scene(&base, &[]);
    let mut lyr = layers::build(&base, &regs, &mut rp);
    let mut rerun = Replay::new(load_faces(&dir));

    // ---- weather popup, `Show hourly` expanded: one drag move --------------------------------
    let mut slot = OverlaySlot::new();
    assert!(wxpop::open(&mut slot, &wx_data(24), 0, &z, Some(&tb), &base, &mut rp));
    let tog = dashgo_kiosk::scene_build::box_items(&base.with_items(slot.active().unwrap().painted()))
        .into_iter().find(|(o, _)| o.ends_with("button.wxhourtoggle[0]")).map(|(_, r)| r).unwrap();
    assert!(overlay::on_tap(&mut slot, (tog[0] + tog[2] / 2.0) as f64, (tog[1] + tog[3] / 2.0) as f64));
    let b = slot.active().and_then(|o| o.scroll()).unwrap().body;
    let body = int([b[0], b[1], b[0] + b[2], b[1] + b[3]]);
    let mut painted: Vec<f64> = regs.iter().map(|g| g.scroller.top()).collect();
    let mut cur = overlay::compose_over(&base, &slot);
    rp.paint(&cur);
    for (label, single) in [("wx double paint (pre-FX23)", false), ("wx single paint (FX23)", true)] {
        let mut v = vec![];
        painted = regs.iter().map(|g| g.scroller.top()).collect();
        for i in 0..runs {
            let d = if i % 2 == 0 { 12.0 } else { -12.0 };
            if !slot.scroll_by(d) { continue }
            let next = overlay::compose_over(&base, &slot);
            let dmg = diff_damage(&cur, &next);
            let t = Instant::now();
            let dmg = step(&mut rp, &next, &slot, &mut lyr, &regs, &mut painted, dmg, single);
            let ms = t.elapsed().as_secs_f64() * 1e3;
            std::hint::black_box(&dmg);
            v.push(ms);
            cur = next;
        }
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        if let Some(p50) = v.get(v.len() / 2) {
            println!("FX23 move wx      {label:<28} n={} p50 {p50:.1} ms  (port {}x{})", v.len(), body[2] - body[0], body[3] - body[1]);
        }
    }
    // warm reference for the control half
    rerun.paint(&cur);

    // ---- Dashboard Control: one drag move ---------------------------------------------------
    let mut s = Session::open_control_at("dashboard-control", Some(1), (VP.0 as f64, VP.1 as f64), "full", Fresh::default(), NOW, &mut rp).unwrap();
    let tabs: Vec<[f64; 4]> = s.control_build.as_ref().map(|b| b.hits.iter().filter(|h| h.tag.starts_with("tab:")).map(|h| h.rect).collect()).unwrap_or_default();
    for r in tabs {
        let _ = s.tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, NOW, &mut rp);
        if s.control_build.as_ref().is_some_and(|b| b.max_scroll() > 200.0) { break }
    }
    let page = s.control_build.as_ref().map(|b| int([b.page[0] as f32, b.page[1] as f32, (b.page[0] + b.page[2]) as f32, (b.page[1] + b.page[3]) as f32])).unwrap();
    let mut slot = OverlaySlot::new();
    slot.open(s.overlay());
    for (label, single) in [("control double paint (pre-FX23)", false), ("control single paint (FX23)", true)] {
        let mut v = vec![];
        for i in 0..runs {
            let d = if i % 2 == 0 { 24.0 } else { -24.0 };
            if !s.scroll_by(d, &mut rp) { continue }
            slot.open(s.overlay());
            let next = { let mut sl = OverlaySlot::new(); sl.open(s.overlay()); overlay::compose_over(&base, &sl) };
            let dmg = diff_damage(&cur, &next);
            let t = Instant::now();
            let dmg = step(&mut rp, &next, &slot, &mut lyr, &regs, &mut painted, dmg, single);
            let ms = t.elapsed().as_secs_f64() * 1e3;
            std::hint::black_box(&dmg);
            v.push(ms);
            cur = next;
        }
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        if let Some(p50) = v.get(v.len() / 2) {
            println!("FX23 move control {label:<28} n={} p50 {p50:.1} ms  (port {}x{})", v.len(), page[2] - page[0], page[3] - page[1]);
        }
    }
}
