//! `scroller` — the scroll physics core, now an exact port of WebKitGTK 2.52.6's kinetic
//! scrolling and smooth scroll-to (chunk K1): drag tracking feeds WebKit's 150 ms momentum
//! history, release starts WebKit's `PerAxisData` closed-form fling with WebKit's
//! re-flick accumulation, and programmatic scroll-to uses WebKit's `ScrollAnimationSmooth`
//! duration + `EaseInOut` curve. Files/lines cited in `kinetic.rs`, `unit_bezier.rs` and
//! `scroll_tuning.rs` are `webkitgtk-2.52.6` at `github.com/WebKit/WebKit`.
//!
//! ## No bounce (audit A-2, owner D37-Q4 resolved)
//! WebKitGTK 2.52.6 has NO rubber-band overscroll on any region — `ScrollableArea` clamps at
//! the scroll extents everywhere (that is why `ScrollAnimationKinetic.cpp:98-104` exists at
//! all). The invented `Overscroll::Rubber` mode and its settle physics are deleted; content
//! stops dead at 0 / max on every region.
//!
//! ## Determinism
//! Time advances in fixed `TICK_MS` quanta; the animations are SERVICED once every
//! `FRAME_MS` of that clock (WebKit advances scrolling animations on the display-frame pump,
//! not per physics tick). The fling is a closed form in frame index (`exp` of an exact
//! product) and the tween is a deterministic Newton/bisection solve, so the same event
//! stream with the same `step` times yields bit-identical `top` values in-process — what
//! makes the replay harness in `tests/input_scroller.rs` a real gate.
//!
//! ## No WebKit artefacts (owner rule D32)
//! Nothing waits, warms or pre-rolls because WebKitGTK was slow. A fling starts on the
//! first frame after release, a catch takes effect on the same event that delivers it, and
//! an animated scroll-to is exactly WebKit's ≤200 ms tween, no longer and no shorter.
use super::kinetic::{self, PerAxisData, ScrollHistory};
use super::scroll_tuning as tune;
use super::tap::SCROLL_EPS_PX;
use super::unit_bezier::ease_in_out_progress;
use super::xevents::InputEvent;

/// One wheel notch in px (F3d-c): the X11 legacy-button wheel has no delta, and the kiosk
/// adopts the Chromium/WebKit one-notch order (1 wheel notch = 120 delta units ≈ 3 lines ≈
/// 100 px). The exact per-device delta belongs to the smooth-gesture work; every consumer here
/// only needs "a notch moves and clamps like any other programmatic scroll".
pub const WHEEL_NOTCH_PX: f64 = 100.0;

/// An active finger/button drag. Velocity is NOT tracked here: WebKit derives it from the
/// timestamped delta history at release (`ScrollAnimationKinetic.cpp:135-154`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Drag {
    /// `top` when the down landed — the tap primitive's `scrolledSinceDown` reference.
    down_top: f64,
    last_y: f64,
    last_t: u64,
}

/// The in-flight kinetic fling (`ScrollAnimationKinetic::PerAxisData` + the frame index it
/// has been serviced at; elapsed is always `frames * FRAME_MS`, which keeps the closed form
/// bit-deterministic on our virtual frame clock).
#[derive(Debug, Clone)]
struct Fling {
    data: PerAxisData,
    frames: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Tween {
    from: f64,
    to: f64,
    /// Display frames serviced so far; elapsed is `services * FRAME_MS` EXACTLY (multiplication,
    /// not accumulated adds) so the solve inputs — and the completion instant — are bit-
    /// deterministic, same convention as `Fling::frames`.
    services: u32,
    dur_ms: f64,
}

/// The caller-side record WebKit keeps for `accumulateVelocityFromPreviousGesture`
/// (`ScrollAnimationKinetic.cpp:237-254`): the last fling that STARTED, as given to
/// `startAnimatedScrollWithInitialVelocity` (`:156-199`): start time, initial offset and the
/// (already-accumulated) initial velocity fed to `PerAxisData`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LastGesture {
    start_ms: f64,
    x0: f64,
    v0: f64,
}

/// The scroll physics state for ONE scroll region.
#[derive(Debug, Clone)]
pub struct Scroller {
    content_h: f64,
    viewport_h: f64,
    max: f64,
    /// Displayed scrollTop, always the value the renderer would apply.
    top: f64,
    drag: Option<Drag>,
    /// The 150 ms momentum sample window, fed by drag moves (`:121-128`).
    history: ScrollHistory,
    fling: Option<Fling>,
    tween: Option<Tween>,
    last_gesture: Option<LastGesture>,
    /// First finger down drives the scroll (touch.js `e.touches[0]` semantics).
    active_touch: Option<u32>,
    pointer_down: bool,
    scrolled_since_down: bool,
    last_step_ms: u64,
    acc_ms: u64,
    /// Virtual display-frame accumulator: animations are serviced once per `FRAME_MS`.
    frame_acc: f64,
}

