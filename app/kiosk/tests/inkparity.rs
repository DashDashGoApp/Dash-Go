#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
// T2d paint-parity evidence harness: the synthetic-bold advance (`Replay.bold_adv`) and the ligature
// attribution of painted pen positions (`Replay.lig_fix`) measured against WebKit's OWN pixels.
//
// The unsanitized captures (never committed) live on the rig: DASHGO_KIOSK_SCENES must name the
// directory of raw `<scene>.json` display lists, each with a sibling `<scene>.png` — the
// WebKitGTK 2.52.6 frame of the same state, 1920×1080. Without the env var the test skips.
// The raw strings are the real household's: this harness prints NUMBERS ONLY — never text, never
// rendered crops, never per-item identities beyond the scene name.
//
// Why `reflow_tol = INFINITY` is "reflow disabled (pure shaped advances, no snap)": build_run
// always rebuilds sub-pixel pen positions from shaped advances (kerning on, like WebKit); the
// snap-back (|pen − recorded x| > reflow_tol ⇒ pen := recorded x) is what masks advance-model
// errors. With an infinite tolerance nothing snaps and the painted positions are the advance model
// alone — the only model that survives into T3 layout, where there are no recorded boxes.
// `snap` variants (tol 0.6) are the R0b behaviour, reported for reference.
//
// Metrics vs the WebKit PNG:
//   full   MAD/255 over every RGB channel of the frame; %px = frames pixels with max-channel |d| > 30
//   txtMAD MAD/255 restricted to the union of the text items' recorded glyph boxes (text-only crop)
//   inkR   mean over text items of (our ink ÷ WebKit ink) inside the item's recorded boxes, where
//          ink = mean |luminance − crop median luminance| over the crop (median = local background;
//          text sits on flat cards). The T2 gate: within ±10 % of 1.0 (mean ink per text crop).
use std::path::{Path, PathBuf};

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::visual::metrics::{Crop, Rgba, crop_mad, crop_mad_masked};
use serde_json::Value;
use tiny_skia::Pixmap;

const W: usize = 1920;
const H: usize = 1080;

fn scenes_dir() -> Option<PathBuf> { std::env::var("DASHGO_KIOSK_SCENES").ok().map(PathBuf::from).filter(|p| p.is_dir()) }
fn fonts() -> String { std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory") }
fn json_file(p: &Path) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap() }

/// One painted frame under a variant, plus its metrics against `ref` (the WebKit PNG).
struct Row { mad: f64, over30: f64, txt_mad: f64, ink_r: f64, ink_crops: usize, ink_skip: usize }

/// Text crops: per text item, the union of its recorded glyph boxes, clamped to the frame.
fn text_rects(dl: &Value) -> Vec<[usize; 4]> {
    let mut out = vec![];
    for it in dl["items"].as_array().into_iter().flatten() {
        if it["k"].as_str() != Some("t") { continue; }
        let Some(gs) = it["g"].as_array() else { continue };
        let (mut u, mut clip) = ([f32::MAX; 4], [0.0f32, 0.0, W as f32, H as f32]);
        if let Some(c) = it["clip"].as_array().filter(|c| c.len() == 4) {
            let v: Vec<f32> = c.iter().map(|n| n.as_f64().unwrap_or(0.0) as f32).collect();
            clip = [v[0], v[1], v[2], v[3]];
        }
        for b in gs {
            let a = match b.as_array() { Some(a) if a.len() >= 5 => a, _ => continue };
            let (x, y, w, h) = (a[1].as_f64().unwrap_or(0.0) as f32, a[2].as_f64().unwrap_or(0.0) as f32,
                                a[3].as_f64().unwrap_or(0.0) as f32, a[4].as_f64().unwrap_or(0.0) as f32);
            // +2 px pad: a fake-bold outline and AA can spill a pixel past the recorded box
            let (x0, y0, x1, y1) = ((x - 2.0).max(clip[0]), (y - 2.0).max(clip[1]), (x + w + 2.0).min(clip[2]), (y + h + 2.0).min(clip[3]));
            if x1 <= x0 || y1 <= y0 { continue; }
            u = [u[0].min(x0), u[1].min(y0), u[2].max(x1), u[3].max(y1)];
        }
        if u[0] > u[2] { continue; }
        let r = [u[0].max(0.0) as usize, u[1].max(0.0) as usize, u[2].min(W as f32) as usize, u[3].min(H as f32) as usize];
        if r[2] > r[0] && r[3] > r[1] { out.push(r); }
    }
    out
}

fn lum(pm: &Pixmap, i: usize) -> f32 { let d = pm.data(); 0.299 * d[i] as f32 + 0.587 * d[i + 1] as f32 + 0.114 * d[i + 2] as f32 }

/// mean |luminance − median luminance| over the crop = ink coverage (median = flat card background)
fn ink(pm: &Pixmap, r: &[usize; 4]) -> f64 {
    let area = (r[2] - r[0]) * (r[3] - r[1]);
    if area == 0 { return 0.0; }
    let stride = (area / 4096).max(1);
    let mut s: Vec<f32> = Vec::with_capacity(area / stride + 1);
    for y in r[1]..r[3] { for x in (r[0]..r[2]).step_by(stride.max(1)) { s.push(lum(pm, (y * W + x) * 4)); } }
    if s.is_empty() { return 0.0; }
    s.sort_by(|a, b| a.total_cmp(b));
    let med = s[s.len() / 2];
    let mut sum = 0.0f64;
    for y in r[1]..r[3] { for x in r[0]..r[2] { sum += (lum(pm, (y * W + x) * 4) - med).abs() as f64; } }
    sum / area as f64
}

