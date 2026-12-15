//! FX71 (Q67) — the insetting shadow's BLUR RADIUS.
//!
//! Before this chunk an `inset` box-shadow ignored its third length: `render/boxes.rs` filled
//! `padding box − inset rect` as a hard ring whatever the blur said. CSS paints that ring as a
//! Gaussian of `sigma = blur / 2`, exactly like an outer shadow, then clips it to the padding box
//! (respecting the border radius). These gates pin the four properties that makes testable without
//! a reference raster:
//!
//! 1. `blur: 0` is still the OLD path, byte for byte (compared against a copy of the old painter
//!    written with tiny-skia directly, kept here as [`ring_reference`]);
//! 2. a blurred ring's alpha falls monotonically from the padding-box edge to the centre, and its
//!    50 % point sits ON the inset edge (the padding box shrunk by the spread, offset by x/y) to
//!    within a pixel — the blur is centred on the shape's edge, not smeared inward;
//! 3. x = y = 0 is symmetric about both axes;
//! 4. an offset MOVES the ring by the offset (thick on the offset side, thin on the other);
//! 5. a rounded box clips the blur to its radius: the corner outside the arc keeps the page.
//!
//! Every scene is synthetic (a white page and one box); nothing here reads a capture.
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use serde_json::json;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};

const W: u32 = 1920;
const H: u32 = 1080;

fn fonts() -> String { std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory") }

/// A white page holding exactly one box: no background, no border, one inset shadow. `r` is
/// `[x, y, w, h]` and is integral, so the renderer's pixel snap is a no-op for the reference.
fn scene(r: [f32; 4], rad: [f32; 4], sh: &str) -> Scene {
    Scene::from_json(&json!({
        "bodyBg": "rgb(255,255,255)",
        "items": [{
            "k": "b", "r": r, "rad": rad, "op": 1, "bg": "rgba(0, 0, 0, 0)",
            "bw": [0, 0, 0, 0], "bs": ["none", "none", "none", "none"],
            "bc": ["rgb(0, 0, 0)", "rgb(0, 0, 0)", "rgb(0, 0, 0)", "rgb(0, 0, 0)"],
            "sh": sh
        }]
    }))
}

fn paint(sc: &Scene) -> Replay {
    let mut r = Replay::new(load_faces(&fonts()));
    r.paint(sc);
    r
}

/// CSS `rgba(r, g, b, a)` for a shadow the test also builds by hand.
fn css(c: [f32; 4]) -> String { format!("rgba({}, {}, {}, {})", c[0], c[1], c[2], c[3]) }

/// The CSS shadow with a blur length `blur` and spread `sp`.
fn shadow(c: [f32; 4], dx: f32, dy: f32, blur: f32, sp: f32) -> String {
    format!("{} {dx}px {dy}px {blur}px {sp}px inset", css(c))
}

/// A rounded rect exactly as the renderer builds one (`render/util.rs::rrect`).
fn rrect(x0: f32, y0: f32, x1: f32, y1: f32, r: [f32; 4]) -> Option<tiny_skia::Path> {
    let m = ((x1 - x0).min(y1 - y0) / 2.0).max(0.0);
    let [tl, tr, br, bl] = r.map(|v| v.min(m).max(0.0));
    let k = 0.552_284_7;
    let mut pb = PathBuilder::new();
    pb.move_to(x0 + tl, y0);
    pb.line_to(x1 - tr, y0);
    if tr > 0.0 { pb.cubic_to(x1 - tr + tr * k, y0, x1, y0 + tr - tr * k, x1, y0 + tr); }
    pb.line_to(x1, y1 - br);
    if br > 0.0 { pb.cubic_to(x1, y1 - br + br * k, x1 - br + br * k, y1, x1 - br, y1); }
    pb.line_to(x0 + bl, y1);
    if bl > 0.0 { pb.cubic_to(x0 + bl - bl * k, y1, x0, y1 - bl + bl * k, x0, y1 - bl); }
    pb.line_to(x0, y0 + tl);
    if tl > 0.0 { pb.cubic_to(x0, y0 + tl - tl * k, x0 + tl - tl * k, y0, x0 + tl, y0); }
    pb.close();
    pb.finish()
}

/// The PRE-FX71 painter, verbatim in miniature: white page, then `padding box − inset rect` as one
/// even-odd path (`boxes.rs::ring_fill` + `bx`). This is the byte reference gate 1 compares to.
fn ring_reference(r: [f32; 4], rad: [f32; 4], c: [f32; 4], g: [f32; 4]) -> Vec<u8> {
    let mut pm = Pixmap::new(W, H).unwrap();
    pm.fill(Color::from_rgba8(255, 255, 255, 255));
    let (x0, y0) = (r[0].round(), r[1].round());
    let (x1, y1) = ((r[0] + r[2]).round(), (r[1] + r[3]).round());
    let sp = g[3];
    let inner = [x0 + sp + g[0], y0 + sp + g[1], x1 - sp + g[0], y1 - sp + g[1]];
    let irad = rad.map(|v| (v - sp).max(0.0));
    let (Some(o), Some(i)) = (rrect(x0, y0, x1, y1, rad), rrect(inner[0], inner[1], inner[2], inner[3], irad)) else { panic!("degenerate reference ring") };
    let mut pb = PathBuilder::new();
    pb.push_path(&o);
    pb.push_path(&i);
    let p = pb.finish().unwrap();
    let mut paint = Paint::default();
    paint.set_color_rgba8(c[0] as u8, c[1] as u8, c[2] as u8, (c[3] * 255.0).round() as u8);
    paint.anti_alias = true;
    pm.fill_path(&p, &paint, FillRule::EvenOdd, Transform::identity(), None);
    pm.data().to_vec()
}

/// Alpha of the shadow at `(x, y)`: the frame is a BLACK shadow over a white page, so the pixel is
/// `255 * (1 - a)`.
fn alpha(r: &Replay, x: u32, y: u32) -> f32 {
    1.0 - r.pm.data()[((y * W + x) * 4) as usize] as f32 / 255.0
}

fn greys(r: &Replay, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * W + x) * 4) as usize;
    [r.pm.data()[i], r.pm.data()[i + 1], r.pm.data()[i + 2]]
}

