#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F3f-launcher — the native APP LAUNCHER overlay gated against the committed WebKit captures.
//!
//! R0 = `fixtures/visual/scenes/launcher_<WxH>.json` (WebKitGTK 2.52.6 display list: the whole
//! dashboard WITH the launcher open). R1 = the same capture with its launcher-layer items removed
//! and `scene_build::build_launcher_overlay`'s items composited in their place
//! (`LauncherBuild::compose_over`) — so every scored pixel under the overlay is painted by Rust
//! while the dashboard behind it stays WebKit's, which is exactly the surface this chunk owns.
//!
//! Gate (both viewports):
//! * STRUCTURE — every captured launcher box that paints a rect (scrim, panel, close, 9 tiles) has
//!   a built item with the same owner key, all four edges within 1px; the test prints
//!   matched/total and the worst edge delta.
//! * PAINT — per-region mean-abs-diff over the launcher's OWN rects (panel + the nine tiles),
//!   pinned to the values measured on this build (a regression fails, closing a gap re-pins).
//! * MUTATION — the same matcher run on a geometry with the grid origin shifted, and again with the
//!   tile pitch changed, must FAIL. That is the non-vacuity proof: the gate reads the built rects,
//!   not a constant, so a geometry regression cannot pass.
use std::collections::HashMap;
use std::path::PathBuf;

use dashgo_kiosk::layout::launcher::layout_launcher;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{build_launcher_geom, build_launcher_overlay, LauncherBuild};
use dashgo_kiosk::visual::metrics::{crop_mad, Crop, Rgba};
use serde_json::Value;
use tiny_skia::Pixmap;

/// Per-region MAD (255ths) measured with this build: (viewport, panel, worst tile). A layer that
/// moves the overlay's paint must re-pin these. The residual is TEXT raster, not geometry: every
/// box is integer-exact, and the ink difference is the shared text-baseline/hinting gap the
/// dashboard gate also carries (the compact tier is worse because the same label text is packed
/// into smaller tiles: 17.4/12.8 px runs hit WebKit's synthetic-bold and sub-pixel pen differently
/// than the 18/13 px base tier). One compact tile ("Short household notes and reminders.") also
/// wraps 0.8 % earlier in WebKit than in our measure, so its second detail line — clipped to 8 px
/// by the tile in the capture — is painted one line shorter here.
const REC: [(&str, f64, f64); 2] = [("1920x1080", 1.074, 2.201), ("1024x600", 3.835, 6.499)];

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

fn take_top_left(pm: &Pixmap, w: u32, h: u32) -> Pixmap {
    let (sw, dw) = (pm.width() as usize, w as usize);
    let mut out = Pixmap::new(w, h).expect("sub pixmap");
    for y in 0..h as usize {
        let (a, b) = (y * sw * 4, y * dw * 4);
        out.data_mut()[b..b + dw * 4].copy_from_slice(&pm.data()[a..a + dw * 4]);
    }
    out
}

fn arr4(v: &Value) -> Option<[f64; 4]> {
    let a = v.as_array()?;
    if a.len() != 4 { return None; }
    Some([a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?, a[3].as_f64()?])
}

/// A captured launcher BOX that paints a rect: a non-transparent background or any live border.
/// (`#applauncher`'s head/grid/status containers are transparent and carry no box — the C1 layout
/// gate owns them.)
fn cap_boxes(cap: &Value) -> Vec<(String, [f64; 4])> {
    let mut out = Vec::new();
    for it in cap["items"].as_array().into_iter().flatten() {
        if it["k"].as_str() != Some("b") { continue; }
        let Some(o) = it["owner"].as_str() else { continue };
        if !o.contains("#applauncher") { continue; }
        let Some(r) = arr4(&it["r"]) else { continue };
        let bg = it["bg"].as_str().unwrap_or("").to_string();
        let opaque = !(bg.is_empty() || bg == "transparent" || bg.replace(' ', "") == "rgba(0,0,0,0)");
        let bordered = it["bw"].as_array().into_iter().flatten().any(|w| w.as_f64().unwrap_or(0.0) > 0.0);
        if opaque || bordered { out.push((o.to_string(), r)); }
    }
    out
}

fn edges(r: [f64; 4]) -> [f64; 4] { [r[0], r[1], r[0] + r[2], r[1] + r[3]] }

