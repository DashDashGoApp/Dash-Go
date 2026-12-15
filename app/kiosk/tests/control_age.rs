//! FX96 item 11 — ONE age formatter for the Dashboard Control console, and no negative ages.
//!
//! The console printed three shapes for "how old is this data": `ago()`'s `Nm ago`, the bare
//! `PAGE RUNNING Nm`, and (on the Calendars page) `Cache 20756d ago`. Two of the three were also
//! fed a SECONDS stamp and subtracted it from a MILLISECOND clock — `events.cache.json`'s
//! `generatedAt` is `time.Now().Unix()` (`app/internal/weather/weather_payload.go:275`,
//! `app/internal/calendar/events/types.go:108`) while `lastCalOK`/`BOOT_TS` are `Date.now()` — and
//! a stamp that sat AHEAD of the pinned clock printed a negative minute count (`-10776m`).
//!
//! The rule this test pins: [`age_label`] is the console's only age string. It normalises a
//! seconds stamp to ms (the same `normalizeEpochMs` rule `app/ui/js/display-health.js:21` already
//! applies to message feeds), floors the delta at zero, and answers `never` / `just now` /
//! `Nm ago` / `Nh ago` / `Nd ago` — never a negative, never a bare number.
use dashgo_kiosk::data::control_api::{age_label, freshness_rows, fmt_age, Fresh};

const NOW: i64 = 1_797_000_000_000;

fn ms_ago(ms: i64) -> String {
    age_label(Some(NOW - ms), NOW)
}

#[test]
fn a_seconds_stamp_is_read_as_seconds_not_as_1970() {
    // The console's calendar freshness/cache stamps arrive in SECONDS (the Go server's
    // `generatedAt`), so `now - t` in ms would read 56 years: the pre-FX96 console printed
    // `Cache 20756d ago` for this exact input.
    let secs = NOW / 1000 - 300;
    assert_eq!(age_label(Some(secs), NOW), "5m ago");
    // The defect itself: the raw ms clock minus a seconds stamp is ~20756 DAYS (the capture's
    // `Cache 20756d ago`), i.e. a days-scale string, not minutes.
    let raw = fmt_age(NOW - secs);
    assert!(raw.ends_with('d') && raw.trim_end_matches('d').parse::<i64>().unwrap() > 20_000, "raw subtraction: {raw}");
}

#[test]
fn a_stamp_ahead_of_the_clock_floors_at_zero() {
    // `-10776m` / `-31428m` in the 1.5.26 captures: a stamp pinned after the clock. The console
    // must never paint a negative age again.
    assert_eq!(ms_ago(-10_776 * 60_000), "just now");
    assert_eq!(age_label(Some(NOW + 1), NOW), "just now");
    assert_eq!(age_label(Some(NOW + 365 * 86_400_000), NOW), "just now");
}

#[test]
fn an_absent_stamp_is_never() {
    assert_eq!(age_label(None, NOW), "never");
    assert_eq!(age_label(Some(0), NOW), "never");
}

#[test]
fn the_label_has_one_shape() {
    let cases = [
        (0, "just now"),
        (59_999, "just now"),
        (60_000, "1m ago"),
        (59 * 60_000, "59m ago"),
        (60 * 60_000, "1h ago"),
        (47 * 3_600_000, "47h ago"),
        (48 * 3_600_000, "2d ago"),
    ];
    for (ms, want) in cases {
        assert_eq!(ms_ago(ms), want, "{ms} ms ago");
    }
    // ONE shape: absent, fresh, or `<n><unit> ago`. A bare number (the old `PAGE RUNNING -10776m`)
    // or a negative one is a failure, not a variant.
    for ms in [0, 1, 59_000, 60_000, 3_600_000, 200 * 3_600_000, -5_000] {
        let s = age_label(Some(NOW - ms), NOW);
        assert!(s == "never" || s == "just now" || s.ends_with(" ago"), "{s} is not one of the console's three shapes");
        assert!(!s.contains('-'), "{s} carries a negative number");
    }
}

#[test]
fn every_freshness_row_uses_that_one_formatter() {
    let fresh = Fresh {
        cal_ok_ms: Some(NOW / 1000 - 120), // seconds, as the server sends it
        wx_ok_ms: Some(NOW + 60_000),      // ahead of the clock
        events: 42,
        boot_ms: Some(NOW - 7 * 60_000),
    };
    let rows = freshness_rows(&fresh, NOW);
    let v: Vec<&str> = rows.iter().map(|s| s.value.as_str()).collect();
    assert_eq!(v, vec!["2m ago", "just now", "42"], "Calendar/Weather rows: {v:?}");
    // `Page running` is the same formatter (it used to print a bare, negative `fmtAge`).
    assert_eq!(age_label(fresh.boot_ms, NOW), "7m ago");
}
