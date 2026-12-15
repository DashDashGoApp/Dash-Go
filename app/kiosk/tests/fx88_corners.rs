#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX88 — corner audit: sample the four corner squares of every ROUNDED box in the committed
//! WebKit display lists, paint the list with `Replay`, and score each corner against the WebKit
//! PNG of the same state where the rig has one (`fixtures/visual/png/*.png`, rig-local).
//!
//! Per corner it reports, in both directions, how many pixels inside the corner square differ by
//! more than [`GROSS`] on any channel:
//!   * `miss` — WebKit has ink the painter does not (a border/shadow/arc the painter dropped or
//!     drew thinner: "rounded in CSS, painted square/absent");
//!   * `extra` — the painter has ink WebKit does not (a square corner, a child bleeding past a
//!     rounded clip, a double-painted rim).
//! A corner whose two adjacent straight edges already differ (a capture-only state difference such
//! as a focus ring, or a whole-tile colour delta) is tagged `state` and kept out of the rankings —
//! the audit is about CORNER geometry, not colour. The threshold is [`EDGE_MED`].
//!
//! Rig-only like every other visual test: without `DASHGO_KIOSK_FONTS` it prints SKIP and returns.
use std::path::{Path, PathBuf};

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use serde_json::Value;
use tiny_skia::Pixmap;

/// A corner pixel whose channel delta exceeds this is structure, not AA.
const GROSS: i32 = 40;
/// Median delta on the adjacent straight edge above which the corner is a state/colour delta.
const EDGE_MED: i32 = 12;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

fn take_top_left(pm: &Pixmap, w: u32, h: u32) -> Pixmap {
    let (sw, dw) = (pm.width() as usize, w as usize);
    let mut out = Pixmap::new(w, h).expect("sub pixmap");
    for y in 0..h as usize {
        let (a, b) = (y * sw * 4, y * dw * 4);
        out.data_mut()[b..b + dw * 4].copy_from_slice(&pm.data()[a..a + dw * 4]);
    }
    out
}

fn px(pm: &Pixmap, x: u32, y: u32) -> [i32; 4] {
    let i = ((y as usize * pm.width() as usize) + x as usize) * 4;
    let d = pm.data();
    [d[i] as i32, d[i + 1] as i32, d[i + 2] as i32, d[i + 3] as i32]
}

fn delta(a: [i32; 4], b: [i32; 4]) -> i32 { (0..4).map(|k| (a[k] - b[k]).abs()).max().unwrap_or(0) }

struct Score {
    miss: u32,
    extra: u32,
    worst: i32,
    edge: i32,
    x: u32,
    y: u32,
}

/// One corner: `n x n` square at the box corner, plus the median delta along the two adjacent
/// straight edges (sampled `2n` in from the corner so the arc itself never enters the strip).
/// A glyph box the corner probe must not score: glyph AA is text parity's business, not the
/// corner audit's (a 10 px key corner is mostly glyph at these sizes).
pub type Glyph = [f32; 4];
fn in_glyph(g: &[Glyph], x: u32, y: u32) -> bool {
    let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
    g.iter().any(|b| x >= b[0] - 1.0 && x <= b[0] + b[2] + 1.0 && y >= b[1] - 1.0 && y <= b[1] + b[3] + 1.0)
}

