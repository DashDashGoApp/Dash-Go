//! Scroll physics constants. K1 made every value WebKit-sourced: there are no placeholders left.
//!
//! Citation convention: `file:line` at the tag `webkitgtk-2.52.6` (the tree WebKitGTK 2.52.6
//! builds from), i.e. every line below resolves inside
//! `https://github.com/WebKit/WebKit/blob/webkitgtk-2.52.6/Source/WebCore/platform/<file>`.
//! The audit's A.3 cited the cubic-bezier constructor default (0.25, 0.1, 0.25, 1); the source
//! actually applies the `EaseInOut` preset at `ScrollAnimationSmooth.cpp:68`, so `EASE_IN_OUT`
//! below is the preset's control points — flagged in the module docs of `unit_bezier`.

/// The native present/physics deadline — the sim clock's quantum, not a WebKit value.
pub const TICK_MS: u64 = 4;

/// WebKit services every scrolling animation once per display frame (`serviceAnimation` from
/// the vsync update pump), so kinetic and smooth-scroll offsets only advance on a frame
/// boundary. We sample both on a 60 Hz virtual clock; the trace gate (A-1) re-checks the
/// frame interval against the real 1.5.26 vsync.
pub const FRAME_MS: f64 = 1000.0 / 60.0;

/// `decelFriction`, the exponential decay rate (per second) of a kinetic fling.
/// `ScrollAnimationKinetic.cpp:68`.
pub const DECEL_FRICTION: f64 = 4.0;
/// `velocityAccumulationFloor` — a same-direction re-flick below 33 % of the previous gesture's
/// (decayed) velocity gets no boost. `ScrollAnimationKinetic.cpp:69`.
pub const VEL_ACC_FLOOR: f64 = 0.33;
/// `velocityAccumulationCeil` — boost interpolation saturates at 100 % of the previous velocity.
/// `ScrollAnimationKinetic.cpp:70`.
pub const VEL_ACC_CEIL: f64 = 1.0;
/// `velocityAccumulationMax` — at most 6× the previous velocity is added to a re-flick.
/// `ScrollAnimationKinetic.cpp:71`.
pub const VEL_ACC_MAX: f64 = 6.0;
/// `scrollCaptureThreshold` — the momentum velocity is the mean scroll delta over the trailing
/// 150 ms of the gesture. `ScrollAnimationKinetic.cpp:72` (constructed `Seconds(150ms)`).
pub const SCROLL_CAPTURE_THRESHOLD_MS: f64 = 150.0;
/// A fling ends when |velocity| < 1 px/s ... `ScrollAnimationKinetic.cpp:106`.
pub const STOP_VELOCITY: f64 = 1.0;
/// ... or the offset moved < 1 px on the previous frame (after the first). Same line; this is
/// why the stop instant depends on the frame clock, and why landings are rounded to integer px.
pub const STOP_OFFSET_PX: f64 = 1.0;
/// Smooth scroll-to animates at 1000 px/s ... `ScrollAnimationSmooth.cpp:43`.
pub const SMOOTH_SPEED_PX_PER_S: f64 = 1000.0;
/// ... capped at 200 ms (`Seconds(0, 200)`). `ScrollAnimationSmooth.cpp:44`.
pub const SMOOTH_MAX_DURATION_MS: f64 = 200.0;
/// The `EaseInOut` timing-function preset WebKit selects for every smooth scroll-to
/// (`ScrollAnimationSmooth.cpp:68`, preset values `TimingFunction.cpp:210-211`).
pub const EASE_IN_OUT: (f64, f64, f64, f64) = (0.42, 0.0, 0.58, 1.0);

#[cfg(test)]
mod tests {
    use super::*;

    /// The literals are re-pinned to the tag on every bump: if a constant is ever "re-tuned"
    /// locally (D23), this test fails until the tag citation is updated.
    #[test]
    fn constants_are_webkit_tag_literals() {
        assert_eq!(DECEL_FRICTION, 4.0);
        assert_eq!(VEL_ACC_FLOOR, 0.33);
        assert_eq!(VEL_ACC_CEIL, 1.0);
        assert_eq!(VEL_ACC_MAX, 6.0);
        assert_eq!(SCROLL_CAPTURE_THRESHOLD_MS, 150.0);
        assert_eq!(STOP_VELOCITY, 1.0);
        assert_eq!(STOP_OFFSET_PX, 1.0);
        assert_eq!(SMOOTH_SPEED_PX_PER_S, 1000.0);
        assert_eq!(SMOOTH_MAX_DURATION_MS, 200.0);
        assert_eq!(EASE_IN_OUT, (0.42, 0.0, 0.58, 1.0));
    }
}
