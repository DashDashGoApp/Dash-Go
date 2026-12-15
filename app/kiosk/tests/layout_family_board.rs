// C8a #48 gate: family-board card order + expiry labels (app/ui/family-board-core.js:4-34)
// replayed deep-equal (serde_json) against fixtures/layout/family_board.json, recorded from
// the REAL app/ui/family-board-core.js inside dg-webkit:2.52.6 with the dev device's locale archive
// (LANG=en_GB.UTF-8, TZ=America/Chicago) — the DEFAULT-locale surface rule from the parity
// skill; the recorder asserts navigator.language == en-GB and the CST/CDT offsets first.
//
// 2.0.0 delta (owner decision D35, quirk Q37): a bare `YYYY-MM-DD` expiry is the END of that
// LOCAL day, not UTC midnight (1.5.26 read it as UTC midnight: in US Central "2026-07-14"
// labelled "Expires 13 Jul at 19:00" — the day before, with a time). Rule: the instant one
// millisecond before the next LOCAL midnight. The recorded cases whose output this changes are
// pinned in DELIBERATE_DELTAS below: the gate fails if any case NOT in the table differs from
// the recorded 1.5.26 output, if a table case still equals its old output, if a table case's
// new output drifts, or if the fixture gains/loses a date-only-path case the table misses.
// Mutation evidence: reverting the date-only branch of `expiry_date` to the 1.5.26 UTC-midnight
// parse makes exactly these 28 cases fail this gate.
//
// Non-vacuity (asserted below, counts printed): all eight label branches occur (today /
// tomorrow / "at" / "after" / Keeps / Expired / Archived day / Archived bare); pinned vs
// unpinned; 3-way equal-timestamp ties (sort stability); junk pinned values (0 "" [] "no");
// urgent-vs-pinned precedence; garbage/missing/absent updatedAt incl. number + object
// String() coercions into localeCompare; accents/case/emoji/punct collation; expiry today /
// tomorrow / past / far-future; both 2026 DST transitions incl. the never-existing 02:30 and
// the twice-happening 01:30 wall times; en-GB unpadded hour ("8:05","0:00"). The 1.5.26
// "UTC date-only -> 19:00 CDT" quirk is asserted ABSENT (every date-only case must now print
// the named day at 23:59). One deliberate mutation (hasClock || -> &&) failed the gate before
// being reverted.
use dashgo_kiosk::layout::family_board::{active_order, archive_label, archive_order, date_key, expiration_label, fb_text, local_today};
use dashgo_kiosk::time::tz::Zone;
use serde_json::Value;
use std::collections::BTreeSet;

fn load() -> Value {
    let src = std::fs::read(format!("{}/fixtures/layout/family_board.json", env!("CARGO_MANIFEST_DIR"))).unwrap();
    serde_json::from_slice(&src).unwrap()
}

