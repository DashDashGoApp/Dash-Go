//! F3b-4a — the calendar EVENT-CHIP's resolved typography: a faithful port of the calendar branch
//! of `applyDashboardTypographySettings` (`app/ui/js/settings-runtime.js:110-117`):
//! `--dash-calendar-event-font` (:112, the area-Calendar SANS slot of `render::fontpresets`),
//! `--dash-calendar-event-weight` (:113, the validated `calendarTextWeight`) and
//! `--dash-calendar-event-size-offset` (:114, the validated `calendarTextSize` written as `Npx` —
//! fractional steps like `-0.5px` are real). The validation is `dashboardTypographyNumber`
//! (:61-71): the allowed grids `calendarTextSize:[-1,-0.5,0,0.5,1]` /
//! `calendarTextWeight:[400,600,700,800,900]`, anything else falls back to the defaults 0 / 700
//! (`DASHBOARD_TYPOGRAPHY_DEFAULTS` :66-67). The CSS consumers are
//! `app/ui/css/dashboard/calendar.css:97` (`.ev`: family + the `calc(--event-title-size + offset)`
//! size + weight), `:115` (`.spanbar`), `:137` (`.ev .etitle`: same calc, inherits the family) and
//! the narrow-media `:21-22` rows (shadowed by `:137/:124` — the `-2px` never applies,
//! capture-proven in `cal_chip::chip_sizes`). `.ev .t` (`:136`) keeps the mono font/time size and
//! weight 600: the three settings never touch it.
use super::model::Settings;
use crate::render::fontpresets::FontSettings;
use serde_json::Value;

/// `DASHBOARD_TYPOGRAPHY_NUMERIC_VALUES.calendarTextSize` (`settings-runtime.js:61`) — note the
/// HALF steps: the offset reaches CSS as `calc(... + 0.5px)`, so it is a real `f64`, not an int.
pub const CAL_SIZE_GRID: [f64; 5] = [-1.0, -0.5, 0.0, 0.5, 1.0];

/// The calendar chip's resolved CSS typography: the font-size offset, the `.ev`/`.etitle` weight,
/// and the `--dash-calendar-event-font` stack.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CalType {
    /// `--dash-calendar-event-size-offset` as px — added to the captured `.etitle` size and fed
    /// into `chip_sizes`/`ClampCtx.size_offset` so chip HEIGHTS track the offset too.
    pub size_offset: f64,
    /// `--dash-calendar-event-weight` (the validated `calendarTextWeight`).
    pub weight: u32,
    /// `--dash-calendar-event-font` (the area-Calendar slot — always the effective preset's SANS).
    pub stack: &'static str,
}

impl CalType {
    /// Resolve from settings. `calendarTextSize`/`calendarTextWeight`/`calendarTextFont` have NO
    /// `Settings` field (`model.rs` is at its line budget), so they are read from the raw settings
    /// JSON like `WxType`/`MsgType`: sizes as JSON numbers on the allowed grid (`Value::as_f64`,
    /// so integer JSON `-1`/`0`/`1` land on the grid too), weights as JSON integers on the allowed
    /// list — anything else falls back to the 0 / 700 defaults (`dashboardTypographyNumber`).
    /// The stack is the area-Calendar slot of a `FontSettings` built from the REAL `fontPreset` +
    /// `calendarTextFont` (reuses `FontSettings::area_stacks()` — no preset table here).
    pub fn from_settings(s: &Settings) -> CalType {
        let size_offset = match s.raw.get("calendarTextSize").and_then(Value::as_f64) {
            Some(v) if CAL_SIZE_GRID.contains(&v) => v,
            _ => 0.0,
        };
        let weight = match s.raw.get("calendarTextWeight").and_then(Value::as_i64) {
            Some(v @ (400 | 600 | 700 | 800 | 900)) => v as u32,
            _ => 700,
        };
        let cal_font = s.raw.get("calendarTextFont").and_then(Value::as_str).map(str::to_string);
        let fs = FontSettings { font_preset: s.font_preset.clone(), calendar_text_font: cal_font, ..Default::default() };
        CalType { size_offset, weight, stack: fs.area_stacks().calendar }
    }
}

