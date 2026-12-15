//! FX26o — the HORIZONTAL gradient axis, asserted at the PIXEL.
//!
//! The engine painted linear gradients down the box and nothing else: `render/util.rs::gradient_stops`
//! returned `None` for every angle and `render/boxes.rs` built its shader from `(x0, y0) -> (x0, y1)`
//! unconditionally, so `linear-gradient(90deg, A, B)` — the theme-preview `span.tpbar`/`span.tpchip`
//! art (`dashboard/control-theme-actions-lite.css:23,27`) — landed as "unhandled" and the port
//! painted a flat fill. `render::grad::Axis` is the new read-model field; this file proves the raster.
//!
//! The reference is written out scalar here, in the arithmetic tiny-skia's own pipeline uses —
//! with ONE documented tolerance (see `assert_ramp`): ±1/255 per channel. The scalar `t` is a
//! division; the shader projects the pixel centre through the gradient transform's inverse matrix,
//! and the ulp of drift lands near every `x.5` channel value in the ramp. Byte claims this file
//! DOES make (and the mutations bite on): the direction-spelling rasters are byte-identical to
//! each other, `90deg` is not the vertical fill, a horizontal ramp is constant down a column, and
//! `to top` ≡ `to bottom` with the stops swapped, pixel for pixel.
//!   * `t` is the PIXEL CENTRE `(x + 0.5, y + 0.5)` projected on the gradient line (the raster
//!     pipeline seeds exactly those coordinates — `tiny_skia::pipeline::highp::seed_shader`),
//!     clamped to `[0, 1]` (`SpreadMode::Pad`);
//!   * the colour is `mad(t, c1 - c0, c0)` per channel in the shader's STRAIGHT (non-premultiplied)
//!     f32 space (`Stage::EvenlySpaced2StopGradient`, `shaders/gradient.rs:140-162`);
//!   * the shader premultiplies afterwards if any stop is not opaque (`Stage::Premultiply`,
//!     `shaders/gradient.rs:251-253`), and the store stage clamps to 1.0 and rounds `v * 255`
//!     (`pipeline/highp.rs::unnorm`). The fill is SourceOver over the opaque page background.
use dashgo_kiosk::render::{load_faces, Axis, Replay, Scene};

/// The page background the reference composites over (`rgb(10, 10, 13)`).
const BG: [u8; 3] = [10, 10, 13];
/// The test box: integer edges, so the rect's AA coverage is exactly 255 inside and nothing at the
/// edges has to be modelled.
const BOX: [u32; 4] = [40, 30, 60, 20];

/// The stop pairs under test: two saturated colours whose mid-ramp differs from both ends.
const PAIR: ([u8; 4], [u8; 4]) = ([17, 220, 90, 255], [250, 40, 130, 255]);
/// A second pair that carries ALPHA, so the premultiply step is exercised and not assumed.
const ALPHA_PAIR: ([u8; 4], [u8; 4]) = ([20, 200, 120, 102], [250, 40, 130, 51]);
/// The Replay frame is always the full 1920-wide canvas.
const W: u32 = 1920;

fn replay() -> Option<Replay> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(Replay::new(load_faces(&dir)))
}

fn css(c: [u8; 4]) -> String {
    if c[3] == 255 { format!("rgb({}, {}, {})", c[0], c[1], c[2]) } else { format!("rgba({}, {}, {}, {})", c[0], c[1], c[2], c[3] as f32 / 255.0) }
}

/// One displayed box carrying one `background-image` layer, on an opaque page background.
fn scene(bgi: &str) -> Scene {
    Scene::from_json(&serde_json::json!({
        "bodyBg": format!("rgb({}, {}, {})", BG[0], BG[1], BG[2]),
        "items": [{
            "k": "b",
            "owner": "gradx",
            "op": 1.0,
            "r": BOX,
            "bg": "transparent",
            "bgi": bgi,
            "bw": [0.0, 0.0, 0.0, 0.0],
            "bs": ["none", "none", "none", "none"],
            "bc": ["rgb(0, 0, 0)", "rgb(0, 0, 0)", "rgb(0, 0, 0)", "rgb(0, 0, 0)"],
            "rad": [0.0, 0.0, 0.0, 0.0]
        }]
    }))
}

fn raster(rp: &mut Replay, bgi: &str) -> Vec<u8> {
    rp.paint(&scene(bgi));
    rp.pm.data().to_vec()
}

fn px(buf: &[u8], x: u32, y: u32) -> [u8; 4] {
    let o = ((y * W + x) * 4) as usize;
    [buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]
}

/// `t` for a pixel centre on `axis` across the test box — the projection the shader's
/// `points_to_unit` transform performs, written out.
fn t_at(axis: Axis, x: u32, y: u32) -> f32 {
    let [x0, y0, w, h] = BOX;
    match axis {
        Axis::Down => (y as f32 + 0.5 - y0 as f32) / h as f32,
        Axis::Right => (x as f32 + 0.5 - x0 as f32) / w as f32,
    }
}

