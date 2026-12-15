// CSS timing functions to spec (T1 anim; matrix row A09 and the ease-* rows).
// cubic-bezier() uses the WebKit/Blink UnitBezier scheme: Newton-Raphson on the x-cubic with a
// bisection fallback, converging well below the 1e-6 gate (EPS below). steps() implements the
// CSS Easing Functions Level 1 §"Output of a step easing function" algorithm verbatim, including
// the before-flag semantics at exact step boundaries.

/// steps() jump term (CSS Easing Functions Level 1; `start` = jump-start, `end` = jump-end).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Jump { Start, End, None, Both }

impl Jump {
    /// Number of jumps in the spec algorithm (the output denominator).
    fn jumps(&self, n: u32) -> f64 {
        match self {
            Jump::Start | Jump::End => n as f64,
            Jump::None => (n as f64) - 1.0,
            Jump::Both => (n as f64) + 1.0,
        }
    }
    /// The `+1` applied to the current step for jump-start / jump-both.
    fn rises_at_start(&self) -> bool { matches!(self, Jump::Start | Jump::Both) }
}

/// A CSS `<easing-function>` used by the animation driver.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Easing {
    Linear,
    Ease,
    EaseIn,
    EaseOut,
    EaseInOut,
    CubicBezier(f64, f64, f64, f64),
    Steps(u32, Jump),
}

impl Easing {
    /// `cubic-bezier(x1, y1, x2, y2)`.
    pub fn bezier(x1: f64, y1: f64, x2: f64, y2: f64) -> Easing { Easing::CubicBezier(x1, y1, x2, y2) }

    /// Evaluate the timing function at animation-progress `p` (clamped to [0, 1] as animations do).
    pub fn eval(&self, p: f64) -> f64 { self.eval_before(p, false) }

    /// As `eval`, with the spec's `before` flag: true while the animation has not yet reached its
    /// active interval (delay phase with backwards fill), which holds the value at the *bottom* of
    /// a step at exact step boundaries. The tween clock sets this during a tween's delay phase.
    pub fn eval_before(&self, p: f64, before: bool) -> f64 {
        let p = p.clamp(0.0, 1.0);
        match *self {
            Easing::Linear => p,
            Easing::Ease => bezier(0.25, 0.1, 0.25, 1.0, p),
            Easing::EaseIn => bezier(0.42, 0.0, 1.0, 1.0, p),
            Easing::EaseOut => bezier(0.0, 0.0, 0.58, 1.0, p),
            Easing::EaseInOut => bezier(0.42, 0.0, 0.58, 1.0, p),
            Easing::CubicBezier(x1, y1, x2, y2) => bezier(x1, y1, x2, y2, p),
            Easing::Steps(n, jump) => steps(n.max(1), jump, p, before),
        }
    }
}

/// CSS preset: the default `ease` used by transitions the author did not name.
pub const CSS_EASE: Easing = Easing::Ease;

/// steps(n, jump) per CSS Easing Functions Level 1:
///   current = floor(p*n); jump-start/jump-both: +1; before-flag && p*n integral: -1;
///   clamp low to 0 (p>=0); jumps = n | n-1 (none) | n+1 (both); clamp high to jumps (p<=1);
///   output = current / jumps.
fn steps(n: u32, jump: Jump, p: f64, before: bool) -> f64 {
    let pn = p * n as f64;
    let mut cur = pn.floor();
    if jump.rises_at_start() { cur += 1.0; }
    if before && pn.fract() == 0.0 { cur -= 1.0; }
    if p >= 0.0 && cur < 0.0 { cur = 0.0; }
    let jumps = jump.jumps(n);
    if p <= 1.0 && cur > jumps { cur = jumps; }
    if jumps <= 0.0 { return p; } // steps(1, jump-none) collapses to a single value; treated as linear
    cur / jumps
}

// ---- cubic-bezier solver (UnitBezier layout) ----


const EPS: f64 = 1e-7;   // tighter than the 1e-6 gate
const NEWTON_ITER: u32 = 8;

#[derive(Clone, Copy)]
struct Coef { a: f64, b: f64, c: f64 } // ((a t + b) t + c) t, with a + b + c = 1

impl Coef {
    fn new(v1: f64, v2: f64) -> Coef {
        let c = 3.0 * v1;
        let b = 3.0 * (v2 - v1) - c;
        Coef { a: 1.0 - c - b, b, c }
    }
    fn eval(&self, t: f64) -> f64 { ((self.a * t + self.b) * t + self.c) * t }
    fn deriv(&self, t: f64) -> f64 { (3.0 * self.a * t + 2.0 * self.b) * t + self.c }
}