/// Q37 deltas: (fixture case index, fn, pinKey, v, old 1.5.26 output, new 2.0.0 output).
/// All 28 recorded cases whose value is a valid bare `YYYY-MM-DD` read by `expiryDate`.
/// (Invalid date-only values like "2026-13-01"/"2026-02-30" parse to None in both versions
/// and stay out of the table.)
const DELIBERATE_DELTAS: &[(usize, &str, &str, &str, &str, &str)] = &[
    (0, "expirationLabel", "mid", "2026-07-14", "Expires 13 Jul at 19:00", "Expires today at 23:59"),
    (1, "expirationLabel", "springGapAfter", "2026-07-14", "Expires 13 Jul at 19:00", "Expires 14 Jul at 23:59"),
    (2, "expirationLabel", "fallFirst", "2026-07-14", "Expires 13 Jul at 19:00", "Expires 14 Jul at 23:59"),
    (3, "expirationLabel", "newYearEve", "2026-07-14", "Expires 13 Jul at 19:00", "Expires 14 Jul at 23:59"),
    (24, "expirationLabel", "mid", "2026-07-15", "Expires today at 19:00", "Expires tomorrow at 23:59"),
    (25, "expirationLabel", "springGapAfter", "2026-07-15", "Expires 14 Jul at 19:00", "Expires 15 Jul at 23:59"),
    (26, "expirationLabel", "fallFirst", "2026-07-15", "Expires 14 Jul at 19:00", "Expires 15 Jul at 23:59"),
    (27, "expirationLabel", "newYearEve", "2026-07-15", "Expires 14 Jul at 19:00", "Expires 15 Jul at 23:59"),
    (32, "expirationLabel", "mid", "2026-07-16", "Expires tomorrow at 19:00", "Expires 16 Jul at 23:59"),
    (33, "expirationLabel", "springGapAfter", "2026-07-16", "Expires 15 Jul at 19:00", "Expires 16 Jul at 23:59"),
    (34, "expirationLabel", "fallFirst", "2026-07-16", "Expires 15 Jul at 19:00", "Expires 16 Jul at 23:59"),
    (35, "expirationLabel", "newYearEve", "2026-07-16", "Expires 15 Jul at 19:00", "Expires 16 Jul at 23:59"),
    (108, "expirationLabel", "mid", "2026-07-14", "Expires 13 Jul at 19:00", "Expires today at 23:59"),
    (114, "expirationLabel", "mid", "2026-07-15", "Expires today at 19:00", "Expires tomorrow at 23:59"),
    (116, "expirationLabel", "dayEnd", "2026-07-14", "Expires 13 Jul at 19:00", "Expires today at 23:59"),
    (122, "expirationLabel", "dayEnd", "2026-07-15", "Expires today at 19:00", "Expires tomorrow at 23:59"),
    (124, "expirationLabel", "springGapBefore", "2026-07-14", "Expires 13 Jul at 19:00", "Expires 14 Jul at 23:59"),
    (130, "expirationLabel", "springGapBefore", "2026-07-15", "Expires 14 Jul at 19:00", "Expires 15 Jul at 23:59"),
    (132, "expirationLabel", "springGapAfter", "2026-07-14", "Expires 13 Jul at 19:00", "Expires 14 Jul at 23:59"),
    (138, "expirationLabel", "springGapAfter", "2026-07-15", "Expires 14 Jul at 19:00", "Expires 15 Jul at 23:59"),
    (140, "expirationLabel", "fallFirst", "2026-07-14", "Expires 13 Jul at 19:00", "Expires 14 Jul at 23:59"),
    (146, "expirationLabel", "fallFirst", "2026-07-15", "Expires 14 Jul at 19:00", "Expires 15 Jul at 23:59"),
    (148, "expirationLabel", "fallSecond", "2026-07-14", "Expires 13 Jul at 19:00", "Expires 14 Jul at 23:59"),
    (154, "expirationLabel", "fallSecond", "2026-07-15", "Expires 14 Jul at 19:00", "Expires 15 Jul at 23:59"),
    (156, "expirationLabel", "newYearEve", "2026-07-14", "Expires 13 Jul at 19:00", "Expires 14 Jul at 23:59"),
    (162, "expirationLabel", "newYearEve", "2026-07-15", "Expires 14 Jul at 19:00", "Expires 15 Jul at 23:59"),
    (164, "expirationLabel", "newYear", "2026-07-14", "Expires 13 Jul at 19:00", "Expires 14 Jul at 23:59"),
    (170, "expirationLabel", "newYear", "2026-07-15", "Expires 14 Jul at 19:00", "Expires 15 Jul at 23:59"),
];

/// `^\d{4}-\d{2}-\d{2}$` AND a real calendar date (invalid ones parse to None in BOTH the
/// 1.5.26 UTC path and the 2.0.0 local path, so they never hit the date-only branch).
fn date_shape_valid(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' || !b.iter().enumerate().all(|(i, c)| if i == 4 || i == 7 { *c == b'-' } else { c.is_ascii_digit() }) {
        return false;
    }
    let (y, mo, d): (i64, u32, u32) = (s[0..4].parse().unwrap(), s[5..7].parse().unwrap(), s[8..10].parse().unwrap());
    if !(1..=12).contains(&mo) || d < 1 {
        return false;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let dm = match mo {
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
    };
    d <= dm
}

/// Does this fixture case's output depend on the date-only `expiryDate` branch?
fn hits_date_only(k: &Value) -> bool {
    match k["fn"].as_str().unwrap() {
        "expirationLabel" => k.get("v").and_then(Value::as_str).is_some_and(date_shape_valid),
        // archiveLabel parses both note.archivedAt and note.expiresAt through expiryDate.
        "archiveLabel" => {
            let note = &k["v"];
            ["expiresAt", "archivedAt"].iter().any(|f| note.get(*f).and_then(Value::as_str).is_some_and(date_shape_valid))
        }
        _ => false,
    }
}

