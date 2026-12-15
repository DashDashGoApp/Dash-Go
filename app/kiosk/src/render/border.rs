//! Borders — CSS paints a border as the annulus between the outer and inner border boxes, so a
//! rounded side has to keep following its corner arc all the way round to the mitre.
//!
//! FX88: the multi-colour and single-side arms used to paint each side as a RECT band clipped out of
//! that annulus. The bands exclude the corner squares, so every corner arc between two painted sides
//! was left unpainted: `button.cb-launch` (`bw=[1,1,1,0]`, r=18) lost its whole right-hand arc,
//! `span.pill` (`bw=[1,1,1,4]`) lost both ends of its 1 px frame, and a `div.ev` accent bar
//! (`bw=[0,0,0,3]`, r=4) poked a square end past the radius. Each painted side is now filled as the
//! annular SECTOR it is — the straight band plus its half of each adjacent corner arc, split at the
//! 45° mitre WebKit uses — and a box whose painted sides share one colour takes the plain ring.
use tiny_skia::*;

use super::boxstat;
use super::util::*;
use super::Replay;

/// A point on the circle at `deg` (screen coords: 0 = +x, y grows down, so angles run clockwise).
fn pt(cx: f32, cy: f32, r: f32, deg: f32) -> (f32, f32) {
    let a = deg.to_radians();
    (cx + r * a.cos(), cy + r * a.sin())
}

/// Append the arc `a0 -> a1` (degrees; clockwise when `a1 > a0`) as cubics of at most 45° each
/// (`k = 4/3 tan(θ/4)`, the standard circle approximation WebKit itself rasterizes against).
fn arc(pb: &mut PathBuilder, cx: f32, cy: f32, r: f32, a0: f32, a1: f32) {
    let steps = ((a1 - a0).abs() / 45.0).ceil().max(1.0) as usize;
    let step = (a1 - a0) / steps as f32;
    if r <= 0.0 {
        let (x, y) = pt(cx, cy, 0.0, a1);
        pb.line_to(x, y);
        return;
    }
    let k = 4.0 / 3.0 * (step.to_radians() / 4.0).tan();
    let s = if step >= 0.0 { 1.0 } else { -1.0 };
    // the arc may start on a DIFFERENT corner's circle: join the current point to it first, or the
    // first cubic would start from the previous corner and bow the straight edge into a curve
    let (jx, jy) = pt(cx, cy, r, a0);
    pb.line_to(jx, jy);
    let mut a = a0;
    for _ in 0..steps {
        let b = a + step;
        let (p0x, p0y) = pt(cx, cy, r, a);
        let (p1x, p1y) = pt(cx, cy, r, b);
        let (ta, tb) = (a.to_radians(), b.to_radians());
        pb.cubic_to(
            p0x - s * k * r * ta.sin(), p0y + s * k * r * ta.cos(),
            p1x + s * k * r * tb.sin(), p1y - s * k * r * tb.cos(),
            p1x, p1y,
        );
        a = b;
    }
}

/// Corner `c` (0 TL, 1 TR, 2 BR, 3 BL) of a rect with radii `rad`: `(cx, cy, r)`.
fn corner(o: [f32; 4], rad: [f32; 4], c: usize) -> (f32, f32, f32) {
    let [x0, y0, x1, y1] = o;
    match c {
        0 => (x0 + rad[0], y0 + rad[0], rad[0]),
        1 => (x1 - rad[1], y0 + rad[1], rad[1]),
        2 => (x1 - rad[2], y1 - rad[2], rad[2]),
        _ => (x0 + rad[3], y1 - rad[3], rad[3]),
    }
}

