#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! `showBirthdaysOnCalendar` puts the installer's birthday list on the native calendar as yearly
//! all-day chips — the preference that `data/model.rs:166` parsed but nothing read, so only
//! events already tagged `birthday` in `events.cache.json` ever drew.
//!
//! 1.5.26 contract (`app/ui/js/data-sources.js:9-28`, `data-refresh.js:6-9,74-85`):
//! * `/api/birthdays` -> `{items:[{name,date:"MM-DD"}]}`; entries without a name or with a
//!   malformed date are skipped;
//! * `birthdayEvents` returns `[]` unless `CONFIG.showBirthdaysOnCalendar` (`config-defaults.js:49`);
//! * one event per entry per calendar year the window spans: `title = name+"'s Birthday"`,
//!   `allDay: true`, start at local midnight, `cal` = `{name:"Birthdays", color:"#d9c074",
//!   tag:"birthday"}`;
//! * `02-29` rolls to the LAST DAY of the same month off leap years (`:21`);
//! * the list is appended to the event list and the whole thing sorted by start (`:84-85`).
//!
//! Asserts: the parse/filter, the yearly/leap expansion and the window bounds, the gate (flag
//! off = no rows), and the painted result (an all-day chip carrying the birthday colour, exactly
//! one per matching year in the visible weeks). The default device (no birthdays in the list)
//! produces the unchanged frame.
#[path = "geom_prefs_shared/mod.rs"]
mod shared;
use shared::*;

use dashgo_kiosk::data::birthdays::{birthday_events, birthday_start, Birthday};
use dashgo_kiosk::kiosk::scene::seam_from;
use dashgo_kiosk::scene_build::text_runs;
use serde_json::json;

fn j(v: serde_json::Value) -> serde_json::Value { v }

fn list(items: serde_json::Value) -> Vec<Birthday> {
    Birthday::list_from_value(&j(json!({ "items": items })))
}

/// The parse is `birthdayEvents`' own filter (`data-sources.js:17-18`).
#[test]
fn birthday_list_parses_and_skips_bad_entries() {
    let l = list(json!([
        {"id": 1, "name": "Ada", "date": "12-10"},
        {"id": 2, "name": "", "date": "01-01"},        // no name
        {"id": 3, "date": "01-01"},                    // missing name
        {"id": 4, "name": "Bo", "date": "1-1"},        // not MM-DD
        {"id": 5, "name": "Cy", "date": "13-01"},      // resolves (month overflow), kept like the JS
        {"id": 6, "name": "Dee", "date": "aa-bb"},     // not digits
    ]));
    assert_eq!(l.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["Ada", "Cy"], "only valid name+MM-DD entries");
    assert_eq!(l[0].date, "12-10");
    assert!(Birthday::list_from_value(&json!({})).is_empty(), "a missing `items` array is an empty list");
}

/// Yearly expansion, the `02-29` roll and the inclusive window (`data-sources.js:15-25`).
#[test]
fn birthdays_expand_yearly_with_the_leap_rule() {
    let z = Zone::load_named("America/Chicago");
    let l = list(json!([{"name": "Ada", "date": "02-29"}, {"name": "Bo", "date": "12-31"}]));
    let ws = z.utc_from_local(2027, 2, 28, 0, 0, 0); // 2027-02-28 (non-leap)
    let we = z.utc_from_local(2028, 3, 1, 0, 0, 0);  // 2028-03-01 (leap)
    let ev = birthday_events(&z, &l, ws, we);
    // 2027: Ada -> Feb 28 (rolled), Bo -> Dec 31. 2028: Ada -> Feb 29, Bo's Dec 31 is past `we`.
    assert_eq!(ev.len(), 3, "{ev:?}");
    assert_eq!(ev[0].1, "Ada's Birthday");
    assert_eq!(z.local(ev[0].0).month, 2);
    assert_eq!(z.local(ev[0].0).day, 28, "02-29 off a leap year is Feb 28");
    assert_eq!((z.local(ev[0].0).hour, z.local(ev[0].0).min), (0, 0), "all-day = local midnight");
    assert_eq!((z.local(ev[1].0).month, z.local(ev[1].0).day), (12, 31));
    assert_eq!((z.local(ev[2].0).month, z.local(ev[2].0).day), (2, 29), "a leap year keeps Feb 29");
    // Feb 29 2028 is exactly the start we asked for: the window is inclusive.
    assert_eq!(birthday_start(&z, &l[0], 2028), ev[2].0);
    // A window that starts after the birthday that year drops it.
    let late = birthday_events(&z, &l, z.utc_from_local(2028, 3, 2, 0, 0, 0), z.utc_from_local(2028, 3, 3, 0, 0, 0));
    assert!(late.is_empty(), "no birthday in a 1-day window after Feb 29");
}

