//! WebKit kinetic fling physics — a line-for-line port of
//! `Source/WebCore/platform/ScrollAnimationKinetic.cpp` at tag `webkitgtk-2.52.6` (all `:line`
//! cites below are that file at that tag, the tree WebKitGTK 2.52.6 builds from). The axis
//! convention differs: WebKit animates the *negative* scroll position, we animate scroll-offset
//! (content top, px, down = increasing); the `-1` at `:153` carries over unchanged because our
//! stored deltas are finger dy (positive = finger down = offset decreasing), matching the sign
//! flip WebKit applies to wheel deltas.
//!
//! Determinism: `animate_scroll` is a closed form in elapsed seconds, so the same frame-clock
//! samples produce bit-identical offsets on any run (owner rule D-: same inputs -> same offsets).

use crate::input::scroll_tuning::*;

/// `PerAxisData` (`:78-112`) — the closed-form solution of `dv/dt = -decelFriction * v`:
/// `offset(t) = coef1 + coef2 * exp(-4t)`, `velocity(t) = -4 * coef2 * exp(-4t)`.
#[derive(Debug, Clone)]
pub struct PerAxisData {
    lower: f64,
    upper: f64,
    coef1: f64,
    coef2: f64,
    offset: f64,
    velocity: f64,
    /// `m_elapsedTime`, seconds since the gesture's `didStart` (`:91-92`).
    elapsed: f64,
}

impl PerAxisData {
    /// `:78-86`.
    pub fn new(lower: f64, upper: f64, initial_offset: f64, initial_velocity: f64) -> PerAxisData {
        PerAxisData {
            lower,
            upper,
            coef1: initial_velocity / DECEL_FRICTION + initial_offset, // :81
            coef2: -initial_velocity / DECEL_FRICTION,                 // :82
            offset: initial_offset.clamp(lower, upper),                // :83 clampTo
            velocity: if initial_offset < lower || initial_offset > upper { 0.0 } else { initial_velocity }, // :84
            elapsed: 0.0,
        }
    }

    /// `:88-112`, called once per display frame with elapsed time since the fling started.
    /// Returns the post-clamp velocity; 0.0 means the animation is over (WebKit's return value
    /// drives `serviceAnimation`'s stop, and the landing offset is rounded to integer px).
    pub fn animate_scroll(&mut self, elapsed_s: f64) -> f64 {
        let last_offset = self.offset;   // :90
        let last_time = self.elapsed;    // :91
        self.elapsed = elapsed_s;        // :92

        let exponential_part = (-DECEL_FRICTION * elapsed_s).exp(); // :94
        self.offset = self.coef1 + self.coef2 * exponential_part;   // :95
        self.velocity = -DECEL_FRICTION * self.coef2 * exponential_part; // :96

        if self.offset < self.lower {            // :98-104 — velocity becomes the bound overshoot,
            self.velocity = self.lower - self.offset; // so a clamped fling dies at the next stop test
            self.offset = self.lower;
        } else if self.offset > self.upper {
            self.velocity = self.upper - self.offset;
            self.offset = self.upper;
        }

        // :106-109 — stop on slow velocity OR <1 px moved on a previous frame, then snap to int px.
        if self.velocity.abs() < STOP_VELOCITY
            || (last_time > 0.0 && (self.offset - last_offset).abs() < STOP_OFFSET_PX)
        {
            self.offset = self.offset.round(); // C++ round(): half away from zero = Rust round()
            self.velocity = 0.0;
        }
        self.velocity // :111
    }

    pub fn offset(&self) -> f64 { self.offset }
    pub fn velocity(&self) -> f64 { self.velocity }

    /// Re-pin the bounds on a rebuild (`ScrollableArea` re-queries `scrollExtentsForAnimation`);
    /// the coefficients stay — WebKit's live extents clamp re-applies at the next frame (`:98-104`).
    pub fn set_bounds(&mut self, lower: f64, upper: f64) {
        self.lower = lower;
        self.upper = upper;
        self.offset = self.offset.clamp(lower, upper);
    }
}

/// The momentum-velocity sample window: `m_scrollHistory` (`:121-154`). Samples are
/// (timestamp ms, finger dy) — WebKit stores wheel events; the window and mean are identical.
#[derive(Debug, Default, Clone)]
pub struct ScrollHistory {
    items: Vec<(f64, f64)>, // (timestamp ms, delta dy)
}