fn score(a: &Pixmap, b: &Pixmap, x0: f32, y0: f32, x1: f32, y1: f32, r: f32, right: bool, bottom: bool, glyphs: &[Glyph]) -> Score {
    // the painter clamps a radius to half the shorter side (`util::rrect`); clamp the probe the same way
    let r = r.min((x1 - x0).min(y1 - y0) / 2.0);
    let n = r.ceil().max(1.0) as u32;
    let (cw, ch) = (a.width(), a.height());
    let cx0 = (if right { (x1 - n as f32).max(0.0) } else { x0.max(0.0) }) as u32;
    let cy0 = (if bottom { (y1 - n as f32).max(0.0) } else { y0.max(0.0) }) as u32;
    let (mut miss, mut extra, mut worst) = (0u32, 0u32, 0i32);
    for yy in cy0..(cy0 + n).min(ch) {
        for xx in cx0..(cx0 + n).min(cw) {
            if in_glyph(glyphs, xx, yy) { continue; }
            let (p, q) = (px(a, xx, yy), px(b, xx, yy));
            let d = delta(p, q);
            worst = worst.max(d);
            if d > GROSS {
                let (ln, lr) = (p[0] + p[1] + p[2], q[0] + q[1] + q[2]);
                if ln < lr { miss += 1; } else { extra += 1; }
            }
        }
    }
    // edge strip: median delta over 64 px of the adjacent straight edge, inset `2n` from the corner
    let yy = if bottom { (y1 as u32).saturating_sub(2) } else { cy0 + 1 };
    let xa = if right { cx0.saturating_sub(64 + 2 * n) } else { cx0 + 2 * n + 2 };
    let mut ds: Vec<i32> = Vec::new();
    if yy < ch {
        for xx in xa..(xa + 64).min(cw) {
            ds.push(delta(px(a, xx, yy), px(b, xx, yy)));
        }
    }
    ds.sort_unstable();
    Score { miss, extra, worst, edge: ds.get(ds.len() / 2).copied().unwrap_or(0), x: cx0, y: cy0 }
}

/// Every committed scene with a rig PNG of the same viewport/state.
fn png_for(scene: &str, view: &str) -> Option<PathBuf> {
    let name = scene.split('_').next()?;
    let p = fix(&format!("png/{name}_{view}.png"));
    p.exists().then_some(p)
}

#[test]
fn corner_sweep_report() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only corner audit)");
        return;
    };
    let faces = load_faces(&fdir);
    let mut replay = Replay::new(faces);
    let dir = fix("scenes");
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".json"))
        .collect();
    names.sort();
    let outdir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fx88");
    let _ = std::fs::create_dir_all(&outdir);
    let (mut boxes, mut corners, mut state) = (0usize, 0usize, 0usize);
    let mut all: Vec<(String, u32, u32, i32, u32, u32, f32)> = Vec::new();
    eprintln!("{:<30} {:>6} {:>6} {:>7} {:>7}", "scene", "round", "corner", "miss", "extra");
    for name in names {
        let stem = name.trim_end_matches(".json");
        let view = stem.rsplit('_').next().unwrap_or("");
        let Some(png) = png_for(stem, view) else { continue };
        let Ok(refp) = Pixmap::load_png(&png) else { continue };
        let raw: Value = serde_json::from_slice(&std::fs::read(dir.join(&name)).unwrap()).unwrap();
        replay.paint(&Scene::from_json(&raw));
        let frame = take_top_left(&replay.pm, refp.width(), refp.height());
        let (mut n_round, mut n_corner, mut s_miss, mut s_extra) = (0usize, 0usize, 0u32, 0u32);
        let mut glyphs: Vec<Glyph> = Vec::new();
        for it in raw["items"].as_array().unwrap() {
            if it["k"].as_str() != Some("t") { continue; }
            for g in it["g"].as_array().into_iter().flatten() {
                let v = g.as_array().unwrap();
                glyphs.push([v[1].as_f64().unwrap() as f32, v[2].as_f64().unwrap() as f32,
                             v[3].as_f64().unwrap() as f32, v[4].as_f64().unwrap() as f32]);
            }
        }
        for it in raw["items"].as_array().unwrap() {
            if it["k"].as_str() != Some("b") { continue; }
            let rad: Vec<f32> = it["rad"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
            if rad.iter().all(|v| *v <= 0.0) { continue; }
            let r = &it["r"];
            let (x0, y0) = (r[0].as_f64().unwrap() as f32, r[1].as_f64().unwrap() as f32);
            let (x1, y1) = (x0 + r[2].as_f64().unwrap() as f32, y0 + r[3].as_f64().unwrap() as f32);
            n_round += 1;
            let owner = it["owner"].as_str().unwrap_or("?");
            let tail: String = owner.split('>').last().unwrap_or(owner).chars().take(40).collect();
            for (ci, (right, bottom)) in [(false, false), (true, false), (true, true), (false, true)].iter().enumerate() {
                if rad[ci] <= 0.0 { continue; }
                n_corner += 1;
                let s = score(&frame, &refp, x0, y0, x1, y1, rad[ci], *right, *bottom, &glyphs);
                if s.edge > EDGE_MED { state += 1; continue; }
                s_miss += s.miss;
                s_extra += s.extra;
                if s.miss > 0 || s.extra > 0 {
                    all.push((format!("{stem:<26} {tail}"), s.miss, s.extra, s.worst, s.x, s.y, rad[ci]));
                }
            }
        }
        eprintln!("{stem:<30} {n_round:>6} {n_corner:>6} {s_miss:>7} {s_extra:>7}");
        boxes += n_round; corners += n_corner;
        let _ = frame.save_png(outdir.join(format!("{stem}.png")));
    }
    eprintln!("\n== top 24 by MISSING ink (WebKit draws a corner the painter does not) ==");
    all.sort_by(|a, b| b.1.cmp(&a.1));
    for (n, m, e, w, x, y, r) in all.iter().take(24) {
        eprintln!("miss {m:>3} extra {e:>3} worst {w:>3} at ({x},{y}) r={r} {n}");
    }
    eprintln!("\n== top 24 by EXTRA ink (painter squares a corner / bleeds past a rounded clip) ==");
    all.sort_by(|a, b| b.2.cmp(&a.2));
    for (n, m, e, w, x, y, r) in all.iter().take(24) {
        eprintln!("extra {e:>3} miss {m:>3} worst {w:>3} at ({x},{y}) r={r} {n}");
    }
    let miss: u32 = all.iter().map(|r| r.1).sum();
    let extra: u32 = all.iter().map(|r| r.2).sum();
    eprintln!("\nTOTAL rounded boxes {boxes}, corners {corners} ({state} state-skipped), gross miss {miss}, extra {extra}");
}

