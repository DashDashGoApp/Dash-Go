// MessageFade — the driver's first consumer, matrix row A09 (#comptext compliment fade).
//
// 1.5.26 behaviour (app/ui, commit ca1f051), reproduced here:
//   rotateCompliment (messages-rotation.js:18-63): out leg opacity 1→0 for `--compfade`
//   (complimentFadeMs, clamped 0..5000, default 750; 0 = instant swap), then the text swap,
//   then the in leg 0→1 for the same duration. Non-lite easing `ease-in-out`
//   (sidebar-weather-messages.css:138); lite `steps(var(--compfade-steps), jump-end)`
//   (lite-dashboard.css:53-61). In 1.5.26 the step count comes from WebKit's present-budget probe
//   (messages-fit.js:338-344): N = clamp(2, round(fadeMs / clamp(presentBudgetMs, 60, 400)), 15).
//   Hidden owner mode liteMessageFade=color fades `color` ease-in-out to transparent
//   (.comp-fading{color:transparent}); color-stepped = steps(6, jump-none) on `color`
//   (lite-dashboard.css:62-70). Lite + showSeconds aligns the swap onto the clock tick and nudges
//   the start 60–120 ms past a second boundary (clockSafeComplimentDelay, messages-fit.js:386-395)
//   — kept as clock_safe_delay_ms() below; scheduling (which tick to aim at) stays with the caller.
//
// Native deviations (documented, deliberate):
//   * The web swap lands one rAF after the out leg ends (plus render verification); the native
//     driver performs the swap exactly at out-leg end and starts the in leg immediately. The legs
//     are then back-to-back and the whole sequence is 2 × fadeMs. The rAF gap was compositor
//     plumbing, not visible timing: the element sits at opacity 0 across it either way.
//   * Lite step count (plan D28, owner): the stepped *shape* stays, but it is no longer tied to
//     WebKit's present budget — steps are paced at the native fade frame interval:
//     N = clamp(2, round(fadeMs / LITE_STEP_MS), LITE_MAX_STEPS) → 23 steps at the 750 ms default
//     (WebKit today: 4). A deliberate smoothness gain; a native fade frame costs 6–8 ms on the dev device.
use std::sync::Arc;

use super::clock::{AnimDriver, Tween};
use super::easing::{Easing, Jump};
use crate::render::{Item, Scene};

/// Native lite fade step pacing (D28): ~30 fps.
pub const LITE_STEP_MS: f64 = 33.0;
/// Upper bound on lite steps (D28): 5000 ms / 33 ≈ 152 would be pointless; 60 keeps long fades at ≥ 12 fps.
pub const LITE_MAX_STEPS: f64 = 60.0;

/// The visible value of a message item when the fade hides it.
const HIDDEN_OPACITY: f32 = 0.0;
/// CSS `transparent` for the color-fade modes.
const TRANSPARENT: [f32; 4] = [0.0, 0.0, 0.0, 0.0];

/// Which property the fade animates (liteMessageFade; "opacity" is the default and the
/// only mode the fade contract asserts on).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FadeMode {
    /// element opacity (both lite and non-lite; the lite variant is stepped)
    Opacity,
    /// text colour → transparent, ease-in-out (hidden owner mode "color")
    Color,
    /// text colour → transparent in steps(6, jump-none) (hidden owner mode "color-stepped")
    ColorStepped,
}

/// Fade configuration, mirroring the settings.json surface.
#[derive(Clone, Copy, Debug)]
pub struct FadeConfig {
    /// `complimentFadeMs` — already clamped by complimentFadeValueMs (0..=5000; 0 = instant).
    pub fade_ms: i64,
    /// lite profile names {lite, zero2, low, low-power} (config-runtime.js:6-11).
    pub lite: bool,
    pub mode: FadeMode,
}

impl Default for FadeConfig {
    fn default() -> FadeConfig {
        FadeConfig { fade_ms: 750, lite: false, mode: FadeMode::Opacity }
    }
}

impl FadeConfig {
    /// complimentFadeValueMs (messages-fit.js:323): finite → clamp 0..5000 rounded; else 750.
    pub fn clamp_fade_ms(raw: f64) -> i64 {
        if raw.is_finite() { raw.round().clamp(0.0, 5000.0) as i64 } else { 750 }
    }

