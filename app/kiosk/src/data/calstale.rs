//! The stale-calendar `#stale` pill ("Check soon: …") — the rule half, no paint.
//!
//! Source of truth (frozen 1.5.26):
//! * `data-refresh.js:66-74` builds `CAL_ISSUES`: one entry per active calendar whose feed can no
//!   longer be read (`if(!r)`) OR whose Last-Modified age exceeds `CONFIG.staleCalHours`
//!   (`staleCalHours` ships 48, `config-defaults.js:56`; `0` disables the age test). The
//!   `holiday`-tagged calendars are exempt from the AGE test (they are updated yearly on purpose).
//!   `nm = cal.name || cal.url`.
//! * `display-health.js:75-76` renders those entries: ONE calendar -> `"<name> stale"`, several ->
//!   `"<n> cals stale"` (n = the ISSUE count, not the calendar count).
//! * `display-health.js:102-103` composes the pill text: `"Check soon: "` + entries joined `" · "`
//!   (U+0020, U+00B7, U+0020). Nothing else is prefixed or suffixed.
//!
//! Kiosk data source: the events cache's `sources[]` (`internal/calendar/events/types.go:30-42`)
//! carries the SAME per-calendar Last-Modified the browser reads off the ICS response
//! (`mtimeMs`, the file the local server serves) plus `tag` and `exists`. `events.cache.json` is
//! the dashboard's primary calendar source, so the age test runs on it without fetching ICS.

use serde_json::Value;

/// One calendar row the age test reads (`sources[]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalSource {
    pub name: String,
    pub tag: String,
    pub mtime_ms: Option<i64>,
    pub exists: bool,
}

/// `sources[]` of `events.cache.json`. A row without a `path`/`url` both still counts (1.5.26 keys
/// off `ACTIVE_CALENDARS`, which comes from the manifest, not the cache).
pub fn sources(cache: &Value) -> Vec<CalSource> {
    cache
        .get("sources")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|s| CalSource {
                    name: s.get("name").and_then(Value::as_str).filter(|n| !n.is_empty())
                        .or_else(|| s.get("url").and_then(Value::as_str)).unwrap_or("").to_string(),
                    tag: s.get("tag").and_then(Value::as_str).unwrap_or("").to_string(),
                    mtime_ms: s.get("mtimeMs").and_then(Value::as_i64),
                    exists: s.get("exists").and_then(Value::as_bool).unwrap_or(true),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `CAL_ISSUES` (`data-refresh.js:66-74`).
pub fn issues(srcs: &[CalSource], now_ms: i64, stale_hours: f64) -> Vec<String> {
    let mut out = Vec::new();
    for s in srcs {
        if !s.exists {
            out.push(s.name.clone());
            continue;
        }
        if stale_hours <= 0.0 || s.tag == "holiday" {
            continue;
        }
        let Some(lm) = s.mtime_ms else { continue };
        let age_h = (now_ms - lm) as f64 / 3_600_000.0;
        if age_h.is_finite() && age_h > stale_hours {
            out.push(s.name.clone());
        }
    }
    out
}

/// The calendar ENTRY text (`display-health.js:76`), or `None` when nothing is stale.
pub fn entry_text(issues: &[String]) -> Option<String> {
    match issues.len() {
        0 => None,
        1 => Some(format!("{} stale", issues[0])),
        n => Some(format!("{n} cals stale")),
    }
}

/// The whole pill string (`display-health.js:102`), or `None` when the pill stays hidden.
pub fn pill_text(issues: &[String]) -> Option<String> {
    entry_text(issues).map(|e| format!("Check soon: {e}"))
}

/// The `code/events.cache.json` path (`data-refresh.js:11-13`): when the events cache LOADS, 1.5.26
/// takes `CAL_ISSUES` verbatim from the cache's own `issues[]` (`event-cache.js:64-66`,
/// `EVENT_CACHE_INFO.issues`) — the Go builder lists only calendars it could not find or read
/// (`internal/calendar/events/cache.go:248-266`). The per-file Last-Modified AGE test
/// (`data-refresh.js:66-74`, [`issues`]) runs only on the ICS fallback path, i.e. when there is no
/// usable cache. FX3: the kiosk used to run the age test over the cache's `sources[]` and flagged
/// app-generated calendars whose files are rewritten only on change (chores/maintenance), so
/// the dev device showed "Check soon: N cals stale" where 1.5.26 shows nothing.
pub fn issues_from_cache(cache: &Value, now_ms: i64, stale_hours: f64) -> Vec<String> {
    if cache.get("events").is_some_and(Value::is_array) {
        return cache.get("issues").and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
    }
    issues(&sources(cache), now_ms, stale_hours)
}