impl Scroller {
    pub fn new(content_h: f64, viewport_h: f64) -> Scroller {
        let max = max_scroll(content_h, viewport_h);
        Scroller {
            content_h, viewport_h, max,
            top: 0.0,
            drag: None, history: ScrollHistory::default(),
            fling: None, tween: None, last_gesture: None,
            active_touch: None, pointer_down: false, scrolled_since_down: false,
            last_step_ms: 0, acc_ms: 0, frame_acc: 0.0,
        }
    }

    // ---- reads ---------------------------------------------------------------------
    /// Current scrollTop (px, from the content top). Integer right after a fling lands —
    /// WebKit rounds the kinetic landing offset (`:107`).
    pub fn top(&self) -> f64 { self.top }
    /// Largest legal scrollTop; 0 when the content is not taller than the viewport.
    pub fn max(&self) -> f64 { self.max }
    pub fn content_h(&self) -> f64 { self.content_h }
    pub fn viewport_h(&self) -> f64 { self.viewport_h }
    /// True while a drag, kinetic fling or animated scroll-to is in progress.
    pub fn is_moving(&self) -> bool {
        self.drag.is_some() || self.fling.is_some() || self.tween.is_some()
    }
    /// True only while a finger/button drag is live (an idle-auto-return must not interrupt one).
    pub fn dragging(&self) -> bool { self.drag.is_some() }
    /// Carry an in-flight gesture/animation over from the scroller this one replaces (a scene
    /// rebuild, F2a): the finger is still down, so dropping the drag would freeze the list
    /// mid-scroll. Extents are re-pinned to the new content height the way WebKit re-queries
    /// `scrollExtentsForAnimation`.
    pub fn resume(&mut self, old: &Scroller) {
        self.top = old.top.clamp(0.0, self.max);
        self.drag = old.drag;
        self.history = old.history.clone();
        self.fling = old.fling.clone().map(|mut f| { f.data.set_bounds(0.0, self.max); f });
        self.tween = old.tween.map(|mut t| { t.to = t.to.clamp(0.0, self.max); t });
        self.last_gesture = old.last_gesture.map(|g| LastGesture { x0: g.x0.clamp(0.0, self.max), ..g });
        self.pointer_down = old.pointer_down;
        self.active_touch = old.active_touch;
        self.last_step_ms = old.last_step_ms;
        self.acc_ms = old.acc_ms;
        self.scrolled_since_down = old.scrolled_since_down;
        // Keep the display-frame phase: rebuilding mid-fling must not shift the service
        // instants, or the trace diverges (the resume test pins this).
        self.frame_acc = old.frame_acc;
    }
    /// A kinetic fling is coasting (a catch clears it, so D5 can log the distinction).
    pub fn flinging(&self) -> bool { self.fling.is_some() }
    /// The tap primitive's `scrolledSinceDown()`: |top − top-at-down| > `SCROLL_EPS_PX`.
    /// Reset on every down, so a tap can ask this at release and cancel correctly.
    pub fn scrolled_since_down(&self) -> bool { self.scrolled_since_down }

    // ---- layout --------------------------------------------------------------------
    /// Content or viewport changed (rotation, reflow, a list growing). Keeps `top` legal
    /// and pulls any in-flight tween/fling inside the new extents.
    pub fn set_metrics(&mut self, content_h: f64, viewport_h: f64) {
        self.content_h = content_h;
        self.viewport_h = viewport_h;
        self.max = max_scroll(content_h, viewport_h);
        if let Some(tw) = self.tween {
            self.tween = Some(Tween { to: tw.to.min(self.max), ..tw });
        }
        if let Some(f) = self.fling.as_mut() { f.data.set_bounds(0.0, self.max); }
        if let Some(g) = self.last_gesture {
            self.last_gesture = Some(LastGesture { x0: g.x0.min(self.max), ..g });
        }
        self.top = self.top.clamp(0.0, self.max);
    }

    // ---- gesture input -------------------------------------------------------------
    /// Press: starts a drag, stops a fling dead (the catch — WebKit's `stop()` commits the
    /// fractional offset), drops a tween, re-bases `scrolled_since_down`, and starts a fresh
    /// momentum window (`clearScrollHistory`, `:130-133`).
    pub fn on_down(&mut self, t_ms: u64, y: f64) {
        if !y.is_finite() { return; }
        self.fling = None;
        self.tween = None;
        self.history.clear();
        self.drag = Some(Drag { down_top: self.top, last_y: y, last_t: t_ms });
        self.scrolled_since_down = false;
    }

