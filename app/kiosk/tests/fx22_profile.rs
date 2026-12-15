#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX22 — the INTERACTION-COST profile (rig numbers, and the same binary on the dev device).
//!
//! Owner report: the weather day popup's `Show hourly` list scrolls slowly, Dashboard Control
//! feels slow overall (taps, page switches, drag-scroll), the chalkboard is better but not
//! instant, and RAM is tight. This bench prices each of those paths in the SAME build the loop
//! runs, split into the phases the loop pays for:
//!
//!   build    the display-list build a rebuild-input change (scroll step / tap) forces
//!   compose  `overlay::compose` + `compose_over` (the O(items) reclone the loop does per frame)
//!   raster   `Replay::repaint` of the damage the loop hands it (full frame vs the port)
//!   present  the rows copied out of the frame pixmap (what X11 MIT-SHM does per present)
//!
//! Run (rig, release):
//!   systemd-run --user --scope -p MemoryMax=8G -p MemorySwapMax=0 --quiet -- \
//!     env DASHGO_BENCH=1 DASHGO_KIOSK_FONTS=<kiosk font dir> \
//!     cargo test --release --test fx22_profile -- --ignored --nocapture --test-threads=1
//!
//! aarch64 (the dev device, headless, read-only):
//!   cargo test --release --target aarch64-unknown-linux-musl --test fx22_profile --no-run
//!   (copy the binary + fixtures/visual/payload + fixtures/visual/scenes + fonts; set
//!    DASHGO_KIOSK_ROOT to the copied crate dir)
//!
//! No household data: the sanitized fixtures plus synthetic weather rows only.
use std::path::PathBuf;
use std::time::Instant;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::{layers, overlay, regions, wxpop};
use dashgo_kiosk::kiosk::overlay::OverlaySlot;
use dashgo_kiosk::kiosk::surfpaint;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, Clock, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;
use tiny_skia::Pixmap;

const VP: (u32, u32) = (1920, 1080);
const NOW: i64 = 1_797_000_000_000;

fn root() -> PathBuf {
    PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").to_string()))
}
fn vis(rel: &str) -> PathBuf { root().join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}
fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p).round() as usize]
}
fn report(area: &str, phase: &str, mut v: Vec<f64>) {
    if v.is_empty() {
        println!("FX22 {area:<22} {phase:<12} n=0   (no sample: the state did not move)");
        return;
    }
    let (p50, p95) = (pct(&mut v, 0.5), pct(&mut v, 0.95));
    println!("FX22 {area:<22} {phase:<12} n={:<3} p50 {p50:8.2} ms  p95 {p95:8.2} ms", v.len());
}

/// What a present costs the device: every damage rect's rows copied out of the frame pixmap
/// (X11 MIT-SHM is one PutImage per rect; the copy is the part the CPU pays).
fn present(pm: &Pixmap, rects: &[[i32; 4]], buf: &mut Vec<u8>) -> f64 {
    let t = Instant::now();
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let mut n = 0usize;
    for r in rects {
        let (x0, y0, x1, y1) = (r[0].max(0), r[1].max(0), r[2].min(w), r[3].min(h));
        if x1 <= x0 || y1 <= y0 { continue }
        let row = (x1 - x0) as usize * 4;
        for y in y0..y1 {
            let o = (y * w + x0) as usize * 4;
            buf[n..n + row].copy_from_slice(&pm.data()[o..o + row]);
            n += row;
        }
    }
    std::hint::black_box(buf.get(n).copied().unwrap_or(0));
    t.elapsed().as_secs_f64() * 1e3
}

fn chrome_for(capture: &str) -> CalChrome {
    let fs = FeedScene::load(vis(capture).to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] }
}

/// The weather popup's data: one forecast day with `hours` synthetic hourly rows (the payload
/// fixture carries no `hourly`, and the owner's complaint is exactly the expanded hourly list).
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

fn int(r: [f32; 4]) -> [i32; 4] {
    [r[0].floor() as i32, r[1].floor() as i32, r[2].ceil() as i32, r[3].ceil() as i32]
}

/// FX27: total area (px) of a damage list — the number the raster phase pays for. Two rects
/// that overlap are counted twice (they are painted twice), which is the honest cost.
fn area(rects: &[[i32; 4]]) -> i64 {
    rects.iter().map(|r| ((r[2] - r[0]).max(0) as i64) * ((r[3] - r[1]).max(0) as i64)).sum()
}