// ---- gate 1 ------------------------------------------------------------------------------------

/// `blur: 0` (all 174 committed scenes) must still be the hard ring: the same path, the same AA,
/// the same bytes — asserted against an independent copy of the old painter.
#[test]
fn blur_zero_keeps_the_hard_ring_byte_for_byte() {
    let c = [0.0, 0.0, 0.0, 0.6];
    let cases: [([f32; 4], [f32; 4], [f32; 4]); 4] = [
        // a square inset border, spread only
        ([600.0, 300.0, 400.0, 300.0], [0.0; 4], [0.0, 0.0, 0.0, 12.0]),
        // a rounded panel, spread only
        ([600.0, 300.0, 400.0, 300.0], [18.0; 4], [0.0, 0.0, 0.0, 8.0]),
        // offset without spread: a one-sided inner highlight
        ([600.0, 300.0, 400.0, 300.0], [10.0, 4.0, 10.0, 4.0], [0.0, 3.0, 0.0, 0.0]),
        // offset AND spread, square
        ([600.0, 300.0, 400.0, 300.0], [0.0; 4], [-4.0, 6.0, 0.0, 10.0]),
    ];
    let faces = load_faces(&fonts());
    for (r, rad, g) in cases {
        let sc = scene(r, rad, &shadow(c, g[0], g[1], 0.0, g[3]));
        let mut rep = Replay::new(faces.clone());
        rep.paint(&sc);
        let want = ring_reference(r, rad, c, g);
        let got = rep.pm.data();
        let bad = gone(want, got);
        assert!(bad.is_none(), "blur 0 moved pixels for r={r:?} rad={rad:?} g={g:?}: first at {:?}", bad);
    }
}

/// First byte that differs, with its pixel and its two values.
fn gone(want: Vec<u8>, got: &[u8]) -> Option<(u32, u32, [u8; 4], [u8; 4])> {
    want.iter().zip(got).position(|(a, b)| a != b).map(|i| {
        let p = (i / 4) as u32;
        (p % W, p / W, want[p as usize * 4..p as usize * 4 + 4].try_into().unwrap(), got[p as usize * 4..p as usize * 4 + 4].try_into().unwrap())
    })
}

// ---- gate 2 ------------------------------------------------------------------------------------