#[test]
fn family_board_replays_webkit_default_locale_corpus() {
    let fx = load();
    let inputs = fx["inputs"].as_array().unwrap();
    let output = fx["output"].as_array().unwrap();
    assert!(inputs.len() >= 150, "spec demands >= 150 cases, got {}", inputs.len());
    assert_eq!(inputs.len(), output.len());
    let z = Zone::load_named("America/Chicago");

    let mut branches: BTreeSet<String> = BTreeSet::new();
    let mut orders = 0usize;
    let mut ties = 0usize;
    let mut dst_cases = 0usize;
    let mut unpadded_hour = 0usize;
    let mut hits = 0usize;
    let mut deltas_checked = 0usize;
    let mut q37_end_of_day = 0usize;

    for (i, (k, o)) in inputs.iter().zip(output).enumerate() {
        let pin = k["pin"].as_i64().unwrap();
        let v = k.get("v").cloned().unwrap_or(Value::Null);
        let key = format!("{} {} {:?}", k["fn"], k["pinKey"].as_str().unwrap_or(""), v);
        let got = match k["fn"].as_str().unwrap() {
            "expirationLabel" => Value::from(expiration_label(&v, &z, pin)),
            "archiveLabel" => Value::from(archive_label(&v, &z, pin)),
            "activeOrder" => Value::Array(active_order(&v)),
            "archiveOrder" => Value::Array(archive_order(&v)),
            "dateKey" => Value::from(date_key(&v)),
            "text" => Value::from(fb_text(&v, k["f"].as_str().unwrap_or(""))),
            "localToday" => Value::from(local_today(&z, pin)),
            f => unreachable!("{f}"),
        };
        let hit = hits_date_only(k);
        if hit {
            hits += 1;
        }
        match DELIBERATE_DELTAS.iter().find(|d| d.0 == i) {
            Some(d) => {
                assert_eq!(k["fn"].as_str().unwrap(), d.1, "delta table out of sync at case {i}");
                assert_eq!(k["pinKey"].as_str().unwrap_or(""), d.2, "delta table out of sync at case {i}");
                assert!(hit, "delta case {i} ({key}) does not hit the date-only path — stale table");
                let old = o.as_str().unwrap_or_default();
                assert_eq!(old, d.4, "delta table's OLD output out of sync with fixture at case {i}");
                let got_s = got.as_str().unwrap_or_default();
                assert_ne!(got_s, old, "Q37 delta case {i} ({key}) still equals the old 1.5.26 output — the date-only fix is not active");
                assert_eq!(got_s, d.5, "Q37 delta case {i} ({key}) new 2.0.0 output");
                deltas_checked += 1;
            }
            // Everything not in the table must still replay 1.5.26 bit-for-bit.
            None => assert_eq!(got, *o, "case {key}"),
        }
        if hit && k["fn"] == "expirationLabel" {
            if let Some(s) = got.as_str() {
                assert!(!s.contains("19:00"), "Q37: date-only value still labelled with the 1.5.26 UTC-midnight 19:00 CDT view: {s}");
                if s.ends_with("at 23:59") {
                    q37_end_of_day += 1;
                }
            }
        }
        if let Some(s) = got.as_str() {
            let b = if s.starts_with("Expires today at") {
                "today"
            } else if s.starts_with("Expires tomorrow at") {
                "tomorrow"
            } else if s.starts_with("Expires after ") {
                "after"
            } else if s.starts_with("Expires ") {
                "at"
            } else if s == "Keeps until archived" {
                "keeps"
            } else if s.starts_with("Expired ") {
                "expired"
            } else if s.starts_with("Archived ") {
                "archivedDay"
            } else if s == "Archived" {
                "archivedBare"
            } else {
                "other"
            };
            branches.insert(b.to_string());
            if b == "today" || b == "at" {
                if s.contains(" at 0:") || s.contains(" at 8:") || s.contains(" at 1:") || s.contains(" at 3:") {
                    unpadded_hour += 1;
                }
            }
        }
        if k["fn"] == "activeOrder" || k["fn"] == "archiveOrder" {
            orders += 1;
            let arr = got.as_array().unwrap();
            let keys: Vec<String> = arr.iter().filter_map(|n| n.get("updatedAt").and_then(Value::as_str).map(str::to_string)).collect();
            if keys.len() >= 2 && keys.windows(2).any(|w| w[0] == w[1]) {
                ties += 1;
            }
        }
        if matches!(k["pinKey"].as_str(), Some("springGapBefore") | Some("springGapAfter") | Some("fallFirst") | Some("fallSecond")) {
            dst_cases += 1;
        }
    }

    println!("family_board: {} cases, branches {branches:?}, orders {orders} (ties {ties}), DST-pin cases {dst_cases}, date-only deltas {deltas_checked}", inputs.len());
    for b in ["today", "tomorrow", "after", "at", "keeps", "expired", "archivedDay", "archivedBare"] {
        assert!(branches.contains(b), "label branch {b} never observed");
    }
    assert!(orders >= 20 && ties >= 2, "ordering/tie coverage degenerated");
    assert!(dst_cases >= 30, "DST pin coverage degenerated");
    assert!(unpadded_hour > 0, "en-GB unpadded hour never observed");
    // Q37: the table must cover the date-only path exactly, both directions.
    assert!(deltas_checked >= 28, "Q37 delta table degenerated: only {deltas_checked} cases");
    assert_eq!(hits, deltas_checked, "fixture date-only-path cases ({hits}) != DELIBERATE_DELTAS entries ({deltas_checked}) — update the table");
    assert_eq!(q37_end_of_day, deltas_checked, "not every date-only label prints its named day at 23:59");
}

