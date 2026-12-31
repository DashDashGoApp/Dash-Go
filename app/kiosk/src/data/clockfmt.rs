//! The 12/24-hour clock for text built on demand: popups, the alert bar and Control labels.
//!
//! 1.5.26 has one global `FMT`, rebuilt when `CONFIG.clock24` flips (`data-core.js:78-93`). This is
//! its counterpart, set from the accepted settings by every `LiveScene` build. It is per THREAD: the
//! frame loop builds every surface on one thread, and parallel tests cannot disturb each other.
//!
//! Cached or fingerprinted painters (calendar cells, span bars, agenda) must NOT read it. They take
//! `GeomType::clock24`, so that a flip is part of their cache key.
use std::cell::Cell;

use super::sunfmt::hm2;
use crate::time::tz::Zone;

thread_local! {
    static CLOCK24: Cell<bool> = const { Cell::new(true) };
}

/// `buildFormatters()` after a settings payload.
pub fn use_clock24(on: bool) {
    CLOCK24.with(|c| c.set(on));
}

pub fn clock24() -> bool {
    CLOCK24.with(Cell::get)
}

/// `FMT.time` for a wall-clock hour and minute: `18:30` or `6:30 PM`.
pub fn hm(hour: u32, min: u32) -> String {
    hm2(hour, min, clock24())
}

/// `FMT.time.format(ms)` in the dashboard's zone.
pub fn time(z: &Zone, ms: i64) -> String {
    crate::layout::calendar::cal_sig::fmt_time(z, clock24(), ms)
}

/// `FMT.hour`: `07` or `7 AM`.
pub fn hour(h: u32) -> String {
    if clock24() {
        return format!("{h:02}");
    }
    let h12 = if h.is_multiple_of(12) { 12 } else { h % 12 };
    format!("{h12} {}", if h < 12 { "AM" } else { "PM" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_clocks_match_intl() {
        assert_eq!((hm(0, 5), hm(18, 30), hour(7)), ("00:05".into(), "18:30".into(), "07".into()));
        use_clock24(false);
        assert_eq!((hm(0, 5), hm(12, 0), hm(18, 30)), ("12:05 AM".into(), "12:00 PM".into(), "6:30 PM".into()));
        // node: Intl.DateTimeFormat("en-US",{hour:"numeric",hour12:true})
        assert_eq!([0, 7, 12, 13].map(hour), ["12 AM", "7 AM", "12 PM", "1 PM"]);
    }
}