    /// Lite step count (D28): 0 fade → 0; else clamp(2, round(fadeMs / LITE_STEP_MS), LITE_MAX_STEPS).
    /// Rust's f64::round is half-away-from-zero, equal to JS Math.round for these positive values.
    pub fn step_count(&self) -> u32 {
        if self.fade_ms <= 0 { return 0; }
        (self.fade_ms as f64 / LITE_STEP_MS).round().clamp(2.0, LITE_MAX_STEPS) as u32
    }

    /// The easing both legs use for this configuration (lite-dashboard.css:53-70).
    pub fn leg_easing(&self) -> Easing {
        match self.mode {
            FadeMode::Color => Easing::EaseInOut,
            FadeMode::ColorStepped => Easing::Steps(6, Jump::None),
            FadeMode::Opacity if self.lite => Easing::Steps(self.step_count(), Jump::End),
            FadeMode::Opacity => Easing::EaseInOut,
        }
    }
}

/// clockSafeComplimentDelay (messages-fit.js:386-395): hold the fade start 60–120 ms past a
/// second boundary when lite + showSeconds, so the whole fade window shares no present with a
/// clock tick. `align` = CONFIG.showSeconds && lite. Only the pure delay math lives here;
/// aiming the rotation timer at the next clock tick (clockAfterTickAt) remains caller-side.
pub fn clock_safe_delay_ms(delay_ms: i64, now_ms: i64, align: bool) -> i64 {
    let delay = delay_ms.max(500);
    if !align { return delay; }
    let projected = (now_ms + delay).rem_euclid(1000);
    if !(60..=120).contains(&projected) { delay + (1000 - projected) + 60 } else { delay }
}

/// A09 in the native kiosk: an out-leg → text-swap → in-leg sequence over one or more message
/// items. begin() adds the tweens to a caller-owned AnimDriver; frames come from the driver's
/// normal paint_frame path (damage = union of both message variants' bboxes).
pub struct MessageFade {
    cfg: FadeConfig,
    /// indices of the message item(s) in the base scene (usually one #comptext item)
    items: Vec<usize>,
    /// the replacement items swapped in at the out/in boundary, aligned with `items`
    next: Vec<Arc<Item>>,
    started_ms: Option<i64>,
}

impl MessageFade {
    pub fn new(cfg: FadeConfig, items: Vec<usize>, next: Vec<Arc<Item>>) -> MessageFade {
        assert_eq!(items.len(), next.len(), "one replacement item per message item");
        MessageFade { cfg, items, next, started_ms: None }
    }
    pub fn cfg(&self) -> &FadeConfig { &self.cfg }

    /// Add this fade's tweens at `now`: out leg [now, now+D), then (delay D, duration D) in leg
    /// carrying the replacement items. D = 0 → a single zero-duration swap (instant swap, one frame).
    /// Out and in legs share the configured easing exactly like the CSS transition does on the web.
    pub fn begin(&mut self, driver: &mut AnimDriver, base: &Scene, now: i64) {
        let d = self.cfg.fade_ms.max(0);
        let ease = self.cfg.leg_easing();
        self.started_ms = Some(now);
        for (&idx, rep) in self.items.iter().zip(&self.next) {
            let it = &base.items[idx];
            match self.cfg.mode {
                FadeMode::Opacity => {
                    let vis = it.opacity();
                    driver.add(Tween::opacity(idx, vis, HIDDEN_OPACITY, now, d, ease));
                    driver.add(Tween::opacity(idx, HIDDEN_OPACITY, vis, now, d, ease)
                        .with_delay(d).with_replace(rep.clone()));
                }
                FadeMode::Color | FadeMode::ColorStepped => {
                    let vis = it.color().unwrap_or([255.0, 255.0, 255.0, 1.0]);
                    driver.add(Tween::color(idx, vis, TRANSPARENT, now, d, ease));
                    driver.add(Tween::color(idx, TRANSPARENT, vis, now, d, ease)
                        .with_delay(d).with_replace(rep.clone()));
                }
            }
        }
    }

    /// Where the sequence stands at `now` (test/observability aid).
    pub fn phase(&self, now: i64) -> FadePhase {
        match self.started_ms {
            None => FadePhase::Idle,
            Some(t0) => {
                let d = self.cfg.fade_ms.max(0);
                if now < t0 { FadePhase::Idle }
                else if now < t0 + d { FadePhase::Out }
                else if now < t0 + 2 * d { FadePhase::In }
                else { FadePhase::Shown }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FadePhase { Idle, Out, In, Shown }
