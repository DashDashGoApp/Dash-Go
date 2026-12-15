//! F3g-display — the two DISPLAY-MODE settings resolved ONCE per build (D41: a typed value per
//! pass, never a raw settings read per frame). They are not section inputs: both act on the frame
//! AFTER the scene is composed, so nothing here touches a section fingerprint.
//!
//! 1.5.26 sources, exactly as ported:
//! * NIGHT DIM — `nightDimOpacity(hour, alerts)` (`display-health.js:130-136`):
//!   `if((settings&&settings.nightDimEnabled===false)||!nd||!nd.level||nd.level>=1)return 0;`
//!   `const active=nd.start>nd.end?(hour>=nd.start||hour<nd.end):(hour>=nd.start&&hour<nd.end);`
//!   `return active?Math.max(0,Math.min(.92,1-Number(nd.level))):0;`
//!   So the value domain is `start`/`end` = LOCAL hours (0..=23 from `getHours()`, compared
//!   numerically with no rounding or validation — a fractional or out-of-range hour is used raw)
//!   and `level` = the brightness floor, 0..1. `level` falsy (0/-0) or `>=1` disables dimming
//!   ("1 or null disables", `config-defaults.js:115`); a NEGATIVE level is truthy in JS, so it
//!   yields `1-level > 1` and lands on the 0.92 ceiling. The window WRAPS past midnight: with
//!   `start>end` the test is `hour>=start||hour<end` (start inclusive, end exclusive) — so the
//!   shipped 23→4 covers hours 23, 0, 1, 2, 3 and NOT 4. `start===end` takes the non-wrap branch
//!   (`hour>=s && hour<e`) and is therefore NEVER active — not "all day". `end` is exclusive
//!   throughout, so the end hour itself is undimmed.
//! * PIXEL SHIFT — `applyPixelShift` (`display-health.js:146-165`): a 20-entry integer
//!   `SHIFT_PATTERN`, `_shiftStep++` then `SHIFT_PATTERN[step%20]` clamped to ±`maxPx`, applied as
//!   `document.body.style.transform="translate(x px,y px)"` once per minute. `maxPx` is
//!   `Math.max(1,CONFIG.pixelShift|0)` — never 0, so a `0` preference still shifts by 1 px.
//!
//! BOTH SWITCHES ARE ON BY DEFAULT, exactly as 1.5.26 ships them: `settings-runtime.js:9` seeds
//! `SETTINGS` with `nightDimEnabled:true, pixelShiftEnabled:true`, and the resolvers keep the
//! switch on for anything except an explicit `false` — `nightDimEnabled: SETTINGS.nightDimEnabled
//! !== false` (`settings-runtime.js:324`) and the same `!== false` reading for `pixelShiftEnabled`.
//! So a MISSING settings payload, a null, or any non-boolean value resolves ON; only a literal
//! `false` turns a mode off. The window/step size come from `config-defaults.js:111,116`
//! (`pixelShift: 2`, `nightDim: {start:23, end:4, level:0.45}`), i.e. the shipped the dev device dims 55%
//! black from 23:00–04:00 and nudges 2 px every minute.
//!
//! Determinism is unchanged: the modes are driven by the FRAME's own clock (`host.epoch_ms()`, the
//! same instant the clock text is built for) and never by `SystemTime::now`, so a fixed host clock
//! replays the identical dim/offset.
use serde_json::Value;

use crate::layout::scroll_policy::js_num;

use super::model::Settings;

/// The shipped `nightDim` window (`config-defaults.js:116`: `{ start: 23, end: 4, level: 0.45 }`).
pub const DEFAULT_NIGHT_DIM: (f64, f64, f64) = (23.0, 4.0, 0.45);
/// The shipped `pixelShift` (`config-defaults.js:111`), px.
pub const DEFAULT_SHIFT_PX: f64 = 2.0;
/// `Math.min(.92, 1-level)` — the ceiling a negative `level` saturates on (`display-health.js:135`).
pub const MAX_DIM_OPACITY: f64 = 0.92;
/// `SHIFT_PATTERN` (`display-health.js:151-152`), verbatim: a closed 20-step loop that returns to
/// `(0,0)` (index 0), so the whole body drifts around a ±maxPx square and comes back.
pub const SHIFT_PATTERN: [(i32, i32); 20] = [
    (0, 0), (1, 0), (2, 0), (2, 1), (2, 2), (1, 2), (0, 2), (-1, 2), (-2, 2), (-2, 1),
    (-2, 0), (-2, -1), (-2, -2), (-1, -2), (0, -2), (1, -2), (2, -2), (2, -1), (1, 1), (-1, -1),
];