/// The blurred ring's crossing of `level`, interpolated between the two samples that straddle it.
fn crossing(v: &[(u32, f32)], level: f32) -> f32 {
    for w in v.windows(2) {
        let ((ya, aa), (_, ab)) = (w[0], w[1]);
        if aa >= level && ab < level {
            return ya as f32 + (aa - level) / (aa - ab);
        }
    }
    f32::NAN
}

/// Width of the 10 %..90 % transition. A HARD ring is a 1 px AA step (≈ 1); a Gaussian of
/// `sigma = blur/2` spreads it over `2.563 * sigma` (the exact normal quantile gap), which is what
/// makes this the gate that a blur-ignoring painter cannot pass.
fn span(v: &[(u32, f32)]) -> f32 { (crossing(v, 0.1) - crossing(v, 0.9)).abs() }

/// The span a Gaussian of `sigma` puts between its 10 % and 90 % points.
fn want_span(sigma: f32) -> f32 { 2.563 * sigma }

#[test]
fn a_blurred_ring_falls_monotonically_through_its_inset_edge() {
    let r = [600.0, 300.0, 400.0, 300.0];
    let (sp, blur) = (40.0, 12.0);
    let c = [0.0, 0.0, 0.0, 1.0];
    let mut rep = Replay::new(load_faces(&fonts()));
    rep.paint(&scene(r, [0.0; 4], &shadow(c, 0.0, 0.0, blur, sp)));
    let col: Vec<(u32, f32)> = (302..500).map(|y| (y, alpha(&rep, 800, y))).collect();
    // solid at the padding-box edge, clear at the centre
    assert!(col[0].1 > 0.95, "the shadow is not solid at the padding-box edge: {}", col[0].1);
    assert!(alpha(&rep, 800, 450) < 0.02, "the shadow reaches the centre: {}", alpha(&rep, 800, 450));
    for w in col.windows(2) {
        assert!(w[1].1 <= w[0].1 + 1.0 / 255.0, "not monotonic at y={}: {} -> {}", w[1].0, w[0].1, w[1].1);
    }
    let drop = col[0].1 - col[col.len() - 1].1;
    assert!(drop > 0.9, "the ring did not fade: {drop}");
    // the Gaussian is CENTRED on the inset edge (300 + spread), 1 px tolerance
    let edge = 300.0 + sp;
    let y50 = crossing(&col, 0.5);
    assert!((y50 - edge).abs() <= 1.0, "50 % point at {y50}, inset edge at {edge}");
    // ... and it is a Gaussian of blur/2, not a hard edge shifted into the box
    let (s, want) = (span(&col), want_span(blur / 2.0));
    assert!((s - want).abs() <= 0.3 * want, "10/90 transition is {s} px, a sigma={} Gaussian wants {want}", blur / 2.0);
    // the ring at blur 0 is the SAME geometry with no transition: the blur really did the work
    let hard = paint(&scene(r, [0.0; 4], &shadow(c, 0.0, 0.0, 0.0, sp)));
    let hcol: Vec<(u32, f32)> = (302..500).map(|y| (y, alpha(&hard, 800, y))).collect();
    assert!(span(&hcol) < 2.0, "the blur-0 ring already has a soft edge: {}", span(&hcol));
    assert_ne!(rep.pm.data(), hard.pm.data(), "blur changed nothing on this scene");
}

// ---- gate 3 ------------------------------------------------------------------------------------

#[test]
fn a_blurred_ring_is_symmetric_without_an_offset() {
    let r = [600.0, 300.0, 400.0, 300.0];
    let rep = paint(&scene(r, [20.0; 4], &shadow([0.0, 0.0, 0.0, 1.0], 0.0, 0.0, 12.0, 24.0)));
    // non-vacuity: there IS a blurred transition to be symmetric about
    let top: Vec<(u32, f32)> = (302..500).map(|y| (y, alpha(&rep, 800, y))).collect();
    assert!((span(&top) - want_span(6.0)).abs() <= 0.3 * want_span(6.0), "top edge transition is {} px", span(&top));
    for k in 4..70u32 {
        let (t, b) = (alpha(&rep, 800, 300 + k), alpha(&rep, 800, 599 - k));
        let (l, rr) = (alpha(&rep, 600 + k, 450), alpha(&rep, 999 - k, 450));
        assert!((t - b).abs() <= 1.0 / 255.0, "vertical asymmetry at k={k}: {t} vs {b}");
        assert!((l - rr).abs() <= 1.0 / 255.0, "horizontal asymmetry at k={k}: {l} vs {rr}");
    }
}

