//! `cal_sig` — layout signatures, iso week badges, the 24h time formatter, and the payMatch
//! classifier, ported operation-for-operation from `calendar-grid.js` + `data-core.js` +
//! `config-defaults.js:148`. The FNV-1a hash mirrors JS `Math.imul`/`>>>` on u32 (wrapping ops).
use crate::time::tz::Zone;

use super::cal_dates::{add_days, get_day, js_round, start_of_day};

/// `calendar-grid.js:isoWeekInfo(d)` — Thursday-based week; inputs are local midnights, so the
/// `(x-week1)/DAY` ms difference may sit ±1h from an integer week on DST weeks and is cleaned by
/// Math.round exactly as the JS does. JS returns the raw formula value (no ISO year fold) — the
/// port stays faithful to the app, not to ISO-8601.
pub fn iso_week_info(z: &Zone, ms: i64) -> (i64, i64) {
    let mut x = start_of_day(z, ms);
    let shift = 3 - ((get_day(z, x) + 6) % 7);
    x = add_days(z, x, shift);
    let year = z.local(x).year;
    let week1 = z.utc_from_local(year, 1, 4, 0, 0, 0); // new Date(x.getFullYear(), 0, 4)
    let fday = (get_day(z, week1) + 6) % 7;
    let week = 1 + js_round((((x - week1) as f64) / 86_400_000.0 - 3.0 + fday as f64) / 7.0) as i64;
    (year, week)
}

/// `calendar-grid.js:isoWeekLabel` — "W"+week padded to 2.
pub fn iso_week_label(z: &Zone, ms: i64) -> String {
    let (_, week) = iso_week_info(z, ms);
    format!("W{:02}", week)
}

/// One input row for `calendarEventSignature`: the exact numbers JS mixes per event.
pub struct SigEvent {
    pub start_ms: i64,
    pub end_ms: Option<i64>,
    pub title_len: usize,
    pub uid_len: usize,
    pub cal_name_len: usize,
    pub owner_len: usize,
    pub all_day: bool,
}

/// `calendar-grid.js:calendarEventSignature`. mix(v) is `h ^= v>>>0; h = imul(h,16777619)`:
/// v>>>0 is ToUint32 (mod 2^32 — Rust `as u32` bit-truncates identically on negatives), and
/// Math.floor(ms/60000) is floor division (div_euclid).
pub fn calendar_event_signature(events: &[SigEvent]) -> String {
    let mut h: u32 = 2166136261;
    let mut mix = |v: i64| {
        h ^= v as u32;
        h = h.wrapping_mul(16777619);
    };
    mix(events.len() as i64); // mix(EVENTS.length||0) — length is never 0-with-... ; len 0 -> 0
    for e in events {
        // JS: Math.floor((+ev.start||0)/60000) — a 0/missing start floors to 0 either way.
        let s = if e.start_ms == 0 { 0 } else { e.start_ms };
        let e_ms = e.end_ms.unwrap_or(e.start_ms);
        let e_ms = if e_ms == 0 { 0 } else { e_ms };
        mix(s.div_euclid(60_000));
        mix(e_ms.div_euclid(60_000));
        mix(e.title_len as i64);
        mix(e.uid_len as i64);
        mix(e.cal_name_len as i64);
        mix(e.owner_len as i64);
        if e.all_day {
            mix(17);
        }
    }
    to_base36(h) // (h>>>0).toString(36)
}

