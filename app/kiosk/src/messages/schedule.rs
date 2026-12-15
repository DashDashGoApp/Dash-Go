//! `schedule` — the date-aware sources of the rotation: temporary spotlight messages and
//! the recurring scheduled messages, plus the calendar helpers they use
//! (`app/ui/js/messages-schedule.js:6-70`). Pure over an injected clock + `Zone`.

use serde_json::{Value, json};

use crate::time::civil::{days_from_civil, weekday_of_epoch_day};
use crate::time::tz::Zone;

use super::jsval::*;

/// `DAY` (`data-core.js:5`).
pub const DAY_MS: f64 = 86_400_000.0;
/// A temporary message with no usable weight is worth this (`messages-schedule.js:9`).
pub const TEMP_DEFAULT_WEIGHT: f64 = 500.0;
/// ... and a scheduled message this (:67).
pub const SCHEDULED_DEFAULT_WEIGHT: f64 = 25.0;
/// `xweeks` is clamped to a 3-or-4-week interval; `xmonths` to 2..=11 (:53,:61).
pub const XWEEKS_MIN: f64 = 3.0;
pub const XWEEKS_MAX: f64 = 4.0;
pub const XMONTHS_MIN: f64 = 2.0;
pub const XMONTHS_MAX: f64 = 11.0;

fn field<'a>(v: &'a Value, key: &str) -> &'a Value {
    v.get(key).unwrap_or(&Value::Null)
}

fn id_field(m: &Value) -> Value {
    m.get("id").cloned().unwrap_or(Value::Null)
}

/// `activeTempMessages` (`messages-schedule.js:6-11`): live while `+expiresAt > now`.
pub fn active_temp_messages(items: &Value, now_ms: f64) -> Vec<Value> {
    let arr: &[Value] = items.as_array().map(|a| a.as_slice()).unwrap_or(&[]);
    arr.iter()
        .filter(|m| {
            to_number(field(m, "expiresAt")) > now_ms && truthy(field(m, "text"))
        })
        .map(|m| {
            json!({
                "text": field(m, "text"),
                "weight": or(field(m, "weight"), TEMP_DEFAULT_WEIGHT),
                "temporary": true,
                "id": id_field(m),
            })
        })
        .collect()
}

/// `_schedDate` (`messages-schedule.js:12-17`): `YYYY-MM-DD` plus `H:MM`, built as a LOCAL
/// wall clock (`new Date(y, mo-1, d, h, mi)` in JS, where months are 0-based; `Zone`
/// takes 1-based months, so the `-1` does not carry over), and a DST gap shifts it forward like V8.
fn sched_date(date_str: &Value, time_str: &Value, zone: &Zone) -> Option<f64> {
    let ds = if truthy(date_str) { to_string(date_str) } else { String::new() };
    let ts = if truthy(time_str) { to_string(time_str) } else { "00:00".to_string() };
    let d: Vec<&str> = ds.split('-').collect();
    if d.len() != 3
        || d[0].len() != 4
        || d[1].len() != 2
        || d[2].len() != 2
        || !d.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let t: Vec<&str> = ts.split(':').collect();
    if t.len() != 2 || (t[0].len() != 1 && t[0].len() != 2) || t[1].len() != 2 || !t.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let (y, mo, day) = (d[0].parse::<i64>().ok()?, d[1].parse::<i64>().ok()?, d[2].parse::<i64>().ok()?);
    let (hh, mi) = (t[0].parse::<i64>().ok()?, t[1].parse::<i64>().ok()?);
    Some(zone.utc_from_local(y, mo, day, hh, mi, 0) as f64)
}

/// `_dateOnlyMs` (:18): local midnight of `d`'s civil day.
fn date_only_ms(ms: f64, zone: &Zone) -> f64 {
    let l = zone.local(ms as i64);
    zone.utc_from_local(l.year, l.month as i64, l.day as i64, 0, 0, 0) as f64
}

/// `new Date(ms).getDay()` (0 = Sunday).
fn get_day(ms: f64, zone: &Zone) -> f64 {
    let l = zone.local(ms as i64);
    weekday_of_epoch_day(days_from_civil(l.year, l.month as i64, l.day as i64)) as f64
}

fn same_month_day(a: f64, b: f64, zone: &Zone) -> bool {
    zone.local(a as i64).day == zone.local(b as i64).day
}

fn same_year_day(a: f64, b: f64, zone: &Zone) -> bool {
    let (x, y) = (zone.local(a as i64), zone.local(b as i64));
    x.month == y.month && x.day == y.day
}

/// `_minutesOfDay` (:19).
fn minutes_of_day(ms: f64, zone: &Zone) -> f64 {
    let l = zone.local(ms as i64);
    (l.hour as i64 * 60 + l.min as i64) as f64
}