// ---- (2) geometry sweep over EVERY committed scene, PNG or not -------------------------------
//
// Each rounded box is painted ALONE on a sentinel background, so its own corner pixels can be
// judged without a reference: the extreme corner of a rounded rect is outside the arc, so with the
// radius honoured it must stay sentinel; a box painted square leaves ink there. This is the check
// that covers the 184 scenes the rig has no WebKit PNG for.
const SENTINEL: &str = "rgb(1, 2, 3)";

fn probe_scene(item: &Value) -> Value {
    serde_json::json!({
        "bodyBg": SENTINEL,
        "viewport": { "w": 1920, "h": 1080, "dpr": 1 },
        "items": [item],
    })
}

fn is_sentinel(pm: &Pixmap, x: u32, y: u32) -> bool {
    let p = px(pm, x, y);
    (p[0] - 1).abs() <= 3 && (p[1] - 2).abs() <= 3 && (p[2] - 3).abs() <= 3
}

/// One probe: paint `item` alone (rounded) and again with every radius forced to 0, then report
/// how much of each corner square the ROUNDING changed.
///
/// The difference is the honest witness: a filled box inks ~78 % of its corner square either way,
/// so ink alone cannot tell a round corner from a square one — but only a rounded corner gives a
/// different picture there. `frac` is the share of the corner square whose pixels moved; a square
/// corner scores 0. Shadows are excluded by the caller (a ring follows the radius on both probes).
fn probe_corners(replay: &mut Replay, item: &Value) -> Vec<f64> {
    let mut flat = item.clone();
    flat["rad"] = serde_json::json!([0.0, 0.0, 0.0, 0.0]);
    replay.paint(&Scene::from_json(&probe_scene(item)));
    let round = take_top_left(&replay.pm, replay.pm.width(), replay.pm.height());
    replay.paint(&Scene::from_json(&probe_scene(&flat)));
    let square = take_top_left(&replay.pm, replay.pm.width(), replay.pm.height());
    let r = &item["r"];
    let (x0, y0) = (r[0].as_f64().unwrap() as f32, r[1].as_f64().unwrap() as f32);
    let (x1, y1) = (x0 + r[2].as_f64().unwrap() as f32, y0 + r[3].as_f64().unwrap() as f32);
    let rad: Vec<f32> = item["rad"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
    let (sx0, sy0, sx1, sy1) = (x0.round() as u32, y0.round() as u32, x1.round() as u32, y1.round() as u32);
    let (cw, ch) = (round.width(), round.height());
    let maxr = ((sx1 - sx0).min(sy1 - sy0) / 2).max(1);
    // the item's own clip: a corner outside it is painted by neither probe, so it proves nothing
    let cl = &item["clip"];
    let (kx0, ky0) = (cl[0].as_f64().unwrap().max(0.0) as u32, cl[1].as_f64().unwrap().max(0.0) as u32);
    let (kx1, ky1) = (cl[2].as_f64().unwrap().max(0.0) as u32, cl[3].as_f64().unwrap().max(0.0) as u32);
    (0..4).map(|c| {
        let n = (rad[c].min(maxr as f32).ceil() as u32).max(1);
        let (cx, cy) = match c { 0 => (sx0, sy0), 1 => (sx1.saturating_sub(n), sy0), 2 => (sx1.saturating_sub(n), sy1.saturating_sub(n)), _ => (sx0, sy1.saturating_sub(n)) };
        let (mut sum, mut tot) = (0u32, 0u32);
        for y in cy.max(ky0)..(cy + n).min(ch).min(ky1) { for x in cx.max(kx0)..(cx + n).min(cw).min(kx1) {
            tot += 1;
            sum += delta(px(&round, x, y), px(&square, x, y)) as u32;
        } }
        // only a corner square wholly inside the item's clip proves anything: a corner the clip
        // cuts leaves rows that both probes fill identically
        if tot < n * n { -1.0 } else { sum as f64 }
    }).collect()
}

#[test]
fn every_rounded_box_paints_its_radius() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only corner audit)");
        return;
    };
    let mut replay = Replay::new(load_faces(&fdir));
    let dir = fix("scenes");
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap()
        .filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".json")).collect();
    names.sort();
    let (mut checked, mut corners, mut bad) = (0usize, 0usize, 0usize);
    let mut per_surface: std::collections::BTreeMap<String, usize> = Default::default();
    let mut report: Vec<String> = Vec::new();
    for name in names {
        let stem = name.trim_end_matches(".json").to_string();
        let surface = stem.split('_').next().unwrap_or("?").to_string();
        let raw: Value = serde_json::from_slice(&std::fs::read(dir.join(&name)).unwrap()).unwrap();
        for it in raw["items"].as_array().unwrap() {
            if it["k"].as_str() != Some("b") { continue; }
            let rad: Vec<f32> = it["rad"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
            if rad.iter().all(|v| *v < 2.0) { continue; }
            // a box with no fill, no painted border and no shadow inks nothing: nothing to judge
            let bg = it["bg"].as_str().unwrap_or("");
            let bw: Vec<f64> = it["bw"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            if bg.ends_with(", 0)") && bw.iter().all(|v| *v == 0.0) && it["sh"].is_null() { continue; }
            // a SPREAD / blurred outer shadow legitimately inks the corner square (its ring follows
            // the radius): those boxes cannot be judged by this probe
            if it["sh"].as_str().is_some_and(|s| !s.is_empty() && !s.contains("inset")) { continue; }
            // an off-canvas box (the space bar runs past the left edge) has corners the canvas
            // never shows: both probes agree there, which proves nothing
            let rr = &it["r"];
            let (bx, by) = (rr[0].as_f64().unwrap(), rr[1].as_f64().unwrap());
            let (bw_, bh_) = (rr[2].as_f64().unwrap(), rr[3].as_f64().unwrap());
            if bx < 0.0 || by < 0.0 || bx + bw_ > 1920.0 || by + bh_ > 1080.0 { continue; }
            checked += 1;
            let ink = probe_corners(&mut replay, it);
            for (c, frac) in ink.iter().enumerate() {
                if rad[c] < 2.0 { continue; }
                corners += 1;
                // a square corner: the radius changes NOTHING here (the two probes are identical)
                if *frac >= 0.0 && *frac < 4.0 {
                    bad += 1;
                    if report.len() < 24 {
                        let tail: String = it["owner"].as_str().unwrap_or("?").split('>').last().unwrap_or("?").chars().take(44).collect();
                        report.push(format!("{stem} {tail} rad={rad:?} corner {c} rounding changes nothing (sum {frac:.0})"));
                    }
                }
            }
            *per_surface.entry(surface.clone()).or_default() += 1;
        }
    }
    for (s, n) in &per_surface { eprintln!("surface {s:<22} rounded boxes {n}"); }
    for l in &report { eprintln!("SQUARE {l}"); }
    eprintln!("geometry sweep: {checked} rounded boxes, {corners} corners probed, {bad} painted square");
    assert_eq!(bad, 0, "{} rounded corner(s) painted square — see SQUARE lines", bad);
}

/// The geometry sweep must be able to FAIL: the same box probed against ITSELF (radius forced to 0
/// on both sides) reports "rounding changes nothing" at every corner, which is exactly the signal a
/// square corner gives. Non-vacuity for [`every_rounded_box_paints_its_radius`].
#[test]
fn the_geometry_sweep_is_not_vacuous() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else { return };
    let mut replay = Replay::new(load_faces(&fdir));
    let raw: Value = serde_json::from_slice(&std::fs::read(fix("scenes/dash_1920x1080.json")).unwrap()).unwrap();
    let rounded = raw["items"].as_array().unwrap().iter()
        .find(|i| i["k"].as_str() == Some("b") && i["rad"].as_array().is_some_and(|a| a[0].as_f64().unwrap() >= 12.0)).unwrap();
    let live = probe_corners(&mut replay, rounded);
    assert!(live.iter().any(|v| *v > 40.0), "a rounded box must move its corners: {live:?}");
    let mut flat = rounded.clone();
    flat["rad"] = serde_json::json!([0.0, 0.0, 0.0, 0.0]);
    // painting a flat box "rounded" and "square" is the same frame: every corner reads 0
    for c in probe_corners(&mut replay, &flat) { assert!(c <= 0.0, "flat box must read as square, got {c}"); }
}

