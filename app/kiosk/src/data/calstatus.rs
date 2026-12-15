//! F22g — the two small Calendars-page models: MOON (`GET /api/moon/status`,
//! `control-location-lock.js:36-44`) and EVENT CACHE (`GET /api/cache/status`,
//! `control-cache.js:55-68`).
//!
//! Every label is the JS expression that paints it:
//! * moon `state = m.stale?"warn":(m.enabled?"ok":"unknown")`,
//!   `title = m.enabled?(m.stale?"Moon calendar needs update":"Moon calendar current"):"Moon calendar disabled"`,
//!   `detail = m.enabled ? (city? city+" · ":"") + (eventCount!=null? eventCount+" phase events":"generated when enabled") + (timezone? " · "+timezone:"") : "Enable Moon phases in generated calendars to show moon events."`;
//! * cache `state = st.valid?(st.stale?"stale":(st.using?"using JSON cache":"valid")):"missing/invalid"`,
//!   `Mode = EVENT_CACHE_INFO.source==="cache" ? "browser using JSON cache" : (source||state)`,
//!   and `Generated`/`Coverage` are `fmtDateTime(epoch_s*1000)` — `FMT.popDay` + `FMT.time`
//!   (`control-status-health.js:61-66`).
use serde_json::Value;

use crate::time::civil::{days_from_civil, weekday_of_epoch_day};
use crate::time::tz::Zone;

const MONTHS_SHORT: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAY_SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/// `fmtDateTime(ms)` (`control-status-health.js:61`): `—` for a falsy stamp, else
/// `FMT.popDay` + a space + `FMT.time` (24-hour on this kiosk).
pub fn fmt_datetime(z: &Zone, ms: i64) -> String {
    if ms == 0 {
        return "\u{2014}".into();
    }
    let l = z.local(ms);
    let dow = weekday_of_epoch_day(days_from_civil(l.year, l.month as i64, l.day as i64)) as usize;
    format!("{}, {} {} {:02}:{:02}", WEEKDAY_SHORT[dow], MONTHS_SHORT[l.month as usize - 1], l.day, l.hour, l.min)
}

/// `GET /api/moon/status`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MoonStatus {
    pub enabled: bool,
    pub stale: bool,
    pub city: String,
    pub event_count: Option<i64>,
    pub timezone: String,
}

impl MoonStatus {
    pub fn from_value(v: &Value) -> MoonStatus {
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        MoonStatus {
            enabled: v.get("enabled").and_then(Value::as_bool).unwrap_or(false),
            stale: v.get("stale").and_then(Value::as_bool).unwrap_or(false),
            city: s("city"),
            event_count: v.get("eventCount").and_then(Value::as_i64),
            timezone: s("timezone"),
        }
    }

    /// `m.stale?"warn":(m.enabled?"ok":"unknown")`.
    pub fn state(&self) -> &'static str {
        if self.stale {
            "warn"
        } else if self.enabled {
            "ok"
        } else {
            "unknown"
        }
    }

    /// `m.enabled?(m.stale?"Moon calendar needs update":"Moon calendar current"):"Moon calendar disabled"`.
    pub fn title(&self) -> &'static str {
        if self.enabled {
            if self.stale {
                "Moon calendar needs update"
            } else {
                "Moon calendar current"
            }
        } else {
            "Moon calendar disabled"
        }
    }

    /// The detail line, built in the JS's own order.
    pub fn detail(&self) -> String {
        if !self.enabled {
            return "Enable Moon phases in generated calendars to show moon events.".into();
        }
        let mut out = String::new();
        if !self.city.is_empty() {
            out.push_str(&self.city);
            out.push_str(" \u{00b7} ");
        }
        match self.event_count {
            Some(n) => out.push_str(&format!("{n} phase events")),
            None => out.push_str("generated when enabled"),
        }
        if !self.timezone.is_empty() {
            out.push_str(&format!(" \u{00b7} {}", self.timezone));
        }
        out
    }
}

/// `GET /api/cache/status` plus the page's own `EVENT_CACHE_INFO.source` (`data-core.js:27`).
#[derive(Clone, Default)]
pub struct CacheStatus {
    pub valid: bool,
    pub stale: bool,
    pub using: bool,
    pub exists: bool,
    pub generated_at: i64,
    pub window_start: i64,
    pub window_end: i64,
    pub event_count: i64,
    pub issues: Vec<String>,
    /// `EVENT_CACHE_INFO.source` — `"cache"` once the app loaded `events.cache.json`, else `"ics"`.
    pub source: String,
    /// The zone `fmtDateTime` renders in.
    pub zone: Option<Zone>,
}

