//! `UnitBezier` — direct port of `Source/WebCore/platform/UnitBezier.h` at tag
//! `webkitgtk-2.52.6` (lines 34-183), plus `TimingFunction::transformProgress`
//! (`TimingFunction.cpp:100-111`): epsilon = 1/(1000·duration), linear shortcut, end-point
//! gradients. Used by the smooth scroll-to (`ScrollAnimationSmooth.cpp:127`) with the
//! `EaseInOut` preset (0.42, 0, 0.58, 1) selected at `ScrollAnimationSmooth.cpp:68`
//! (preset values `TimingFunction.cpp:210-211`).

use crate::input::scroll_tuning::EASE_IN_OUT;

const BEZIER_EPSILON: f64 = 1e-7; // UnitBezier.h:38
const MAX_NEWTON_ITERATIONS: usize = 4; // UnitBezier.h:39
const SPLINE_SAMPLES: usize = 11; // UnitBezier.h:36

pub struct UnitBezier {
    ax: f64, bx: f64, cx: f64,
    ay: f64, by: f64, cy: f64,
    start_gradient: f64, end_gradient: f64,
    spline_samples: [f64; SPLINE_SAMPLES],
}

impl UnitBezier {
    /// `UnitBezier.h:41-91`.
    pub fn new(p1x: f64, p1y: f64, p2x: f64, p2y: f64) -> UnitBezier {
        let cx = 3.0 * p1x;
        let bx = 3.0 * (p2x - p1x) - cx;
        let ax = 1.0 - cx - bx;
        let cy = 3.0 * p1y;
        let by = 3.0 * (p2y - p1y) - cy;
        let ay = 1.0 - cy - by;

        // End-point gradients extrapolate results outside [0, 1] (`UnitBezier.h:52-86`).
        let start_gradient = if p1x > 0.0 { p1y / p1x }
            else if p1y == 0.0 && p2x > 0.0 { p2y / p2x }
            else if p1y == 0.0 && p2y == 0.0 { 1.0 }
            else { 0.0 };
        let end_gradient = if p2x < 1.0 { (p2y - 1.0) / (p2x - 1.0) }
            else if p2y == 1.0 && p1x < 1.0 { (p1y - 1.0) / (p1x - 1.0) }
            else if p2y == 1.0 && p1y == 1.0 { 1.0 }
            else { 0.0 };

        let delta_t = 1.0 / (SPLINE_SAMPLES as f64 - 1.0);
        let mut bez = UnitBezier {
            ax, bx, cx, ay, by, cy, start_gradient, end_gradient,
            spline_samples: [0.0; SPLINE_SAMPLES],
        };
        for i in 0..SPLINE_SAMPLES {
            bez.spline_samples[i] = bez.sample_curve_x(i as f64 * delta_t); // :88-90
        }
        bez
    }

    fn sample_curve_x(&self, t: f64) -> f64 { ((self.ax * t + self.bx) * t + self.cx) * t }   // :93-97
    fn sample_curve_y(&self, t: f64) -> f64 { ((self.ay * t + self.by) * t + self.cy) * t }   // :99-102
    fn sample_derivative_x(&self, t: f64) -> f64 { (3.0 * self.ax * t + 2.0 * self.bx) * t + self.cx } // :104-107

    /// `UnitBezier.h:110-159` — spline-sample initial guess, ≤4 Newton steps, bisection fallback.
    fn solve_curve_x(&self, x: f64, epsilon: f64) -> f64 {
        let (mut t0, mut t1) = (0.0, 0.0);
        let (mut t2, mut x2) = (x, 0.0); // :110 initial guess t2 = x
        let mut d2;

        let delta_t = 1.0 / (SPLINE_SAMPLES as f64 - 1.0); // :120-128
        for i in 1..SPLINE_SAMPLES {
            if x <= self.spline_samples[i] {
                t1 = delta_t * i as f64;
                t0 = t1 - delta_t;
                t2 = t0 + (t1 - t0) * (x - self.spline_samples[i - 1])
                    / (self.spline_samples[i] - self.spline_samples[i - 1]);
                break;
            }
        }

        let newton_epsilon = BEZIER_EPSILON.min(epsilon); // :130-141
        for _ in 0..MAX_NEWTON_ITERATIONS {
            x2 = self.sample_curve_x(t2) - x;
            if x2.abs() < newton_epsilon { return t2; }
            d2 = self.sample_derivative_x(t2);
            if d2.abs() < BEZIER_EPSILON { break; }
            t2 -= x2 / d2;
        }
        if x2.abs() < epsilon { return t2; } // :142-143

        while t0 < t1 { // bisection, :145-155
            x2 = self.sample_curve_x(t2);
            if (x2 - x).abs() < epsilon { return t2; }
            if x > x2 { t0 = t2; } else { t1 = t2; }
            t2 = (t1 + t0) * 0.5;
        }
        t2 // failure, :157-158 — WebKit returns the last iterate
    }

    /// `UnitBezier.h:161-168`.
    pub fn solve(&self, x: f64, epsilon: f64) -> f64 {
        if x < 0.0 { return 0.0 + self.start_gradient * x; }
        if x > 1.0 { return 1.0 + self.end_gradient * (x - 1.0); }
        self.sample_curve_y(self.solve_curve_x(x, epsilon))
    }
}

/// `TimingFunction::transformProgress(progress, duration_seconds)` (`TimingFunction.cpp:100-111`)
/// for the smooth scroll-to's `EaseInOut` preset. `duration` is in SECONDS — the epsilon that
/// sets solver tolerance is 1/(1000·duration), so every frame of a given tween must pass the
/// same duration (WebKit does: it passes `m_duration.value()`).
pub fn ease_in_out_progress(fraction: f64, duration_s: f64) -> f64 {
    let (x1, y1, x2, y2) = EASE_IN_OUT;
    if duration_s >= f64::MAX { return fraction; } // TimingFunction.cpp:105 (linear fallback)
    let epsilon = 1.0 / (1000.0 * duration_s); // :109
    UnitBezier::new(x1, y1, x2, y2).solve(fraction, epsilon) // :110
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_and_symmetry() {
        // Durations ≥ SMOOTH_MAX give the shortest tween's epsilon, <1000ms gives longer.
        let b = UnitBezier::new(0.42, 0.0, 0.58, 1.0);
        assert_eq!(b.solve(0.0, 5e-3), 0.0);
        assert!((b.solve(1.0, 5e-3) - 1.0).abs() < 5e-3);
        // ease-in-out is point-symmetric about (0.5, 0.5): y(0.5) lands on 0.5 within epsilon.
        assert!((b.solve(0.5, 5e-3) - 0.5).abs() < 5e-3);
        // Ease-in at a quarter is behind linear; ease-out ahead (monotonic sanity).
        assert!(b.solve(0.25, 1e-3) < 0.25);
        assert!(b.solve(0.75, 1e-3) > 0.75);
    }

    #[test]
    fn progress_epsilon_follows_duration() {
        // A 200 ms tween solves with epsilon 1/(1000*0.2)=5e-3; both agree to <1e-3.
        let a = ease_in_out_progress(0.3, crate::input::scroll_tuning::SMOOTH_MAX_DURATION_MS / 1000.0);
        let b = ease_in_out_progress(0.3, 0.1);
        assert!((a - b).abs() < 1e-3);
        assert!(a < 0.3 && a > 0.0);
    }
}