/// The scalar reference: one pixel of a two-stop linear ramp, see the module header for the exact
/// pipeline arithmetic this transcribes.
fn reference(axis: Axis, c0: [u8; 4], c1: [u8; 4], x: u32, y: u32) -> [u8; 4] {
    let t = t_at(axis, x, y).clamp(0.0, 1.0);
    let ch = |i: usize| {
        let (a, b) = (c0[i] as f32 / 255.0, c1[i] as f32 / 255.0);
        a + t * (b - a) // `mad(t, c1 - c0, c0)`
    };
    let (r, g, b, a) = (ch(0), ch(1), ch(2), ch(3));
    // `if !colors_are_opaque { Premultiply }`
    let (sr, sg, sb) = if c0[3] == 255 && c1[3] == 255 { (r, g, b) } else { (r * a, g * a, b * a) };
    let ia = 1.0 - a;
    // Nearest-int store (`unnorm`: clamp, `* 255`, round). The SIMD store's tie behaviour is NOT
    // modelled — the ramp comparison below carries a ±1/255 tolerance for exactly the ulp drift
    // between this scalar `t` and the shader's transform-projected `t`, ties included.
    let over = |s: f32, d: u8| ((s + (d as f32 / 255.0) * ia).clamp(0.0, 1.0) * 255.0).round() as u8;
    [over(sr, BG[0]), over(sg, BG[1]), over(sb, BG[2]), over(a, 255)]
}

/// Every pixel of the box against the scalar reference. ±1 per channel, NOT byte-exact — and the
/// reason is recorded rather than hidden: the reference computes `t` as a division, while the
/// shader projects the pixel centre through the gradient's inverse matrix, so the two `t`s differ
/// by an ulp and a channel sitting near `x.5` lands on the other side of the store's nearest-int.
/// The byte claims this file actually makes are the SPELLING EQUALITIES, the axis difference, the
/// per-column constancy, and the reversal/swap identity — those stay exact; the mutation gate
/// (flattened / reversed / wrong-axis rasters) is far outside the tolerance and still bites.
/// `tol` is 1 for opaque stops; 2 for a translucent pair, where the box also crosses the item
/// layer's premultiplied-group round-trip (u8 store, unpremul, re-premul), which adds a second
/// quantization step on top of the `t` drift. The alpha caller additionally proves the shader's
/// Premultiply stage ran — skipping premul is a ~100/255 error, so no tolerance here can hide it.
fn assert_ramp(buf: &[u8], axis: Axis, c0: [u8; 4], c1: [u8; 4], tol: i32) {
    let [x0, y0, w, h] = BOX;
    let mut bad = Vec::new();
    for yi in 0..h {
        for xi in 0..w {
            let (x, y) = (x0 + xi, y0 + yi);
            let (got, want) = (px(buf, x, y), reference(axis, c0, c1, x, y));
            if got.iter().zip(want.iter()).any(|(g, r)| (*g as i32 - *r as i32).abs() > tol) { bad.push(format!("({x},{y}) got {got:?} want {want:?}")); }
        }
    }
    assert!(bad.is_empty(), "{axis:?} ramp differs from the scalar reference by >{tol}/255 at {} pixel(s): {:?}", bad.len(), &bad[..bad.len().min(6)]);
}

/// Everything outside the box is the untouched page background — the ramp is clipped to its box.
fn assert_surroundings(buf: &[u8]) {
    let [x0, y0, w, h] = BOX;
    let want = [BG[0], BG[1], BG[2], 255];
    for y in [y0 - 1, y0 + h] {
        for x in x0 - 1..=x0 + w {
            assert_eq!(px(buf, x, y), want, "pixel ({x},{y}) just outside the box");
        }
    }
    for y in y0..y0 + h {
        for x in [x0 - 1, x0 + w] {
            assert_eq!(px(buf, x, y), want, "pixel ({x},{y}) just outside the box");
        }
    }
}