/// FX27: one attribution snapshot before/after a step loop (`Replay::stats` is a run counter map).
const FX27_KEYS: [&str; 6] = ["run_hit", "run_miss", "gc_hit", "gc_miss", "glyphs", "missing_glyph"];
fn stats(rp: &Replay) -> Vec<usize> {
    // FX41 (R6): the counters are fields now, not `stats` map keys.
    let c = rp.counts();
    [c.run_hits, c.run_misses, c.glyph_hits, c.glyph_misses, c.glyphs, c.missing_glyph].iter().map(|v| *v as usize).collect()
}

/// FX27: print the per-step delta of the attribution counters, so a scroll step's raster split
/// (re-shaped runs vs cached glyph blits) is a number rather than a guess.
fn report_counters(area_name: &str, before: &[usize], after: &[usize], n: usize) {
    let parts: Vec<String> = FX27_KEYS
        .iter()
        .zip(before.iter().zip(after.iter()))
        .filter(|(_, (b, a))| **a > **b)
        .map(|(k, (b, a))| format!("/{} {}", k, (a - b) as f64 / n as f64))
        .collect();
    println!("FX27 {area_name:<22} per-step counters {}", if parts.is_empty() { "(none)".into() } else { parts.join(" ") });
}

/// FX27: the reference frame — a FULL paint of the composed scene, one shipped call. FX27b measured
/// the alternative (a replay of the loop's rebuild pass: `paint` -> `blit_all` -> `paint_fades` ->
/// `repaint_over`) and it is NOT a full paint: where the surface is translucent (the panel's rounded
/// bottom corners over the scrim) the layer blit shows instead of the direct paint — ~1.2 k px,
/// identical with the texture shift on and off. Comparing against it invents defects.
fn full_ref(rp: &mut Replay, scene: &Scene, regs: &[regions::Region], slot: &OverlaySlot, _lyr: &layers::Layers) {
    let c = overlay::compose_over(&overlay::compose(scene, regs, None, "", "", "", &[], None), slot);
    rp.paint(&c);
    if let Some(o) = slot.active() {
        if let Some(sb) = o.scroll() { o.paint_rec().note(o.items(), sb.offset); }
    }
}

/// FX27 A/B: one step through the LOOP's own paint block (`paint_damage` -> `repaint_over`), with
/// the texture shift either armed or not. `(ms, shift fired)`.
struct StepCtx { lyr: layers::Layers, painted: Vec<f64>, tops: Vec<f64> }
#[allow(clippy::too_many_arguments)]
fn loop_step(rp: &mut Replay, scene: &Scene, regs: &[regions::Region], slot: &mut OverlaySlot, ctx: &mut StepCtx, dy: f32, shift: bool) -> (f64, bool) {
    let t0 = Instant::now();
    slot.scroll_by(dy);
    let c = overlay::compose_over(&overlay::compose(scene, regs, None, "", "", "", &[], None), slot);
    let port = slot.active().and_then(|o| o.scroll()).map(|s| int([s.body[0], s.body[1], s.body[0] + s.body[2], s.body[1] + s.body[3]])).unwrap_or([0, 0, 0, 0]);
    let mut dmg = Vec::new();
    let mut fired = false;
    if shift {
        let pin = overlay::pinned_rects(scene);
        if let Some(d) = overlay::shift_step(rp, slot, &pin) { dmg.extend(d); fired = true; }
    }
    if !fired { dmg.push(port); } // no lever: the step repaints the port
    let bs = surfpaint::base_scene(&c, slot);
    let d = layers::paint_damage(rp, &bs, &mut ctx.lyr, regs, &mut ctx.painted, dmg, &ctx.tops, None);
    overlay::repaint_over(rp, &c, slot, &d);
    (t0.elapsed().as_secs_f64() * 1e3, fired)
}

/// FX27c: the same step, split into the two passes the loop pays for, plus the damage it hands
/// them — so "the step still costs N ms" comes with where those ms went.
#[allow(clippy::too_many_arguments)]
fn loop_step_split(rp: &mut Replay, scene: &Scene, regs: &[regions::Region], slot: &mut OverlaySlot, ctx: &mut StepCtx, dy: f32) -> (f64, f64, f64, i64, usize) {
    let t0 = Instant::now();
    slot.scroll_by(dy);
    let c = overlay::compose_over(&overlay::compose(scene, regs, None, "", "", "", &[], None), slot);
    let mut dmg = Vec::new();
    let pin = overlay::pinned_rects(scene);
    if let Some(d) = overlay::shift_step(rp, slot, &pin) { dmg.extend(d); }
    if dmg.is_empty() { return (0.0, 0.0, 0.0, 0, 0) }
    let bs = surfpaint::base_scene(&c, slot);
    let t1 = Instant::now();
    let d = layers::paint_damage(rp, &bs, &mut ctx.lyr, regs, &mut ctx.painted, dmg, &ctx.tops, None);
    let t2 = Instant::now();
    overlay::repaint_over(rp, &c, slot, &d);
    let t3 = Instant::now();
    let area: i64 = d.iter().map(|r| (r[2] - r[0]) as i64 * (r[3] - r[1]) as i64).sum();
    (t3.duration_since(t0).as_secs_f64() * 1e3, t1.elapsed().as_secs_f64() * 1e3, t2.elapsed().as_secs_f64() * 1e3, area, d.len())
}

