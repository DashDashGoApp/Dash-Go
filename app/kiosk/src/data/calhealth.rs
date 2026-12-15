//! F22g-e — the Calendar source health card's model (`GET /api/cache/status` via
//! `renderCtrlCalendarHealthPanel`), `control-calendars-logs.js:1-100`.
//!
//! Labels per the JS:
//! * `calendarHealthLevelClass` (`:1-6`): `action -> bad`, `check -> warn`, `healthy -> ok`, else `unknown`;
//! * `calendarHealthLabel` (`:7-14`): the row's own `label`, else Action needed / Check soon /
//!   Healthy / Hidden / Unknown;
//! * `calendarSourceDetail` (`:15-24`): `shown|hidden`, `fmtBytes(size)`, `updated <ago>`,
//!   `symlink`, `cache stale`, joined with ` · `;
//! * the summary card (`:25-39`): `"<enabled> shown · <hidden> hidden · <eventCount> cached events"`
//!   and `Cache <ago(generatedAt)>`, plus four `ctrlHealthPill`s;
//! * a row's source cell (`:83-86`): `fmtDateTime(mtimeMs)` or `missing`, and
//!   `symlink → <realPath>` or `content hash <sha256[0..12]>`.
use serde_json::Value;

use crate::data::display_api::fmt_bytes;
use crate::time::tz::Zone;

use super::calstatus::fmt_datetime;

/// The four levels' badge class (`:1-6`).
pub fn level_class(level: &str) -> &'static str {
    match level {
        "action" => "bad",
        "check" => "warn",
        "healthy" => "ok",
        _ => "unknown",
    }
}

/// `calendarHealthLabel(level,label)` (`:7-14`).
pub fn health_label(level: &str, label: &str) -> String {
    if !label.is_empty() {
        return label.to_string();
    }
    match level {
        "action" => "Action needed",
        "check" => "Check soon",
        "healthy" => "Healthy",
        "info" => "Hidden",
        _ => "Unknown",
    }
    .to_string()
}

/// One `calendars[]` row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub name: String,
    pub url: String,
    pub tag: String,
    pub level: String,
    pub label: String,
    pub events: i64,
    pub size: Option<i64>,
    pub mtime_ms: Option<i64>,
    pub enabled: bool,
    pub color: String,
    pub problems: Vec<String>,
    pub is_symlink: bool,
    pub real_path: String,
    pub sha256: String,
    pub cache_stale: bool,
}

impl Row {
    fn from_value(v: &Value) -> Row {
        let r = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        Row {
            name: r("name"),
            url: r("url"),
            tag: r("tag"),
            level: r("level"),
            label: r("label"),
            events: v.get("events").and_then(Value::as_i64).unwrap_or(0),
            size: v.get("size").and_then(Value::as_i64),
            mtime_ms: v.get("mtimeMs").and_then(Value::as_i64),
            enabled: v.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            color: r("color"),
            problems: v.get("problems").and_then(Value::as_array).map(|a| a.iter().filter_map(|p| p.as_str().map(str::to_string)).collect()).unwrap_or_default(),
            is_symlink: v.get("isSymlink").and_then(Value::as_bool).unwrap_or(false),
            real_path: r("realPath"),
            sha256: v.pointer("/source/sha256").and_then(Value::as_str).unwrap_or("").to_string(),
            cache_stale: v.get("cacheFresh").and_then(Value::as_bool) == Some(false),
        }
    }

    pub fn class(&self) -> &'static str {
        level_class(&self.level)
    }

    pub fn health(&self) -> String {
        health_label(&self.level, &self.label)
    }

    /// `calendarSourceDetail(c)` (`:15-24`).
    pub fn detail(&self, now_ms: i64) -> String {
        let mut bits = vec![if self.enabled { "shown".to_string() } else { "hidden".to_string() }];
        if let Some(s) = self.size {
            bits.push(fmt_bytes(s as f64));
        }
        if let Some(m) = self.mtime_ms.filter(|m| *m > 0) {
            bits.push(format!("updated {} ago", crate::data::control_api::fmt_age(now_ms - m)));
        }
        if self.is_symlink {
            bits.push("symlink".into());
        }
        if self.cache_stale {
            bits.push("cache stale".into());
        }
        bits.join(" \u{00b7} ")
    }

    /// The issue line: the problems joined, else [`Row::detail`] (`:79-82`).
    pub fn issue(&self, now_ms: i64) -> String {
        if self.problems.is_empty() {
            self.detail(now_ms)
        } else {
            self.problems.join(" \u{00b7} ")
        }
    }

    /// `fmtDateTime(mtimeMs)` or `missing` (`:84`).
    pub fn source_main(&self, z: &Zone) -> String {
        match self.mtime_ms.filter(|m| *m > 0) {
            Some(m) => fmt_datetime(z, m),
            None => "missing".into(),
        }
    }

    /// `symlink → realPath` / `content hash <sha256[0..12]>` / empty (`:85`).
    pub fn source_meta(&self) -> String {
        if self.is_symlink && !self.real_path.is_empty() {
            return format!("symlink \u{2192} {}", self.real_path);
        }
        if !self.sha256.is_empty() {
            let h: String = self.sha256.chars().take(12).collect();
            return format!("content hash {h}");
        }
        String::new()
    }
}

