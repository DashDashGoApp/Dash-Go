#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX27d — GLYPH-BAND culling inside the scrolled-step surface pass, and its pixel gate.
//!
//! FX27c left the weather popup's hourly-scroll step at 64.9 ms p50 on the dev device, of which 42.8 ms
//! was `overpaint::repaint_over` — the surface pass — over a 63-row damage band. The band culled
//! ITEMS (`meets(it.bbox, window)`) and nothing inside them, so every text item that met the band
//! blitted its whole run: a port's worth of glyphs re-blitted strip after strip.
//!
//! FX27d walks the run. `overpaint::window_paint` hands the pass the rect it will COPY BACK
//! (`r.band = Some(d)`), and `paint_text` skips every glyph whose covering box — the advance span
//! plus a one-em margin, computed once when the run is shaped (`render::textrun::Placed`) — misses
//! that rect. A skipped glyph could not have changed a surviving pixel: the padded window is
//! painted into a scratch target and only the damage interior is copied back to the frame. Pens are
//! untouched (the same `(x, by, sub)` blits), so the pixels that DO survive are the same pixels.
//!
//! The gate is byte equality between three arms of the SAME 8-step walk — no lever, lever with
//! run-level culling only (`DASHGO_FX27_GLYPH_OFF=1`, forced here through `set_glyph_cull`), lever
//! with glyph-level culling (the default) — each compared with a fresh FULL paint of the same
//! state, at both shipping viewports. Non-vacuity is a number: the ON arm must blit strictly fewer
//! glyphs than the OFF arm, per step, over the same frames.
use std::collections::BTreeMap;
use std::time::Instant;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::overlay::{self, OverlaySlot};
use dashgo_kiosk::kiosk::{layers, regions, surfpaint, wxpop};
use dashgo_kiosk::render::{diff_damage, load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;

/// The crate root the fixtures are read from: `DASHGO_KIOSK_ROOT` on a device (the test binary is
/// cross-built, so `CARGO_MANIFEST_DIR` names a path that does not exist there), else this crate.
fn root() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").to_string()))
}
fn vis(rel: &str) -> std::path::PathBuf {
    root().join("fixtures/visual").join(rel)
}
fn json(p: &std::path::PathBuf) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}
/// the per-item-kind accumulated time `paint_one` already records (µs), for the pass detail line
const US_KEYS: [&'static str; 5] = ["us_text", "us_box", "us_svg", "us_img", "us_value"];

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

/// One forecast day with 24 synthetic hourly rows — the expanded `Show hourly` list (the surface
/// FX27 measured: synthetic values only, no household data).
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

/// The composed frame the loop paints.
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
/// `(damage, shift fired, glyph blits, band-pass glyph blits, glyphs culled)`.
fn step(rp: &mut Replay, rig: &mut Rig, p: &mut Vec<f64>, prev: &Scene, cur: &Scene, shift: bool) -> (Vec<[i32; 4]>, bool, u64, u64, u64) {
    let tops: Vec<f64> = rig.regs.iter().map(|g| g.scroller.top()).collect();
    rp.shift = None;
    let (b0, c0, d0) = (rp.glyph_blits, rp.glyph_culled, rp.glyph_blits_band);
    let mut dmg = Vec::new();
    let mut fired = false;
    if shift {
        let pinned = overlay::pinned_rects(&rig.scene);
        if let Some(d) = overlay::shift_step(rp, &rig.slot, &pinned) { dmg.extend(d); fired = true; }
    }
    dmg.extend(diff_damage(prev, cur));
    let d = surfpaint::step_paint(rp, cur, &rig.slot, &mut rig.lyr, &rig.regs, p, dmg, &tops);
    (d, fired, rp.glyph_blits - b0, rp.glyph_blits_band - d0, rp.glyph_culled - c0)
}

fn npx_all(a: &[u8], b: &[u8]) -> usize { a.chunks(4).zip(b.chunks(4)).filter(|(x, y)| x != y).count() }

/// THE gate: three arms of the same 8-step walk (incl. the fractional step), at both viewports.
///
/// * every arm's PORT is byte-identical to a fresh full paint (the FX27c invariant, unchanged);
/// * the two LEVER arms are byte-identical to EACH OTHER over the whole frame, step for step —
///   that is the FX27d question: the glyph walk must not change a pixel anywhere;
/// * non-vacuity: on the glyph arm, per step, strictly fewer glyphs are blitted than on the
///   run-level arm, and the cull actually skipped glyphs.
#[test]
fn glyph_band_cull_is_byte_identical() {
    let Some(fonts) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        println!("fx27d: no DASHGO_KIOSK_FONTS, skipped");
        return;
    };
    let steps = [24.0f32, 24.0, -24.0, 24.0, -24.0, -24.0, 12.5, 24.0];
    let mut checked = 0;
    let (mut tot_off, mut tot_on) = (0u64, 0u64);
    for vp in [(1920u32, 1080u32), (1024, 600)] {
        let (mut rp, mut rig) = open_hourly(&fonts, vp).expect("popup");
        let arms: [(&str, bool, Option<bool>); 3] = [
            ("no-lever", false, Some(false)),
            ("lever+run-level", true, Some(false)),
            ("lever+glyph-level", true, Some(true)),
        ];
        let mut frames: Vec<Vec<Vec<u8>>> = Vec::new();
        let mut counts: Vec<Vec<(u64, u64, u64)>> = Vec::new();
        for &(name, shift, cull) in &arms {
            overlay::set_glyph_cull(cull);
            rig.slot.scroll_by(-1e6);
            let mut p: Vec<f64> = rig.regs.iter().map(|g| g.scroller.top()).collect();
            let mut prev = full_ref(&mut rp, &rig);
            let (mut shots, mut cnt) = (Vec::new(), Vec::new());
            for (i, d) in steps.iter().enumerate() {
                if !rig.slot.scroll_by(*d) { continue }
                let cur = composed(&rig);
                let (dmg, fired, blits, band_blits, culled) = step(&mut rp, &mut rig, &mut p, &prev, &cur, shift);
                let got_port = port_rows(&rp, rig.body);
                let got_frame = rp.pm.data().to_vec();
                let want = { full_ref(&mut rp, &rig); port_rows(&rp, rig.body) };
                let np = npx_all(&got_port, &want);
                // THE FX27c invariant (step_paint leaves the PORT a full paint): STRICT (np == 0) for
                // all three arms at BOTH viewports, including 1024x600 + lever — the arm that carried
                // Q53's ceiling until FX27f.
                //
                // Q53 was not a scroll-step defect at all: it was the CLIP-MASK cache
                // (`render::Replay::masks`, keyed by the clip rect alone) caching an entry built
                // against a different ANCHOR. `layers::build` paints each region layer with
                // `Replay::canvas` set to that layer's box, so a page-sized clip lit a mask of
                // `clip ∩ layer_box`; back on the page canvas the poisoned entry made every
                // page-sized fill paint only the part of the frame the layer box covered and the
                // frame silently kept its old pixels elsewhere. A carried row is compared against
                // what a full paint would put there, so the frame's stale pixels showed up as a
                // uniform +6/channel wash confined to the carried window (measured: 24,040 px at
                // 1024x600 step 0, rows 1..229 of the port, every one of them equal to the previous
                // frame's pixel 24 rows down — a faithful carry of a frame painted through a
                // half-covering mask). FX27f stores the anchor in the entry and rebuilds on a
                // mismatch; the ceiling is gone and the delta is 0 on all 48 steps.
                if np != 0 {
                    let pw = (rig.body[2] - rig.body[0]) as usize;
                    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
                    for (k, (a, b)) in got_port.chunks(4).zip(want.chunks(4)).enumerate() {
                        if a != b { let (x, y) = (k % pw, k / pw); x0 = x0.min(x); y0 = y0.min(y); x1 = x1.max(x); y1 = y1.max(y); }
                    }
                    println!("fx27d {vp:?} {name} step {i}: PORT DELTA {np} px, rows {y0}..{y1}, cols {x0}..{x1} (fired {fired})");
                }
                assert!(np == 0,
                    "{vp:?} {name} step {i} ({d:+.1} px): {np} port px differ from a full paint");
                let area: i64 = dmg.iter().map(|r| (r[2] - r[0]).max(0) as i64 * (r[3] - r[1]).max(0) as i64).sum();
                println!("fx27d {vp:?} {name:<18} step {i} ({d:+.1} px) damage {} rect(s) {area} px | blits {blits:5} (band {band_blits:5}) culled {culled:4} fired {fired}",
                    dmg.len());
                if name == "lever+run-level" { tot_off += blits; }
                if name == "lever+glyph-level" {
                    tot_on += blits;
                    assert!(culled > 0, "{vp:?} step {i}: the glyph cull skipped nothing");
                }
                shots.push(got_frame);
                cnt.push((blits, band_blits, culled));
                prev = cur;
                checked += 1;
            }
            frames.push(shots);
            counts.push(cnt);
        }
        // The lever arms against each other, WHOLE frame, step for step.
        for (i, (a, b)) in frames[1].iter().zip(&frames[2]).enumerate() {
            let n = npx_all(a, b);
            assert_eq!(n, 0, "{vp:?} step {i}: run-level and glyph-level frames differ by {n} px");
            let (off, on) = (counts[1][i].0, counts[2][i].0);
            assert!(on < off, "{vp:?} step {i}: glyph arm blitted {on} glyphs, run-level {off} — no cull");
        }
        // Documented pre-existing property: the shifted step and the full-port step are port-exact
        // but not FRAME-exact against each other (FX27c only ever gated the port).
        let n = npx_all(&frames[0][0], &frames[1][0]);
        println!("fx27d {vp:?}: no-lever vs lever frame delta {n} px (outside the port, pre-existing, identical for both lever arms)");
        overlay::set_glyph_cull(None);
    }
    println!("fx27d: {checked} steps x 3 arms x 2 viewports, port byte-identical to a full paint, both lever arms frame-identical; glyph blits ON {tot_on} vs OFF {tot_off} ({:.1}% fewer)",
        100.0 * (tot_off - tot_on) as f64 / tot_off as f64);
}