/// `nightDim` + `nightDimEnabled` as 1.5.26 resolves them for one build.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NightDim {
    /// `nightDimEnabled !== false` (`settings-runtime.js:324`): ON unless the key is literally false.
    pub enabled: bool,
    /// Local hour the window opens, INCLUSIVE (`nd.start`).
    pub start: f64,
    /// Local hour the window closes, EXCLUSIVE (`nd.end`).
    pub end: f64,
    /// Brightness floor, 0..1; `1-level` is the black overlay's opacity (`display-health.js:135`).
    pub level: f64,
}

impl NightDim {
    /// `nd.start>nd.end ? (hour>=start||hour<end) : (hour>=start&&hour<end)` — the wrap test
    /// (`display-health.js:134`). `start===end` lands in the second branch and is never active.
    pub fn active(&self, hour: f64) -> bool {
        if !(self.start.is_finite() && self.end.is_finite()) {
            return false;
        }
        if self.start > self.end {
            hour >= self.start || hour < self.end
        } else {
            hour >= self.start && hour < self.end
        }
    }

    /// The translucent black the overlay paints, 0..=0.92 (`display-health.js:130-136`). The
    /// `!nd.level` guard is `level == 0` here: JS falsiness on a number is exactly `0`/`-0`/NaN,
    /// and NaN cannot reach this struct (`js_num` never yields it from JSON).
    pub fn opacity(&self, hour: f64) -> f32 {
        if !self.enabled || self.level == 0.0 || self.level.is_nan() || self.level >= 1.0 {
            return 0.0;
        }
        if !self.active(hour) {
            return 0.0;
        }
        (1.0 - self.level).clamp(0.0, MAX_DIM_OPACITY) as f32
    }
}

/// `pixelShift` + `pixelShiftEnabled`: the burn-in nudge's step size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelShift {
    /// `pixelShiftEnabled !== false`, shipped `true` (`settings-runtime.js:9`): ON unless false.
    pub enabled: bool,
    /// `Math.max(1, pixelShift|0)`: at least 1 px, so the pattern always bites.
    pub max_px: i32,
}

impl PixelShift {
    /// `shiftOffset(step,maxPx)` (`display-health.js:153-158`): `SHIFT_PATTERN[step%20]`, each axis
    /// clamped to ±maxPx. `step` is the JS `_shiftStep` counter AFTER its `++`, i.e. the first
    /// applied step is 1 → `(1,0)`, and step 0 is the untranslated frame.
    pub fn offset(&self, step: u64) -> (i32, i32) {
        if !self.enabled {
            return (0, 0);
        }
        let px = self.max_px.max(1);
        let (x, y) = SHIFT_PATTERN[(step % SHIFT_PATTERN.len() as u64) as usize];
        (x.clamp(-px, px), y.clamp(-px, px))
    }
}

/// The resolved display modes for one build.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayType {
    pub night: NightDim,
    pub shift: PixelShift,
}

/// `nightDim`: the settings object when it IS an object (`CONFIG.nightDim`, whose shipped default
/// is 23→4 @ 0.45), else that default. A partial object keeps JS semantics — a missing key is
/// `undefined`, and `js_num(null)` = 0 makes the window empty / the level falsy, i.e. inert.
fn night_dim(raw: &Value) -> NightDim {
    let enabled = enabled_unless_false(raw, "nightDimEnabled");
    let (mut start, mut end, mut level) = DEFAULT_NIGHT_DIM;
    if let Some(Value::Object(o)) = raw.get("nightDim") {
        let g = |k: &str| js_num(o.get(k).unwrap_or(&Value::Null));
        start = g("start");
        end = g("end");
        level = g("level");
    }
    NightDim { enabled, start, end, level }
}

/// `pixelShift` (`CONFIG.pixelShift`, default 2) through `Math.max(1, x|0)`; `|0` truncates toward
/// zero and maps NaN to 0, which is Rust's `as i32` for every value a JSON number can hold.
fn pixel_shift(raw: &Value) -> PixelShift {
    let enabled = enabled_unless_false(raw, "pixelShiftEnabled");
    let px = raw.get("pixelShift").map_or(DEFAULT_SHIFT_PX, js_num);
    PixelShift { enabled, max_px: (px as i32).max(1) }
}

/// `SETTINGS[k] !== false` (`settings-runtime.js:324`, seeded `true` at `:9`): a missing key, a
/// null, a string, a number — anything but a literal JSON `false` — leaves the mode ON.
fn enabled_unless_false(raw: &Value, key: &str) -> bool {
    !matches!(raw.get(key), Some(Value::Bool(false)))
}

impl DisplayType {
    pub fn from_raw(raw: &Value) -> DisplayType {
        DisplayType { night: night_dim(raw), shift: pixel_shift(raw) }
    }

    pub fn from_settings(s: &Settings) -> DisplayType {
        DisplayType::from_raw(&s.raw)
    }
}

