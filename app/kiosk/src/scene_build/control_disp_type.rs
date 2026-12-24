//! F22d — the Display page's **Dashboard display** card body (`#ctrldashboarddisplay`), 1:1 with
//! `control-dashboard-typography.js` + `control/display-weather.css`'s `renderCtrlDashboardDisplay`.
//!
//! `renderCtrlDashboardDisplay` (`control-display-weather.js:11-21`) puts TWO children in the host:
//! the typography editor (`renderCtrlDashboardTypography`, `control-dashboard-typography.js:60-92`,
//! a `section.dashboard-typography` it PREPENDS into the host so it is the first `section` child)
//! and the `actionGroup("Clock & footer", …, "displaygroup grid-3-provider")` whose three actions
//! are `caction`s (`:16-20`). The brief for this chunk named "sidebar + agenda toggles"; the frozen
//! JS has none — the toggles are Clock format (`CONFIG.clock24`), Weather units
//! (`CONFIG.tempUnit`) and Clock seconds (`CONFIG.showSeconds`), and those are what is painted.
use crate::data::model::Settings;

/// One `DASHBOARD_TYPOGRAPHY_TARGETS` row (`control-dashboard-typography.js:4-9`).
pub(crate) struct Target {
    pub label: &'static str,
    pub detail: &'static str,
    /// Settings keys: `(size, weight, font)` (`keys:{size,weight,font}`).
    pub keys: (&'static str, &'static str, &'static str),
    pub sizes: &'static [(f64, &'static str)],
    pub weights: &'static [(f64, &'static str)],
}

const CAL_SIZES: [(f64, &str); 5] = [(-1.0, "Compact"), (-0.5, "Small"), (0.0, "Default"), (0.5, "Large"), (1.0, "Extra large")];
const CAL_WEIGHTS: [(f64, &str); 5] = [(400.0, "Light"), (600.0, "Regular"), (700.0, "Default"), (800.0, "Strong"), (900.0, "Bold")];
const STD_SIZES: [(f64, &str); 5] = [(-2.0, "Compact"), (-1.0, "Small"), (0.0, "Default"), (1.0, "Large"), (2.0, "Extra large")];
const STD_WEIGHTS: [(f64, &str); 5] = [(400.0, "Light"), (500.0, "Regular"), (600.0, "Default"), (700.0, "Strong"), (800.0, "Bold")];
const MSG_WEIGHTS: [(f64, &str); 5] = [(600.0, "Light"), (700.0, "Regular"), (800.0, "Default"), (850.0, "Strong"), (900.0, "Bold")];

/// The four targets in `Object.entries` order (`:5-8`).
pub(crate) const TARGETS: [Target; 4] = [
    Target { label: "Calendar events", detail: "Event cards, multiday bars, and agenda titles.", keys: ("calendarTextSize", "calendarTextWeight", "calendarTextFont"), sizes: &CAL_SIZES, weights: &CAL_WEIGHTS },
    Target { label: "Clock & date", detail: "Sidebar date and main time.", keys: ("clockTextSize", "clockTextWeight", "clockTextFont"), sizes: &STD_SIZES, weights: &STD_WEIGHTS },
    Target { label: "Weather text", detail: "Current conditions and forecast rows.", keys: ("weatherTextSize", "weatherTextWeight", "weatherTextFont"), sizes: &STD_SIZES, weights: &STD_WEIGHTS },
    Target { label: "Rotating messages", detail: "Bottom message text; fitting still protects long messages.", keys: ("messageTextSize", "messageTextWeight", "messageTextFont"), sizes: &STD_SIZES, weights: &MSG_WEIGHTS },
];

/// `DASHBOARD_TYPOGRAPHY_FONT_CHOICES` (`:10`).
pub(crate) const FONTS: [(f64, &str); 5] = [(0.0, "System"), (0.0, "Rounded"), (0.0, "Default"), (0.0, "Readable"), (0.0, "Mono")];
pub(crate) const FONT_KEYS: [&str; 5] = ["system", "rounded", "default", "readable", "mono"];

pub(crate) fn num_of(s: &Settings, key: &str) -> f64 {
    match key {
        "calendarTextSize" => s.raw.get("calendarTextSize").and_then(|v| v.as_f64()).unwrap_or(0.0),
        "calendarTextWeight" => s.raw.get("calendarTextWeight").and_then(|v| v.as_f64()).unwrap_or(700.0),
        "clockTextSize" | "weatherTextSize" | "messageTextSize" => s.raw.get(key).and_then(|v| v.as_f64()).unwrap_or(0.0),
        "clockTextWeight" | "weatherTextWeight" => s.raw.get(key).and_then(|v| v.as_f64()).unwrap_or(600.0),
        _ => s.raw.get(key).and_then(|v| v.as_f64()).unwrap_or(800.0),
    }
}

pub(crate) fn font_of(s: &Settings, key: &str) -> &'static str {
    let own = s.raw.get(key).and_then(|v| v.as_str());
    let name = own.unwrap_or(s.font_preset.as_str());
    FONT_KEYS.iter().copied().find(|k| *k == name).unwrap_or("default")
}
