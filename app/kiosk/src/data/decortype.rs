//! F3g — the `seasonalDecor` VISUAL setting resolved ONCE per build (the D41/F3b pattern: a
//! typed value per pass, never a raw settings read per item).
//!
//! 1.5.26 sources:
//! * the three values are the keys of `SEASONAL_DECOR_MODES` (`settings-runtime.js:50-54`):
//!   `off` (default, `config-defaults.js:107`), `subtle` ("five quiet static SVG accents"),
//!   `standard` ("up to ten … including Lite").
//! * `settings-runtime.js:271` admits a persisted value only when it is one of those keys, and the
//!   Control picker's `visualChoice(SEASONAL_DECOR_MODES, value, "off")` (`:192`) falls back to
//!   `off` for anything else — so an unknown/empty/absent name IS `off`, never a third state.
//! * the count per mode is `SEASONAL_DECOR_COUNTS` (`calendar-seasonal-decor.js:19`: subtle 5,
//!   standard 10) and the subtle-only class is `decor-subtle` (there is no `decor-standard`).
use serde_json::Value;

use super::model::Settings;

/// `SEASONAL_DECOR_MODES` — the three settable values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecorMode {
    Off,
    Subtle,
    Standard,
}

impl DecorMode {
    /// The string the settings file carries and `seasonalDecorSignature()` embeds (`"<mode>:<kind>"`).
    pub fn key(self) -> &'static str {
        match self {
            DecorMode::Off => "off",
            DecorMode::Subtle => "subtle",
            DecorMode::Standard => "standard",
        }
    }

    /// `SEASONAL_DECOR_MODES[s.seasonalDecor] ? value : "off"` (`settings-runtime.js:271`, `:192`).
    pub fn parse(s: &str) -> DecorMode {
        match s {
            "subtle" => DecorMode::Subtle,
            "standard" => DecorMode::Standard,
            _ => DecorMode::Off,
        }
    }
}

/// The resolved setting for one build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecorType {
    pub mode: DecorMode,
}

/// `seasonalDecor` exactly as 1.5.26 resolves it: `SETTINGS.seasonalDecor || CONFIG.seasonalDecor
/// || "off"` (`calendar-seasonal-decor.js:27-30`), admitted only when the persisted value is a key
/// of `SEASONAL_DECOR_MODES` (`settings-runtime.js:50-54,271`). The shipped default and every
/// missing/empty/unknown value are `off` (`config-defaults.js:107`, `settings-runtime.js:192`).
pub fn seasonal_decor_mode(raw: &Value) -> &str {
    match raw.get("seasonalDecor") {
        Some(Value::String(s)) if matches!(s.as_str(), "subtle" | "standard") => s.as_str(),
        _ => "off",
    }
}

impl DecorType {
    pub fn from_settings(s: &Settings) -> Self {
        DecorType { mode: DecorMode::parse(seasonal_decor_mode(&s.raw)) }
    }
}
