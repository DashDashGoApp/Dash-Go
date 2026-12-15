//! T6-wire — the `displaySleep*` preferences resolved ONCE per settings payload (D41 shape,
//! like `data::idletype` / `data::caltype`): the three keys the display-sleep client reads
//! (`ui/js/settings-display-sleep.js:32-40`, tag v1.5.26).
//!
//! # Defaults
//! `settings-runtime.js:12` ships `displaySleepEnabled:false, displaySleepOff:"22:30",
//! displaySleepOn:"06:00"` in the `SETTINGS` default object, so a settings file without the keys
//! behaves exactly like one that spells those values out: display sleep is OFF by default.
//! `settings-runtime.js:350-352` normalises a falsy value back to the same defaults when it
//! re-posts the settings (`SETTINGS.displaySleepOff||"22:30"`), so an empty string is the
//! default here too. A non-string value cannot come from the Control panel (the inline time
//! editor validates `^([01]?\d|2[0-3]):[0-5]\d$`, `control-navigation.js:70`) and falls back as
//! well; an unparseable-but-present string is kept verbatim, because the JS `minutesOfDay`
//! returns null for it and the client then never sleeps (`settings-display-sleep.js:1-5,7`).
use serde_json::Value;

use super::model::Settings;
use crate::kiosk::displaysleep::Schedule;

/// `displaySleepOff` default (`settings-runtime.js:12`).
pub const DEFAULT_OFF: &str = "22:30";
/// `displaySleepOn` default (`settings-runtime.js:12`).
pub const DEFAULT_ON: &str = "06:00";
/// `displaySleepEnabled` default (`settings-runtime.js:12`) — the feature ships OFF.
pub const DEFAULT_ENABLED: bool = false;

/// The three settings keys the display-sleep client consumes, already defaulted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplaySleepPrefs {
    /// `SETTINGS.displaySleepEnabled` (`!!`, :33/:39/:113).
    pub enabled: bool,
    /// `SETTINGS.displaySleepOff` (:37).
    pub off: String,
    /// `SETTINGS.displaySleepOn` (:38).
    pub on: String,
}

impl Default for DisplaySleepPrefs {
    fn default() -> DisplaySleepPrefs {
        DisplaySleepPrefs { enabled: DEFAULT_ENABLED, off: DEFAULT_OFF.into(), on: DEFAULT_ON.into() }
    }
}

/// One clock string: a present, non-empty string is kept verbatim (an unparseable one is the
/// caller's business — `parse_clock_minutes` returns None and the range test is false, exactly
/// like `minutesOfDay` returning null); anything else is the shipped default.
fn clock_str(raw: &Value, key: &str, default: &str) -> String {
    match raw.get(key) {
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        _ => default.to_string(),
    }
}

impl DisplaySleepPrefs {
    /// Resolve from the raw settings JSON (`DashboardData.settings.raw`).
    pub fn from_raw(raw: &Value) -> DisplaySleepPrefs {
        DisplaySleepPrefs {
            // `!!SETTINGS.displaySleepEnabled` — only a truthy value enables it.
            enabled: raw.get("displaySleepEnabled").map(|v| match v {
                Value::Bool(b) => *b,
                Value::Null => DEFAULT_ENABLED,
                Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
                Value::String(s) => !s.is_empty() && s != "0" && s != "false",
                _ => true,
            }).unwrap_or(DEFAULT_ENABLED),
            off: clock_str(raw, "displaySleepOff", DEFAULT_OFF),
            on: clock_str(raw, "displaySleepOn", DEFAULT_ON),
        }
    }

    /// The D41 shape: resolve from the typed settings section (it keeps the raw JSON).
    pub fn from_settings(s: &Settings) -> DisplaySleepPrefs {
        DisplaySleepPrefs::from_raw(&s.raw)
    }

    /// The pure machine's schedule — `[enabled, off, on]` (`settings-display-sleep.js:32-40`).
    pub fn schedule(&self) -> Schedule {
        Schedule::new(self.enabled, &self.off, &self.on)
    }

    /// `displaySleepScheduleSignature()` (:32-34) — what the machine compares to decide a
    /// schedule change resets `DISPLAY_SLEEP_WAKE_OVERRIDE`.
    pub fn signature(&self) -> String {
        self.schedule().signature()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults_are_the_shipped_ones() {
        let p = DisplaySleepPrefs::from_raw(&json!({}));
        assert_eq!(p, DisplaySleepPrefs::default());
        assert!(!p.enabled, "display sleep ships OFF (settings-runtime.js:12)");
        assert_eq!((p.off.as_str(), p.on.as_str()), ("22:30", "06:00"));
    }

    #[test]
    fn stored_values_win_and_empties_fall_back() {
        let p = DisplaySleepPrefs::from_raw(&json!({
            "displaySleepEnabled": true, "displaySleepOff": "23:15", "displaySleepOn": ""
        }));
        assert!(p.enabled);
        assert_eq!(p.off, "23:15");
        assert_eq!(p.on, DEFAULT_ON, "`displaySleepOn||\"06:00\"` (settings-runtime.js:352)");
        // an unparseable string is kept: the JS minutesOfDay then yields null (never sleeps)
        let q = DisplaySleepPrefs::from_raw(&json!({ "displaySleepEnabled": true, "displaySleepOff": "aa:bb" }));
        assert_eq!(q.off, "aa:bb");
        assert!(!q.schedule().in_range(crate::kiosk::displaysleep::Clock::at(23, 0)));
    }

    #[test]
    fn signature_matches_the_js_join() {
        let p = DisplaySleepPrefs::from_raw(&json!({ "displaySleepEnabled": true }));
        assert_eq!(p.signature(), "true|22:30|06:00");
    }
}
