// anim — the T1 tween driver: exact CSS timing functions (easing), a fixed-timestep animation
// clock with an injectable time source that tweens scene item opacity/colour with damage-limited,
// byte-exact repaints through the existing partial-repaint path (clock), and its first consumer,
// the A09 compliment message fade (message).
//
// Frame loop contract (main loop):
//   1. `MessageFade::begin` (or `AnimDriver::add`) queues tweens;
//   2. paint immediately, then whenever `next_wake()` fires (or never again if it is None — idle
//      schedules no frames, so there is no busy loop):
//   3. `let (scene, rects) = driver.paint_frame(&base);`
//   4. `replay.repaint(&scene, &rects);` — the exact partial-repaint path — then present `rects`.
// Never `update()` a tweened variant: animated items keep their source content hash by design,
// so hash-diff damage would (correctly) see no change; damage comes from the animated bboxes.
pub mod chorewheel;
pub mod clock;
pub mod easing;
pub mod message;
pub mod tfx;

pub use chorewheel::{result_scene, spin_backdrop_from, spin_backdrop_rect, spin_easing, spin_target_degrees, wheel_from_dl, wheel_groups, ChoreWheelSpin, SpinPhase, WheelGeom, WheelGroups, DRIFT_MS, DRIFT_SCALE, FALLBACK_MS, LABEL_MS, LABEL_PULSE_OPACITY, LABEL_PULSE_SCALE, POP_MS, POP_OPACITY, POP_SCALE, POINTER_MS, POINTER_ROT, POINTER_Y, SPIN_MS, SPIN_STEP_MS, SPIN_TURNS};
pub use tiny_skia::Transform; // re-exported: tests and callers build/inspect item matrices
pub use clock::{AnimDriver, Fill, ManualClock, Prop, TimeFn, Tween, lerp_color, now_ms};
pub use easing::{Easing, Jump};
pub use message::{FadeConfig, FadeMode, FadePhase, MessageFade, clock_safe_delay_ms};
pub use tfx::{Origin, Tfx, matrix_angle, matrix_scale, matrix_translate};