fn measure(pm: &Pixmap, rf: &Pixmap, mask: &Vec<bool>, rects: &[[usize; 4]]) -> Row {
    // MAD + %>30 now come from the crate's shared core (src/visual/metrics.rs), the verbatim move
    // of the two loops this function used to carry; `ink` below is T2d-only.
    let (a, b) = (Rgba::from_pixmap(pm), Rgba::from_pixmap(rf));
    let frame = Crop::new(0, 0, W as u32, H as u32);
    let (full, txt) = (crop_mad(a, b, frame), crop_mad_masked(a, b, frame, mask));
    let (mut ratio_sum, mut got, mut skip) = (0.0f64, 0usize, 0usize);
    for r in rects {
        let (iw, ir) = (ink(rf, r), ink(pm, r));
        if iw < 0.35 { skip += 1; continue; } // no visible WebKit ink: the ratio is undefined
        ratio_sum += ir / iw; got += 1;
    }
    Row { mad: full.mad, over30: full.over30_pct,
          txt_mad: txt.mad,
          ink_r: if got > 0 { ratio_sum / got as f64 } else { 1.0 }, ink_crops: got, ink_skip: skip }
}

fn run_variant(r: &mut Replay, sc: &Scene, bold1: bool, lig_fix: bool, snap: bool) -> Pixmap {
    r.bold_adv = if bold1 { 1.0 } else { 0.0 };
    r.lig_fix = lig_fix;
    r.reflow = true;
    r.reflow_tol = if snap { 0.6 } else { f32::INFINITY };
    r.paint(sc);
    r.pm.clone()
}

#[test]
fn webkit_pixel_parity_bold_advance_and_ligature() {
    let Some(dir) = scenes_dir() else { eprintln!("SKIP: DASHGO_KIOSK_SCENES is not set (raw captures are never committed)"); return };
    let mut scenes: Vec<PathBuf> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("json")).collect();
    scenes.sort();
    assert!(!scenes.is_empty(), "no .json scenes in {}", dir.display());
    let fdir = fonts();
    let faces = load_faces(&fdir);
    let mut replay = Replay::new(faces);
    // variant order: (bold_adv, lig_fix, snap) — snap variants are the R0b reference
    const VARS: [(bool, bool, bool); 8] = [
        (true, false, false), (false, false, false), (true, true, false), (false, true, false),
        (true, false, true), (false, false, true), (true, true, true), (false, true, true)];
    const TAG: [&str; 8] = ["bold1 ligcur snapOFF", "bold0 ligcur snapOFF", "bold1 ligfix snapOFF", "bold0 ligfix snapOFF",
                            "bold1 ligcur snapON ", "bold0 ligcur snapON ", "bold1 ligfix snapON ", "bold0 ligfix snapON "];
    eprintln!("scene       variant               MAD/255   %px>30  txtMAD   inkR  crops(skip)");
    let mut chosen_gate: Vec<(String, bool, f64)> = vec![];
    for jf in &scenes {
        let name = jf.file_stem().unwrap().to_string_lossy().to_string();
        let png = jf.with_extension("png");
        if !png.exists() { eprintln!("{name}: no WebKit PNG, skipped"); continue; }
        let dl = json_file(jf);
        let rf = Pixmap::load_png(&png).unwrap_or_else(|e| panic!("{name}: cannot read {}: {e}", png.display()));
        assert_eq!((rf.width() as usize, rf.height() as usize), (W, H), "{name}: WebKit PNG is not {W}x{H}");
        let rects = text_rects(&dl);
        let mut mask = vec![false; W * H];
        for rc in &rects { for y in rc[1]..rc[3] { for x in rc[0]..rc[2] { mask[y * W + x] = true; } } }
        let sc = Scene::from_json(&dl);
        for (vi, &(b1, lf, snap)) in VARS.iter().enumerate() {
            let pm = run_variant(&mut replay, &sc, b1, lf, snap);
            let m = measure(&pm, &rf, &mask, &rects);
            eprintln!("{name:<11} {:<21} {:7.3} {:7.2} {:6.3} {:6.4} {}({})", TAG[vi], m.mad, m.over30, m.txt_mad, m.ink_r, m.ink_crops, m.ink_skip);
            if vi == 3 { chosen_gate.push((name.clone(), (m.ink_r - 1.0).abs() <= 0.10, m.ink_r)); } // bold0 ligfix snapOFF = chosen default
        }
    }
    // T2 ink gate (plan): mean ink per text crop within ±10 % of WebKit — per scene on the chosen
    // no-snap variant (bold_adv = 0, ligature split). Failures are printed, then asserted.
    let mut fails = vec![];
    for (name, ok, r) in &chosen_gate {
        eprintln!("INKGATE {:<12} bold0/ligfix/no-snap inkR = {r:.4}  {}", name, if *ok { "PASS" } else { "FAIL (gate ±0.10)" });
        if !*ok { fails.push((name.clone(), *r)); }
    }
    assert!(fails.is_empty(), "T2 ink gate (±10 %) failed on: {fails:?}");
}
