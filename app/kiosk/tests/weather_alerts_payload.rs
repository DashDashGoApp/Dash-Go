//! `/api/weather`'s `alerts` array -> the alert bar's list.
//!
//! Fixtures are the payload the t6-alertsrv control server serves (a properties
//! subset per feature, fictional "Sample County", no real ids or coordinates).
//! The expected lists are the 1.5.26 rule from `settings-alerts.js:12-31`
//! (`activeAlerts`), which `data/alerts.rs::active_alerts` ports literally.
use dashgo_kiosk::data::weather_alerts::{active_from_weather, alert_features, min_severity};
use serde_json::{json, Value};

/// 2026-11-19T18:00:00Z — "now" for every case below.
const NOW: i64 = 1_795_111_200_000;

/// A served alert item (only the keys NWS supplied are present).
fn item(event: &str, severity: &str, ends: Option<&str>, expires: Option<&str>) -> Value {
    let mut v = json!({
        "event": event,
        "severity": severity,
        "areaDesc": "Sample County",
        "headline": format!("{event} headline"),
        "description": "Synthetic test alert.",
    });
    if let Some(e) = ends {
        v["ends"] = json!(e);
    }
    if let Some(x) = expires {
        v["expires"] = json!(x);
    }
    v
}

fn weather(alerts: Value) -> Value {
    json!({
        "current": { "temperature_2m": 41.0 },
        "daily": { "time": ["2026-11-19"] },
        "location": { "lat": 40.0, "lon": -100.0 },
        "alertsStatus": { "enabled": true, "ok": true, "count": 3, "cacheHit": false, "ttlSeconds": 300 },
        "alerts": alerts,
    })
}

#[test]
fn server_payload_maps_to_the_1_5_26_list() {
    let doc = weather(json!([
        // Severe, still active, ends at 20:00Z.
        item("Severe Thunderstorm Warning", "Severe", Some("2026-11-19T20:00:00Z"), None),
        // Moderate, no end at all (kept: the JS treats "no end" as active).
        item("Flood Watch", "Moderate", None, None),
        // Minor: filtered when minSeverity is moderate.
        item("Frost Advisory", "Minor", Some("2026-11-19T19:00:00Z"), None),
        // Already over: dropped whatever the severity.
        item("Expired Extreme", "Extreme", Some("2026-11-19T17:00:00Z"), None),
    ]));

    let out = active_from_weather(&doc, NOW, "moderate");
    let names: Vec<&str> = out.iter().map(|a| a.event.as_str()).collect();
    assert_eq!(names, vec!["Severe Thunderstorm Warning", "Flood Watch"], "severity then soonest-ending");
    assert_eq!(out[0].severity, "severe", "severity is lower-cased like the JS class");
    assert_eq!(out[0].area, "Sample County");
    assert_eq!(out[0].headline, "Severe Thunderstorm Warning headline");
    assert_eq!(out[0].desc, "Synthetic test alert.");
    assert_eq!(out[0].instruction, "", "an absent instruction is empty, not missing");
    assert_eq!(out[0].ends_ms, Some(NOW + 2 * 3_600_000));
    assert_eq!(out[1].ends_ms, None);

    // The same document at minSeverity=minor keeps the minor advisory, still
    // ordered above nothing but below moderate/severe.
    let all = active_from_weather(&doc, NOW, "minor");
    let names: Vec<&str> = all.iter().map(|a| a.event.as_str()).collect();
    assert_eq!(names, vec!["Severe Thunderstorm Warning", "Flood Watch", "Frost Advisory"]);
    // extreme threshold drops everything active here.
    assert!(active_from_weather(&doc, NOW, "extreme").is_empty());
}

#[test]
fn expires_is_the_fallback_when_ends_is_absent() {
    // The server omits `ends` when NWS did not send one, so `ends || expires`
    // must resolve to `expires` — and an already-expired one must drop.
    let doc = weather(json!([
        item("Wind Advisory", "Moderate", None, Some("2026-11-19T21:00:00Z")),
        item("Old Advisory", "Moderate", None, Some("2026-11-19T16:00:00Z")),
    ]));
    let out = active_from_weather(&doc, NOW, "moderate");
    let names: Vec<&str> = out.iter().map(|a| a.event.as_str()).collect();
    assert_eq!(names, vec!["Wind Advisory"]);
    assert_eq!(out[0].ends_ms, Some(NOW + 3 * 3_600_000));
}

#[test]
fn absent_or_malformed_field_is_an_empty_list() {
    // A pre-t6-alertsrv server sends no `alerts` key at all.
    let old = json!({ "current": { "temperature_2m": 41.0 }, "daily": { "time": ["2026-11-19"] } });
    assert!(alert_features(&old).is_empty());
    assert!(active_from_weather(&old, NOW, "minor").is_empty());
    // Degraded server shape: the gate reported a failure and sent an empty array.
    let failed = weather(json!([]));
    assert!(active_from_weather(&failed, NOW, "minor").is_empty());
    // Anything that is not an array is treated the same way.
    assert!(alert_features(&weather(json!({ "unexpected": true }))).is_empty());
    assert!(alert_features(&weather(Value::Null)).is_empty());
}

#[test]
fn features_are_rewrapped_for_the_shared_filter() {
    let doc = weather(json!([item("Flood Watch", "Moderate", None, None)]));
    let features = alert_features(&doc);
    assert_eq!(features.len(), 1);
    assert_eq!(features[0]["properties"]["event"], "Flood Watch");
    assert_eq!(features[0]["properties"]["severity"], "Moderate");
}

#[test]
fn min_severity_reads_the_settings_with_the_js_default() {
    assert_eq!(min_severity(&json!({})), "moderate");
    assert_eq!(min_severity(&json!({ "weatherAlerts": { "enabled": true } })), "moderate");
    assert_eq!(min_severity(&json!({ "weatherAlerts": { "minSeverity": "severe" } })), "severe");
    assert_eq!(min_severity(&json!({ "weatherAlerts": { "minSeverity": null } })), "moderate");
    // A non-string is stringified like `String(x)`, which `sevRank` then ranks 0
    // (the filter treats a 0 minimum as `minor`) — never a crash, never a widen.
    assert_eq!(min_severity(&json!({ "weatherAlerts": { "minSeverity": 3 } })), "3");
}