impl ScrollHistory {
    /// `appendToScrollHistory` (`:121-128`): drop samples older than the 150 ms capture
    /// threshold, then append. Pruning happens on APPEND only, exactly as in WebKit — a long
    /// pause before lift-off does not empty the window by itself.
    pub fn append(&mut self, t_ms: f64, delta: f64) {
        self.items.retain(|(ts, _)| t_ms - *ts <= SCROLL_CAPTURE_THRESHOLD_MS); // :123-125
        self.items.push((t_ms, delta)); // :127
    }

    /// `computeVelocity` (`:135-154`): the sum of window deltas over the window span, negated
    /// (finger-dy to offset-velocity), in px/s. Clears history on the success path only —
    /// the `last == first` early return at `:143-144` deliberately does not clear.
    pub fn compute_velocity(&mut self) -> f64 {
        let Some(&(first, _)) = self.items.first() else { return 0.0 }; // :137-138
        let last = self.items[self.items.len() - 1].0;                  // :141
        if last == first { return 0.0; }                                // :143-144
        let accum: f64 = self.items.iter().map(|(_, d)| d).sum();       // :146-148
        self.items.clear();                                             // :151
        -accum / ((last - first) / 1000.0)                              // :153 (negate, per-second)
    }

    /// `clearScrollHistory` (`:130-133`) — the new-gesture path calls this on finger down.
    pub fn clear(&mut self) { self.items.clear(); }
    pub fn is_empty(&self) -> bool { self.items.is_empty() }
}

/// The `accumulateVelocity` lambda (`:171-181`): a same-direction re-flick whose magnitude is
/// at least `floor` × the previous (decayed) velocity is boosted by an interpolation of that
/// previous velocity, capped at `max` ×. Sign check uses `signbit`, so −0.0 and tiny negatives
/// behave exactly as in C++.
pub fn accumulate_velocity(velocity: f64, previous_velocity: f64) -> f64 {
    if velocity.is_sign_negative() == previous_velocity.is_sign_negative() // std::signbit
        && velocity.abs() >= (previous_velocity * VEL_ACC_FLOOR).abs() // :172-173
    {
        let min_velocity = previous_velocity * VEL_ACC_FLOOR; // :174
        let max_velocity = previous_velocity * VEL_ACC_CEIL;  // :175
        let multiplier = (velocity - min_velocity) / (max_velocity - min_velocity); // :176
        return velocity + previous_velocity * multiplier.min(VEL_ACC_MAX); // :177
    }
    velocity // :180
}

