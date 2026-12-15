#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F17 capture gate — the native CHALKBOARD surface against the REAL 1.5.26 app in WebKitGTK 2.52.6
//! (`fixtures/visual/scenes/chalk_1920x1080.json` + `chalk_1024x600.json`, unit `chalk`).
//!
//! Two joins, per unit:
//! 1. **Boxes.** Every painted box below `#chalkboard[17]>` by its canonical element key: the root,
//!    `.cb-panel`, `.cb-head`, the `#cbboardstate` pill and its `<i>`, the six `.cb-btn` tools, the six
//!    `.cb-color` swatches, undo/redo/close, `#cbboard`, `.cb-foot`, the `.cb-board-pick` pill and its
//!    two choices, `Clear temp`/`Clear all`. Bar: every edge <= 1 px. `chalkProbe` (the capture's own
//!    head/tools/colors/board/foot rects) is asserted as a non-vacuity landmark.
//! 2. **Text.** Every run below the same marker: `sd` (the string) plus its FIRST glyph box, x and
//!    glyph-top within 1.5 px — the bar the rest of the app gates use.
//!
//! Then the INK: the capture's `svg#cbsvg` carries the committed payload's stroke as a `<polyline>`
//! in BOARD coordinates; the native build must emit the same polyline set, and every sampled
//! centre-line point of the capture's stroke must lie within 1 px of the native stroke. The unit's
//! clock had already expired the payload's temporary stroke (every band group is empty in the
//! capture), so the gate pins `now` one ms past the payload's last `expiresAt` — the fade rule
//! itself is gated in `apps::chalk`'s unit tests.
//!
//! Mutations (proven in `chalk_layout::tests` + here): a 4 px viewport change moves the right-aligned
//! chrome off the capture's boxes; shifting the ink by 2 px breaks the 1 px centre-line bar.
use std::collections::BTreeMap;

use dashgo_kiosk::kiosk::apps::chalk::Chalk;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::chalk::build;
use serde_json::Value;

fn rp() -> Replay {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else { panic!("DASHGO_KIOSK_FONTS required") };
    Replay::new(load_faces(&dir))
}

fn payload() -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/payload/chalk.json");
    serde_json::from_slice(&std::fs::read(p).expect("chalk payload")).expect("json")
}

fn scene(size: &str) -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("fixtures/visual/scenes/chalk_{size}.json"));
    serde_json::from_slice(&std::fs::read(p).expect("chalk scene")).expect("json")
}

/// The owner tail below `#chalkboard[17]>` (the root itself maps to `""`).
fn key_of(owner: &str) -> Option<String> {
    const MARK: &str = "#chalkboard[17]";
    let i = owner.find(MARK)?;
    let rest = &owner[i + MARK.len()..];
    Some(rest.strip_prefix('>').unwrap_or("").to_string())
}

fn cap_boxes(c: &Value) -> BTreeMap<String, [f64; 4]> {
    let mut out = BTreeMap::new();
    for it in c["items"].as_array().expect("items") {
        if it.get("k").and_then(Value::as_str) != Some("b") { continue }
        let Some(o) = it.get("owner").and_then(Value::as_str) else { continue };
        let (Some(k), Some(r)) = (key_of(o), it.get("r").and_then(Value::as_array)) else { continue };
        out.insert(k, [r[0].as_f64().unwrap(), r[1].as_f64().unwrap(), r[2].as_f64().unwrap(), r[3].as_f64().unwrap()]);
    }
    out
}

fn cap_texts(c: &Value) -> BTreeMap<String, (String, f64, f64)> {
    let mut out = BTreeMap::new();
    for it in c["items"].as_array().expect("items") {
        if it.get("k").and_then(Value::as_str) != Some("t") { continue }
        let (Some(o), Some(s)) = (it.get("owner").and_then(Value::as_str), it.get("s").and_then(Value::as_str)) else { continue };
        let Some(k) = key_of(o) else { continue };
        let Some(g0) = it.get("g").and_then(Value::as_array).and_then(|g| g.first()).and_then(Value::as_array) else { continue };
        out.insert(k, (s.to_string(), g0[1].as_f64().unwrap(), g0[2].as_f64().unwrap()));
    }
    out
}