// ---- gate 4 ------------------------------------------------------------------------------------

#[test]
fn an_offset_moves_the_blurred_ring() {
    let r = [600.0, 300.0, 400.0, 300.0];
    let (sp, dy) = (40.0, 20.0);
    let c = [0.0, 0.0, 0.0, 1.0];
    // both edges, at the same box, with and without the offset
    let edges = |rep: &Replay| {
        let top: Vec<(u32, f32)> = (302..500).map(|y| (y, alpha(rep, 800, y))).collect();
        let bot: Vec<(u32, f32)> = (400..598).rev().map(|y| (y, alpha(rep, 800, y))).collect();
        // both edges are blurred by the same Gaussian (a hard ring would span ~1 px)
        for v in [&top, &bot] { assert!((span(v) - want_span(6.0)).abs() <= 0.3 * want_span(6.0), "edge transition is {} px", span(v)); }
        (crossing(&top, 0.5), crossing(&bot, 0.5))
    };
    let (t0, b0) = edges(&paint(&scene(r, [0.0; 4], &shadow(c, 0.0, 0.0, 12.0, sp))));
    assert!((t0 - (300.0 + sp)).abs() <= 1.0, "un-offset top 50 % point at {t0}, want {}", 300.0 + sp);
    assert!((b0 - (600.0 - sp)).abs() <= 1.0, "un-offset bottom 50 % point at {b0}, want {}", 600.0 - sp);
    // the inset rect moves DOWN by `dy`: the ring thickens at the top, thins at the bottom
    let (t1, b1) = edges(&paint(&scene(r, [0.0; 4], &shadow(c, 0.0, dy, 12.0, sp))));
    assert!((t1 - (t0 + dy)).abs() <= 1.0, "top edge did not follow the offset: {t0} -> {t1}, want {}", t0 + dy);
    assert!((b1 - (b0 + dy)).abs() <= 1.0, "bottom edge did not follow the offset: {b0} -> {b1}, want {}", b0 + dy);
}

// ---- gate 5 ------------------------------------------------------------------------------------

#[test]
fn a_rounded_box_clips_the_blur_to_its_radius() {
    let r = [600.0, 300.0, 400.0, 300.0];
    let rep = paint(&scene(r, [60.0; 4], &shadow([0.0, 0.0, 0.0, 1.0], 0.0, 0.0, 12.0, 40.0)));
    let page = [255u8, 255, 255];
    // outside the corner arc (arc centre (660,360), r=60) the page is untouched ...
    for (x, y) in [(603u32, 303u32), (610, 305), (604, 320), (630, 301)] {
        let d = (((x as f32 + 0.5) - 660.0).powi(2) + ((y as f32 + 0.5) - 360.0).powi(2)).sqrt();
        assert!(d > 62.0, "sample ({x},{y}) is not outside the arc ({d})");
        assert_eq!(greys(&rep, x, y), page, "the blur escaped the corner radius at ({x}, {y})");
    }
    // ... while the flat edge beside the corner carries it, and the arc's inner side does too
    assert!(alpha(&rep, 800, 303) > 0.9, "no shadow on the flat top edge: {}", alpha(&rep, 800, 303));
    let d = (((612.0f32 + 0.5) - 660.0).powi(2) + ((352.0f32 + 0.5) - 360.0).powi(2)).sqrt();
    assert!(d < 56.0, "sample is not inside the arc ({d})");
    assert!(alpha(&rep, 612, 352) > 0.85, "the shadow does not follow the arc: {}", alpha(&rep, 612, 352));
    // the flat edge's own transition is a Gaussian of blur/2, i.e. the arc above is clipping a BLUR
    let edge: Vec<(u32, f32)> = (302..500).map(|y| (y, alpha(&rep, 800, y))).collect();
    assert!((span(&edge) - want_span(6.0)).abs() <= 0.3 * want_span(6.0), "top edge transition is {} px", span(&edge));
    // nothing is painted outside the padding box at all
    for (x, y) in [(599u32, 450u32), (1000, 450), (800, 299), (800, 600)] {
        assert_eq!(greys(&rep, x, y), page, "the blur bled outside the padding box at ({x}, {y})");
    }
}