/// FX27d device bench (the dev device): the same binary, both arms interleaved, 3 rounds x 20 steps, the
/// step split the way FX27c measured it — compose (+shift) | paint_damage | surface — plus the
/// glyph counts each arm paid. `DASHGO_BENCH=1 cargo test --release --test fx27d_glyph_cull
/// -- --ignored --nocapture`.
#[test]
#[ignore = "FX27d device bench: needs DASHGO_BENCH=1 + DASHGO_KIOSK_FONTS"]
fn fx27d_glyph_bench() {
    if std::env::var("DASHGO_BENCH").is_err() {
        println!("fx27d bench skipped (set DASHGO_BENCH=1)");
        return;
    }
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let rounds: usize = std::env::var("DASHGO_BENCH_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(3);
    let steps: usize = std::env::var("DASHGO_BENCH_RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(20);
    let (mut rp, mut rig) = open_hourly(&fonts, (1920, 1080)).expect("popup");
    rp.set_paint_stats(true); // FX41 (R6): the µs `us_*` attribution is opt-in, this bench wants it
    let (mut v_off, mut v_on) = (vec![], vec![]);
    let (mut c_off, mut c_on) = (vec![], vec![]);
    let (mut po, mut pon) = (vec![], vec![]);
    let (mut so, mut son) = (vec![], vec![]);
    let (mut g_off, mut g_on) = (0u64, 0u64);
    let (mut w_off, mut w_on) = (0u64, 0u64);
    let (mut off_stats, mut on_stats): (BTreeMap<&'static str, usize>, BTreeMap<&'static str, usize>) = (BTreeMap::new(), BTreeMap::new());
    let (mut b_off, mut b_on) = (0u64, 0u64);
    rig.slot.scroll_by(-1e6);
    let port = rig.body;
    for r in 0..rounds {
        full_ref(&mut rp, &rig);
        for i in 0..steps {
            let dy = if i % 2 == 0 { 24.0 } else { -24.0 };
            for arm in 0..2 {
                overlay::set_glyph_cull(Some(arm == 1));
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
                let (gb0, gc0, w0) = (rp.glyph_blits, rp.glyph_culled, rp.windows);
                let st0: Vec<(&'static str, usize)> = US_KEYS.iter().map(|k| (*k, rp.stats.get(*k).copied().unwrap_or(0))).collect();
                let bs = surfpaint::base_scene(&c, &rig.slot);
                let d = layers::paint_damage(&mut rp, &bs, &mut rig.lyr, &rig.regs, &mut painted, dmg, &tops, None);
                let t2 = Instant::now();
                overlay::repaint_over(&mut rp, &c, &rig.slot, &d);
                let t3 = Instant::now();
                let total = t3.duration_since(t0).as_secs_f64() * 1e3;
                let comp = t1.duration_since(t0).as_secs_f64() * 1e3;
                let base = t2.duration_since(t1).as_secs_f64() * 1e3;
                let surf = t3.duration_since(t2).as_secs_f64() * 1e3;
                if arm == 0 {
                    v_off.push(total); c_off.push(comp); po.push(base); so.push(surf);
                    g_off += rp.glyph_blits - gb0; b_off += rp.glyph_culled - gc0;
                    for (k, v) in st0.iter() { *off_stats.entry(*k).or_insert(0) += rp.stats.get(k).copied().unwrap_or(0) - v; }
                    w_off += rp.windows - w0;
                } else {
                    v_on.push(total); c_on.push(comp); pon.push(base); son.push(surf);
                    g_on += rp.glyph_blits - gb0; b_on += rp.glyph_culled - gc0;
                    for (k, v) in st0.iter() { *on_stats.entry(*k).or_insert(0) += rp.stats.get(k).copied().unwrap_or(0) - v; }
                    w_on += rp.windows - w0;
                }
                if i == 0 && arm == 0 { println!("fx27d bench round {r}: port {port:?}"); }
            }
        }
    }
    overlay::set_glyph_cull(None);
    let q = |v: &mut Vec<f64>, p: f64| { v.sort_by(|a, b| a.partial_cmp(b).unwrap()); v[((v.len() as f64 - 1.0) * p).round() as usize] };
    for (name, v, c, b, s, g) in [("run-level", &mut v_off, &mut c_off, &mut po, &mut so, g_off),
                                  ("glyph-level", &mut v_on, &mut c_on, &mut pon, &mut son, g_on)] {
        let (p50, p95) = (q(v, 0.5), q(v, 0.95));
        println!("FX27d {name:<12} step p50 {p50:6.2} ms  p95 {p95:6.2} ms  ratio {:.1}% of 111 ms  | compose {:.2} paint_damage {:.2} surface {:.2} | glyph blits {g}",
            p50 * 100.0 / 111.0, q(c, 0.5), q(b, 0.5), q(s, 0.5));
    }
    for (name, st, w) in [("run-level", &off_stats, w_off), ("glyph-level", &on_stats, w_on)] {
        let n = (steps * rounds).max(1) as usize;
        let parts: Vec<String> = st.iter().filter(|(_, v)| **v > 0).map(|(k, v): (&&'static str, &usize)| format!("{k} {}us", v / n)).collect();
        println!("FX27d {name:<12} pass detail: windows {} /step | {}", w / (steps.max(1) as u64 * rounds.max(1) as u64), parts.join(" "));
    }
    println!("FX27d non-vacuity: glyph blits OFF {g_off} ON {g_on} ({:.1}% fewer), culled {b_off}->{b_on}",
        100.0 * (g_off as f64 - g_on as f64) / g_off.max(1) as f64);
}
