//! `showBirthdaysOnCalendar` — the installer birthday list expanded into the synthetic yearly
//! all-day events the browser puts on the dashboard calendar.
//!
//! Source of truth (frozen 1.5.26):
//! * `/api/birthdays` -> `{items:[{id,name,date:"MM-DD"}, …]}` (`http_routes_get.go:104`,
//!   `control-special-feeds.js:26-27`); the client keeps it as `window.DASHBOARD_LOCAL.birthdays`
//!   (`control-special-feeds.js:1-3`).
//! * `birthdayEvents(winStart,winEnd)` (`data-sources.js:9-28`) is the ONLY place that turns that
//!   list into events, and it returns `[]` unless `CONFIG.showBirthdaysOnCalendar`
//!   (`config-defaults.js:49`, shipped `true`).
//! * Every year the window spans gets one event per entry, `title: name+"'s Birthday"`,
//!   `allDay:true`, `start` = that year's local midnight, `cal = BIRTHDAY_CAL`
//!   (`{name:"Birthdays", color:"#d9c074", tag:"birthday"}`, `:10`).
//! * A day that does not exist in the year rolls to the LAST DAY OF THE SAME MONTH: `02-29`
//!   becomes Feb 28 off leap years (`:21` — `new Date(y,m,0)`).
//! * The window is `[startOfWeek(today)-weeksAbove*7, startOfWeek(today)+(weeksBelow+1)*7]`
//!   (`data-refresh.js:6-9`), inclusive at both ends (`:23`).

use serde_json::Value;

use crate::time::tz::Zone;

/// `BIRTHDAY_CAL.color` (`data-sources.js:10`) — the birthday calendar's own colour.
pub const BIRTHDAY_COLOR: &str = "#d9c074";

/// One installer birthday entry (only the two fields the calendar reads).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Birthday {
    pub name: String,
    pub date: String,
}

impl Birthday {
    /// `GET /api/birthdays` -> the `items` array, entries without a non-empty `name` and a valid
    /// `MM-DD` `date` dropped exactly as `birthdayEvents` skips them (`data-sources.js:17`).
    pub fn list_from_value(v: &Value) -> Vec<Birthday> {
        v.get("items")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Birthday::from_item).collect())
            .unwrap_or_default()
    }

    fn from_item(it: &Value) -> Option<Birthday> {
        let name = it.get("name").and_then(Value::as_str).filter(|s| !s.is_empty())?;
        let date = it.get("date").and_then(Value::as_str)?;
        if !valid_mmdd(date) {
            return None;
        }
        Some(Birthday { name: name.to_string(), date: date.to_string() })
    }

    /// `(month, day)` — the two `MM-DD` numbers.
    fn parts(&self) -> (i64, i64) {
        let m = self.date[0..2].parse().unwrap_or(0);
        let d = self.date[3..5].parse().unwrap_or(0);
        (m, d)
    }
}

/// `^(\\d{2})-(\\d{2})$` (`data-sources.js:18`).
fn valid_mmdd(s: &str) -> bool {
    s.len() == 5
        && s.as_bytes()[2] == b'-'
        && s.bytes().enumerate().all(|(i, b)| i == 2 || b.is_ascii_digit())
}

fn leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

/// Days in the normalised month `m` (1..=12); `m` outside 1..=12 rolls like `new Date(y, m, 0)`.
fn days_in_month(y: i64, m: i64) -> (i64, i64, i64) {
    let y = y + (m - 1).div_euclid(12);
    let m = (m - 1).rem_euclid(12) + 1;
    let d = match m {
        2 => if leap(y) { 29 } else { 28 },
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (y, m, d)
}

/// The local midnight of `name`'s birthday in `year`, with the `:21` roll-to-month-end rule.
pub fn birthday_start(z: &Zone, b: &Birthday, year: i64) -> i64 {
    let (m, day) = b.parts();
    let (y, m, last) = days_in_month(year, m);
    let day = if (1..=last).contains(&day) { day } else { last };
    z.utc_from_local(y, m, day, 0, 0, 0)
}

/// `birthdayEvents(winStart,winEnd)`: one all-day event per entry per year the window touches.
/// `(start_ms, title)` in list order (the JS pushes `y` outer, list inner; the caller re-sorts the
/// whole event list by start exactly like `data-refresh.js:85`).
pub fn birthday_events(z: &Zone, list: &[Birthday], win_start: i64, win_end: i64) -> Vec<(i64, String)> {
    let y0 = z.local(win_start).year;
    let y1 = z.local(win_end).year;
    let mut out = Vec::new();
    for y in y0..=y1 {
        for b in list {
            let start = birthday_start(z, b, y);
            if start >= win_start && start <= win_end {
                out.push((start, format!("{}'s Birthday", b.name)));
            }
        }
    }
    out
}