/// `String(x).split(":").map(Number)` for the `H:MM` bounds of `_insideTimeWindow`.
fn time_parts(v: &Value, default: &str) -> Option<(f64, f64)> {
    let s = if truthy(v) { to_string(v) } else { default.to_string() };
    let nums: Vec<f64> = s
        .split(':')
        .map(|p| trim_js(p).parse::<f64>().unwrap_or(f64::NAN))
        .collect();
    if nums.len() < 2 || nums.iter().any(|n| n.is_nan()) {
        return None;
    }
    Some((nums[0], nums[1]))
}

/// `_insideTimeWindow` (:22-28); an end before the start wraps past midnight.
fn inside_time_window(ms: f64, start: &Value, end: &Value, zone: &Zone) -> bool {
    let (s, e) = match (time_parts(start, "00:00"), time_parts(end, "23:59")) {
        (Some(a), Some(b)) => (a, b),
        _ => return false,
    };
    let (s, e) = (s.0 * 60.0 + s.1, e.0 * 60.0 + e.1);
    let n = minutes_of_day(ms, zone);
    if e >= s { n >= s && n <= e } else { n >= s || n <= e }
}

/// `addDays` (`data-core.js:13`): civil-day arithmetic in local time (DST-safe).
fn add_days(ms: f64, n: i64, zone: &Zone) -> f64 {
    let l = zone.local(ms as i64);
    zone.utc_from_local(l.year, l.month as i64, l.day as i64 + n, 0, 0, 0) as f64
}

/// `Math.round` (rounds half toward +infinity), which is what the DST-tolerant week math needs.
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// `activeScheduledMessages` (`messages-schedule.js:29-70`): which recurrence entries are on
/// air at `now_ms`.
pub fn active_scheduled_messages(items: &Value, now_ms: f64, zone: &Zone) -> Vec<Value> {
    let arr: &[Value] = items.as_array().map(|a| a.as_slice()).unwrap_or(&[]);
    let today = date_only_ms(now_ms, zone);
    let mut out = Vec::new();
    for m in arr {
        if !m.is_object() || !truthy(field(m, "text")) {
            continue;
        }
        let Some(start) = sched_date(field(m, "startDate"), field(m, "startTime"), zone) else {
            continue;
        };
        let start_day = date_only_ms(start, zone);
        if today < start_day {
            continue;
        }
        let rec = if truthy(field(m, "recurrence")) { to_string(field(m, "recurrence")) } else { "once".to_string() };
        if rec == "once" {
            let end_default = field(m, "endDate");
            let end_date = if truthy(end_default) { end_default.clone() } else { field(m, "startDate").clone() };
            let Some(mut end) = sched_date(&end_date, &if truthy(field(m, "endTime")) { field(m, "endTime").clone() } else { json!("23:59") }, zone) else {
                continue;
            };
            if end < start {
                end = add_days(end, 1, zone);
            }
            if now_ms < start || now_ms > end {
                continue;
            }
        } else {
            let stop = if truthy(field(m, "endDate")) { sched_date(field(m, "endDate"), &json!("23:59"), zone) } else { None };
            if let Some(stop) = stop
                && now_ms > stop {
                    continue;
                }
            if !inside_time_window(now_ms, field(m, "startTime"), field(m, "endTime"), zone) {
                continue;
            }
            if rec == "weekly" || rec == "biweekly" || rec == "xweeks" {
                let days: Vec<f64> = match field(m, "days") {
                    Value::Array(a) if !a.is_empty() => a.iter().map(to_number).collect(),
                    _ => vec![get_day(start, zone)],
                };
                if !days.iter().any(|d| *d == get_day(now_ms, zone)) {
                    continue;
                }
                // Rounded day difference: a span across a DST changeover is 23 or 25 hours
                // per day, and plain floor division would drop a whole week.
                let weeks = (js_round((today - start_day) / DAY_MS) / 7.0).floor();
                if rec == "biweekly" && weeks % 2.0 != 0.0 {
                    continue;
                }
                if rec == "xweeks" {
                    let interval = XWEEKS_MIN.max(XWEEKS_MAX.min(or(field(m, "intervalWeeks"), 3.0)));
                    if weeks < 0.0 || weeks % interval != 0.0 {
                        continue;
                    }
                }
            } else if rec == "monthly" {
                if !same_month_day(now_ms, start, zone) {
                    continue;
                }
            } else if rec == "xmonths" {
                if !same_month_day(now_ms, start, zone) {
                    continue;
                }
                let (a, b) = (zone.local(now_ms as i64), zone.local(start as i64));
                let diff = (a.year - b.year) * 12 + (a.month as i64 - b.month as i64);
                let interval = XMONTHS_MIN.max(XMONTHS_MAX.min(or(field(m, "intervalMonths"), 2.0)));
                if diff < 0 || (diff as f64) % interval != 0.0 {
                    continue;
                }
            } else if rec == "yearly"
                && !same_year_day(now_ms, start, zone) {
                    continue;
                }
        }
        out.push(json!({
            "text": field(m, "text"),
            "weight": or(field(m, "weight"), SCHEDULED_DEFAULT_WEIGHT),
            "scheduled": true,
            "id": id_field(m),
        }));
    }
    out
}
