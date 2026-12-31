//! F6 — the small DATE helpers the simple popups share: `FMT.dayLong` (`data-core.js:85`,
//! `{weekday:"long",month:"long",day:"numeric"}` at `LOCALE` en-US), the `YYYY-MM-DD` parse/format
//! pair `managed-schedules-popup.js:11-16` uses, and `addDays` on a calendar day.
//!
//! `managedScheduleLocalDate` builds `new Date(y, m-1, d)` — LOCAL midnight — and the label is
//! `FMT.dayLong.format(d)`. The kiosk only ever needs the calendar day itself, so the civil
//! arithmetic is exact and no zone is involved.
use crate::time::civil::{civil_from_days, days_from_civil, weekday_of_epoch_day};

/// `Intl` long weekday names at en-US.
// `weekday_of_epoch_day` is JS `getDay()`: 0 = Sunday (`civil.rs:37-39`).
const WEEKDAY_LONG: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
/// `Intl` long month names at en-US.
const MONTH_LONG: [&str; 12] = [
    "January", "February", "March", "April", "May", "June",
    "July", "August", "September", "October", "November", "December",
];

/// One calendar day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Day {
    pub y: i64,
    pub m: i64,
    pub d: i64,
}

impl Day {
    pub fn new(y: i64, m: i64, d: i64) -> Day {
        Day { y, m, d }
    }
    /// `managedScheduleLocalDate(iso)` (`managed-schedules-popup.js:11-14`): strict
    /// `^(\d{4})-(\d{2})-(\d{2})$`, and `null` when the constructed date is invalid
    /// (`Number.isNaN(+value)`) — a `2026-02-31` rolls over in JS, so the check is only for a
    /// parseable field, exactly as there.
    pub fn parse_iso(iso: &str) -> Option<Day> {
        let b = iso.as_bytes();
        if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
            return None;
        }
        let num = |r: std::ops::Range<usize>| -> Option<i64> {
            let s = &iso[r];
            if s.bytes().all(|c| c.is_ascii_digit()) { s.parse().ok() } else { None }
        };
        let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
        if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
            return None;
        }
        Some(Day { y, m, d })
    }
    /// `managedScheduleISO(date)` (`:15`): zero-padded `YYYY-MM-DD`.
    pub fn iso(self) -> String {
        format!("{:04}-{:02}-{:02}", self.y, self.m, self.d)
    }
    /// `FMT.dayLong.format(date)`: `"Monday, July 14"`.
    pub fn long(self) -> String {
        let dow = weekday_of_epoch_day(days_from_civil(self.y, self.m, self.d)) as usize % 7;
        format!("{}, {} {}", WEEKDAY_LONG[dow], MONTH_LONG[(self.m as usize - 1) % 12], self.d)
    }
    /// `addDays(date, n)` — the civil day `n` days away.
    pub fn add(self, n: i64) -> Day {
        let (y, m, d) = civil_from_days(days_from_civil(self.y, self.m, self.d) + n);
        Day { y, m: m as i64, d: d as i64 }
    }
    /// The `new Date()` "today" comparison `appCalendarActionStatus` makes (`date<today`).
    pub fn today_in(zone: &crate::time::tz::Zone, now_ms: i64) -> Day {
        let l = zone.local(now_ms);
        Day { y: l.year, m: l.month as i64, d: l.day as i64 }
    }
}

/// `FMT.dayLong.format(day)` for a `Date` at local midnight (the group popups' `#popwhen`).
pub fn day_long(day: Day) -> String {
    day.long()
}

/// One line for a simple popup's `#popwhen` from a wall-clock span: `dayLong · HH:MM` (+ ` – HH:MM`
/// when it ends the same day), the single-line projection of `eventPopupWhen`'s multi-line fragment
/// (`event-popup.js:12-33`) — the shared simple shell has one `when` line, not a `span.wstart`/
/// `span.wend` pair.
pub fn when_label(zone: &crate::time::tz::Zone, start_ms: i64, end_ms: Option<i64>) -> String {
    let l = zone.local(start_ms);
    let day = Day { y: l.year, m: l.month as i64, d: l.day as i64 };
    let mut out = format!("{} · {}", day.long(), crate::data::clockfmt::time(zone, start_ms));
    if let Some(e) = end_ms {
        let el = zone.local(e);
        if (el.year, el.month, el.day) == (l.year, l.month, l.day) {
            out.push_str(&format!(" – {}", crate::data::clockfmt::time(zone, e)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::Day;

    #[test]
    fn iso_round_trip_and_labels() {
        let d = Day::parse_iso("2026-07-14").expect("parses");
        assert_eq!(d.iso(), "2026-07-14");
        assert_eq!(d.long(), "Tuesday, July 14");
        assert!(Day::parse_iso("2026-7-14").is_none());
        assert!(Day::parse_iso("2026-13-01").is_none());
    }

    #[test]
    fn add_days_crosses_months() {
        assert_eq!(Day::new(2026, 1, 31).add(1).iso(), "2026-02-01");
        assert_eq!(Day::new(2026, 3, 1).add(-1).iso(), "2026-02-28");
        assert_eq!(Day::new(2026, 12, 25).add(7).iso(), "2027-01-01");
    }
}