/// The structural gate core: match captured boxes to built boxes BY OWNER, compare the four edges.
/// Returns (matched, total, worst edge delta in px).
fn match_boxes(cap: &[(String, [f64; 4])], built: &[(String, [f64; 4])]) -> (usize, usize, f64) {
    let map: HashMap<&str, [f64; 4]> = built.iter().map(|(o, r)| (o.as_str(), *r)).collect();
    let (mut matched, mut worst) = (0usize, 0.0f64);
    for (o, c) in cap {
        let Some(b) = map.get(o.as_str()) else { continue };
        let (ce, be) = (edges(*c), edges(*b));
        let worst_edge = (0..4).map(|i| (ce[i] - be[i]).abs()).fold(0.0, f64::max);
        worst = worst.max(worst_edge);
        if worst_edge <= 1.0 { matched += 1; }
    }
    (matched, cap.len(), worst)
}

fn layout_fixture(vw: u32, vh: u32, profile: &str, fdir: &str) -> (LauncherBuild, Value) {
    let payload = json(&fix("payload/launcher.json"));
    let mut rp = Replay::new(load_faces(fdir));
    let build = build_launcher_overlay(&payload, (vw as f64, vh as f64), profile, &mut rp);
    // OT5-3: the 1920x1080 witness is the BALANCED twin (`launcher_1920x1080_base`); 1024x600 was
    // captured balanced, so its shipped file is the base frame.
    let stem = if vw == 1920 { format!("launcher_{vw}x{vh}_base") } else { format!("launcher_{vw}x{vh}") };
    let cap = json(&fix(&format!("scenes/{stem}.json")));
    (build, cap)
}

#[test]
fn built_launcher_matches_the_capture_at_both_viewports() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    for (vw, vh, profile) in [(1920u32, 1080u32, "balanced"), (1024, 600, "balanced")] {
        let (build, cap_dl) = layout_fixture(vw, vh, profile, &fdir);
        assert_eq!(build.apps, 9, "{vw}x{vh}: the registry paints nine tiles");
        assert_eq!(build.boxes, 12, "{vw}x{vh}: scrim + panel + close + 9 tiles");
        assert_eq!(build.icons, 9, "{vw}x{vh}: one icon per tile");
        // Runs: head runs + 9 tile titles + every wrapped label line. The counts are pinned so a
        // dropped run (or a phantom wrap) fails here, not silently in the pixels: the base tier
        // wraps tile 4's title and six detail blocks; the compact tier wraps two detail blocks
        // (WebKit wraps a third by 0.8 %, see REC).
        assert_eq!(build.runs, if vw == 1920 { 28 } else { 22 }, "{vw}x{vh}: painted text runs");

        // STRUCTURE: every captured painted box, same owner, all four edges within 1px.
        let cap = cap_boxes(&cap_dl);
        assert_eq!(cap.len(), 12, "{vw}x{vh}: the capture paints 12 launcher boxes");
        let (matched, total, worst) = match_boxes(&cap, &build.box_rects());
        eprintln!("{vw}x{vh} structure: {matched}/{total} boxes within 1px, worst edge delta {worst:.3}px ({} runs, {} icons)", build.runs, build.icons);
        assert_eq!(matched, total, "{vw}x{vh}: {matched}/{total} launcher boxes matched (worst {worst:.3}px)");
        assert!(worst <= 1.0, "{vw}x{vh}: worst edge delta {worst:.3}px > 1px");

        // PAINT: dashboard = the capture minus its launcher layer, plus the built overlay.
        let cap_scene = Scene::from_json(&cap_dl);
        let composed = build.compose_over(&cap_scene);
        let mut r0 = Replay::new(load_faces(&fdir));
        r0.paint(&cap_scene);
        let w0 = take_top_left(&r0.pm, vw, vh);
        let mut r1 = Replay::new(load_faces(&fdir));
        r1.paint(&composed);
        let w1 = take_top_left(&r1.pm, vw, vh);
        if let Ok(dir) = std::env::var("SAVE") {
            let _ = w0.save_png(format!("{dir}/launcher_{vw}_r0.png"));
            let _ = w1.save_png(format!("{dir}/launcher_{vw}_r1.png"));
        }
        let (a, b) = (Rgba::from_pixmap(&w0), Rgba::from_pixmap(&w1));

        // The launcher's OWN rects: the panel and each tile (the scrim is a full-screen wash whose
        // MAD is dominated by the unchanged dashboard behind it, so it is not a surface region).
        let mut regions: Vec<(&str, Crop)> = Vec::new();
        let mut tiles: Vec<Crop> = Vec::new();
        for (o, r) in &cap {
            let crop = Crop::new(r[0].max(0.0) as u32, r[1].max(0.0) as u32, r[2].ceil() as u32, r[3].ceil() as u32);
            if o.ends_with("section.app-launcher-panel[0]") { regions.push(("panel", crop)); }
            if o.contains("button.app-launcher-tile[") { tiles.push(crop); }
        }
        assert_eq!(tiles.len(), 9, "{vw}x{vh}: nine tile regions");
        let rec = REC.iter().find(|(v, _, _)| *v == format!("{vw}x{vh}")).expect("recorded row");
        let panel_mad = crop_mad(a, b, regions[0].1).mad;
        let tile_mads: Vec<f64> = tiles.iter().map(|c| crop_mad(a, b, *c).mad).collect();
        let worst_tile = tile_mads.iter().copied().fold(0.0, f64::max);
        let mean_tile: f64 = tile_mads.iter().sum::<f64>() / tile_mads.len() as f64;
        eprintln!(
            "{vw}x{vh} paint: panel MAD {panel_mad:.3}, tiles mean {mean_tile:.3} worst {worst_tile:.3} -> {:?}",
            tile_mads.iter().map(|m| (m * 1000.0).round() / 1000.0).collect::<Vec<_>>()
        );
        assert!(panel_mad <= rec.1 + 0.01, "{vw}x{vh}: panel MAD {panel_mad:.3} regressed past {:.3}", rec.1);
        assert!(worst_tile <= rec.2 + 0.01, "{vw}x{vh}: worst tile MAD {worst_tile:.3} regressed past {:.3}", rec.2);
    }
}