    /// Finger move: scrollTop follows the finger 1:1 (finger down ⇒ top decreases), hard
    /// clamped at both bounds like `ScrollableArea`; every delta goes into the momentum
    /// window raw, as WebKit appends wheel events (`:121-128`).
    pub fn on_move(&mut self, t_ms: u64, y: f64) {
        if !y.is_finite() { return; }
        let Some(mut d) = self.drag else { return };
        let dy = y - d.last_y;
        self.follow(dy);
        self.history.append(t_ms as f64, dy);
        d.last_y = y;
        d.last_t = t_ms;
        if (self.top - d.down_top).abs() > SCROLL_EPS_PX { self.scrolled_since_down = true; }
        self.drag = Some(d);
    }

    /// Release: fold the final position in, then the WebKit gesture-start path
    /// (`startAnimatedScrollWithInitialVelocity`, `:156-199`): mean velocity over the 150 ms
    /// window (`:135-154`), stacked on the previous fling's decayed velocity
    /// (`:237-254` + the lambda at `:171-181`). A zero window mean means no fling (`:163`) —
    /// there is no minimum-fling threshold beyond WebKit's own.
    pub fn on_up(&mut self, t_ms: u64, y: f64) {
        if !y.is_finite() { return; }
        let Some(d) = self.drag.take() else { return };
        if y != d.last_y {
            self.follow(y - d.last_y);
            self.history.append(t_ms as f64, y - d.last_y);
        }
        let raw_v = self.history.compute_velocity(); // :163 (isZero check below)
        if raw_v == 0.0 { return; }
        let prev = match self.last_gesture {
            Some(g) => kinetic::decayed_previous_velocity(g.start_ms, g.x0, g.v0, t_ms as f64, 0.0, self.max),
            None => 0.0,
        };
        let v = kinetic::accumulate_velocity(raw_v, prev);
        if self.max <= 0.0 { return; } // short content: no extents to animate inside
        self.last_gesture = Some(LastGesture { start_ms: t_ms as f64, x0: self.top, v0: v });
        self.fling = Some(Fling { data: PerAxisData::new(0.0, self.max, self.top, v), frames: 0 });
        self.frame_acc = 0.0;
    }

    /// Feed one D4 event. First finger down owns the scroll; touch-emulated pointer events
    /// are already filtered upstream, and motion with no button held is ignored.
    pub fn handle(&mut self, ev: &InputEvent) {
        match ev {
            InputEvent::TouchBegin { id, y, t_ms, .. } => {
                if self.active_touch.is_none() {
                    self.active_touch = Some(*id);
                    self.on_down(*t_ms, *y);
                }
            }
            InputEvent::TouchUpdate { id, y, t_ms, .. } => {
                if self.active_touch == Some(*id) { self.on_move(*t_ms, *y); }
            }
            InputEvent::TouchEnd { id, y, t_ms, .. } => {
                if self.active_touch == Some(*id) {
                    self.active_touch = None;
                    self.on_up(*t_ms, *y);
                }
            }
            InputEvent::PointerDown { y, t_ms, .. } => {
                if !self.pointer_down { self.pointer_down = true; self.on_down(*t_ms, *y); }
            }
            InputEvent::PointerMove { button, y, t_ms, .. } => {
                // XI2 motion carries the last-pressed button; 0 is a plain hover move,
                // which must never scroll (the D4 decoder documents this split).
                if self.pointer_down && *button != 0 { self.on_move(*t_ms, *y); }
            }
            InputEvent::PointerUp { y, t_ms, .. } => {
                if self.pointer_down { self.pointer_down = false; self.on_up(*t_ms, *y); }
            }
            InputEvent::Wheel { up, .. } => self.on_wheel(*up),
            InputEvent::Key { .. } => {}
        }
    }

    /// One wheel notch over this region (F3d-c). X11's legacy-button wheel carries no delta, so
    /// a notch scrolls `WHEEL_NOTCH_PX` — the Chromium/WebKit one-notch order (120 delta units,
    /// ~3 lines) — through the SAME clamped `scroll_to` every other programmatic scroll uses,
    /// so the wheel cannot overshoot `[0, max]` any more than a drag can.
    pub fn on_wheel(&mut self, up: bool) {
        let d = if up { -WHEEL_NOTCH_PX } else { WHEEL_NOTCH_PX };
        self.scroll_to(self.top + d, false);
    }