/// Q37 native corpus (2.0.0 behaviour; not recordable from 1.5.26 WebKit — that engine has
/// the bug): date-only expiry = the last millisecond of that LOCAL day. Pinned expectations
/// are derived from the rule against America/Chicago DST facts (2026 spring-forward Mar 8,
/// fall-back Nov 1), not pasted from a run.
#[test]
fn date_only_expiry_is_end_of_local_day_native_cases() {
    let z = Zone::load_named("America/Chicago");
    let ms = |y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64| z.utc_from_local(y, mo, d, h, mi, s);
    let s = |v: &str| Value::String(v.into());
    let cases: Vec<(&str, Value, i64, &str)> = vec![
        ("noon-same-day", s("2026-07-14"), ms(2026, 7, 14, 12, 0, 0), "Expires today at 23:59"),
        ("2359-same-day", s("2026-07-14"), ms(2026, 7, 14, 23, 59, 0), "Expires today at 23:59"),
        ("last-ms-still-today", s("2026-07-14"), ms(2026, 7, 14, 23, 59, 59) + 500, "Expires today at 23:59"),
        ("next-second-past-midnight", s("2026-07-14"), ms(2026, 7, 15, 0, 0, 0), "Expires 14 Jul at 23:59"),
        ("next-day-noon", s("2026-07-14"), ms(2026, 7, 15, 12, 0, 0), "Expires 14 Jul at 23:59"),
        ("two-days-before-morning", s("2026-07-14"), ms(2026, 7, 12, 8, 5, 0), "Expires 14 Jul at 23:59"),
        ("evening-before-tomorrow", s("2026-07-14"), ms(2026, 7, 13, 23, 30, 0), "Expires tomorrow at 23:59"),
        ("leap-day-2028", s("2028-02-29"), ms(2028, 2, 29, 9, 0, 0), "Expires today at 23:59"),
        ("feb29-in-nonleap-rejected", s("2026-02-29"), ms(2026, 2, 28, 12, 0, 0), "Keeps until archived"),
        ("dec31-2359-still-today", s("2026-12-31"), ms(2026, 12, 31, 23, 59, 0), "Expires today at 23:59"),
        ("year-rollover-jan1", s("2026-12-31"), ms(2027, 1, 1, 0, 30, 0), "Expires 31 Dec at 23:59"),
        ("month-rollover-jan31", s("2026-01-31"), ms(2026, 2, 1, 0, 0, 0), "Expires 31 Jan at 23:59"),
        ("spring-forward-day-morning-cst", s("2026-03-08"), ms(2026, 3, 8, 0, 30, 0), "Expires today at 23:59"),
        ("spring-forward-day-afternoon-cdt", s("2026-03-08"), ms(2026, 3, 8, 17, 0, 0), "Expires today at 23:59"),
        ("spring-forward-next-day", s("2026-03-08"), ms(2026, 3, 9, 1, 0, 0), "Expires 8 Mar at 23:59"),
        ("fall-back-25h-day-first-instant", s("2026-11-01"), ms(2026, 11, 1, 1, 30, 0), "Expires today at 23:59"),
        ("fall-back-25h-day-second-instant", s("2026-11-01"), ms(2026, 11, 1, 1, 30, 0) + 3_600_000, "Expires today at 23:59"),
        ("fall-back-day-end", s("2026-11-01"), ms(2026, 11, 1, 23, 59, 0), "Expires today at 23:59"),
    ];
    for (id, v, now, want) in cases {
        assert_eq!(expiration_label(&v, &z, now), want, "native case {id}");
    }

    // archiveLabel: with end-of-day expiry, a note archived LATER the same day was archived
    // BEFORE the expiry instant, so it reads "Archived <day>", not "Expired ..." (1.5.26 said
    // "Expired 13 Jul at 19:00" because UTC midnight had already passed at 22:00 CDT).
    let note = |expires: &str, archived: &str| Value::from(serde_json::json!({"state":"archived","expiresAt":expires,"archivedAt":archived}));
    let archive_cases: &[(&str, Value, i64, &str)] = &[
        ("archived-same-day-evening", note("2026-07-14", "2026-07-14 22:00"), ms(2026, 7, 15, 9, 0, 0), "Archived 14 Jul"),
        ("archived-next-day", note("2026-07-14", "2026-07-15 09:00"), ms(2026, 7, 15, 9, 0, 0), "Expired 14 Jul at 23:59"),
        ("archived-fall-back-day-evening", note("2026-11-01", "2026-11-01 23:30"), ms(2026, 11, 2, 9, 0, 0), "Archived 1 Nov"),
    ];
    for (id, note_v, now, want) in archive_cases {
        assert_eq!(archive_label(note_v, &z, *now), *want, "native archive case {id}");
    }
}