impl Default for DisplayType {
    /// An absent settings payload = the shipped defaults: both modes ON, `nightDim` 23→4 @ 0.45,
    /// `pixelShift` 2 px (`config-defaults.js:111,116`).
    fn default() -> DisplayType {
        DisplayType::from_raw(&Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shipped defaults (EMPTY settings raw): both modes are ON, as 1.5.26 ships them.
    #[test]
    fn empty_settings_ship_both_modes_on() {
        let d = DisplayType::default();
        assert_eq!(d, DisplayType::from_raw(&Value::Null));
        assert_eq!(d, DisplayType::from_raw(&serde_json::json!({})), "an empty payload is the defaults");
        assert_eq!((d.night.enabled, d.shift.enabled), (true, true), "settings-runtime.js:9,324");
        assert_eq!(
            (d.night.start, d.night.end, d.night.level),
            DEFAULT_NIGHT_DIM,
            "config-defaults.js:116"
        );
        assert_eq!(d.shift.max_px, 2, "config-defaults.js:111 `pixelShift: 2`");
    }

    /// 23:30 local sits inside the shipped 23→4 window, so the default build dims to `1-level`
    /// (0.55); 12:00 is outside it and is NOT dimmed — the same build, only the clock differs.
    #[test]
    fn default_night_dim_follows_the_shipped_window() {
        let d = DisplayType::default();
        assert_eq!(d.night.opacity(23.5), 0.55_f32, "23:30 → a 0.55 black overlay");
        assert_eq!(d.night.opacity(12.0), 0.0, "12:00 → no overlay");
        for h in [23.0, 0.0, 3.99] {
            assert_eq!(d.night.opacity(h), 0.55_f32, "{h} is inside 23→4");
        }
        for h in [4.0, 12.0, 22.99] {
            assert_eq!(d.night.opacity(h), 0.0, "{h} is outside 23→4");
        }
    }

    /// Only a literal `false` disables: a missing key, a null and a non-boolean all stay ON.
    #[test]
    fn explicit_false_disables_and_everything_else_does_not() {
        let off = DisplayType::from_raw(&serde_json::json!({ "nightDimEnabled": false }));
        assert!(!off.night.enabled);
        assert_eq!(off.night.opacity(23.5), 0.0, "an explicit false dims nothing");
        assert!(off.shift.enabled, "the other switch is untouched");
        for v in [serde_json::json!(null), serde_json::json!(true), serde_json::json!("false"), serde_json::json!(0)] {
            let d = DisplayType::from_raw(&serde_json::json!({ "nightDimEnabled": v }));
            assert!(d.night.enabled, "nightDimEnabled={v} must resolve ON (`!== false`)");
        }
    }

    /// `pixelShiftEnabled` defaults on and `pixelShift` defaults to 2; false stops the nudge.
    #[test]
    fn default_pixel_shift_is_two_px_and_false_disables() {
        let d = DisplayType::default();
        assert!(d.shift.enabled);
        assert_eq!(d.shift.max_px, 2);
        assert_eq!(d.shift.offset(0), (0, 0), "step 0 = the untranslated frame");
        assert_eq!(d.shift.offset(1), (1, 0), "the first minute tick nudges by 1 px");
        assert_eq!(d.shift.offset(2), (2, 0));

        let off = DisplayType::from_raw(&serde_json::json!({ "pixelShiftEnabled": false }));
        assert!(!off.shift.enabled);
        for s in 0..40 {
            assert_eq!(off.shift.offset(s), (0, 0), "step {s} must not move with the switch off");
        }
        for v in [serde_json::json!(null), serde_json::json!(true), serde_json::json!("x")] {
            let d = DisplayType::from_raw(&serde_json::json!({ "pixelShiftEnabled": v }));
            assert!(d.shift.enabled, "pixelShiftEnabled={v} must resolve ON (`!== false`)");
        }
    }

    /// `start===end` is the EMPTY window even with the shipped switch ON: never all day.
    #[test]
    fn empty_window_never_dims_even_when_enabled() {
        let d = DisplayType::from_raw(&serde_json::json!({ "nightDim": { "start": 6, "end": 6, "level": 0.45 } }));
        assert!(d.night.enabled);
        for h in 0..24 {
            assert_eq!(d.night.opacity(h as f64), 0.0, "start==end must not dim {h}:00");
        }
    }

    /// The window test table: wrap, boundaries (start inclusive / end exclusive), equal start=end.
    #[test]
    fn window_wraps_and_boundaries_are_half_open() {
        let n = |s: f64, e: f64| NightDim { enabled: true, start: s, end: e, level: 0.5 };
        let w = n(23.0, 4.0);
        assert!(!w.active(22.0) && w.active(23.0) && w.active(0.0) && w.active(3.99) && !w.active(4.0));
        let d = n(8.0, 17.0);
        assert!(!d.active(7.99) && d.active(8.0) && d.active(16.99) && !d.active(17.0));
        assert!(!n(6.0, 6.0).active(6.0), "start==end is the empty window, never all day");
        assert!(!n(6.0, 6.0).active(0.0));
    }
}