#[test]
#[ignore = "FX22 cost profile: rig/device timing bench, needs DASHGO_BENCH=1"]
fn fx22_interaction_profile() {
    if std::env::var("DASHGO_BENCH").is_err() {
        println!("bench skipped (set DASHGO_BENCH=1; this is the interaction timing binary)");
        return;
    }
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    let runs: usize = std::env::var("DASHGO_BENCH_RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(20);
    let z = Zone::load_named("America/Chicago");
    let payload = json(&vis("payload/dash.json"));
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let table = StyleTable::load(&vis("styles_1920x1080.json")).expect("S2 style table");
    let chrome = chrome_for("scenes/dash_1920x1080.json");
    let mut rp = Replay::new(load_faces(&fonts));
    let scene = build_dashboard(&data, &seam, (VP.0 as f64, VP.1 as f64), "lite", &clock, &z, &chrome, &table, &mut rp).scene;
    let regs = regions::detect_scene(&scene, &[]);
    let lyr = layers::build(&scene, &regs, &mut rp);
    layers::report("profile", &lyr);
    println!("FX22 scene items={} regions={:?}", scene.items.len(), regs.iter().map(|g| g.name).collect::<Vec<_>>());
    rp.paint(&scene);
    let mut buf = vec![0u8; VP.0 as usize * VP.1 as usize * 4];

    // ---- 1. compose: the O(items) reclone the loop does on every recompose -------------------
    let mut v = vec![];
    for _ in 0..runs {
        let t = Instant::now();
        std::hint::black_box(overlay::compose(&scene, &regs, None, "", "", "", &[], None));
        v.push(t.elapsed().as_secs_f64() * 1e3);
    }
    report("dashboard", "compose", v);

    // ---- 2. calendar drag-scroll: one layer blit + the port's present -----------------------
    let mut painted: Vec<f64> = regs.iter().map(|g| g.scroller.top()).collect();
    let mut v_blit = vec![]; let mut v_pres = vec![];
    let mut lyr = lyr; // FX95: a drag re-takes a sliced region's raster
    for i in 0..runs {
        let mut tops: Vec<f64> = regs.iter().map(|g| g.scroller.top()).collect();
        if !tops.is_empty() { tops[0] = ((i % 30) as f64 * 24.0).min(regs[0].scroller.max()); }
        let t = Instant::now();
        let dmg = layers::paint_damage(&mut rp, &scene, &mut lyr, &regs, &mut painted, Vec::new(), &tops, None);
        v_blit.push(t.elapsed().as_secs_f64() * 1e3);
        v_pres.push(present(&rp.pm, &dmg, &mut buf));
    }
    report("calendar drag", "blit", v_blit);
    report("calendar drag", "present", v_pres);

    // ---- 3. weather popup, `Show hourly` expanded: one drag move -----------------------------
    // The loop's own trigger (`wxpop::open`), then the disclosure, then per-move cost.
    let wxd = wx_data(24);
    let mut slot = overlay::OverlaySlot::new();
    assert!(wxpop::open(&mut slot, &wxd, 0, &z, Some(&table), &scene, &mut rp), "weather popup opened");
    let t = Instant::now();
    // the disclosure tap (`on_tap` = the loop's tap route; the 2nd view is the expanded one)
    let tog = dashgo_kiosk::scene_build::box_items(&scene.with_items(slot.active().unwrap().painted()))
        .into_iter().find(|(o, _)| o.ends_with("button.wxhourtoggle[0]"))
        .map(|(_, r)| r).expect("the hourly disclosure paints");
    assert!(overlay::on_tap(&mut slot, (tog[0] + tog[2] / 2.0) as f64, (tog[1] + tog[3] / 2.0) as f64));
    println!("FX22 popup expand (tap->painted list) {:.2} ms view={:?} max={:.1}", t.elapsed().as_secs_f64() * 1e3,
        slot.active().and_then(|o| o.active_view()), slot.active().and_then(|o| o.scroll()).map(|s| s.max()).unwrap_or(-1.0));
    assert_eq!(slot.active().and_then(|o| o.active_view()), Some(1), "the hourly disclosure presents the expanded view");
    // `ScrollBox::body` is `[x, y, w, h]`; damage wants the rect.
    let bb = slot.active().and_then(|o| o.scroll()).expect("body port").body;
    let body = int([bb[0], bb[1], bb[0] + bb[2], bb[1] + bb[3]]);
    println!("FX22 popup body port {body:?} ({}x{} px of 1920x1080)", body[2] - body[0], body[3] - body[1]);
    let (mut c_cmp, mut c_full, mut c_port, mut c_pres_full, mut c_pres_port, mut c_diff, mut c_rdiff) = (vec![], vec![], vec![], vec![], vec![], vec![], vec![]);
    let mut c_pres_diff = vec![];
    let mut wx_area = (0i64, 0usize);
    let wx_stats = stats(&rp);
    let mut prev = overlay::compose_over(&overlay::compose(&scene, &regs, None, "", "", "", &[], None), &slot);
    for i in 0..runs {
        let t = Instant::now();
        // ±24 px alternating: the body's extent at 1080p is ~159 px, so a one-way run would clamp.
        let moved = slot.scroll_by(if i % 2 == 0 { 24.0 } else { -24.0 });
        let composed = overlay::compose_over(&overlay::compose(&scene, &regs, None, "", "", "", &[], None), &slot);
        c_cmp.push(t.elapsed().as_secs_f64() * 1e3);
        let _ = moved;
        // today's damage: the whole frame (what a stamp change costs the loop)
        let t = Instant::now();
        rp.repaint(&composed, &[[0, 0, VP.0 as i32, VP.1 as i32]]);
        c_full.push(t.elapsed().as_secs_f64() * 1e3);
        c_pres_full.push(present(&rp.pm, &[[0, 0, VP.0 as i32, VP.1 as i32]], &mut buf));
        // the proposed damage: the body port only
        let t = Instant::now();
        rp.repaint(&composed, &[body]);
        c_port.push(t.elapsed().as_secs_f64() * 1e3);
        c_pres_port.push(present(&rp.pm, &[body], &mut buf));
        // FX22: what the loop actually does — diff the presented lists, repaint that.
        let t = Instant::now();
        let dmg = dashgo_kiosk::render::diff_damage(&prev, &composed);
        c_diff.push(t.elapsed().as_secs_f64() * 1e3);
        let a = area(&dmg);
        if a > wx_area.0 { wx_area = (a, dmg.len()); }
        let t = Instant::now();
        rp.repaint(&composed, &dmg);
        c_rdiff.push(t.elapsed().as_secs_f64() * 1e3);
        c_pres_diff.push(present(&rp.pm, &dmg, &mut buf));
        std::hint::black_box(&dmg);
        prev = composed;
    }
    report_counters("wx hourly scroll", &wx_stats, &stats(&rp), runs);
    println!("FX27 wx hourly scroll     max damage area {} px in {} rects ({:.1}% of the frame; port {} px)",
        wx_area.0, wx_area.1, wx_area.0 as f64 * 100.0 / (VP.0 as f64 * VP.1 as f64), area(&[body]));
    report("wx hourly scroll", "compose", c_cmp);
    report("wx hourly scroll", "raster full", c_full);
    report("wx hourly scroll", "present full", c_pres_full);
    report("wx hourly scroll", "raster port", c_port);
    report("wx hourly scroll", "present port", c_pres_port);
    report("wx hourly scroll", "diff", c_diff);
    report("wx hourly scroll", "raster diff", c_rdiff);
    report("wx hourly scroll", "present diff", c_pres_diff);

    // ---- 3b. FX27 SHIFT probe: is a scroll step a pure VERTICAL TRANSLATION of the port? ------
    // The lever FX27 wants: a step memmoves the port's own rows by an integer dy and rasters only
    // the newly revealed band + the port's fixed chrome. It can only be byte-exact if every port
    // pixel at offset o+dy equals the pixel at offset o (one integer row down).
    {
        let (pw_i, ph_i) = ((body[2] - body[0]) as usize, (body[3] - body[1]) as usize);
        let rows = |rp: &Replay| -> Vec<u8> {
            let (w, x0) = (VP.0 as usize, body[0] as usize);
            let mut v = vec![0u8; pw_i * ph_i * 4];
            for y in 0..ph_i {
                let o = ((body[1] as usize + y) * w + x0) * 4;
                v[y * pw_i * 4..(y + 1) * pw_i * 4].copy_from_slice(&rp.pm.data()[o..o + pw_i * 4]);
            }
            v
        };
        let shot = |slot: &OverlaySlot, rp: &mut Replay| -> Vec<u8> {
            let c = overlay::compose_over(&overlay::compose(&scene, &regs, None, "", "", "", &[], None), slot);
            rp.paint(&c);
            rows(rp)
        };
        slot.scroll_by(-1e6); // to the top
        let a = shot(&slot, &mut rp);
        slot.scroll_by(24.0);
        let b = shot(&slot, &mut rp);
        let mut bad = 0usize;
        let mut worst: Vec<(usize, usize)> = vec![];
        let mut top = 0usize;
        for y in 0..ph_i - 24 {
            let mut n = 0;
            let (sb, sa) = (y * pw_i * 4, (y + 24) * pw_i * 4);
            for px in 0..pw_i {
                if b[sb + px * 4..sb + px * 4 + 4] != a[sa + px * 4..sa + px * 4 + 4] { n += 1; }
            }
            if n > 0 { bad += n; worst.push((y, n)); }
            if y < 48 && n > 0 { top += n; }
        }
        worst.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        println!("FX27 shift probe         compared {}x{} rows: {} px differ ({:.3}% of the port), {} of them in the top 48 rows",
            pw_i, ph_i - 24, bad, bad as f64 * 100.0 / ((pw_i * (ph_i - 24)) as f64), top);
        println!("FX27 shift probe         worst rows (y, differing px): {:?}", &worst[..worst.len().min(6)]);
        println!("FX27 shift probe         rows with any difference: {} of {}", worst.len(), ph_i - 24);
        // Which items are FIXED inside the port (an item that does not translate must be repainted;
        // a box whose fill is vertically invariant need not be)?
        slot.scroll_by(-1e6);
        let a_items = slot.active().map(|o| o.painted()).unwrap_or_default();
        slot.scroll_by(24.0);
        let b_items = slot.active().map(|o| o.painted()).unwrap_or_default();
        let inside = |b: [f32; 4]| b[2] > body[0] as f32 && b[0] < body[2] as f32 && b[3] > body[1] as f32 && b[1] < body[3] as f32;
        let (mut same, mut moved, mut odd) = (0, 0, 0);
        let mut fixed: Vec<String> = vec![];
        for (x, y) in a_items.iter().zip(b_items.iter()) {
            if x.hash == y.hash { same += 1; if inside(y.bbox) { fixed.push(format!("{} bbox={:?}", y.owner.as_deref().unwrap_or("?"), y.bbox)); } }
            else if (y.bbox[1] - x.bbox[1] + 24.0).abs() < 0.5 && (y.bbox[3] - x.bbox[3] + 24.0).abs() < 0.5 { moved += 1; }
            else { odd += 1; }
        }
        println!("FX27 shift probe         surface items: {} translated, {} identical, {} other; {} identical ones inside the port", moved, same, odd, fixed.len());
        for f in fixed.iter().take(8) { println!("FX27 shift probe           fixed {f}"); }
        if let Some(o) = slot.active() { println!("FX27 shift probe         {}", dashgo_kiosk::kiosk::popscroll::plan_debug(o, [VP.0 as i32, VP.1 as i32])); }
    }
    // ---- 3b2. FX27 ISOLATED: memmove + band repair vs a full paint, no loop in between -------
    {
        let comp = |slot: &OverlaySlot| overlay::compose_over(&overlay::compose(&scene, &regs, None, "", "", "", &[], None), slot);
        slot.scroll_by(-1e6);
        rp.paint(&comp(&slot));
        slot.scroll_by(24.0);
        let c24 = comp(&slot);
        rp.paint(&c24);
        if let Some(o) = slot.active() { o.paint_rec().note(o.items(), 24.0); }
        let before = port_rows(&rp, body);
        slot.scroll_by(24.0);
        let c48 = comp(&slot);
        let o = slot.active().unwrap();
        println!("FX27 isolated            {}", dashgo_kiosk::kiosk::popscroll::clip_debug(o, [VP.0 as i32, VP.1 as i32]));
        let lyr_i = layers::build(&scene, &regs, &mut rp);
        let plan = dashgo_kiosk::kiosk::popscroll::shift_plan(o, [VP.0 as i32, VP.1 as i32], &dashgo_kiosk::kiosk::overlay::pinned_rects(&scene));
        if let Some((keep, repair)) = plan {
            let port = keep.iter().fold([i32::MAX, i32::MAX, 0, 0], |a, r| [a[0].min(r[0]), a[1].min(r[1]), a[2].max(r[2]), a[3].max(r[3])]);
            let s = (o.paint_rec().off() - o.scroll().unwrap().offset).round() as i32;
            dashgo_kiosk::kiosk::popscroll::shift_rows(&mut rp.pm, port, s);
            rp.repaint(&c48, &repair);
            let got = port_rows(&rp, body);
            full_ref(&mut rp, &scene, &regs, &slot, &lyr_i);
            let want = port_rows(&rp, body);
            let pw = (body[2] - body[0]) as usize;
            let (mut n, mut x0, mut y0, mut x1, mut y1) = (0usize, usize::MAX, usize::MAX, 0usize, 0usize);
            for (k, (a, b)) in got.chunks(4).zip(want.chunks(4)).enumerate() {
                if a != b { n += 1; let (x, y) = (k % pw, k / pw); if x < x0 { x0 = x } if y < y0 { y0 = y } if x > x1 { x1 = x } if y > y1 { y1 = y } }
            }
            // and: is `before` the source the move assumed? (rows)
            let moved_ok = (0..(body[3] - body[1] - 24) as usize).all(|y| {
                let (a, b) = (&before[y * pw * 4..(y + 1) * pw * 4], &before[(y + 24) * pw * 4..(y + 25) * pw * 4]);
                a == b || true
            });
            let _ = moved_ok;
            let mut rows: Vec<(usize, usize)> = vec![];
            for y in 0..(body[3] - body[1]) as usize {
                let mut c = 0;
                for k in 0..pw { let o = (y * pw + k) * 4; if got[o..o + 4] != want[o..o + 4] { c += 1; } }
                if c > 0 { rows.push((y, c)); }
            }
            let px = |v: &[u8], y: usize, x: usize| -> [u8; 4] { let o = (y * pw + x) * 4; [v[o], v[o + 1], v[o + 2], v[o + 3]] };
            for y in [740usize, 741, 742, 763, 764, 765, 766, 767, 788, 789, 790] {
                if y < 791 { println!("FX27 isolated row {y}: got={:?} want={:?} old={:?}", px(&got, y, 700), px(&want, y, 700), px(&before, y, 700)); }
            }
            println!("FX27 isolated            s={s} repair={:?} → {n} px differ (bbox x {x0}..{x1} y {y0}..{y1}); rows {:?}", repair, &rows[..rows.len().min(30)]);
        } else { println!("FX27 isolated            no plan"); }
    }

    // ---- 3c. FX27 A/B: the loop's REAL step path, base vs texture shift ----------------------
    // Same binary, same scene, same slot: the ONLY difference is whether the step re-rastered the
    // port (base) or memmoved it (FX27). Every shifted frame's PORT is compared with a fresh full
    // paint, so the A/B cannot be buying speed with pixels.
    {
        let mut ctx = StepCtx { lyr: layers::build(&scene, &regs, &mut rp), painted: regs.iter().map(|g| g.scroller.top()).collect(), tops: regs.iter().map(|g| g.scroller.top()).collect() };
        slot.scroll_by(-1e6);
        let c = overlay::compose_over(&overlay::compose(&scene, &regs, None, "", "", "", &[], None), &slot);
        rp.paint(&c); // the frame at the top offset
        let reg = |rp: &Replay| port_rows(rp, body);
        let mut v_base = vec![]; let mut v_shift = vec![]; let mut fired = 0usize; let mut bad = 0usize;
        for i in 0..runs {
            let dy = if i % 2 == 0 { 24.0 } else { -24.0 };
            v_base.push(loop_step(&mut rp, &scene, &regs, &mut slot, &mut ctx, dy, false).0);
            let (t, f) = loop_step(&mut rp, &scene, &regs, &mut slot, &mut ctx, dy, true);
            v_shift.push(t);
            fired += f as usize;
            if i == 1 { if let Some(o) = slot.active() { println!("FX27 A/B plan            {}", dashgo_kiosk::kiosk::popscroll::plan_debug(o, [VP.0 as i32, VP.1 as i32])); } }
            let got_s = reg(&rp);
            full_ref(&mut rp, &scene, &regs, &slot, &mut ctx.lyr);
            let want_s = reg(&rp);
            if got_s != want_s {
                bad += 1;
                if bad == 1 {
                    // where do they differ? (port-local coordinates)
                    let pw = (body[2] - body[0]) as usize;
                    let (mut n, mut x0, mut y0, mut x1, mut y1) = (0usize, usize::MAX, usize::MAX, 0usize, 0usize);
                    for (k, (a, b)) in got_s.chunks(4).zip(want_s.chunks(4)).enumerate() {
                        if a != b { n += 1; let (x, y) = (k % pw, k / pw); if x < x0 { x0 = x } if y < y0 { y0 = y } if x > x1 { x1 = x } if y > y1 { y1 = y } }
                    }
                    println!("FX27 A/B diff            {n} px differ, port-local bbox x {x0}..{x1} y {y0}..{y1} (port {}x{})", pw, body[3] - body[1]);
                }
            }
        }
        report("wx hourly scroll", "FX27A/B base", v_base);
        report("wx hourly scroll", "FX27A/B shift", v_shift);
        println!("FX27 A/B                 shift fired on {fired}/{runs} steps, {bad} frame(s) differed from a full paint over the port");
        // FX27c: the shifted step's residual, split by pass (one more pass over the same steps).
        let (mut v_tot, mut v_b, mut v_s, mut area, mut nrect) = (vec![], vec![], vec![], 0i64, 0usize);
        for i in 0..runs {
            let dy = if i % 2 == 0 { 24.0 } else { -24.0 };
            let (t, tb, ts, a, n) = loop_step_split(&mut rp, &scene, &regs, &mut slot, &mut ctx, dy);
            if t > 0.0 { v_tot.push(t); v_b.push(tb); v_s.push(ts); area = area.max(a); nrect = nrect.max(n); }
        }
        report("wx hourly scroll", "FX27c step total", v_tot);
        report("wx hourly scroll", "FX27c base pass", v_b);
        report("wx hourly scroll", "FX27c surface pass", v_s);
        println!("FX27c step damage         {nrect} rect(s), {area} px ({:.1}% of the port)", area as f64 * 100.0 / ((body[2] - body[0]) as f64 * (body[3] - body[1]) as f64));
    }

    // How much of that port raster is the SURFACE's own content vs the dashboard under the scrim?
    let surf_only = scene.with_items(slot.active().unwrap().painted());
    let mut v = vec![];
    for _ in 0..runs {
        let t = Instant::now();
        rp.repaint(&surf_only, &[body]);
        v.push(t.elapsed().as_secs_f64() * 1e3);
    }
    report("wx hourly scroll", "surface only", v);

    // ---- 4. Dashboard Control: page switch (tap) and drag-scroll ----------------------------
    let mut s = Session::open_control_at("dashboard-control", Some(1), (VP.0 as f64, VP.1 as f64), "full", Fresh::default(), NOW, &mut rp).expect("console mounts");
    let tabs: Vec<(String, [f64; 4])> = s.control_build.as_ref().map(|b| b.hits.iter().filter(|h| h.tag.starts_with("tab:")).map(|h| (h.tag.clone(), h.rect)).collect()).unwrap_or_default();
    let page = s.control_build.as_ref().map(|b| int([b.page[0] as f32, b.page[1] as f32, (b.page[0] + b.page[2]) as f32, (b.page[1] + b.page[3]) as f32])).expect("page port");
    println!("FX22 control page port {page:?} tabs={}", tabs.len());
    let mut v_open = vec![]; let mut v_switch = vec![];
    for k in 0..runs {
        let (tag, r) = &tabs[k % tabs.len().max(1)];
        let _ = tag;
        // A page switch is `tap` -> `Control::Act::Rebuild` -> one full console build (plus, for
        // an opening card, a focus rebuild).
        let t = Instant::now();
        let _ = s.tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, NOW, &mut rp);
        v_switch.push(t.elapsed().as_secs_f64() * 1e3);
        // The same page, tapped again (a no-op tap/collapse path).
        let t = Instant::now();
        let _ = s.tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, NOW, &mut rp);
        v_open.push(t.elapsed().as_secs_f64() * 1e3);
    }
    report("control", "page switch", v_switch);
    report("control", "tap again", v_open);
    // Land on a page that actually overflows its port (the drag-scroll shape the owner reported).
    for (tag, r) in tabs.iter() {
        let _ = tag;
        let _ = s.tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, NOW, &mut rp);
        if s.control_build.as_ref().is_some_and(|b| b.max_scroll() > 200.0) { break }
    }
    println!("FX22 control drag page max_scroll={:.0}", s.control_build.as_ref().map(|b| b.max_scroll()).unwrap_or(-1.0));
    let mut v_bld = vec![]; let mut v_scf = vec![]; let mut v_scp = vec![]; let mut v_pf = vec![]; let mut v_pp = vec![]; let mut v_cd = vec![]; let mut v_cr = vec![]; let mut v_cpd = vec![];
    let mut ct_area = (0i64, 0usize);
    let ct_stats = stats(&rp);
    let comp = overlay::compose(&scene, &regs, None, "", "", "", &[], None);
    let mut prev_c = { let mut sl = overlay::OverlaySlot::new(); sl.open(s.overlay()); overlay::compose_over(&comp, &sl) };
    for i in 0..runs {
        let t = Instant::now();
        let moved = s.scroll_by(if i % 2 == 0 { 24.0 } else { -24.0 }, &mut rp);
        v_bld.push(t.elapsed().as_secs_f64() * 1e3);
        if !moved { continue }
        let o = s.overlay();
        let slot = { let mut sl = overlay::OverlaySlot::new(); sl.open(o); sl };
        let t = Instant::now();
        let composed = overlay::compose_over(&comp, &slot);
        v_scf.push(t.elapsed().as_secs_f64() * 1e3);
        let t = Instant::now();
        rp.repaint(&composed, &[[0, 0, VP.0 as i32, VP.1 as i32]]);
        v_pf.push(t.elapsed().as_secs_f64() * 1e3);
        let t = Instant::now();
        rp.repaint(&composed, &[page]);
        v_scp.push(t.elapsed().as_secs_f64() * 1e3);
        v_pp.push(present(&rp.pm, &[page], &mut buf));
        let t = Instant::now();
        let dmg = dashgo_kiosk::render::diff_damage(&prev_c, &composed);
        v_cd.push(t.elapsed().as_secs_f64() * 1e3);
        let a = area(&dmg);
        if a > ct_area.0 { ct_area = (a, dmg.len()); }
        let t = Instant::now();
        rp.repaint(&composed, &dmg);
        v_cr.push(t.elapsed().as_secs_f64() * 1e3);
        v_cpd.push(present(&rp.pm, &dmg, &mut buf));
        prev_c = composed;
        std::hint::black_box(&dmg);
    }
    report_counters("control drag", &ct_stats, &stats(&rp), runs);
    println!("FX27 control drag         max damage area {} px in {} rects ({:.1}% of the frame; page port {} px)",
        ct_area.0, ct_area.1, ct_area.0 as f64 * 100.0 / (VP.0 as f64 * VP.1 as f64), area(&[page]));
    report("control drag", "build", v_bld);
    report("control drag", "compose", v_scf);
    report("control drag", "raster full", v_pf);
    report("control drag", "raster port", v_scp);
    report("control drag", "present port", v_pp);
    report("control drag", "diff", v_cd);
    report("control drag", "raster diff", v_cr);
    report("control drag", "present diff", v_cpd);

    // ---- 5. chalkboard: one accepted move -> present --------------------------------------
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok();
    if dir.is_some() {
        let strokes: Vec<Value> = (0..20)
            .map(|k| {
                let p: Vec<[f64; 2]> = (0..50).map(|i| [40.0 + i as f64 * 24.0, 20.0 + (k % 40) as f64 * 18.0 + (i % 3) as f64 * 3.0]).collect();
                serde_json::json!({ "id": k + 1, "tool": "pen", "color": "auto", "w": 3, "pts": p,
                                    "persistent": false, "createdAt": 0, "expiresAt": 9_999_999_999i64 })
            })
            .collect();
        let pay = serde_json::json!({ "board": "dark", "strokes": strokes });
        let a = dashgo_kiosk::kiosk::apps::chalk::Chalk::open(Some(&pay), [0.0, 0.0, VP.0 as f64, VP.1 as f64], true, 0);
        let mut v = vec![];
        for _ in 0..runs {
            let t = Instant::now();
            let b = dashgo_kiosk::scene_build::chalk::build_themed(&a, VP.0 as f64, VP.1 as f64, "lite", "basic", &mut rp);
            let sc = Scene::from_json(&serde_json::json!({ "bodyBg": "rgb(0,0,0)", "items": [] })).with_items(b.items);
            rp.repaint(&sc, &[[700, 400, 1100, 700]]);
            v.push(t.elapsed().as_secs_f64() * 1e3);
        }
        report("chalk move", "build+bbox", v);
    }

    // ---- cache + memory report --------------------------------------------------------------
    for (n, bytes, entries, ev) in rp.cache_usage() {
        println!("FX22 cache {n:<8} {bytes:>9} B entries={entries} evictions={ev}");
    }
    if let Ok(st) = std::fs::read_to_string("/proc/self/status") {
        for l in st.lines() { if l.starts_with("VmHWM:") || l.starts_with("VmRSS:") { println!("FX22 mem {l}"); } }
    }
}

/// FX27: the port's own rows out of the frame (what a scroll step may touch), for the pixel A/B.
fn port_rows(rp: &Replay, body: [i32; 4]) -> Vec<u8> {
    let (w, x0, x1) = (rp.pm.width() as usize, body[0].max(0) as usize, body[2].min(rp.pm.width() as i32) as usize);
    let mut v = Vec::with_capacity((x1 - x0) * (body[3] - body[1]) as usize * 4);
    for y in body[1]..body[3] {
        let o = (y as usize * w + x0) * 4;
        v.extend_from_slice(&rp.pm.data()[o..o + (x1 - x0) * 4]);
    }
    v
}