fn to_base36(mut v: u32) -> String {
    if v == 0 {
        return "0".into();
    }
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while v > 0 {
        out.push(digits[(v % 36) as usize]);
        v /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

/// `calendar-grid.js:calendarWeatherSignature` (WX daily arrays as plain inputs). JS
/// `Math.round(arr&&arr[i]||0)` = half toward +inf; falsy slots land on 0 either way.
pub fn calendar_weather_signature(dates: &[String], hi: &[f64], lo: &[f64], n: usize) -> String {
    if dates.is_empty() {
        return "nowx".into();
    }
    let mut out = String::new();
    for i in 0..n.min(dates.len()) {
        let rh = js_round(hi.get(i).copied().unwrap_or(0.0)) as i64;
        let rl = js_round(lo.get(i).copied().unwrap_or(0.0)) as i64;
        out.push_str(&format!("{}:{}/{};", dates[i], rh, rl));
    }
    out
}

/// `FMT.time` with the shipped default `CONFIG.clock24: true` (hour:"numeric", minute:"2-digit",
/// hour12:false) — Node 26 en-US prints zero-padded `HH:MM` (recorded: "09:00","00:00","23:59").
pub fn fmt_time_24(z: &Zone, ms: i64) -> String {
    let l = z.local(ms);
    format!("{:02}:{:02}", l.hour, l.min)
}

/// `FMT.time` for the `CONFIG.clock24: false` path (`buildFormatters()`, data-core.js:79-94,
/// rebuilt when the setting flips): `Intl.DateTimeFormat(LOCALE,{hour:"numeric",minute:"2-digit",
/// hour12:true})` — recorded byte-exact in `fixtures/layout/cal_spanbar.json` (node v26.8.1,
/// en-US): 12-hour hour WITHOUT leading zero, two-digit minute, a PLAIN space (U+0020) before
/// the AM/PM dayperiod ("10:05 PM", "7:00 AM", "12:05 AM").
pub fn fmt_time_12(z: &Zone, ms: i64) -> String {
    let l = z.local(ms);
    let h = l.hour % 12;
    let hr12 = if h == 0 { 12 } else { h };
    let ap = if l.hour < 12 { "AM" } else { "PM" };
    format!("{hr12}:{:02} {ap}", l.min)
}

/// `FMT.time.format` dispatch on the (runtime-mutable) `CONFIG.clock24`.
pub fn fmt_time(z: &Zone, clock24: bool, ms: i64) -> String {
    if clock24 {
        fmt_time_24(z, ms)
    } else {
        fmt_time_12(z, ms)
    }
}

/// `CONFIG.payMatch = /pay\s?day/i` — literal "pay" + optional single whitespace + "day",
/// case-insensitive (`\s` restricted to the ASCII whitespace class the app's titles exercise).
pub fn pay_match(title: &str) -> bool {
    let lc: Vec<char> = title.chars().map(|c| c.to_ascii_lowercase()).collect();
    let m: Vec<char> = "pay".chars().collect();
    let d: Vec<char> = "day".chars().collect();
    let ws = |c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}' | '\u{b}');
    for i in 0..lc.len() {
        if i + 3 <= lc.len() && lc[i..i + 3] == m[..] {
            let mut j = i + 3;
            if j < lc.len() && ws(lc[j]) {
                j += 1;
            }
            if j + 3 <= lc.len() && lc[j..j + 3] == d[..] {
                return true;
            }
        }
    }
    false
}

/// JS Number -> shortest round-trip decimal for the span-bar `calc(x% ...)` style strings
/// (values are always `k/7*100`, k in 0..=7 — never exponent notation). Rust `{}` and V8 String()
/// agree on every reachable value (the full plan replay asserts this against 239 recorded
/// renderCalendar outputs); the v8 unit test pins the k table against node directly.
pub fn js_num(x: f64) -> String {
    format!("{}", x)
}

/// `FMT.monthS` (en-US short months, the kiosk LOCALE).
pub fn month_short(month: u32) -> &'static str {
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    M[(month as usize).saturating_sub(1) % 12]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn base36_matches_js_tostring36() {
        // node: (2166136261>>>0).toString(36) === "ztntfp" (verified against node 26)
        assert_eq!(to_base36(2166136261), "ztntfp");
        assert_eq!(to_base36(0), "0");
        assert_eq!(to_base36(35), "z");
        assert_eq!(to_base36(36), "10");
    }
    #[test]
    fn pay_match_matches_the_regex() {
        assert!(pay_match("pay day payout reminder for June"));
        assert!(pay_match("Payday"));
        assert!(pay_match("PAY\tDAY"));
        assert!(!pay_match("payment day"));
        assert!(!pay_match("paid day"));
        assert!(pay_match("ppay day")); // regex is unanchored: "pay day" occurs inside
        assert!(!pay_match("pay  day")); // two spaces: \s? matches at most one
    }
    #[test]
    fn js_num_style_strings_match_v8() {
        let want = ["0", "14.285714285714285", "28.57142857142857", "42.857142857142854", "57.14285714285714", "71.42857142857143", "85.71428571428571", "100"];
        for k in 0..=7usize {
            let x = (k as f64 / 7.0) * 100.0;
            assert_eq!(js_num(x), want[k], "k={k}");
        }
    }
    #[test]
    fn fmt_time_12_matches_recorded_intl() {
        // Byte-for-byte the strings node v26.8.1 Intl en-US hour12:true recorded in
        // fixtures/layout/cal_spanbar.json (plain U+0020 before AM/PM).
        let z = Zone::load_named("America/Chicago");
        let mk = |h: i64, mi: i64| z.utc_from_local(2026, 11, 4, h, mi, 0);
        assert_eq!(fmt_time_12(&z, mk(22, 5)), "10:05 PM");
        assert_eq!(fmt_time_12(&z, mk(7, 0)), "7:00 AM");
        assert_eq!(fmt_time_12(&z, mk(0, 5)), "12:05 AM");
        assert_eq!(fmt_time_12(&z, mk(12, 30)), "12:30 PM");
        assert_eq!(fmt_time_12(&z, mk(13, 5)), "1:05 PM");
        assert_eq!(fmt_time(&z, false, mk(22, 5)), "10:05 PM");
        assert_eq!(fmt_time(&z, true, mk(22, 5)), "22:05");
    }
    #[test]
    fn iso_week_matches_recorded_anchors() {
        let z = Zone::load_named("America/Chicago");
        let mk = |y: i64, m: i64, d: i64| z.utc_from_local(y, m, d, 0, 0, 0);
        assert_eq!(iso_week_info(&z, mk(2026, 12, 28)), (2026, 53));
        assert_eq!(iso_week_info(&z, mk(2027, 1, 1)), (2026, 53));
        assert_eq!(iso_week_info(&z, mk(2026, 1, 4)), (2026, 1));
        assert_eq!(iso_week_info(&z, mk(2026, 6, 7)), (2026, 23));
        assert_eq!(iso_week_label(&z, mk(2026, 12, 28)), "W53");
    }
}
