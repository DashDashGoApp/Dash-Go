//! `cal_dates` — the calendar JS's date helpers (`data-core.js:5-21`) replayed on the generic
//! C3b `Zone`: startOfDay/startOfWeek/addDays/sameDay/localDateKey/getDay. All calendar wall-clock
//! arithmetic is calendar-day based (never +n*DAY ms), exactly like the JS: a week containing a
//! DST changeover would otherwise land at 23:00/01:00 and mislabel cells (the JS comments say so;
//! the multi-TZ fixtures pin the behavior).

use crate::layout::launcher::LPU;
use crate::time::civil::{civil_from_days, days_from_civil, weekday_of_epoch_day};
use crate::time::tz::Zone;

pub const DAY_MS: f64 = 86_400_000.0;

/// JS `Math.round`: half toward +infinity (Rust `f64::round` is half-away-from-zero — different
/// on negatives, e.g. parity/week math in zones west of Greenwich).
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// JS `startOfDay(d)` = `new Date(y, mo, d)` — local midnight of `ms`'s civil day (V8 gap/overlap
/// rules via `Zone`).
pub fn start_of_day(z: &Zone, ms: i64) -> i64 {
    z.start_of_day_ms(ms)
}

/// JS `addDays(d, n)` = `new Date(y, mo, d + n)` — civil-day addition, wall time preserved.
/// Calendar callers pass local midnights, so the day-resolved wall time stays 00:00-equivalent.
pub fn add_days(z: &Zone, ms: i64, n: i64) -> i64 {
    z.add_days_ms(ms, n)
}

/// JS `d.getDay()` for a local instant.
pub fn get_day(z: &Zone, ms: i64) -> i64 {
    let l = z.local(ms);
    weekday_of_epoch_day(days_from_civil(l.year, l.month as i64, l.day as i64))
}

/// JS `startOfWeek(d)` — local-day subtraction to the configured first weekday.
pub fn start_of_week(z: &Zone, ms: i64, first_day_of_week: i64) -> i64 {
    let x = start_of_day(z, ms);
    let diff = (get_day(z, x) - first_day_of_week + 7) % 7;
    add_days(z, x, -diff)
}

/// JS `sameDay(a, b)`.
pub fn same_day(z: &Zone, a: i64, b: i64) -> bool {
    let (la, lb) = (z.local(a), z.local(b));
    la.year == lb.year && la.month == lb.month && la.day == lb.day
}

/// JS `localDateKey(d)` = `"YYYY-MM-DD"` local.
pub fn local_date_key(z: &Zone, ms: i64) -> String {
    let l = z.local(ms);
    format!("{}-{:02}-{:02}", l.year, l.month, l.day)
}

pub fn local_month(z: &Zone, ms: i64) -> u32 {
    z.local(ms).month
}
pub fn local_date(z: &Zone, ms: i64) -> u32 {
    z.local(ms).day
}
pub fn local_year(z: &Zone, ms: i64) -> i64 {
    z.local(ms).year
}

/// Epoch-day of the local civil day containing `ms` (DST-safe: derived from local fields).
pub fn local_epoch_day(z: &Zone, ms: i64) -> i64 {
    let l = z.local(ms);
    days_from_civil(l.year, l.month as i64, l.day as i64)
}

/// Whole local calendar days from `from_ms`'s day to `to_ms`'s day. Counted on civil dates, so a
/// 23 h or 25 h DST day is still one day (an ms difference divided by 86 400 000 truncates the
/// 23 h spring-forward day to zero and moves every later event one day early).
pub fn day_diff(z: &Zone, from_ms: i64, to_ms: i64) -> i64 {
    local_epoch_day(z, to_ms) - local_epoch_day(z, from_ms)
}

/// Local civil instant for an (epoch-day, wall-time-of-day) pair — used by the geometry port;
/// mirrors `new Date(y, mo, d)` + ms offset at midnight anchors.
pub fn midnight_on_epoch_day(z: &Zone, epoch_day: i64) -> i64 {
    let (y, m, d) = civil_from_days(epoch_day);
    z.utc_from_local(y, m as i64, d as i64, 0, 0, 0)
}

/// `LPU` re-export so geometry callers share one LayoutUnit constant through this module.
pub const LPU_UNITS: i64 = LPU;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn js_round_matches_math_round_on_negatives() {
        assert_eq!(js_round(-2.5), -2.0); // Math.round(-2.5) === -2 (Rust .round() would be -3)
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-0.5), -0.0);
    }
    #[test]
    fn chatham_midnights_are_not_day_aligned() {
        let z = Zone::load_named("Pacific/Chatham");
        let ms = z.utc_from_local(2026, 6, 14, 0, 0, 0); // +12:45 winter
        assert_ne!(ms % (86_400_000), 0);
        assert_eq!(local_date_key(&z, ms), "2026-06-14");
    }
}
