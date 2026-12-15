//! `family_board` — the Family Message Board card ordering + expiry label decisions
//! (app/ui/family-board-core.js:4-34: `activeOrder`/`archiveOrder`/`expirationLabel` +
//! `archiveLabel`/`dateKey`/`text`/`localToday`) replayed exactly.
//!
//! Engine: recorded inside dg-webkit:2.52.6 with the dev device's locale archive (LANG=en_GB.UTF-8,
//! TZ=America/Chicago) — `expirationLabel`/`archiveLabel` call `toLocaleTimeString`/
//! `toLocaleDateString(undefined)` and both orderings sort by `localeCompare()`, i.e. the
//! DEFAULT locale (parity-skill rule: never record a default-locale surface in Node).
//! Gate: tests/layout_family_board.rs against fixtures/layout/family_board.json.
//! 2.0.0 delta (D35/Q37): bare `YYYY-MM-DD` expiry = end of local day (see `expiry_date`);
//! the recorded cases it changes are pinned in the test's DELIBERATE_DELTAS table.
//!
//! en-GB format facts pinned by the fixture (JSC 2.52.6 + libicu76 76.1): hour 'numeric' is
//! NOT zero-padded in h23 ("8:05", "0:00"); date {month:'short',day:'numeric'} is "14 Jul"
//! (day first, no comma, no narrow spaces). Date.parse outlier kept out of scope: bare
//! integer strings ("0") take a JSC legacy path the Rust parser does not model.

