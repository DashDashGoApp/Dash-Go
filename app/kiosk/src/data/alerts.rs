//! NWS active weather alerts — the data model behind `#alertbar`/`#alerttab` and the alert popup.
//!
//! ## What 1.5.26 actually reads
//! `loadAlerts` (`app/ui/js/settings-alerts.js:33-70`) fetches **NWS GeoJSON straight from the
//! browser**: `CONFIG.nwsApi + "/alerts/active?point=lat,lon"` (`:43-46`), then hands
//! `j.features` to the PURE filter [`active_alerts`] (`activeAlerts`, `:12-31`). There is **no
//! `/api/alerts` endpoint** in the 1.5.26 Go control server (`git grep alerts v1.5.26 -- app/*.go`
//! finds only settings/config names, and the kiosk's `data/load.rs` fetches no alert document), so
//! the native side has no ready-made server payload to type against: this module types the NWS
//! `feature.properties` subset the UI consumes, and the LIVE WIRING (a fetch of the same
//! `alerts/active?point=` URL through the control server, plus the `CONFIG.weatherAlerts`
//! gate/`minSeverity` and the 5-minute refresh the JS arms) is a NAMED FOLLOW-UP — see
//! `kiosk/alertpop.rs`.
//!
//! ## The filter, ported
//! * a feature without `properties` is skipped;
//! * `ends = properties.ends || properties.expires`; an alert already over (`!(ends > now)`) is
//!   dropped, and a feature with NO end time is kept (the JS treats "no end" as still active);
//! * `sevRank(severity) < sevRank(minSeverity || "minor") || 1` is dropped — note the literal
//!   `sevRank(min)||1`, so a garbage `minSeverity` behaves like `minor`;
//! * the list is sorted most-severe first, then soonest-ending, and an alert with no end sorts
//!   AFTER one with an end at the same rank (`(a.ends&&b.ends)?a-b:(a.ends?-1:b.ends?1:0)`).
//! * a QUIRK that falls out of `||1`: the minimum rank can never be 0, so a feature whose
//!   `severity` is missing or unrecognised (`sevRank` 0) is ALWAYS dropped, whatever `minSeverity`
//!   says. [`Alert::severity`]'s `"unknown"` default is therefore unreachable through this filter.
//!
//! Strings are copied verbatim: `event || "Weather Alert"`, `headline/description/instruction/`
//! `areaDesc || ""`, `severity` lower-cased (`"unknown"` when absent). The POPUP's `Severity` word
//! capitalises that lower-cased value back (`settings-alerts.js:143-145`), which is why
//! [`Alert::severity`] keeps the JS's lower case and the builder re-capitalises it.
use serde_json::Value;

/// One active alert, exactly the object `activeAlerts` pushes (`settings-alerts.js:23-31`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Alert {
    /// `p.event || "Weather Alert"` — the popup's `#poptitle`.
    pub event: String,
    /// `p.headline || ""`.
    pub headline: String,
    /// `p.description || ""`.
    pub desc: String,
    /// `p.instruction || ""`.
    pub instruction: String,
    /// `p.areaDesc || ""` — the popup's `Area` row.
    pub area: String,
    /// `String(p.severity || "unknown").toLowerCase()` — the banner's `sev-*` class and the
    /// `#popwhen` word.
    pub severity: String,
    /// `new Date(p.ends || p.expires)` in epoch ms; `None` = the JS's `null` end.
    pub ends_ms: Option<i64>,
}

/// `SEV_RANK` (`settings-alerts.js:4`) — unknown severities rank 0 (`||0`, not `||1`).
pub fn sev_rank(s: &str) -> u8 {
    match s.trim().to_ascii_lowercase().as_str() {
        "extreme" => 4,
        "severe" => 3,
        "moderate" => 2,
        "minor" => 1,
        _ => 0,
    }
}

/// `activeAlerts(features, now, minSeverity)` (`settings-alerts.js:12-31`), ported literally.
pub fn active_alerts(features: &[Value], now_ms: i64, min_severity: &str) -> Vec<Alert> {
    // `const min = sevRank(minSeverity||"minor")||1;` — a 0 rank falls back to `minor`.
    let min = match sev_rank(min_severity) {
        0 => 1,
        r => r,
    };
    let mut out: Vec<Alert> = Vec::new();
    for f in features {
        let Some(p) = f.get("properties") else { continue };
        let ends_ms = parse_ends(p.get("ends").or_else(|| p.get("expires")));
        // `if(ends && !(ends>now)) continue;` — a null end survives.
        if ends_ms.is_some_and(|e| e <= now_ms) {
            continue;
        }
        let severity = str_at(p, "severity").to_ascii_lowercase();
        if sev_rank(&severity) < min {
            continue;
        }
        let event = str_at(p, "event");
        out.push(Alert {
            event: if event.is_empty() { "Weather Alert".to_string() } else { event },
            headline: str_at(p, "headline"),
            desc: str_at(p, "description"),
            instruction: str_at(p, "instruction"),
            area: str_at(p, "areaDesc"),
            severity: if severity.is_empty() { "unknown".to_string() } else { severity },
            ends_ms,
        });
    }
    out.sort_by(|a, b| {
        sev_rank(&b.severity).cmp(&sev_rank(&a.severity)).then_with(|| match (a.ends_ms, b.ends_ms) {
            (Some(x), Some(y)) => x.cmp(&y),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        })
    });
    out
}

/// `p[k] || ""` — a non-string renders as its JSON text, matching JS template coercion closely
/// enough for the four NWS strings this model carries; a missing/null key is `""`.
fn str_at(p: &Value, k: &str) -> String {
    match p.get(k) {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
    }
}