impl CacheStatus {
    pub fn from_value(v: &Value) -> CacheStatus {
        let n = |k: &str| v.get(k).and_then(Value::as_i64).unwrap_or(0);
        CacheStatus {
            valid: v.get("valid").and_then(Value::as_bool).unwrap_or(false),
            stale: v.get("stale").and_then(Value::as_bool).unwrap_or(false),
            using: v.get("using").and_then(Value::as_bool).unwrap_or(false),
            exists: v.get("exists").and_then(Value::as_bool).unwrap_or(false),
            generated_at: n("generatedAt"),
            window_start: n("windowStart"),
            window_end: n("windowEnd"),
            event_count: n("eventCount"),
            issues: v.get("issues").and_then(Value::as_array).map(|a| a.iter().map(|i| i.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default(),
            source: v.get("source").and_then(Value::as_str).unwrap_or("ics").to_string(),
            zone: None,
        }
    }

    /// `st.valid?(st.stale?"stale":(st.using?"using JSON cache":"valid")):"missing/invalid"`.
    pub fn state(&self) -> &'static str {
        if !self.valid {
            "missing/invalid"
        } else if self.stale {
            "stale"
        } else if self.using {
            "using JSON cache"
        } else {
            "valid"
        }
    }

    /// `EVENT_CACHE_INFO.source==="cache" ? "browser using JSON cache" : (source||state)`.
    pub fn mode(&self) -> String {
        if self.source == "cache" {
            "browser using JSON cache".into()
        } else if self.source.is_empty() {
            self.state().to_string()
        } else {
            self.source.clone()
        }
    }

    fn zone(&self) -> Zone {
        match &self.zone {
            Some(z) => z.clone(),
            None => Zone::load_default(),
        }
    }

    /// `fmtDateTime(st.generatedAt)` — the API reports SECONDS, the formatter takes ms.
    pub fn generated_label(&self) -> String {
        fmt_datetime(&self.zone(), self.generated_at.saturating_mul(1000))
    }

    /// `fmtDateTime(st.windowStart)+" → "+fmtDateTime(st.windowEnd)`.
    pub fn coverage_label(&self) -> String {
        let z = self.zone();
        format!("{} \u{2192} {}", fmt_datetime(&z, self.window_start.saturating_mul(1000)), fmt_datetime(&z, self.window_end.saturating_mul(1000)))
    }

    /// `st.issues.slice(0,3).join(" · ")` — the note card's detail for a cache WITH notes.
    pub fn issues_label(&self) -> String {
        self.issues.iter().take(3).cloned().collect::<Vec<_>>().join(" \u{00b7} ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The moon card's three strings, one per JS branch (`control-location-lock.js:38-41`).
    #[test]
    fn the_moon_strings_follow_the_js_branches() {
        let cur = MoonStatus::from_value(&json!({"enabled":true,"stale":false,"city":"Sampletown","eventCount":24,"timezone":"America/Chicago"}));
        assert_eq!((cur.state(), cur.title()), ("ok", "Moon calendar current"));
        assert_eq!(cur.detail(), "Sampletown \u{00b7} 24 phase events \u{00b7} America/Chicago");
        let stale = MoonStatus::from_value(&json!({"enabled":true,"stale":true,"eventCount":3}));
        assert_eq!((stale.state(), stale.title()), ("warn", "Moon calendar needs update"));
        assert_eq!(stale.detail(), "3 phase events");
        let off = MoonStatus::from_value(&json!({"enabled":false}));
        assert_eq!((off.state(), off.title()), ("unknown", "Moon calendar disabled"));
        assert_eq!(off.detail(), "Enable Moon phases in generated calendars to show moon events.");
        let none = MoonStatus::from_value(&json!({"enabled":true}));
        assert_eq!(none.detail(), "generated when enabled");
    }

    /// The cache state/mode ladder (`control-cache.js:56-57`), including the `ics` default source.
    #[test]
    fn the_cache_state_and_mode_are_the_js_expressions() {
        let v = |j: serde_json::Value| CacheStatus::from_value(&j);
        assert_eq!(v(json!({"valid":true,"using":true})).state(), "using JSON cache");
        assert_eq!(v(json!({"valid":true,"stale":true})).state(), "stale");
        assert_eq!(v(json!({"valid":true})).state(), "valid");
        assert_eq!(v(json!({})).state(), "missing/invalid");
        assert_eq!(v(json!({"valid":true})).mode(), "ics");
        assert_eq!(v(json!({"valid":true,"source":"cache"})).mode(), "browser using JSON cache");
        assert_eq!(v(json!({"valid":true,"source":""})).mode(), "valid");
    }

    /// `fmtDateTime` is `FMT.popDay` + `FMT.time`, and a falsy stamp is the em dash.
    #[test]
    fn the_datetime_label_is_popday_plus_time() {
        let z = Zone::utc();
        assert_eq!(fmt_datetime(&z, 0), "\u{2014}");
        // 2026-11-19T14:05:00Z is a Thursday.
        assert_eq!(fmt_datetime(&z, 1_795_097_100_000), "Thu, Nov 19 14:05");
        let c = CacheStatus { generated_at: 1_795_097_100, window_start: 1_795_097_100, window_end: 1_795_100_700, zone: Some(z), ..CacheStatus::default() };
        assert_eq!(c.generated_label(), "Thu, Nov 19 14:05");
        assert_eq!(c.coverage_label(), "Thu, Nov 19 14:05 \u{2192} Thu, Nov 19 15:05");
        assert_eq!(c.issues_label(), "");
    }
}