/// The annular sector side `i` (0 top, 1 right, 2 bottom, 3 left) of `outer` minus `inner`:
/// the straight band plus half of each adjacent corner arc, meeting its neighbours on the 45°
/// diagonals. `inner` carries the same corner radii the ring uses (`irad`), so the sector's inner
/// boundary is exactly the ring's — the bands and the arcs cannot disagree by a pixel.
fn side_path(outer: [f32; 4], inner: [f32; 4], rad: [f32; 4], irad: [f32; 4], i: usize) -> Option<Path> {
    let (a, b) = (i, (i + 1) % 4);
    let base = 180.0 + 90.0 * i as f32;
    let (oax, oay, oar) = corner(outer, rad, a);
    let (obx, oby, obr) = corner(outer, rad, b);
    let (iax, iay, iar) = corner(inner, irad, b);
    let (ibx, iby, ibr) = corner(inner, irad, a);
    let mut pb = PathBuilder::new();
    let (sx, sy) = pt(oax, oay, oar, base + 45.0);
    pb.move_to(sx, sy);
    arc(&mut pb, oax, oay, oar, base + 45.0, base + 90.0);
    arc(&mut pb, obx, oby, obr, base + 90.0, base + 135.0);
    let (ex, ey) = pt(iax, iay, iar, base + 135.0);
    pb.line_to(ex, ey);
    arc(&mut pb, iax, iay, iar, base + 135.0, base + 90.0);
    arc(&mut pb, ibx, iby, ibr, base + 90.0, base + 45.0);
    pb.close();
    pb.finish()
}

/// Paint every border side of the box `rect` (`[x0, y0, x1, y1]`, already pixel-snapped).
pub(super) fn paint(r: &mut Replay, it: &super::scene::BoxItem, rect: [f32; 4], ck: Option<[i32; 4]>, op: f32) {
    let (bw, bc, rad) = (it.bw, it.bc, it.rad);
    let on = |i: usize| bw[i] > 0.0 && it.bs_on[i] && bc[i][3] > 0.0;
    let [x0, y0, x1, y1] = rect;
    let rounded = rad.iter().any(|v| *v > 0.0);
    // FX13: identical sides take the one-pass ring whatever the widths; FX88 widens that to ONE
    // COLOUR on every painted side when the unpainted sides have no width at all (the launcher
    // button's `bw=[1,1,1,0]`), which is the same ring exactly.
    let uniform = (0..4).all(on) && (1..4).all(|i| bw[i] == bw[0] && bc[i] == bc[0]);
    let one_colour = (0..4).all(|i| on(i) || bw[i] == 0.0)
        && (0..4).any(on)
        && (0..4).filter(|i| on(*i)).all(|i| bc[i] == bc[0]);
    if !rounded {
        let sides = [(0usize, x0, y0, x1, y0 + bw[0]), (1, x1 - bw[1], y0, x1, y1), (2, x0, y1 - bw[2], x1, y1), (3, x0, y0, x0 + bw[3], y1)];
        for (i, a, b, c, d) in sides {
            if !on(i) { continue; }
            if let Some(rc) = Rect::from_ltrb(a, b, c, d) {
                r.bx(boxstat::R_SIDE, &PathBuilder::from_rect(rc), &paint_rgba(bc[i], op), ck);
            }
        }
        return;
    }
    let ins = |i: usize| if on(i) { bw[i] } else { 0.0 };
    // F3c-1 (G14): a side that is `none`/zero-width insets 0 and contributes no ring area, so the
    // ring's inner rect is the painted sides' inset only.
    let inner = [x0 + ins(3), y0 + ins(0), x1 - ins(1), y1 - ins(2)];
    let irad = [
        (rad[0] - ins(3).max(ins(0))).max(0.0), (rad[1] - ins(1).max(ins(0))).max(0.0),
        (rad[2] - ins(1).max(ins(2))).max(0.0), (rad[3] - ins(3).max(ins(2))).max(0.0),
    ];
    if (uniform || one_colour) && (0..4).all(|i| on(i) || bw[i] == 0.0) {
        match r.ring_fill([x0, y0, x1, y1], rad, inner, irad) {
            Some(p) => r.bx(boxstat::R_RING, &p, &paint_rgba(bc[0], op), ck),
            None => boxstat::skip(),
        }
        return;
    }
    for i in 0..4 {
        if !on(i) { continue; }
        match side_path([x0, y0, x1, y1], inner, rad, irad, i) {
            Some(p) => r.bx(boxstat::R_RING, &p, &paint_rgba(bc[i], op), ck),
            None => boxstat::skip(),
        }
    }
}
