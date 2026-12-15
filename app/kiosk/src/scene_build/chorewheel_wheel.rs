//! F16 — the wheel's CONIC-GRADIENT wedges (`chore-wheel.js:69-74,85`), painted as one SVG.
//!
//! 1.5.26 sets `segments.style.background = conic-gradient(<color> a% b%, …)` — a conic gradient
//! starting at 0deg (12 o'clock) and running CLOCKWISE, one equal wedge per candidate
//! (`width = 100/candidates.length`), and turns the whole disc with
//! `transform: rotate(targetDegrees deg)` (or the tween's angle). The native renderer has no conic
//! gradient, so the same geometry is emitted as filled circular sectors: identical boundaries,
//! colours and rotation, which is what a wedge-boundary sample can compare.
//!
//! Colours are reused by index modulo the six-colour table, exactly as `colors[index%length]`.
use super::chorewheel_kit::WEDGES;

/// One sector path for `[a0, a1]` degrees (0 = 12 o'clock, clockwise) in a 100x100 viewBox.
fn sector(a0: f64, a1: f64) -> String {
    let p = |a: f64| {
        let r = a.to_radians();
        (50.0 + 50.0 * r.sin(), 50.0 - 50.0 * r.cos())
    };
    let (x0, y0) = p(a0);
    let (x1, y1) = p(a1);
    let large = if a1 - a0 > 180.0 { 1 } else { 0 };
    format!("M50 50 L{x0:.3} {y0:.3} A50 50 0 {large} 1 {x1:.3} {y1:.3} Z")
}

/// The disc as SVG: `count` equal sectors (the JS `100/count` percentages), rotated by `angle`.
/// `None` for an empty candidate list — 1.5.26 then paints `var(--card)`, i.e. a plain disc.
pub fn wedges(count: usize, angle: f64) -> Option<String> {
    if count == 0 { return None }
    let mut body = String::new();
    if count == 1 {
        body.push_str(&format!("<circle cx=\"50\" cy=\"50\" r=\"50\" fill=\"{}\"/>", WEDGES[0]));
    } else {
        let width = 360.0 / count as f64;
        for i in 0..count {
            let a0 = -90.0 + i as f64 * width + angle;
            let a1 = a0 + width;
            body.push_str(&format!("<path d=\"{}\" fill=\"{}\"/>", sector(a0, a1), WEDGES[i % WEDGES.len()]));
        }
    }
    Some(format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\">{body}</svg>"))
}

/// The wedge boundary angles for a candidate count (degrees, 0 = 12 o'clock, clockwise, BEFORE the
/// disc's rotation) — what the capture gate samples instead of comparing pixels.
pub fn boundaries(count: usize) -> Vec<f64> {
    (0..count).map(|i| 360.0 * i as f64 / count as f64).collect()
}

/// The wedge index under the fixed top pointer for a rotation `angle` — `(360 - angle%360)/width`
/// minus the half-wedge offset, wrapped. Used by the spin test and the wedge-boundary gate.
pub fn wedge_under_pointer(count: usize, angle: f64) -> usize {
    if count == 0 { return 0 }
    let width = 360.0 / count as f64;
    let a = (360.0 - angle.rem_euclid(360.0)).rem_euclid(360.0);
    (((a / width) - 0.5).round() as i64).rem_euclid(count as i64) as usize
}