impl Default for CalType {
    /// The shipped defaults: offset 0 / weight 700 / the `default` preset's SANS slot — exactly
    /// the constants `calendar.rs` hardcoded before F3b-4a (`preset_stacks("default").0`, the
    /// `ClampCtx { size_offset: 0, weight: 700 }`), so the default build stays byte-identical.
    fn default() -> CalType {
        CalType::from_settings(&Settings::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::fontpresets::{preset_stacks, FONT_PRESETS};
    use serde_json::json;

    fn ct(v: serde_json::Value) -> CalType {
        CalType::from_settings(&Settings::from_value(&v))
    }

    /// `calendarTextSize` (`settings-runtime.js:61,66,71`): the grid is HALF-stepped
    /// (-1, -0.5, 0, 0.5, 1); anything off-grid, non-numeric or absent falls back to 0.
    #[test]
    fn size_grid_and_fallback() {
        for ok in [-1.0f64, -0.5, 0.0, 0.5, 1.0] {
            assert_eq!(ct(json!({ "calendarTextSize": ok })).size_offset, ok, "size {ok} is on the grid");
        }
        // integers land on the grid through as_f64 exactly like JS `Number(0)` === 0
        assert_eq!(ct(json!({ "calendarTextSize": -1 })).size_offset, -1.0, "integer -1 is on the grid");
        for bad in [json!(2), json!(-2), json!(0.25), json!(-0.75), json!(1.5), json!("0.5"), json!("1"), json!(null), json!(true), json!([1])] {
            assert_eq!(ct(json!({ "calendarTextSize": bad })).size_offset, 0.0, "size {bad} must fall back to 0");
        }
        assert_eq!(ct(json!({})).size_offset, 0.0, "absent key: the 0 default");
    }

    /// `calendarTextWeight` (`settings-runtime.js:61,66,70`): allowed 400/600/700/800/900 — note
    /// the calendar grid SKIPS 500/850 (unlike clock/weather); anything else falls back to 700.
    #[test]
    fn weight_grid_and_fallback() {
        for ok in [400u64, 600, 700, 800, 900] {
            assert_eq!(ct(json!({ "calendarTextWeight": ok })).weight, ok as u32, "weight {ok} is in the allowed list");
        }
        for bad in [500u64, 850, 450, 300, 0, 901] {
            assert_eq!(ct(json!({ "calendarTextWeight": bad })).weight, 700, "weight {bad} must fall back to 700");
        }
        for bad in [json!("700"), json!(700.5), json!(null), json!(true)] {
            assert_eq!(ct(json!({ "calendarTextWeight": bad })).weight, 700, "weight {bad} must fall back to 700");
        }
        assert_eq!(ct(json!({})).weight, 700, "absent key: the 700 default");
    }

    /// The stack (`settings-runtime.js:112`): the area-Calendar slot is ALWAYS the effective
    /// preset's SANS slot; an explicit `calendarTextFont` pick beats the global `fontPreset`;
    /// an unknown raw key lands on the default SANS slot (`area_stack`'s raw-key quirk).
    #[test]
    fn stack_follows_the_calendar_area_rules() {
        assert_eq!(ct(json!({})).stack, FONT_PRESETS[0].1, "no settings: the default preset's SANS slot");
        assert!(ct(json!({ "calendarTextFont": "readable" })).stack.contains("Atkinson Hyperlegible"), "readable -> its sans stack");
        assert_eq!(ct(json!({ "fontPreset": "rounded" })).stack, FONT_PRESETS[2].1, "no explicit pick: the rounded preset's sans slot");
        assert_eq!(ct(json!({ "fontPreset": "rounded", "calendarTextFont": "default" })).stack, FONT_PRESETS[0].1, "explicit calendarTextFont default beats a rounded fontPreset");
        assert_eq!(ct(json!({ "calendarTextFont": "mono" })).stack, FONT_PRESETS[4].1, "a mono pick still uses the MONO preset's SANS slot");
        assert_eq!(ct(json!({ "calendarTextFont": "bogus" })).stack, FONT_PRESETS[0].1, "unknown raw key -> the default SANS slot");
        assert_eq!(ct(json!({ "fontPreset": "bogus" })).stack, FONT_PRESETS[0].1, "unknown global key -> the default SANS slot");
    }

    /// `CalType::default()` = 0.0 / 700 / the `default` preset's SANS slot — the pre-F3b-4a
    /// constants (`preset_stacks("default").0`, `ClampCtx { size_offset: 0, weight: 700 }`), so
    /// the untouched device build is byte-identical.
    #[test]
    fn default_reproduces_the_pinned_constants() {
        let d = CalType::default();
        assert_eq!(d.size_offset, 0.0);
        assert_eq!(d.weight, 700);
        assert_eq!(d.stack, FONT_PRESETS[0].1);
        assert_eq!(d.stack, preset_stacks("default").0, "the paint path compares the stack against the default preset's sans");
    }
}
