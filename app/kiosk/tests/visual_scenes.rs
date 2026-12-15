#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
// T3 visual gate, V3 acceptance (c): every committed display list (fixtures/visual/scenes/*.json,
// the owner-keyed synthetic scene dumps) must parse with `Scene::from_json` and paint with `Replay`.
// For each manifest crop we also report the PAINT ANCHOR: MAD between the Replay render of the
// captured scene and the WebKit `get_snapshot` PNG of the same state, over the crop rect. This is
// REPORT ONLY (the T5 paint lane owns the anchor cap); the parse/paint assertions are the gate.
// Rig-only like inkparity: needs DASHGO_KIOSK_FONTS and the rig-local PNGs (manifest "png" paths);
// without the fonts the whole test skips, without a given PNG that anchor line prints SKIP.
use std::path::{Path, PathBuf};

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::visual::metrics::{Crop, Rgba, crop_mad};
use serde_json::Value;
use tiny_skia::Pixmap;

fn manifest() -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/manifest.json");
    serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}
fn scene_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}

/// Copy the top-left w×h of a (1920×1080) Replay frame into its own pixmap (viewports < 1920).
fn take_top_left(pm: &Pixmap, w: u32, h: u32) -> Pixmap {
    let (sw, dw) = (pm.width() as usize, w as usize);
    let mut out = Pixmap::new(w, h).expect("sub pixmap");
    for y in 0..h as usize {
        let (a, b) = (y * sw * 4, y * dw * 4);
        out.data_mut()[b..b + dw * 4].copy_from_slice(&pm.data()[a..a + dw * 4]);
    }
    out
}

#[test]
fn committed_scenes_parse_paint_and_anchor() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only visual scene gate)");
        return;
    };
    let man = manifest();
    let crops = man["crops"].as_array().expect("manifest crops");
    assert_eq!(crops.len(), 14, "six crops x two viewports + launcher/osk split");
    let faces = load_faces(&fdir);
    let mut replay = Replay::new(faces);
    let mut painted = 0usize;
    eprintln!("crop                     viewport    items  paint-anchor MAD/255");
    for e in crops {
        let sp = scene_path(e["scene"].as_str().unwrap());
        let dl: Value = serde_json::from_slice(&std::fs::read(&sp).unwrap_or_else(|x| panic!("{}: {x}", sp.display())))
            .unwrap_or_else(|x| panic!("{}: {x}", sp.display()));
        let scene = Scene::from_json(&dl); // (c) parse acceptance
        assert!(!scene.items.is_empty(), "{}: empty scene", sp.display());
        replay.paint(&scene); // (c) paint acceptance — a panic here fails the gate
        painted += 1;
        let (vw, vh) = (e["viewport"]["w"].as_u64().unwrap() as u32, e["viewport"]["h"].as_u64().unwrap() as u32);
        let r = e["cropRect"].as_array().unwrap();
        let (x, y, cw, ch) = (r[0].as_u64().unwrap() as u32, r[1].as_u64().unwrap() as u32, r[2].as_u64().unwrap() as u32, r[3].as_u64().unwrap() as u32);
        let rel = e["pngCommitted"].as_str().unwrap();
        let png = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel);
        let Some(ref_) = Pixmap::load_png(&png).ok() else {
            eprintln!("{:<24} {:>5}x{:<4} {:>6}  SKIP (PNG not on rig)", e["crop"].as_str().unwrap(), vw, vh, scene.items.len());
            continue;
        };
        assert_eq!((ref_.width(), ref_.height()), (vw, vh), "{}: PNG size != viewport", png.display());
        let frame = take_top_left(&replay.pm, vw, vh);
        let mad = crop_mad(Rgba::from_pixmap(&frame), Rgba::from_pixmap(&ref_), Crop::new(x, y, cw, ch)).mad;
        eprintln!("{:<24} {:>5}x{:<4} {:>6}  {mad:.3}", e["crop"].as_str().unwrap(), vw, vh, scene.items.len(), mad = mad);
    }
    assert_eq!(painted, crops.len(), "every committed scene must parse and paint");
}
