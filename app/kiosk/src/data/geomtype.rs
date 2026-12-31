//! F3b-4c — the two resolved GEOMETRY preferences: a faithful port of the `rowHeight` /
//! `sidebarWidth` branch of `applyDashboardTypographySettings`
//! (`app/ui/js/settings-runtime.js:277` — `for (const k of ["rowHeight","sidebarWidth"]) if
//! (Number.isFinite(+s[k])) CONFIG[k] = +s[k];`) and the two custom-property writes at `:282-283`
//! (`--dash-rowheight-preference` / `--dash-sidebarwidth-preference`, both in px). Defaults come
//! from `settings-runtime.js:10` (`rowHeight: 210, sidebarWidth: 380`).
//!
//! FX79 adds the two COUNT preferences of the same settings file (`weeksBelow`,
//! `weatherForecastMaxDays`): they size no box, they decide how many day rows the agenda and the
//! weather readers emit — both are layout inputs of the sidebar column, so they resolve here with
//! the px preferences instead of being re-read at each call site (see [`GeomType`]).
//!
//! These are GEOMETRY preferences, not typography: `app/ui/css/dashboard/base.css` feeds each one
//! straight into a tier clamp —
//! `--rowheight: clamp(var(--tier-rowheight-min), var(--dash-rowheight-preference), var(--tier-rowheight-max))`
//! and the same shape for `--sidebarwidth` — so the value stored here is the RAW preference and the
//! CLAMP lives where the tier bounds live (`layout::calendar::cal_geom::row_height`,
//! `layout::calendar::agenda_geom::sidebar_width`). This type must never clamp.
//!
//! Acceptance mirrors JS `+s[k]`: a JSON number (int or float) is taken as-is, a JSON string that
//! parses as a finite number is taken (JS coerces `"240"` and even `" 240.5 "`), and anything else
//! — absent, `null`, a bool, an array, a junk string, or a value that is not finite — leaves the
//! shipped default, exactly like `Number.isFinite(+s[k])` rejecting the write.
use super::model::Settings;
use serde_json::Value;

/// `CONFIG.rowHeight` (`settings-runtime.js:10`) — the `--dash-rowheight-preference` default.
pub const DEFAULT_ROW_HEIGHT_PX: f64 = 210.0;
/// `CONFIG.sidebarWidth` (`settings-runtime.js:10`) — the `--dash-sidebarwidth-preference` default.
pub const DEFAULT_SIDEBAR_WIDTH_PX: f64 = 380.0;

/// The two raw geometry preferences as the settings file states them (unclamped — see the header),
/// plus FX79's two resolved COUNT preferences — the settings that change how many rows a reader
/// emits rather than how big one is:
/// * `agenda_weeks_below` — `CONFIG.weeksBelow` (`config-defaults.js:27`, Control "Calendar ahead"
///   capped 2..=16, `control-navigation.js:26`). The agenda renderer takes its horizon as
///   `Math.max(1, Math.round(Number(CONFIG.weeksBelow) || 8)) * 7` days
///   (`calendar-agenda.js:62`, `layout::calendar::agenda::visible_days`), i.e. the SAME weeks the
///   calendar grid plans its rows below the current week with (`Settings::calendar_weeks`), so the
///   two readers cannot disagree about how far ahead "the plan" reaches.
/// * `wx_forecast_days` — `CONFIG.weatherForecastMaxDays` (`config-defaults.js:36`, default 16),
///   resolved as `Math.max(1, Number(v) || 16)` exactly like `weather-now.js:64` and
///   `calendar-grid.js:38` read it. In the browser this ceiling is applied to `WX.daily` itself by
///   the blend (`weather-blend.js:257`), so BOTH the `#wx14` strip and the calendar cells' weather
///   chips see a daily array cut to this many days; the kiosk paints the server's merge, which is
///   sized by the server's own provider config, so it must apply the window itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeomType {
    /// `--dash-rowheight-preference` in px: the calendar week-row height the tier clamp consumes.
    pub row_height_px: f64,
    /// `--dash-sidebarwidth-preference` in px: the sidebar column width the tier clamp consumes.
    pub sidebar_width_px: f64,
    /// FX79: the agenda's horizon in weeks below the current week (clamped 2..=16, like the grid).
    pub agenda_weeks_below: i64,
    /// FX79: the weather daily window in days (`max(1, weatherForecastMaxDays)`).
    pub wx_forecast_days: i64,
    /// `CONFIG.clock24`: the event-time format. A layout input, because `6:30 AM` is wider than `06:30`.
    pub clock24: bool,
}

/// FX79: `settings-runtime.js:11` ships `weeksBelow: 10` — the agenda horizon at the stock settings.
pub const DEFAULT_WEEKS_BELOW: i64 = 10;
/// FX79: `config-defaults.js:36` ships `weatherForecastMaxDays: 16` — the stock daily window.
pub const DEFAULT_WEATHER_FORECAST_MAX_DAYS: i64 = 16;