/// The pinned clock: one ms past the payload's last expiry (see the module doc).
fn now_ms(payload: &Value) -> i64 {
    payload["strokes"].as_array().map(|a| a.iter().filter_map(|s| s["expiresAt"].as_i64()).max().unwrap_or(0)).unwrap_or(0) + 1
}

fn native(payload: &Value, vp: (f64, f64), profile: &str, rp: &mut Replay) -> dashgo_kiosk::scene_build::chalk::ChalkBody {
    let lite = profile == "lite";
    let c = Chalk::open(Some(payload), [0.0, 0.0, vp.0, vp.1], lite, now_ms(payload));
    build(&c, vp.0, vp.1, profile, rp)
}

#[test]
fn chalk_surface_boxes_and_text_join_the_webkit_capture() {
    for (vp, profile, size) in [((1920.0, 1080.0), "lite", "1920x1080"), ((1024.0, 600.0), "balanced", "1024x600")] {
        join_boxes(vp, profile, size);
    }
}

fn join_boxes(vp: (f64, f64), profile: &str, size: &str) {
    let mut rp = rp();
    let payload = payload();
    let cap = scene(size);
    let b = native(&payload, vp, profile, &mut rp);

    // Non-vacuity: the capture's own probe is the landmark set.
    let probe = &cap["chalkProbe"];
    let head = &probe["head"].as_array().unwrap();
    assert!((b.geom.head[3] - head[3].as_f64().unwrap()).abs() <= 1.0, "{size}: head height {:?} vs probe {head:?}", b.geom.head);
    let tools = &probe["tools"].as_array().unwrap();
    assert!((b.geom.tools[0] - tools[0].as_f64().unwrap()).abs() <= 1.0, "{size}: tools x {:?} vs probe {tools:?}", b.geom.tools);
    let foot = &probe["foot"].as_array().unwrap();
    assert!((b.geom.foot[1] - foot[1].as_f64().unwrap()).abs() <= 1.0, "{size}: foot y {:?} vs probe {foot:?}", b.geom.foot);

    let want = cap_boxes(&cap);
    assert!(want.len() >= 20, "{size}: capture carries the chalk boxes ({})", want.len());
    let mut got: BTreeMap<String, [f64; 4]> = BTreeMap::new();
    for it in &b.items {
        let (Some(o), Some((r, ..))) = (it.owner.clone(), it.box_geom()) else { continue };
        if let Some(k) = key_of(&o) { got.insert(k, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64]); }
    }
    let mut checked = 0;
    for (k, w) in &want {
        let g = got.get(k).unwrap_or_else(|| panic!("{size}: native paints no box for {k:?}; have {:?}", got.keys().collect::<Vec<_>>()));
        for i in 0..4 {
            assert!((g[i] - w[i]).abs() <= 1.0, "{size}: box {k:?} edge {i}: native {} vs capture {} ({g:?} vs {w:?})", g[i], w[i]);
        }
        checked += 1;
    }
    // Text: string + first glyph box (<= 1.5 px on x and glyph top).
    let tw = cap_texts(&cap);
    assert!(tw.len() >= 12, "{size}: capture carries the chalk runs ({})", tw.len());
    let mut tg: BTreeMap<String, (String, f64, f64)> = BTreeMap::new();
    for it in &b.items {
        let (Some(o), Some((g, s))) = (it.owner.clone(), it.text_geom()) else { continue };
        if let Some(k) = key_of(&o) { tg.insert(k, (s, g[0] as f64, g[1] as f64)); }
    }
    let mut runs = 0;
    for (k, (s, x, y)) in &tw {
        let (gs, gx, gy) = tg.get(k).unwrap_or_else(|| panic!("{size}: no native run for {k:?}; have {:?}", tg.keys().collect::<Vec<_>>()));
        assert_eq!(gs, s, "{size}: run {k:?} text");
        assert!((gx - x).abs() <= 1.5, "{size}: run {k:?} pen x {gx} vs {x}");
        assert!((gy - y).abs() <= 1.5, "{size}: run {k:?} glyph top {gy} vs {y}");
        runs += 1;
    }
    println!("chalk_capture {size}: {checked} boxes + {runs} runs joined");
}