    /// Programmatic scroll — `ScrollAnimationSmooth::startAnimatedScrollToDestination`
    /// ported: destination clamped into extents, duration = min(|Δ| / 1000 px/s, 200 ms)
    /// (`ScrollAnimationSmooth.cpp:103-107`), `EaseInOut` curve (`:68`), instant when
    /// already there (`:61-63`). A live gesture or fling is cancelled.
    pub fn scroll_to(&mut self, target: f64, animated: bool) {
        if !target.is_finite() { return; }
        let to = target.clamp(0.0, self.max); // :59 constrainedBetween
        self.drag = None;
        self.active_touch = None;
        self.pointer_down = false;
        self.fling = None;
        self.tween = None;
        let dist = (to - self.top).abs(); // :104 euclidianDistance, single axis
        let dur_ms = (dist / tune::SMOOTH_SPEED_PX_PER_S * 1000.0).min(tune::SMOOTH_MAX_DURATION_MS);
        if animated && dist > 0.0 && dur_ms > 0.0 {
            self.tween = Some(Tween { from: self.top, to, services: 0, dur_ms });
            self.frame_acc = 0.0;
        } else {
            self.top = to;
        }
    }

    // ---- time ----------------------------------------------------------------------
    /// Advance to `now_ms` and return the current scrollTop. Whole `TICK_MS` quanta run;
    /// the remainder is held in the accumulator, so step cadence does not change physics.
    pub fn step(&mut self, now_ms: u64) -> f64 {
        // F3d-c: bounded catch-up. The host clock is epoch-scale, so a scroller's very first
        // step sees dt = the whole epoch (1e12 ms) — 4e11 idle quanta, minutes of frozen loop.
        // Animation only ever services real time (a fling converges well under one second of
        // quanta; idle ticks are no-ops), so dropping catch-up beyond 1 s changes no physics
        // any test depends on and turns the landmine into a 250-tick skip.
        let dt = now_ms.saturating_sub(self.last_step_ms).min(1000);
        self.last_step_ms = now_ms;
        self.acc_ms += dt;
        while self.acc_ms >= tune::TICK_MS {
            self.acc_ms -= tune::TICK_MS;
            self.tick();
        }
        self.top
    }

    fn tick(&mut self) {
        if self.fling.is_none() && self.tween.is_none() {
            self.frame_acc = 0.0; // no animation to service; don't bank phase
            return;
        }
        self.frame_acc += tune::TICK_MS as f64;
        while self.frame_acc >= tune::FRAME_MS {
            self.frame_acc -= tune::FRAME_MS;
            self.service_frame();
        }
    }

    /// One display frame of the animation pump (`serviceAnimation` for each active type).
    fn service_frame(&mut self) {
        if let Some(f) = self.fling.as_mut() {
            f.frames += 1;
            // Closed form at exact frame multiples of FRAME_MS (`:94-96` via PerAxisData).
            let v = f.data.animate_scroll(f.frames as f64 * tune::FRAME_MS / 1000.0);
            // ScrollableArea commits through scrollTo: never past the extents, even by the
            // half-up rounding of the landing snap (`:107`).
            self.top = f.data.offset().clamp(0.0, self.max);
            if v == 0.0 { self.fling = None; } // :106-109 stop rule
        }
        if let Some(mut tw) = self.tween {
            tw.services += 1;
            let elapsed_ms = tw.services as f64 * tune::FRAME_MS; // :121 m_startTime-based elapsed
            let fraction = (elapsed_ms / tw.dur_ms).min(1.0); // :125 clamped at endTime
            if elapsed_ms >= tw.dur_ms {
                // fraction 1 → progress 1 within solver epsilon; ScrollableArea commits the
                // destination exactly when the animation ends (:128-133 + didEnd commit).
                self.top = tw.to;
                self.tween = None;
            } else {
                let p = ease_in_out_progress(fraction, tw.dur_ms / 1000.0); // :126
                self.top = (tw.from + (tw.to - tw.from) * p).clamp(0.0, self.max);
                self.tween = Some(tw);
            }
        }
    }

    // ---- internals -----------------------------------------------------------------
    /// Drag follow: `top -= finger dy`, hard clamped at both extents like `ScrollableArea`.
    fn follow(&mut self, dy: f64) {
        self.top = if self.max <= 0.0 { 0.0 } else { (self.top - dy).clamp(0.0, self.max) };
    }
}

fn max_scroll(content_h: f64, viewport_h: f64) -> f64 {
    if !content_h.is_finite() || !viewport_h.is_finite() { return 0.0; }
    (content_h - viewport_h).max(0.0)
}