/// `new Date(x)` for the two shapes `ends`/`expires` arrive in: an epoch-millisecond NUMBER, or an
/// ISO-8601 instant WITH a zone (`2026-11-19T17:00:00-06:00`, `...Z`, `...+00:00` — what NWS
/// serves). A zone-less date string is **not** parsed here: JS resolves it as LOCAL wall time, so
/// it needs the kiosk's [`crate::time::tz::Zone`] and belongs to the loader, not this pure model.
pub fn parse_ends(v: Option<&Value>) -> Option<i64> {
    match v? {
        Value::Number(n) => n.as_f64().filter(|f| f.is_finite()).map(|f| f as i64),
        Value::String(s) => parse_iso_ms(s),
        _ => None,
    }
}

/// `YYYY-MM-DDTHH:MM[:SS[.fff]][Z|±HH:MM]` -> epoch ms. `None` when there is no zone designator.
fn parse_iso_ms(s: &str) -> Option<i64> {
    let t = s.trim();
    let (date, rest) = t.split_once('T')?;
    let (y, m, d) = date_parts(date)?;
    let (body, off_min) = split_zone(rest)?;
    let mut hms = body.split(':');
    let hh: i64 = hms.next()?.parse().ok()?;
    let mi: i64 = hms.next().unwrap_or("0").parse().ok()?;
    let ss: i64 = hms.next().unwrap_or("0").split('.').next()?.parse().ok()?;
    if !(0..24).contains(&hh) || !(0..60).contains(&mi) || !(0..61).contains(&ss) {
        return None;
    }
    let days = crate::time::civil::days_from_civil(y, m, d);
    let local_s = days * 86_400 + hh * 3_600 + mi * 60 + ss;
    Some((local_s - off_min as i64 * 60) * 1000)
}

fn date_parts(date: &str) -> Option<(i64, i64, i64)> {
    let mut it = date.split('-');
    let (y, m, d) = (it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some((y, m, d))
}

/// Split a zone designator off `HH:MM[:SS]`; returns (time part, offset in MINUTES east of UTC).
fn split_zone(rest: &str) -> Option<(&str, i32)> {
    if let Some(body) = rest.strip_suffix('Z').or_else(|| rest.strip_suffix('z')) {
        return Some((body, 0));
    }
    // The offset starts at the last '+'/'-' that is not the first character of the time.
    let idx = rest.rfind(['+', '-'])?;
    let (body, zone) = rest.split_at(idx);
    let sign = if zone.starts_with('-') { -1 } else { 1 };
    let z = &zone[1..];
    let (oh, om) = z.split_once(':')?;
    let (oh, om): (i32, i32) = (oh.parse().ok()?, om.parse().ok()?);
    Some((body, sign * (oh * 60 + om)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn feature(event: &str, severity: &str, ends: Option<&str>) -> Value {
        let mut p = json!({"event": event, "severity": severity, "areaDesc": "Sample County"});
        if let Some(e) = ends {
            p["ends"] = json!(e);
        }
        json!({ "properties": p })
    }

    #[test]
    fn filters_by_end_time_and_severity_then_sorts() {
        let now = 1_795_100_000_000; // the pinned day's noon-ish; exact value irrelevant
        let fs = vec![
            feature("Minor One", "Minor", Some("2026-11-19T23:00:00-06:00")),
            feature("Severe One", "severe", Some("2026-11-19T20:00:00-06:00")),
            feature("Moderate One", "moderate", None),
            feature("Over Already", "extreme", Some("2026-11-18T00:00:00-06:00")),
            json!({"no": "properties"}),
        ];
        let out = active_alerts(&fs, now, "");
        let names: Vec<&str> = out.iter().map(|a| a.event.as_str()).collect();
        // severe (rank 3) first, then moderate (rank 2, no end), then minor.
        assert_eq!(names, vec!["Severe One", "Moderate One", "Minor One"]);
        assert_eq!(out[1].severity, "moderate");
        assert_eq!(out[1].ends_ms, None);
    }

    #[test]
    fn ends_parse_with_offsets_and_numbers() {
        let z = crate::time::tz::Zone::load_named("America/Chicago");
        let iso = parse_iso_ms("2026-11-19T17:00:00-06:00").expect("iso");
        assert_eq!(iso, z.utc_from_local_pick(2026, 11, 19, 17, 0, 0, false));
        assert_eq!(parse_iso_ms("2026-11-19T23:00:00Z"), parse_iso_ms("2026-11-19T17:00:00-06:00"));
        assert_eq!(parse_ends(Some(&json!(1_795_100_000_000i64))), Some(1_795_100_000_000i64));
        assert_eq!(parse_iso_ms("2026-11-19T17:00:00"), None, "zone-less is the loader's job");
        assert_eq!(parse_ends(Some(&json!(null))), None);
    }

    #[test]
    fn defaults_match_the_js() {
        let now = 0;
        let fs = vec![json!({"properties": {"severity": "Minor", "ends": "2027-01-01T00:00:00Z"}})];
        let out = active_alerts(&fs, now, "garbage");
        assert_eq!(out.len(), 1, "a garbage minSeverity behaves like `minor`");
        assert_eq!(out[0].event, "Weather Alert");
        assert_eq!(out[0].area, "");
        assert_eq!(sev_rank("EXTREME"), 4);
        // Quirk: an alert with NO severity can never pass — `sevRank(min)||1` floors the minimum at
        // `minor` (rank 1) while `sevRank(undefined)` is 0, so the JS drops it too. The model's
        // `"unknown"` default is therefore unreachable through the filter.
        let none = active_alerts(&[json!({"properties": {"ends": "2027-01-01T00:00:00Z"}})], now, "");
        assert_eq!(none.len(), 0, "sevRank(undefined)=0 < min(minor)=1");
    }
}