/// `accumulateVelocityFromPreviousGesture` (`:237-254`): replay the previous fling's closed
/// form to NOW (a single `animateScroll` at the full elapsed) and read back its velocity —
/// that is the momentum "still in the air" the next flick can stack onto.
pub fn decayed_previous_velocity(
    last_start_ms: f64, last_initial_offset: f64, last_initial_velocity: f64,
    now_ms: f64, lower: f64, upper: f64,
) -> f64 {
    let mut data = PerAxisData::new(lower, upper, last_initial_offset, last_initial_velocity); // :246-248
    data.animate_scroll((now_ms - last_start_ms) / 1000.0); // :239, :251
    data.velocity() // :253
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64) -> bool { (a - b).abs() < 5e-10 }

    /// Closed form at fixed t, hand-checked literals (`:94-96`).
    /// g1: v0=400, x0=0, t=ln2/4 → e^{-4t}=1/2 → offset=100-50=50, v=-4·(-100)·0.5=200.
    /// g2: v0=1000, x0=10, t=0.25 → coef1=260, coef2=-250 → 260-250·e⁻¹=168.0301397071394,
    ///     v=1000·e⁻¹=367.87944117144233.
    /// g3: v0=3, x0=100, t=0.276 → v=3e⁻¹·¹⁰⁴=0.9947<1 → snap: round(100.5013…)=101, v=0.
    #[test]
    fn closed_form_golden_offsets() {
        let mut d = PerAxisData::new(0.0, 1e9, 0.0, 400.0);
        assert_eq!(d.coef1, 100.0); // :81 hand-check: 400/4 + 0
        assert_eq!(d.coef2, -100.0); // :82
        d.animate_scroll(0.25 * std::f64::consts::LN_2);
        assert!(near(d.offset(), 50.0) && near(d.velocity(), 200.0), "{}/{}", d.offset(), d.velocity());

        let mut d = PerAxisData::new(0.0, 1e9, 10.0, 1000.0);
        d.animate_scroll(0.25);
        assert!(near(d.offset(), 168.0301397071394) && near(d.velocity(), 367.87944117144233),
            "{}/{}", d.offset(), d.velocity());

        let mut d = PerAxisData::new(0.0, 1e9, 100.0, 3.0);
        let v = d.animate_scroll(0.276);
        assert_eq!(v, 0.0);
        assert_eq!(d.offset(), 101.0); // :107 integer landing
    }

    /// The 150 ms window (`:123-125, :135-153`): a sample 190 ms before the newest one is gone,
    /// one exactly 150 ms back survives the retain bound; v = −Σdy/Δt over what remains.
    #[test]
    fn velocity_window_drops_old_samples() {
        let mut h = ScrollHistory::default();
        h.append(0.0, -100.0);   // 190 ms old at the newest sample: dropped
        h.append(40.0, -45.0);   // kept: exactly at the 150 ms retain bound
        h.append(190.0, -45.0);  // newest
        // window = [40,190]: Σ = −90, Δt = 0.15 s → v = +600
        assert_eq!(h.compute_velocity(), 600.0);
        assert!(h.is_empty()); // :151
    }

    /// Re-flick accumulation (`:171-181`), including the 6× cap and the sub-floor / opposite
    /// direction passes.
    #[test]
    fn accumulation_cases() {
        assert_eq!(accumulate_velocity(500.0, -3000.0), 500.0); // opposite sign: untouched
        assert_eq!(accumulate_velocity(500.0, 3000.0), 500.0); // |500| < 0.33·3000 = 990: no boost
        // same dir fast: prev=1877.4…(=2000·e^-0.064… use exact decayed) → boost applies
        let prev = 2000.0_f64 * (-0.064_f64).exp();
        let v = accumulate_velocity(2000.0, prev);
        let mult = (2000.0 - prev * 0.33) / (prev * 1.0 - prev * 0.33);
        assert!(near(v, 2000.0 + prev * mult.min(6.0)));
        assert!(v > 2000.0 && v < 2000.0 + 6.0 * prev + 1e-6);
        // mult cap: a wild same-dir velocity adds at most 6× previous
        let v = accumulate_velocity(100_000.0, 1000.0);
        assert!(near(v, 106_000.0));
        // -0.0 previous (signbit true) vs +v: untouched, as std::signbit does
        assert_eq!(accumulate_velocity(500.0, -0.0), 500.0);
        // +0.0 previous: same sign, mult=inf → std::min(inf,6)=6 → +0 boost
        assert_eq!(accumulate_velocity(500.0, 0.0), 500.0);
    }

    /// A caught-then-still gesture can still stack: the decay replay (`:237-254`) decays the
    /// PREVIOUS gesture from ITS start, not from the catch.
    #[test]
    fn previous_gesture_decays_from_its_start() {
        let v = decayed_previous_velocity(0.0, 100.0, 2000.0, 16.0, 0.0, 1e9);
        assert!(near(v, 2000.0 * (-0.064_f64).exp()));
        // minutes later the previous momentum is fully gone (stop rule zeroes it)
        assert_eq!(decayed_previous_velocity(0.0, 100.0, 2000.0, 300_000.0, 0.0, 1e9), 0.0);
    }

    /// Clamp rule (`:98-104`): past a bound, velocity becomes the (negative) overshoot and the
    /// offset sits exactly on the bound; the stop rule's <1 px condition then ends it.
    #[test]
    fn bound_clamp_sets_velocity_to_overshoot() {
        let mut d = PerAxisData::new(0.0, 100.0, 90.0, 4000.0);
        d.animate_scroll(0.2); // closed form is way past 100
        assert_eq!(d.offset(), 100.0);
        assert!(d.velocity() < 0.0); // velocity := upper - closed-form offset (big negative)
        assert_eq!(d.animate_scroll(0.3), 0.0); // offset moved 0 px < 1 → stop rule
        assert_eq!(d.offset(), 100.0);
    }
}