use crate::layout::calendar::collate::js_compare;
use crate::time::tz::Zone;
use serde_json::Value;

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// JS `String(value)` for JSON values (arrays join with "," like JS).
pub fn js_display(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Array(a) => a.iter().map(js_display).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null | Value::Bool(false) => false,
        Value::Number(n) => n.as_f64().is_none_or(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// `text(value, fallback)` (:4): String(value==null ? fallback||"" : value).trim().
pub fn fb_text(v: &Value, fallback: &str) -> String {
    if v.is_null() {
        fallback.to_string()
    } else {
        js_display(v).trim().to_string()
    }
}

/// `dateKey(value)` (:5-6): keep only /^\d{4}-\d{2}-\d{2}$/.
pub fn date_key(v: &Value) -> String {
    let s = fb_text(v, "");
    let b = s.as_bytes();
    let ok = b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter().enumerate().all(|(i, c)| if i == 4 || i == 7 { *c == b'-' } else { c.is_ascii_digit() });
    if ok { s } else { String::new() }
}

/// `localToday()` (:7) for a pinned now.
pub fn local_today(z: &Zone, now_ms: i64) -> String {
    let l = z.local(now_ms);
    format!("{}-{:02}-{:02}", l.year, l.month, l.day)
}

fn days_in_month(y: i64, m: u32) -> u32 {
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn digits(s: &str, at: usize, n: usize) -> Option<i64> {
    let b = s.as_bytes();
    if at + n > b.len() || !b[at..at + n].iter().all(u8::is_ascii_digit) {
        return None;
    }
    s[at..at + n].parse().ok()
}

const DAY_MS: i64 = 86_400_000;

fn iso_date_ms(y: i64, m: i64, d: i64) -> Option<i64> {
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || d > days_in_month(y, m as u32) as i64 {
        return None;
    }
    let days = crate::time::civil::days_from_civil(y, m, d);
    Some(days * DAY_MS)
}

/// End-of-local-day instant for a bare `YYYY-MM-DD` date (Q37 fix, D35): one millisecond
/// before the NEXT local midnight. Derived from the next local midnight (not 23:59:59.999 of
/// this day) so a DST shift inside the day still yields the day's true last instant, and
/// month/year rollovers are exact (`days_from_civil` normalizes `day + 1` past the month end).
fn date_only_end_of_local_day(z: &Zone, y: i64, mo: i64, d: i64) -> i64 {
    z.utc_from_local(y, mo, d + 1, 0, 0, 0) - 1
}

/// `expiryDate(value)` (:9): Date.parse(text(value)) as local-ms, or None (NaN).
/// Models exactly the shapes present in the recorded corpus (all verified against JSC),
/// with ONE deliberate 2.0.0 delta (owner decision D35, quirk Q37): a bare `YYYY-MM-DD`
/// is the END of that local day, not UTC midnight (1.5.26 read it as UTC midnight, so in
/// US Central it labelled "2026-07-14" as "Expires 13 Jul at 19:00" — the day before, with
/// a clock time). End-of-day keeps the note on the board for the whole named day, which is
/// what the label wording says while it is that day (`expirationLabel` prints "Expires
/// today at 23:59" — a future event, never "already expired today"); start-of-day would
/// mean the note is already expired at the first minute of the day it names. See the
/// DELIBERATE_DELTAS table in tests/layout_family_board.rs for the 28 recorded 1.5.26
/// cases this rule changes.
/// Other shapes: `YYYY-MM-DDTHH:MM[:SS[.sss]][Z|±HH:MM]` (naive = LOCAL,
/// V8 gap rule shifts nonexistent times forward, ambiguous local picks the first wall
/// occurrence — both via Zone), `YYYY-MM-DD HH:MM` (local), `MM/DD/YYYY` (local midnight).
pub fn expiry_date(v: &Value, z: &Zone) -> Option<i64> {
    let s = fb_text(v, "");
    let b = s.as_bytes();
    let parse_time = |h: i64, mi: i64, se: i64| -> bool { (0..=23).contains(&h) && (0..=59).contains(&mi) && (0..=59).contains(&se) };
    // ISO date part common prefix
    if let (Some(y), Some(mo), Some(d)) = (digits(&s, 0, 4), digits(&s, 5, 2), digits(&s, 8, 2))
        && b.len() >= 10 && b[4] == b'-' && b[7] == b'-' {
            let date_ok = (1..=12).contains(&mo) && (1..=days_in_month(y, mo as u32) as i64).contains(&d);
            if !date_ok {
                return None;
            }
            if s.len() == 10 {
                // Q37 (D35): date-only = end of that LOCAL day (was 1.5.26's UTC midnight).
                return Some(date_only_end_of_local_day(z, y, mo, d));
            }
            // time part: T or space separator
            let sep = b[10];
            if (sep == b'T' || sep == b' ') && s.len() >= 16 && (b[13] == b':')
                && let (Some(h), Some(mi)) = (digits(&s, 11, 2), digits(&s, 14, 2)) {
                    let mut se = 0;
                    let mut at = 16;
                    if s.len() > 16 && b[16] == b':' {
                        se = digits(&s, 17, 2)?;
                        at = 19;
                        if s.len() > 19 && b[19] == b'.' {
                            if s.len() < 23 || !s.as_bytes()[20..23].iter().all(u8::is_ascii_digit) {
                                return None;
                            }
                            at = 23;
                        }
                    }
                    if !parse_time(h, mi, se) {
                        return None;
                    }
                    let rest = &s[at..];
                    if sep == b' ' && !rest.is_empty() {
                        return None;
                    }
                    let utc = if rest.is_empty() {
                        z.utc_from_local(y, mo, d, h, mi, se)
                    } else if rest == "Z" {
                        let day = iso_date_ms(y, mo, d)?;
                        return Some(day + h * 3_600_000 + mi * 60_000 + se * 1000);
                    } else if rest.len() == 6 && (rest.as_bytes()[0] == b'+' || rest.as_bytes()[0] == b'-') && rest.as_bytes()[3] == b':' {
                        let oh = digits(rest, 1, 2)?;
                        let om = digits(rest, 4, 2)?;
                        let sign = if rest.as_bytes()[0] == b'-' { -1 } else { 1 };
                        let day = iso_date_ms(y, mo, d)?;
                        return Some(day + h * 3_600_000 + mi * 60_000 + se * 1000 - sign * (oh * 3_600_000 + om * 60_000));
                    } else {
                        return None;
                    };
                    return Some(utc);
                }
            return None;
        }
    // MM/DD/YYYY local midnight
    if b.len() == 10 && b[2] == b'/' && b[5] == b'/'
        && let (Some(mo), Some(d), Some(y)) = (digits(&s, 0, 2), digits(&s, 3, 2), digits(&s, 6, 4))
            && (1..=12).contains(&mo) && (1..=days_in_month(y, mo as u32) as i64).contains(&d) {
                return Some(z.utc_from_local(y, mo, d, 0, 0, 0));
            }
    None
}

fn en_gb_time(h: u32, mi: u32) -> String {
    format!("{h}:{mi:02}")
}
fn en_gb_day(l: &crate::time::tz::LocalTime) -> String {
    format!("{} {}", l.day, MONTHS[l.month as usize - 1])
}

/// `expirationLabel(value)` (:11-19) for a pinned now.
pub fn expiration_label(v: &Value, z: &Zone, now_ms: i64) -> String {
    let Some(ms) = expiry_date(v, z) else {
        return "Keeps until archived".into();
    };
    let nl = z.local(now_ms);
    let dl = z.local(ms);
    let tomorrow = z.utc_from_local(nl.year, nl.month as i64, nl.day as i64 + 1, 0, 0, 0);
    let tl = z.local(tomorrow);
    let has_clock = dl.hour != 0 || dl.min != 0;
    let time = en_gb_time(dl.hour, dl.min);
    if dl.year == nl.year && dl.month == nl.month && dl.day == nl.day {
        return format!("Expires today at {time}");
    }
    if dl.year == tl.year && dl.month == tl.month && dl.day == tl.day {
        return format!("Expires tomorrow at {time}");
    }
    let day = en_gb_day(&dl);
    if has_clock {
        format!("Expires {day} at {time}")
    } else {
        format!("Expires after {day}")
    }
}

/// `archiveLabel(note)` (:31-35).
pub fn archive_label(note: &Value, z: &Zone, now_ms: i64) -> String {
    let get = |k: &str| note.get(k).cloned().unwrap_or(Value::Null);
    let (archived_at, expires_raw, expires_at) = (get("archivedAt"), get("expiresAt"), get("expiresAt"));
    let a = expiry_date(&archived_at, z);
    let e = expiry_date(&expires_at, z);
    if let (Some(a), Some(e)) = (a, e)
        && a >= e {
            // `Expired ${expirationLabel(expiresAt).replace(/^Expires\s+/, "")}`
            let label = expiration_label(&expires_raw, z, now_ms);
            let rest = match label.strip_prefix("Expires") {
                Some(t) => t.trim_start().to_string(),
                None => label.clone(),
            };
            return format!("Expired {rest}");
        }
    match a.map(|ms| en_gb_day(&z.local(ms))) {
        Some(day) => format!("Archived {day}"),
        None => "Archived".into(),
    }
}

fn field_display(note: &Value, key: &str) -> String {
    // `String(note[key] || "")` — falsy (incl. missing/null/0/""/false) becomes ""
    match note.get(key) {
        Some(v) if js_truthy(v) => js_display(v),
        _ => String::new(),
    }
}

/// `activeOrder(notes)` (:21-27): active notes, urgent first, then pinned, then updatedAt
/// descending by localeCompare (stable ties). Returns the reordered owned notes.
pub fn active_order(notes: &Value) -> Vec<Value> {
    let arr: Vec<Value> = notes.as_array().cloned().unwrap_or_default();
    let mut out: Vec<Value> = arr
        .into_iter()
        .filter(|n| js_truthy(n) && n.get("state").and_then(Value::as_str) == Some("active"))
        .collect();
    out.sort_by(|a, b| {
        let au = a.get("priority").and_then(Value::as_str) == Some("urgent");
        let bu = b.get("priority").and_then(Value::as_str) == Some("urgent");
        if au != bu {
            return if au { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater };
        }
        let ap = a.get("pinned").is_some_and(js_truthy);
        let bp = b.get("pinned").is_some_and(js_truthy);
        if ap != bp {
            return if ap { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater };
        }
        let ka = field_display(a, "updatedAt");
        let kb = field_display(b, "updatedAt");
        // String(b.updatedAt||"").localeCompare(String(a.updatedAt||"")) — descending
        match js_compare(&kb, &ka) {
            -1 => std::cmp::Ordering::Less,
            1 => std::cmp::Ordering::Greater,
            _ => std::cmp::Ordering::Equal,
        }
    });
    out
}

/// `archiveOrder(notes)` (:28): archived notes, key `archivedAt || updatedAt || ""`,
/// localeCompare descending (stable ties).
pub fn archive_order(notes: &Value) -> Vec<Value> {
    let arr: Vec<Value> = notes.as_array().cloned().unwrap_or_default();
    let mut out: Vec<Value> = arr
        .into_iter()
        .filter(|n| js_truthy(n) && n.get("state").and_then(Value::as_str) == Some("archived"))
        .collect();
    out.sort_by(|a, b| {
        let key = |n: &Value| {
            let av = n.get("archivedAt").filter(|v| js_truthy(v));
            let uv = n.get("updatedAt").filter(|v| js_truthy(v));
            match (av, uv) {
                (Some(v), _) => js_display(v),
                (None, Some(v)) => js_display(v),
                _ => String::new(),
            }
        };
        match js_compare(&key(b), &key(a)) {
            -1 => std::cmp::Ordering::Less,
            1 => std::cmp::Ordering::Greater,
            _ => std::cmp::Ordering::Equal,
        }
    });
    out
}