/// `st.calendarSummary` (`:25-39`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub level: String,
    pub label: String,
    pub total: i64,
    pub enabled: i64,
    pub hidden: i64,
    pub check: i64,
    pub action: i64,
    pub event_count: i64,
    pub generated_at: i64,
}

impl Summary {
    /// The summary card's detail line.
    pub fn detail(&self) -> String {
        format!("{} shown \u{00b7} {} hidden \u{00b7} {} cached events", self.enabled, self.hidden, self.event_count)
    }

    pub fn class(&self) -> &'static str {
        level_class(&self.level)
    }

    pub fn state(&self) -> String {
        health_label(&self.level, &self.label)
    }

    /// The four `ctrlHealthPill`s: `(label, class, value)` (`:34-38`).
    pub fn pills(&self) -> Vec<(&'static str, &'static str, String)> {
        vec![
            ("Sources", "ok", format!("{}", self.total)),
            ("Shown", "ok", format!("{}", self.enabled)),
            ("Check soon", if self.check > 0 { "warn" } else { "ok" }, format!("{}", self.check)),
            ("Action needed", if self.action > 0 { "bad" } else { "ok" }, format!("{}", self.action)),
        ]
    }
}

/// The card's whole read (`st` from `/api/cache/status`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Health {
    pub summary: Summary,
    pub rows: Vec<Row>,
}

impl Health {
    pub fn from_value(v: &Value) -> Health {
        let s = v.get("calendarSummary").cloned().unwrap_or(Value::Null);
        let n = |k: &str| s.get(k).and_then(Value::as_i64).unwrap_or(0);
        let summary = Summary {
            level: s.get("level").and_then(Value::as_str).unwrap_or("").to_string(),
            label: s.get("label").and_then(Value::as_str).unwrap_or("").to_string(),
            total: n("total"),
            enabled: n("enabled"),
            hidden: n("hidden"),
            check: n("check"),
            action: n("action"),
            event_count: v.get("eventCount").and_then(Value::as_i64).unwrap_or(0),
            generated_at: v.get("generatedAt").and_then(Value::as_i64).unwrap_or(0),
        };
        Health {
            summary,
            rows: v.get("calendars").and_then(Value::as_array).map(|a| a.iter().map(Row::from_value).collect()).unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc() -> Health {
        Health::from_value(&json!({
            "eventCount": 42,
            "generatedAt": 1796998800,
            "calendarSummary": {"level":"healthy","label":"","total":2,"enabled":1,"hidden":1,"check":0,"action":0},
            "calendars": [
                {"name":"Household plans","url":"/calendars/household.ics","level":"healthy","events":24,"size":18432,"mtimeMs":1796900000000i64,"enabled":true,"tag":"local"},
                {"name":"Workshop rota","url":"/calendars/workshop.ics","level":"check","events":12,"problems":["a","b"],"isSymlink":true,"realPath":"/calendars/r.ics","cacheFresh":false}
            ]
        }))
    }

    /// The level/label maps (`:1-14`).
    #[test]
    fn the_level_and_label_maps_are_the_js() {
        assert_eq!(level_class("action"), "bad");
        assert_eq!(level_class("check"), "warn");
        assert_eq!(level_class("healthy"), "ok");
        assert_eq!(level_class("info"), "unknown");
        assert_eq!(health_label("check", ""), "Check soon");
        assert_eq!(health_label("check", "Stale"), "Stale");
        assert_eq!(health_label("info", ""), "Hidden");
        assert_eq!(health_label("nonsense", ""), "Unknown");
    }

    /// `calendarSourceDetail` (`:15-24`) and the two source-cell strings (`:84-85`).
    #[test]
    fn the_row_details_are_the_js_expressions() {
        let d = doc();
        let now = 1_797_000_000_000;
        // Every expression is the JS's: 1,666.7 min -> `fmtAge` rounds to hours (< 48 h) = 28h.
        assert_eq!(d.rows[0].detail(now), "shown \u{00b7} 18 KB \u{00b7} updated 28h ago");
        assert_eq!(d.rows[1].detail(now), "shown \u{00b7} symlink \u{00b7} cache stale");
        assert_eq!(d.rows[1].issue(now), "a \u{00b7} b");
        let z = Zone::utc();
        // 1_796_900_000_000 ms = 2026-12-10 10:53:20 UTC (a Thursday).
        assert_eq!(d.rows[0].source_main(&z), "Thu, Dec 10 10:53");
        assert_eq!(d.rows[1].source_meta(), "symlink \u{2192} /calendars/r.ics");
        let mut r = d.rows[0].clone();
        r.mtime_ms = None;
        assert_eq!(r.source_main(&z), "missing");
        r.sha256 = "0123456789abcdef".into();
        assert_eq!(r.source_meta(), "content hash 0123456789ab");
    }

    /// The summary card's detail + the four pills (`:27-38`).
    #[test]
    fn the_summary_and_pills_are_the_js() {
        let d = doc();
        assert_eq!(d.summary.detail(), "1 shown \u{00b7} 1 hidden \u{00b7} 42 cached events");
        assert_eq!(d.summary.state(), "Healthy");
        let p = d.summary.pills();
        assert_eq!(p[0], ("Sources", "ok", "2".to_string()));
        assert_eq!(p[2], ("Check soon", "ok", "0".to_string()));
        assert_eq!(p[3], ("Action needed", "ok", "0".to_string()));
    }
}