/// `+s[k]` + `Number.isFinite`: JSON number as-is, numeric string coerced, everything else `None`.
/// (`Number` also accepts hex/exponent forms Rust's `parse` rejects; a string that fails to parse
/// keeps the default, which is the same net effect 1.5.26 has for a junk value — no write.)
fn js_number(v: &Value) -> Option<f64> {
    let x = match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    };
    x.filter(|v| v.is_finite())
}

impl GeomType {
    /// Resolve from the raw settings JSON (`calendarText*` is read the same way in
    /// `data::caltype::from_settings` — `Settings` has no field for these keys).
    pub fn from_settings(s: &Settings) -> GeomType {
        GeomType {
            row_height_px: js_number(s.raw.get("rowHeight").unwrap_or(&Value::Null)).unwrap_or(DEFAULT_ROW_HEIGHT_PX),
            sidebar_width_px: js_number(s.raw.get("sidebarWidth").unwrap_or(&Value::Null)).unwrap_or(DEFAULT_SIDEBAR_WIDTH_PX),
            // FX79: the same clamp the calendar grid plans with (`Settings::calendar_weeks`, 2..=16),
            // so the agenda horizon and the grid's weeks-below window are one value.
            agenda_weeks_below: s.calendar_weeks().1,
            // FX79: `Math.max(1, Number(v) || 16)`: a missing key is the 16 default (`Settings` already
            // carries it), and 0 is the 1-day minimum (FX75/Q27), never "unbounded".
            wx_forecast_days: s.weather_forecast_max_days.max(1) as i64,
            clock24: s.clock24,
        }
    }
}