// ---- (3) children overhanging a rounded parent's corner ---------------------------------------
//
// WebKit clips an `overflow:hidden` child to the parent's rounded border box; the painter's clip
// masks are RECTANGLES (`render/cache.rs`), so a child that reaches the parent's corner square is
// clipped square. This test finds the pairs by DOM ancestry in the display list and asks the only
// question that matters for parity: does dropping the child change a pixel in the corner square the
// parent's radius cuts away? A child painted in the parent's own colour does not (the day popup's
// `#pophead`), a child with its own fill does (the map toolbar, the chalkboard head).
fn arc_cut(a: &Value, px: f64, py: f64) -> bool {
    let r: Vec<f64> = a["r"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    let rad: Vec<f64> = a["rad"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    let (x0, y0, x1, y1) = (r[0], r[1], r[0] + r[2], r[1] + r[3]);
    if px < x0 || px > x1 || py < y0 || py > y1 { return false; }
    let m = (r[2].min(r[3]) / 2.0).max(0.0);
    let (tl, tr, br, bl) = (rad[0].min(m), rad[1].min(m), rad[2].min(m), rad[3].min(m));
    if px < x0 + tl && py < y0 + tl { return (px - x0 - tl).powi(2) + (py - y0 - tl).powi(2) > tl * tl; }
    if px > x1 - tr && py < y0 + tr { return (px - x1 + tr).powi(2) + (py - y0 - tr).powi(2) > tr * tr; }
    if px > x1 - br && py > y1 - br { return (px - x1 + br).powi(2) + (py - y1 + br).powi(2) > br * br; }
    if px < x0 + bl && py > y1 - bl { return (px - x0 + bl).powi(2) + (py - y1 + bl).powi(2) > bl * bl; }
    false
}

#[test]
fn children_overhanging_a_rounded_corner() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only corner audit)");
        return;
    };
    let mut replay = Replay::new(load_faces(&fdir));
    let dir = fix("scenes");
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap()
        .filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".json")).collect();
    names.sort();
    let (mut pairs, mut visible, mut px_total) = (0usize, 0usize, 0usize);
    let mut report: Vec<String> = Vec::new();
    for name in names {
        let stem = name.trim_end_matches(".json").to_string();
        let raw: Value = serde_json::from_slice(&std::fs::read(dir.join(&name)).unwrap()).unwrap();
        let items = raw["items"].as_array().unwrap();
        for a in items {
            if a["k"].as_str() != Some("b") { continue; }
            let rad: Vec<f64> = a["rad"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            if rad.iter().cloned().fold(0.0, f64::max) < 5.0 { continue; }
            let (ao, ao_ord) = (a["owner"].as_str().unwrap_or(""), a["o"].as_f64().unwrap_or(0.0));
            let r: Vec<f64> = a["r"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            let probes = [(r[0] + 1.0, r[1] + 1.0), (r[0] + r[2] - 1.0, r[1] + 1.0), (r[0] + r[2] - 1.0, r[1] + r[3] - 1.0), (r[0] + 1.0, r[1] + r[3] - 1.0)];
            for b in items {
                if b["k"].as_str() != Some("b") { continue; }
                let bo = b["owner"].as_str().unwrap_or("");
                if !bo.starts_with(&format!("{ao}>")) || b["o"].as_f64().unwrap_or(0.0) <= ao_ord { continue; }
                if b["rad"].as_array().is_some_and(|v| v.iter().any(|x| x.as_f64().unwrap() > 0.0)) { continue; }
                let br: Vec<f64> = b["r"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
                let covers = |px: f64, py: f64| px >= br[0] && px <= br[0] + br[2] && py >= br[1] && py <= br[1] + br[3];
                if !probes.iter().any(|(px, py)| arc_cut(a, *px, *py) && covers(*px, *py)) { continue; }
                pairs += 1;
                // paint the scene with and without the child and score the corner squares
                replay.paint(&Scene::from_json(&raw));
                let with: Vec<u8> = replay.pm.data().to_vec();
                let mut cut = raw.clone();
                cut["items"] = Value::Array(items.iter().filter(|i| *i != b).cloned().collect());
                replay.paint(&Scene::from_json(&cut));
                let without: Vec<u8> = replay.pm.data().to_vec();
                let n = rad.iter().cloned().fold(0.0, f64::max).min(24.0) as u32;
                let mut ink = 0usize;
                for (px, py) in probes {
                    let (cx, cy) = if px < r[0] + r[2] / 2.0 { (px as u32, py as u32) } else { ((px - n as f64 + 1.0) as u32, py as u32) };
                    let cy = if py < r[1] + r[3] / 2.0 { cy } else { (py - n as f64 + 1.0) as u32 };
                    for y in cy..(cy + n).min(1080) { for x in cx..(cx + n).min(1920) {
                        let i = ((y as usize * 1920) + x as usize) * 4;
                        if delta([with[i] as i32, with[i + 1] as i32, with[i + 2] as i32, 0], [without[i] as i32, without[i + 1] as i32, without[i + 2] as i32, 0]) > 24 { ink += 1; }
                    } }
                }
                if ink > 0 {
                    visible += 1;
                    px_total += ink;
                    let tail = |o: &str| o.split('>').last().unwrap_or(o).chars().take(34).collect::<String>();
                    report.push(format!("{stem:<22} r={} child {} paints {ink}px past {}'s corner", rad.iter().cloned().fold(0.0, f64::max), tail(bo), tail(ao)));
                }
            }
        }
    }
    for l in &report { eprintln!("BLEED {l}"); }
    eprintln!("child/rounded-corner pairs: {pairs}, visibly overhanging the arc: {visible} ({px_total} px)");
    // REPORT, not a gate: these are the states 1.5.26 CLIPS with `overflow:hidden` (every popup's
    // `#pophead`, the fit dock's body, the chalkboard head). The parity fix belongs to the builder
    // that paints them (`scene_build/popup_*.rs` give the head the panel's inner radius), so this
    // sweep exists to keep the list short and to name what a future rounded clip would cover.
}