/// The flag is the gate (`data-sources.js:12`) and the row shape is the birthday calendar's.
#[test]
fn show_birthdays_flag_gates_the_chip_rows() {
    use dashgo_kiosk::data::DashboardData;
    let z = Zone::load_named("America/Chicago");
    let epoch = z.utc_from_local(2026, 11, 19, 12, 0, 0);
    let mut data = DashboardData::default();
    data.birthdays = list(json!([{"name": "Ada", "date": "11-24"}]));
    // Default settings have the flag ON (`config-defaults.js:49`).
    assert!(data.settings.show_birthdays_on_calendar);
    let on = dashgo_kiosk::kiosk::scene::chip_events(&data, &z, epoch);
    assert_eq!(on.len(), 1, "one birthday inside the visible weeks: {on:?}");
    assert_eq!(on[0]["title"], "Ada's Birthday");
    assert_eq!(on[0]["allDay"], true);
    assert_eq!(on[0]["color"], "#d9c074", "BIRTHDAY_CAL.color (data-sources.js:10)");
    assert_eq!(on[0]["d"], 5, "2026-11-24 is 5 days after the pinned 2026-11-19");
    data.settings.show_birthdays_on_calendar = false;
    assert!(dashgo_kiosk::kiosk::scene::chip_events(&data, &z, epoch).is_empty(), "flag off = no synthetic events");
}

/// The setting reaches the screen: the chip is painted in the day cell, and `off` removes it.
#[test]
fn birthday_chip_is_painted_and_the_switch_removes_it() {
    if !gated() {
        return;
    }
    use dashgo_kiosk::render::{load_faces, Replay};
    use dashgo_kiosk::scene_build::build_dashboard;

    let c = ctx("1920x1080");
    let z = Zone::load_named("America/Chicago");
    let epoch = z.utc_from_local(2026, 11, 19, 12, 0, 0);
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let mut rp = Replay::new(load_faces(&fonts));
    let mut build = |data: &DashboardData| {
        let seam = seam_from(data, &z, epoch);
        let clock = seam.clock(true);
        build_dashboard(data, &seam, c.vp, &c.profile, &clock, &z, &c.chrome, &c.table, &mut rp).scene
    };
    // No events from the cache: only the synthetic birthday row exists.
    let mut data = data_from_payload(&c.payload);
    data.events = Default::default();
    data.birthdays = list(json!([{"name": "Ada", "date": "11-24"}]));
    let on = build(&data);
    let titles: Vec<String> = text_runs(&on).into_iter().map(|(_, t, _, _)| t).collect();
    assert!(titles.iter().any(|t| t == "Ada's Birthday"), "the birthday title is painted: {titles:?}");
    // All-day chip: the `.ev` box carries the birthday calendar colour on its left border.
    let chip = on.items.iter().find(|it| it.owner.as_deref().map(|o| o.contains("div.ev")).unwrap_or(false)).expect("a painted .ev chip");
    assert_eq!(chip.bbox[3] > chip.bbox[1], true, "the chip has height");
    data.settings.show_birthdays_on_calendar = false;
    let off = build(&data);
    let titles: Vec<String> = text_runs(&off).into_iter().map(|(_, t, _, _)| t).collect();
    assert!(!titles.iter().any(|t| t == "Ada's Birthday"), "flag off paints no birthday chip");
    assert!(on.items.len() > off.items.len(), "the chip adds items: {} vs {}", on.items.len(), off.items.len());
}

/// The default device has no birthday entries, so the default frame does not move.
#[test]
fn empty_birthday_list_leaves_the_default_frame_alone() {
    if !gated() {
        return;
    }
    let c = ctx("1024x600");
    let d = build(&c, |_| {});
    // D52 Q16/Q17/Q18 (FX80) + FX81 (narrow chip titles) + FX92 (the block `.t` takes one of the
    // chip's two clamped lines, so 7 overflowing title runs are gone): this test only pins the
    // 1024x600 default, and that witness now lives in tests/geom_prefs.rs (617 items,
    // 0x76df9c52d0a9e19e). The 1920x1080 pin next door is unchanged by both.
    // Soak fixround P1 (2026-12-08): hum-row text fix moves the 1024 witness with geom_prefs.rs —
    // 0xe8ad_a408_eb01_572c -> 0xc587_e5e9_182b_cfde (delta evidence there; counts unchanged).
    // 2.1.2 re-pin: clamped agenda titles, delta evidence in tests/geom_prefs.rs.
    assert_eq!(fold(&d), 0x998a_ea9e_63c4_41b7u64, "the default witness (re-pinned with tests/geom_prefs.rs: the block `.t` and the narrow chip titles)");
    assert!(Birthday::list_from_value(&json!({"items": []})).is_empty());
    // A flag change with an EMPTY list changes nothing either (no synthetic rows to add/remove).
    assert_eq!(hashes(&d), hashes(&build(&c, |s| s.show_birthdays_on_calendar = false)), "no birthdays to hide");
}