fn bezier(x1: f64, y1: f64, x2: f64, y2: f64, x: f64) -> f64 {
    if x <= 0.0 { return 0.0; }
    if x >= 1.0 { return 1.0; }
    if x1 == y1 && x2 == y2 { return x; } // identity control points: the curve is y = x
    let (cx, cy) = (Coef::new(x1, x2), Coef::new(y1, y2));
    // Newton-Raphson: fast when the derivative is healthy and convergence is monotone.
    let mut t = x;
    for _ in 0..NEWTON_ITER {
        let err = cx.eval(t) - x;
        if err.abs() < EPS { return cy.eval(t); }
        let d = cx.deriv(t);
        if d.abs() < 1e-6 { break; } // flat spot: fall through to bisection
        t -= err / d;
    }
    // Bisection fallback: the x-cubic is monotone on [0,1] for CSS-conformant control points
    // (x1,x2 in [0,1]); converge on |cx(t) - x| < EPS.
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    let mut t = (lo + hi) * 0.5;
    for _ in 0..128 {
        let err = cx.eval(t) - x;
        if err.abs() < EPS { break; }
        if err > 0.0 { hi = t } else { lo = t }
        t = (lo + hi) * 0.5;
    }
    cy.eval(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Reference outputs computed independently (40-digit decimal bisection on the x-cubic).
    // Column order: p = 0.1, 0.25, 0.3, 0.5, 0.7, 0.75, 0.9.
    const PS: [f64; 7] = [0.1, 0.25, 0.3, 0.5, 0.7, 0.75, 0.9];
    fn check(e: Easing, want: [f64; 7]) {
        for (&p, &w) in PS.iter().zip(&want) {
            let got = e.eval(p);
            assert!((got - w).abs() < 1e-6, "{e:?} at {p}: got {got}, want {w}");
        }
    }

    #[test]
    fn bezier_presets_match_independent_reference() {
        check(Easing::Ease, [0.094796306, 0.408510591, 0.513315161, 0.802403388, 0.940764614, 0.960458978, 0.994316477]);
        check(Easing::EaseIn, [0.017026610, 0.093464651, 0.129576761, 0.315356813, 0.554814033, 0.621861869, 0.839427846]);
        check(Easing::EaseOut, [0.160572154, 0.378138131, 0.445185967, 0.684643187, 0.870423239, 0.906535349, 0.982973390]);
        check(Easing::EaseInOut, [0.019722454, 0.129161931, 0.187395907, 0.500000000, 0.812604093, 0.870838069, 0.980277546]);
        check(Easing::bezier(0.12, 0.79, 0.14, 1.0), [0.542709395, 0.825916354, 0.867863317, 0.955402776, 0.988059362, 0.992216587, 0.998951344]);
    }

    #[test]
    fn bezier_endpoints_linearity_and_identity() {
        for e in [Easing::Linear, Easing::Ease, Easing::EaseIn, Easing::EaseOut, Easing::EaseInOut,
                  Easing::bezier(0.12, 0.79, 0.14, 1.0), Easing::bezier(0.0, 0.0, 1.0, 1.0)] {
            assert_eq!(e.eval(0.0), 0.0);
            assert_eq!(e.eval(1.0), 1.0);
        }
        assert_eq!(Easing::Linear.eval(0.37), 0.37);
        // linear control points are the identity curve
        assert_eq!(Easing::bezier(0.0, 0.0, 1.0, 1.0).eval(0.37), 0.37);
    }

    #[test]
    fn bezier_overshoot_and_out_of_range_input() {
        // y control points outside [0,1]: overshoot is legal (e.g. a spring-ish curve)
        let e = Easing::bezier(0.5, -0.5, 0.5, 1.5);
        assert!(e.eval(0.1) < 0.0, "expected undershoot early");
        assert!(e.eval(0.9) > 1.0, "expected overshoot late");
        // input progress is clamped like an animation's
        assert_eq!(e.eval(-1.0), 0.0);
        assert_eq!(e.eval(2.0), 1.0);
    }

    #[test]
    fn bezier_matches_curve_parametrically() {
        // For a sampled t-grid of the x-cubic, y(eval(x(t))) ≈ y(t) to solver tolerance.
        let (x1, y1, x2, y2) = (0.25, 0.1, 0.25, 1.0);
        let (cx, cy) = (Coef::new(x1, x2), Coef::new(y1, y2));
        let e = Easing::bezier(x1, y1, x2, y2);
        for i in 1..40 {
            let t = i as f64 / 40.0;
            let got = e.eval(cx.eval(t));
            assert!((got - cy.eval(t)).abs() < 1e-5, "t={t}: {got} vs {}", cy.eval(t));
        }
    }

    #[test]
    fn steps_boundaries_per_spec() {
        // steps(2, jump-end): 0 on [0, 1/2), 1/2 on [1/2, 1), 1 at p=1 (fill reaches the to value
        // at the transition's end; the timing function itself returns jumps/jumps = 1 there).
        let e = Easing::Steps(2, Jump::End);
        assert_eq!(e.eval(0.0), 0.0);
        assert_eq!(e.eval(0.4999999), 0.0);
        assert_eq!(e.eval(0.5), 0.5);
        assert_eq!(e.eval(0.9999999), 0.5);
        assert_eq!(e.eval(1.0), 1.0);
        // steps(1, jump-end) (the classic `step-end`): 0 everywhere active, 1 only at p=1.
        let e = Easing::Steps(1, Jump::End);
        assert_eq!(e.eval(0.0), 0.0);
        assert_eq!(e.eval(0.9999999), 0.0);
        assert_eq!(e.eval(1.0), 1.0);
        // steps(1, jump-start) (`step-start`): 1 from p=0 on.
        let e = Easing::Steps(1, Jump::Start);
        assert_eq!(e.eval(0.0), 1.0);
        assert_eq!(e.eval(1.0), 1.0);
    }

    #[test]
    fn steps_full_tables_per_jump_term() {
        // p-grid at and between exact step boundaries for n=4; values are exact fractions, compare exactly.
        let grid = [0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0];
        let cases: [(Jump, [f64; 9]); 4] = [
            (Jump::End,  [0.0, 0.0, 0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1.0]),
            (Jump::Start, [0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1.0, 1.0, 1.0]),
            (Jump::None, [0.0, 0.0, 1.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0, 1.0, 1.0, 1.0]), // n-1=3 jumps: cur/3
            (Jump::Both, [0.2, 0.2, 0.4, 0.4, 0.6, 0.6, 0.8, 0.8, 1.0]),     // n+1=5 jumps: cur/5
        ];
        for (jump, want) in cases {
            let e = Easing::Steps(4, jump);
            for (&p, &w) in grid.iter().zip(&want) {
                assert!((e.eval(p) - w).abs() < 1e-12, "steps(4, {jump:?}) at {p}: {} vs {w}", e.eval(p));
            }
        }
        // steps(6, jump-none) — the hidden color-stepped fade mode (lite-dashboard.css): 0..4/5, then 1 at p=1.
        let e = Easing::Steps(6, Jump::None);
        for (i, p) in [0.0, 1.0 / 6.0, 2.0 / 6.0, 3.0 / 6.0, 4.0 / 6.0, 5.0 / 6.0, 1.0].iter().enumerate() {
            let want = if *p >= 1.0 { 1.0 } else { i as f64 / 5.0 };
            assert!((e.eval(*p) - want).abs() < 1e-12, "steps(6,none) at {p}");
        }
    }

    #[test]
    fn steps_before_flag_holds_the_bottom_of_the_step_at_boundaries() {
        // With before=true (delay phase), an integral p*n holds the bottom of the step.
        for jump in [Jump::Start, Jump::End, Jump::None, Jump::Both] {
            let e = Easing::Steps(4, jump);
            assert_eq!(e.eval_before(0.0, true), 0.0, "{jump:?} at start of delay");
            // at an exact boundary the flag holds one jump below the active-flag output (floor 0)
            let cur = {
                let mut c = 1.0f64; // floor(0.25 * 4)
                if jump.rises_at_start() { c += 1.0; }
                c -= 1.0;           // before flag: p*n is integral
                c.max(0.0)
            };
            let want = cur / jump.jumps(4);
            assert!((e.eval_before(0.25, true) - want).abs() < 1e-12, "{jump:?}: {} vs {want}", e.eval_before(0.25, true));
        }
        // non-integral p*n: the flag changes nothing
        let e = Easing::Steps(4, Jump::End);
        assert_eq!(e.eval_before(0.3, true), e.eval_before(0.3, false));
    }
}