impl Default for GeomType {
    /// The shipped defaults (210 / 380, 10 weeks, 16 days) — exactly the numbers the layout call
    /// sites hardcoded before F3b-4c/FX79, so an untouched device build stays byte-identical.
    fn default() -> GeomType {
        GeomType {
            row_height_px: DEFAULT_ROW_HEIGHT_PX,
            sidebar_width_px: DEFAULT_SIDEBAR_WIDTH_PX,
            agenda_weeks_below: DEFAULT_WEEKS_BELOW,
            wx_forecast_days: DEFAULT_WEATHER_FORECAST_MAX_DAYS,
            clock24: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::calendar::agenda_geom::sidebar_width;
    use crate::layout::calendar::cal_geom::{row_height, tier_tokens};
    use serde_json::json;

    fn g(v: serde_json::Value) -> GeomType {
        GeomType::from_settings(&Settings::from_value(&v))
    }

    /// Defaults: absent keys, an empty settings object, and `GeomType::default()` all land on the
    /// `settings-runtime.js:10` numbers the layout hardcoded before F3b-4c.
    #[test]
    fn defaults_are_the_pinned_constants() {
        let d = GeomType::default();
        assert_eq!((d.row_height_px, d.sidebar_width_px), (210.0, 380.0));
        assert_eq!(g(json!({})), d, "empty settings object: the defaults");
        assert_eq!(g(json!(null)), d, "no settings at all: the defaults");
        assert_eq!(g(json!({"rowHeight": 240})).sidebar_width_px, 380.0, "one key set keeps the other default");
        assert_eq!(g(json!({"sidebarWidth": 300})).row_height_px, 210.0, "one key set keeps the other default");
    }

    /// JSON numbers — integers AND fractions — are accepted as-is (`+s[k]` is the identity).
    #[test]
    fn json_numbers_are_taken_as_is() {
        for ok in [240.0f64, 210.0, 168.5, 96.0, 1000.0, 0.0, -20.0, 1e3] {
            assert_eq!(g(json!({"rowHeight": ok})).row_height_px, ok, "rowHeight {ok} is a finite JSON number");
        }
        for ok in [420.0f64, 380.0, 275.25, 240.0, 0.0, -1.5] {
            assert_eq!(g(json!({"sidebarWidth": ok})).sidebar_width_px, ok, "sidebarWidth {ok} is a finite JSON number");
        }
        // JSON INTEGERS (the shape the settings file actually stores) land on the same f64.
        assert_eq!(g(json!({"rowHeight": 240_i64})).row_height_px, 240.0, "a JSON int is taken as-is");
        assert_eq!(g(json!({"sidebarWidth": 420_u64})).sidebar_width_px, 420.0, "a JSON uint is taken as-is");
    }

    /// Numeric STRINGS are coerced by JS `+` (`"240"`, `" 240.5 "`, `"1e2"`) and survive the
    /// `Number.isFinite` guard, so the setting reaches the layout.
    #[test]
    fn numeric_strings_are_coerced_like_js() {
        for (s, want) in [("240", 240.0f64), (" 240 ", 240.0), ("168.5", 168.5), ("1e2", 100.0), ("-3", -3.0), ("0", 0.0)] {
            assert_eq!(g(json!({"rowHeight": s})).row_height_px, want, "+\"{s}\" === {want}");
        }
        for (s, want) in [("420", 420.0f64), (" 300.5 ", 300.5), ("2e2", 200.0)] {
            assert_eq!(g(json!({"sidebarWidth": s})).sidebar_width_px, want, "+\"{s}\" === {want}");
        }
    }

    /// Anything JS `+` turns into NaN — or that is not a scalar at all — fails
    /// `Number.isFinite(+s[k])`, so NO write happens and the default stays.
    #[test]
    fn junk_keeps_the_default() {
        for bad in [json!(""), json!("  "), json!("abc"), json!("240px"), json!("24 0"), json!(null), json!(true), json!(false), json!([240]), json!({"v":240})] {
            assert_eq!(g(json!({"rowHeight": bad.clone()})).row_height_px, 210.0, "rowHeight {bad} is not a finite number");
        }
        for bad in [json!("380px"), json!(null), json!(true), json!([])] {
            assert_eq!(g(json!({"sidebarWidth": bad.clone()})).sidebar_width_px, 380.0, "sidebarWidth {bad} is not a finite number");
        }
        // serde_json cannot even represent Infinity/NaN, so the closest witness is a string that
        // parses to a non-finite f64: JS `+\"Infinity\"` is Infinity, which isFinite rejects.
        for s in ["inf", "infinity", "NaN", "nan"] {
            assert!(!s.trim().parse::<f64>().map(f64::is_finite).unwrap_or(false), "\"{s}\" must not be accepted as finite");
            assert_eq!(g(json!({"rowHeight": s})).row_height_px, 210.0, "\"{s}\" keeps the default");
        }
    }

    /// FX79: the two COUNT preferences read the settings model, not the raw JSON: `weeksBelow` is
    /// clamped exactly like the grid (`Settings::calendar_weeks`, 2..=16) and
    /// `weatherForecastMaxDays` keeps its 1-day floor (FX75/Q27), so a hand-edited 0 is one day and
    /// never "unbounded".
    #[test]
    fn count_preferences_follow_the_model_reader() {
        let d = GeomType::default();
        assert_eq!((d.agenda_weeks_below, d.wx_forecast_days), (10, 16), "the shipped defaults");
        assert_eq!(g(json!({})), d, "an empty settings object resolves to the same defaults");
        assert_eq!(g(json!({"weeksBelow": 2})).agenda_weeks_below, 2);
        assert_eq!(g(json!({"weeksBelow": 16})).agenda_weeks_below, 16);
        assert_eq!(g(json!({"weeksBelow": 40})).agenda_weeks_below, 16, "the Control card's upper bound");
        assert_eq!(g(json!({"weeksBelow": 0})).agenda_weeks_below, 2, "the Control card's lower bound");
        assert_eq!(g(json!({"weatherForecastMaxDays": 3})).wx_forecast_days, 3);
        assert_eq!(g(json!({"weatherForecastMaxDays": 0})).wx_forecast_days, 1, "0 is the 1-day minimum");
        assert_eq!(g(json!({"weatherForecastMaxDays": 40})).wx_forecast_days, 40, "no ceiling here: the reader min()s with the payload");
    }

    /// Clamping is NOT this type's job: the resolved value stays the raw preference, and the tier
    /// bounds only ever apply inside the layout functions (base.css's `clamp()` shape).
    #[test]
    fn clamping_is_the_layout_functions_job() {
        let big = g(json!({"rowHeight": 900, "sidebarWidth": 420}));
        assert_eq!(big.row_height_px, 900.0, "a huge preference is stored raw — no clamp here");
        assert_eq!(big.sidebar_width_px, 420.0, "a wide preference is stored raw — no clamp here");
        // base tier: rowheight 150..280, sidebarwidth 300..520; compact: 132..168 / 280..340.
        assert_eq!(row_height(&tier_tokens("base"), big.row_height_px), 280.0, "base tier clamps 900 -> its max");
        assert_eq!(row_height(&tier_tokens("compact"), 240.0), 168.0, "compact tier clamps 240 -> its max");
        assert_eq!(row_height(&tier_tokens("compact"), 20.0), 132.0, "and up to its min");
        assert_eq!(sidebar_width("base", 420.0), 420.0, "420 is inside the base range");
        assert_eq!(sidebar_width("compact", 420.0), 340.0, "compact clamps 420 -> 340");
        assert_eq!(sidebar_width("base", 40.0), 300.0, "base clamps 40 -> 300");
        // The DEFAULT preference is already inside every tier range it is used in, which is why the
        // default build is unaffected by the clamp being reached at all.
        assert_eq!(row_height(&tier_tokens("base"), 210.0), 210.0);
        assert_eq!(row_height(&tier_tokens("compact"), 210.0), 168.0, "the 210 default DOES clamp to 168 at compact — pre-existing, unchanged");
        assert_eq!(sidebar_width("base", 380.0), 380.0);
        assert_eq!(sidebar_width("compact", 380.0), 340.0, "the 380 default DOES clamp to 340 at compact — pre-existing, unchanged");
    }
}
