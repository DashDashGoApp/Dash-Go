// Exact fast compositing (render/fast.rs) vs tiny-skia's own pipelines on the real fixtures: every full frame and
// every partial repaint must be byte-identical with `exact_fast` on and off (the oracle pins the result per arch;
// this pins the equivalence on whatever arch runs it, including ones without committed digests).
use std::path::PathBuf;

use dashgo_kiosk::render::{diff_damage, load_faces, Replay, Scene};
use serde_json::Value;

fn fonts() -> String { std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory") }
fn root() -> PathBuf { PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or(env!("CARGO_MANIFEST_DIR").into())) }
fn load(s: &str) -> Value { serde_json::from_slice(&std::fs::read(root().join("fixtures").join(format!("{s}.json"))).unwrap()).unwrap() }

fn replay(fdir: &str, fast: bool) -> Replay { let mut r = Replay::new(load_faces(fdir)); r.exact_fast = fast; r }

#[test]
fn full_frames_match_reference_pipeline() {
    let fdir = fonts();
    for s in ["main", "menu", "osk", "day"] {
        let sc = Scene::from_json(&load(s));
        let (mut a, mut b) = (replay(&fdir, true), replay(&fdir, false));
        a.paint(&sc);
        b.paint(&sc);
        let diff = a.pm.data().iter().zip(b.pm.data()).filter(|(x, y)| x != y).count();
        assert_eq!(diff, 0, "{s}: fast compositing differs from tiny-skia in {diff} bytes");
    }
}

#[test]
fn overlay_updates_match_reference_pipeline() {
    let fdir = fonts();
    let main = load("main");
    for s in ["menu", "osk", "day"] {
        // main + the scene's overlay layer, opened and closed through update()
        let mut open = main.clone();
        let top: Vec<Value> = load(s)["items"].as_array().unwrap().iter()
            .filter(|it| it["zp"].as_array().and_then(|a| a.first()).and_then(|v| v.as_i64()).unwrap_or(0) >= 95).cloned().collect();
        open["items"].as_array_mut().unwrap().extend(top);
        let (m, o) = (Scene::from_json(&main), Scene::from_json(&open));
        let (mut a, mut b) = (replay(&fdir, true), replay(&fdir, false));
        a.paint(&m);
        b.paint(&m);
        for (x, y) in [(&m, &o), (&o, &m)] {
            a.update(x, y);
            b.update(x, y);
            assert!(a.pm.data() == b.pm.data(), "{s}: overlay update differs between fast and reference compositing");
        }
        // a partial repaint across the overlay (region edges clip paths: exercises the clipped-coverage path)
        let rects = diff_damage(&m, &o);
        a.repaint(&o, &rects);
        b.repaint(&o, &rects);
        assert!(a.pm.data() == b.pm.data(), "{s}: partial repaint differs between fast and reference compositing");
    }
}