/// Non-vacuity: the SAME matcher must reject a geometry whose grid origin or tile pitch is wrong.
/// The paint pass is driven through `build_launcher_geom`, so this proves the gate scores the built
/// rects rather than a table of expected numbers.
#[test]
fn a_wrong_grid_origin_or_pitch_fails_the_gate() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    for (vw, vh, profile) in [(1920u32, 1080u32, "balanced"), (1024, 600, "balanced")] {
        let (clean, cap_dl) = layout_fixture(vw, vh, profile, &fdir);
        let cap = cap_boxes(&cap_dl);
        let (m, t, w) = match_boxes(&cap, &clean.box_rects());
        assert_eq!(m, t, "{vw}x{vh}: the unmutated build must pass before a mutation can prove anything ({w:.3}px)");

        let payload = json(&fix("payload/launcher.json"));
        let base = layout_launcher(vw as i64, vh as i64);

        // (a) grid origin: every tile 2px right and down (the C1 grid rect never moves the panel).
        let mut origin = base;
        for t in origin.tiles.iter_mut() { t.x += 128; t.y += 128; }
        let mut rp = Replay::new(load_faces(&fdir));
        let apps = dashgo_kiosk::scene_build::apps_from_payload(&payload);
        let shifted = build_launcher_geom(&origin, (vw as f64, vh as f64), &apps, profile, &mut rp);
        let (m, t, w) = match_boxes(&cap, &shifted.box_rects());
        eprintln!("{vw}x{vh} mutation grid-origin: {m}/{t} matched, worst {w:.3}px");
        assert!(m < t || w > 1.0, "{vw}x{vh}: a 2px grid-origin shift must fail the gate");

        // (b) tile pitch: 2px more between columns (the first column stays put).
        let mut pitch = base;
        for (i, t) in pitch.tiles.iter_mut().enumerate() { t.x += 128 * (i % 3) as i64; }
        let mut rp = Replay::new(load_faces(&fdir));
        let stretched = build_launcher_geom(&pitch, (vw as f64, vh as f64), &apps, profile, &mut rp);
        let (m, t, w) = match_boxes(&cap, &stretched.box_rects());
        eprintln!("{vw}x{vh} mutation tile-pitch: {m}/{t} matched, worst {w:.3}px");
        assert!(m < t || w > 1.0, "{vw}x{vh}: a 2px tile-pitch change must fail the gate");
    }
}
