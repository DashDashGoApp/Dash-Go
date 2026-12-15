#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX18 — `bindTripleTap` binds the ELEMENT (`#wxnow`, the lane, `#stale`, the moon), so three presses
//! on three DIFFERENT children of it (the big temperature, the icon, a UV pill …) are one triple
//! (v1.5.26 boot.js:79-81). The router used to bind the exact LEAF key a press hit, so a triple
//! spread over the panel's children never fired — the owner's "triple tap on the now weather is
//! missing" on the device. Uses the committed 1920x1080 dashboard capture (real owner keys).
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture};
use dashgo_kiosk::kiosk::actions_gesture::bind_key;
use dashgo_kiosk::kiosk::regions;
use dashgo_kiosk::render::Scene;
use serde_json::Value;
use std::path::PathBuf;

fn scene() -> Scene {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/scenes/dash_1920x1080.json");
    let raw: Value = serde_json::from_slice(&std::fs::read(p).expect("capture")).expect("json");
    Scene::from_json(&raw)
}

fn today() -> Date {
    Date { y: 2026, m: 11, d: 19 }
}

/// Up to `n` press points inside `mark`'s element whose HIT leaf keys all differ.
fn distinct_points(sc: &Scene, mark: &str, n: usize) -> Vec<(f64, f64, String)> {
    let mut out: Vec<(f64, f64, String)> = Vec::new();
    for it in sc.items.iter() {
        let Some(owner) = it.owner.as_deref() else { continue };
        if !owner.contains(mark) {
            continue;
        }
        let b = it.bbox;
        let (x, y) = (((b[0] + b[2]) / 2.0) as f64, ((b[1] + b[3]) / 2.0) as f64);
        let Some(hit) = regions::hit(sc, x, y) else { continue };
        if !hit.contains(mark) || out.iter().any(|(_, _, k)| *k == hit) {
            continue;
        }
        out.push((x, y, hit));
        if out.len() == n {
            break;
        }
    }
    out
}

fn press(r: &mut actions::TapRouter, sc: &Scene, x: f64, y: f64, t: u64, touch: bool) -> Vec<(String, TapGesture)> {
    let mut got = Vec::new();
    if touch {
        got.extend(r.feed(&InputEvent::TouchBegin { id: 7, x, y, t_ms: t }, sc, &[]));
        got.extend(r.feed(&InputEvent::TouchEnd { id: 7, x, y, t_ms: t + 60 }, sc, &[]));
    } else {
        got.extend(r.feed(&InputEvent::PointerDown { button: 1, x, y, t_ms: t }, sc, &[]));
        got.extend(r.feed(&InputEvent::PointerUp { button: 1, x, y, t_ms: t + 60 }, sc, &[]));
    }
    got
}

fn triple(sc: &Scene, pts: &[(f64, f64, String)], step: u64, touch: bool) -> Vec<(String, TapGesture)> {
    let mut r = actions::TapRouter::new();
    let mut got = Vec::new();
    for (i, (x, y, _)) in pts.iter().enumerate() {
        got.extend(press(&mut r, sc, *x, *y, 1000 + i as u64 * step, touch));
    }
    got
}

#[test]
fn a_triple_spread_over_wxnow_children_opens_the_radar() {
    let sc = scene();
    let pts = distinct_points(&sc, "div#wxnow", 3);
    assert_eq!(pts.len(), 3, "the capture paints three distinct leaves inside #wxnow: {pts:?}");
    for touch in [true, false] {
        let got = triple(&sc, &pts, 150, touch);
        let fired: Vec<_> = got.iter().filter(|(_, g)| *g == TapGesture::TripleTap).collect();
        assert_eq!(fired.len(), 1, "touch={touch}: one triple over {:?}, got {got:?}", pts.iter().map(|p| &p.2).collect::<Vec<_>>());
        assert_eq!(actions::resolve(&sc, today(), &fired[0].0, TapGesture::TripleTap), Some(Action::Radar));
        // Spaced past the 650 ms gap: never a triple.
        let slow = triple(&sc, &pts, 800, touch);
        assert!(slow.iter().all(|(_, g)| *g != TapGesture::TripleTap), "touch={touch}: spaced taps fired {slow:?}");
    }
}

#[test]
fn the_lane_triple_clusters_on_the_lane_not_the_leaf() {
    let sc = scene();
    let lane = "section.has-app-launcher#compliment";
    let pts: Vec<_> = distinct_points(&sc, lane, 12)
        .into_iter()
        .filter(|(_, _, k)| !k.contains("#cblaunch") && !k.contains("cb-launch") && !k.contains("div#sun") && !k.contains("#stale"))
        .take(3)
        .collect();
    if pts.len() < 3 {
        eprintln!("SKIP: the capture's lane has fewer than three distinct leaves: {pts:?}");
        return;
    }
    let got = triple(&sc, &pts, 200, true);
    let fired: Vec<_> = got.iter().filter(|(_, g)| *g == TapGesture::TripleTap).collect();
    assert_eq!(fired.len(), 1, "one lane triple over {:?}, got {got:?}", pts.iter().map(|p| &p.2).collect::<Vec<_>>());
    assert_eq!(actions::resolve(&sc, today(), &fired[0].0, TapGesture::TripleTap), Some(Action::MessageOptions));
}

#[test]
fn bind_key_cuts_at_the_bound_element_and_leaves_single_taps_alone() {
    let wx = "html[0]>body[0]>div#app[4]>div#sidebar[0]>section#weather[1]>div#wxnow[0]";
    assert_eq!(bind_key(&format!("{wx}>div.meta[2]>span.wxpills[2]>span.pill.uv-low[0]~t0")), wx);
    assert_eq!(bind_key(&format!("{wx}>div.big[0]~t0")), wx);
    assert_eq!(bind_key(&format!("{wx}~t1")), wx);
    let snap = "html[0]>body[0]>section#calwrap[0]>button.show#snapback[0]";
    assert_eq!(bind_key(snap), snap, "a single-tap surface keeps its leaf key");
}