/// The capture's `svg#cbsvg` markup: every `<polyline points="…">` in paint order.
fn polylines(svg: &str) -> Vec<Vec<[f64; 2]>> {
    let mut out = Vec::new();
    for chunk in svg.split("<polyline ").skip(1) {
        let Some(p) = chunk.find("points=\"") else { continue };
        let rest = &chunk[p + 8..];
        let Some(end) = rest.find('"') else { continue };
        let pts: Vec<[f64; 2]> = rest[..end].split(' ').filter_map(|p| {
            let (x, y) = p.split_once(',')?;
            Some([x.parse::<f64>().ok()?, y.parse::<f64>().ok()?])
        }).collect();
        if !pts.is_empty() { out.push(pts) }
    }
    out
}

fn cap_svg(c: &Value) -> String {
    for it in c["items"].as_array().expect("items") {
        let Some(o) = it.get("owner").and_then(Value::as_str) else { continue };
        if o.contains("#cbsvg[0]") {
            return it.get("svg").and_then(Value::as_str).unwrap_or_default().to_string();
        }
    }
    String::new()
}

/// Distance from `p` to the segment `a-b`.
fn dist_seg(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
    let (wx, wy) = (p[0] - a[0], p[1] - a[1]);
    let c = vx * vx + vy * vy;
    let mut t = if c != 0.0 { (wx * vx + wy * vy) / c } else { 0.0 };
    t = t.clamp(0.0, 1.0);
    ((p[0] - (a[0] + t * vx)).powi(2) + (p[1] - (a[1] + t * vy)).powi(2)).sqrt()
}

/// Sampled centre-line deviation of `want` from `got` (max over points and segments).
fn ink_deviation(want: &[[f64; 2]], got: &[[f64; 2]]) -> f64 {
    let mut worst: f64 = 0.0;
    for p in want {
        let mut best = f64::INFINITY;
        for i in 0..got.len() {
            let d = if i == 0 { ((p[0] - got[0][0]).powi(2) + (p[1] - got[0][1]).powi(2)).sqrt() } else { dist_seg(*p, got[i - 1], got[i]) };
            best = best.min(d);
        }
        worst = worst.max(best);
    }
    worst
}

#[test]
fn chalk_ink_centre_line_matches_the_capture_within_one_px() {
    let mut rp = rp();
    let payload = payload();
    for (vp, profile, size) in [((1920.0, 1080.0), "lite", "1920x1080"), ((1024.0, 600.0), "balanced", "1024x600")] {
        let cap = scene(size);
        let want = polylines(&cap_svg(&cap));
        assert_eq!(want.len(), 1, "{size}: the unit paints the committed persistent stroke only");
        let b = native(&payload, vp, profile, &mut rp);
        let svg = b.items.iter().find_map(|it| it.svg_src().filter(|s| s.contains("id=\"cbsvg\"")).map(|s| s.to_string())).expect("native svg");
        assert!(svg.contains(&format!("viewBox=\"0 0 {:.0} {:.0}\"", b.board[2], b.board[3])), "{size}: board-local viewBox");
        let got = polylines(&svg);
        assert_eq!(got.len(), 1, "{size}: one committed stroke (the temporary one is expired at the pin)");
        let dev = ink_deviation(&want[0], &got[0]);
        assert!(dev <= 1.0, "{size}: centre-line deviation {dev:.3} px");
        // Mutation: 2 px of drift must break the 1 px bar.
        let moved: Vec<[f64; 2]> = got[0].iter().map(|p| [p[0] + 2.0, p[1]]).collect();
        assert!(ink_deviation(&want[0], &moved) > 1.0, "{size}: the 1 px bar is sensitive");
        println!("chalk_ink {size}: {} points, max deviation {dev:.3} px", want[0].len());
    }
}