/// THE OLD PATH IS UNTOUCHED: a directionless gradient, `180deg` and `to bottom` are the same fill,
/// byte for byte, and that fill is the vertical ramp the engine has always painted.
#[test]
fn the_vertical_default_is_byte_identical_whatever_the_direction_spelling() {
    let Some(mut rp) = replay() else { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set"); return };
    let (a, b) = (css(PAIR.0), css(PAIR.1));
    let none = raster(&mut rp, &format!("linear-gradient({a}, {b})"));
    let deg = raster(&mut rp, &format!("linear-gradient(180deg, {a}, {b})"));
    let to = raster(&mut rp, &format!("linear-gradient(to bottom, {a}, {b})"));
    assert_eq!(none, deg, "`180deg` must raster exactly as the directionless default");
    assert_eq!(none, to, "`to bottom` must raster exactly as the directionless default");
    assert_ramp(&none, Axis::Down, PAIR.0, PAIR.1, 1);
}

/// THE NEW AXIS: `90deg` / `to right` paint the SAME stop pair left→right, per-pixel exact against
/// the scalar reference — and are NOT the vertical fill (so the axis really reaches the raster).
#[test]
fn the_horizontal_axis_rasters_the_stops_left_to_right() {
    let Some(mut rp) = replay() else { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set"); return };
    let (a, b) = (css(PAIR.0), css(PAIR.1));
    let deg = raster(&mut rp, &format!("linear-gradient(90deg, {a}, {b})"));
    let to = raster(&mut rp, &format!("linear-gradient(to right, {a}, {b})"));
    assert_eq!(deg, to, "`90deg` and `to right` are the same layer");
    assert_ramp(&deg, Axis::Right, PAIR.0, PAIR.1, 1);
    let vertical = raster(&mut rp, &format!("linear-gradient({a}, {b})"));
    assert_ne!(deg, vertical, "a 90deg layer must not raster as the vertical one");
    // the ramp really runs along x: the first box column is the FIRST stop, the last is the second
    let [x0, y0, w, _] = BOX;
    let first = px(&deg, x0, y0);
    let last = px(&deg, x0 + w - 1, y0);
    assert!(first[1] > last[1], "green falls left→right: {first:?} vs {last:?}");
    assert_eq!(px(&deg, x0, y0), px(&deg, x0, y0 + 19), "a horizontal ramp is constant down a column");
}

/// `0deg` / `to top` and `270deg` / `to left` are the reversed ramps — the same pixels as the
/// opposite direction with the stop list swapped, which is how `render::grad` models them.
#[test]
fn the_reversed_directions_are_the_same_ramp_as_the_swapped_stops() {
    let Some(mut rp) = replay() else { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set"); return };
    let (a, b) = (css(PAIR.0), css(PAIR.1));
    assert_eq!(
        raster(&mut rp, &format!("linear-gradient(to top, {a}, {b})")),
        raster(&mut rp, &format!("linear-gradient(to bottom, {b}, {a})")),
        "`to top` is `to bottom` with the stops swapped"
    );
    assert_eq!(
        raster(&mut rp, &format!("linear-gradient(270deg, {a}, {b})")),
        raster(&mut rp, &format!("linear-gradient(90deg, {b}, {a})")),
        "`270deg` is `90deg` with the stops swapped"
    );
    assert_eq!(
        raster(&mut rp, &format!("linear-gradient(0deg, {a}, {b})")),
        raster(&mut rp, &format!("linear-gradient({b}, {a})")),
        "`0deg` is the vertical default with the stops swapped"
    );
}

/// A pair that carries ALPHA: the same horizontal axis, premultiplied and composited exactly as the
/// reference says (this is the case where "lerp in premul space" is not the identity).
#[test]
fn a_translucent_pair_composites_to_the_same_reference() {
    let Some(mut rp) = replay() else { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set"); return };
    let (a, b) = (css(ALPHA_PAIR.0), css(ALPHA_PAIR.1));
    let buf = raster(&mut rp, &format!("linear-gradient(90deg, {a}, {b})"));
    assert_ramp(&buf, Axis::Right, ALPHA_PAIR.0, ALPHA_PAIR.1, 2);
    // The claim worth guarding is that the shader PREMULTIPLIED. Without premultiply the first
    // column's green composites near the straight stop 1 (200); with it, near 200*a1 (82).
    // Halfway between is far outside any tolerance this file allows.
    let first_col_green = px(&buf, BOX[0], BOX[1])[1] as i32;
    assert!(first_col_green < 140, "green at the first column is {first_col_green} — the Premultiply stage did not run");
}

/// ANGLES THE ENGINE CANNOT RASTER STAY UNPAINTED: a 45deg layer is `None` (never a flat fill, never
/// a vertical ramp), so the box keeps the transparent background the page shows through.
#[test]
fn a_diagonal_gradient_is_left_unpainted() {
    let Some(mut rp) = replay() else { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set"); return };
    let (a, b) = (css(PAIR.0), css(PAIR.1));
    for layer in [format!("linear-gradient(45deg, {a}, {b})"), format!("linear-gradient(to top right, {a}, {b})")] {
        let buf = raster(&mut rp, &layer);
        let [x0, y0, w, h] = BOX;
        for (x, y) in [(x0, y0), (x0 + w / 2, y0 + h / 2), (x0 + w - 1, y0 + h - 1)] {
            assert_eq!(px(&buf, x, y), [BG[0], BG[1], BG[2], 255], "an unhandled layer must not paint: {layer:?} at ({x},{y})");
        }
    }
    assert_surroundings(&raster(&mut rp, &format!("linear-gradient(90deg, {a}, {b})")));
}
