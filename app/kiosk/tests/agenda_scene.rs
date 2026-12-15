//! Rust twin of the synthetic agenda scene injected by app/kiosk/tools/capture/wk_agenda_geom.py
//! (byte-identical literals; the JS twin keeps the same day/hour/owner/uid plan). All events are
//! synthetic; nothing here reads or resembles real the dev device data.
#![allow(dead_code)]
use dashgo_kiosk::layout::calendar::agenda::AgendaEvent;
use dashgo_kiosk::time::tz::Zone;

/// 120-char clamp title base (the JS slices this to 120 chars).
pub const T120_BASE: &str = "alpha bravo charlie delta echo foxtrot golf hotel india kilo lima mike november oscar papa quebec romeo sierra tango uniform victor whiskey xray";

pub fn t120() -> String {
    T120_BASE.chars().take(120).collect()
}

/// Pinned today (2026-11-19 00:00 America/Chicago) — matches the page Date shim.
pub fn today_ms(z: &Zone) -> i64 {
    z.utc_from_local_pick(2026, 11, 19, 0, 0, 0, false)
}

/// Wall-clock ms for day-offset d from today at h:mi (Nov/Dec 2026 CST — no DST seam here).
/// DST-safe stepping via the zone itself (same helper family the app's addDays uses).
fn wall(z: &Zone, d: i64, h: i64, mi: i64) -> i64 {
    let base = z.add_days_ms(today_ms(z), d);
    let l = z.local(base);
    z.utc_from_local(l.year, l.month as i64, l.day as i64, h, mi, 0)
}

/// One scene row: day offset, clock, end-after-minutes (null = no end), title, owner, uid.
struct Ev {
    d: i64,
    h: i64,
    mi: i64,
    plus: Option<i64>,
    title: &'static str,
    owner: &'static str,
    uid: &'static str,
    all_day: bool,
}

const EVS: [Ev; 26] = [
    Ev { d: 0, h: 0, mi: 0, plus: None, title: "Tidy Workshop", owner: "chore-wheel", uid: "ag-chore", all_day: true },
    Ev { d: 0, h: 0, mi: 0, plus: None, title: "Gutter Flush", owner: "maintenance", uid: "ag-maint", all_day: true },
    Ev { d: 0, h: 7, mi: 0, plus: Some(45), title: "Morning Brief", owner: "", uid: "", all_day: false },
    Ev { d: 0, h: 12, mi: 30, plus: Some(45), title: "Lunch Sync", owner: "", uid: "", all_day: false },
    Ev { d: 0, h: 16, mi: 0, plus: Some(0), title: "Quick Check", owner: "", uid: "", all_day: false },
    Ev { d: 1, h: 9, mi: 0, plus: Some(60), title: "@T120@", owner: "", uid: "", all_day: false },
    Ev { d: 1, h: 18, mi: 30, plus: None, title: "Night Route", owner: "", uid: "", all_day: false },
    Ev { d: 2, h: 0, mi: 0, plus: None, title: "Filter Swap", owner: "maintenance", uid: "", all_day: true },
    Ev { d: 2, h: 0, mi: 0, plus: None, title: "Evening Wind-Down", owner: "routines", uid: "", all_day: true },
    Ev { d: 3, h: 8, mi: 0, plus: Some(30), title: "Event A0", owner: "", uid: "", all_day: false },
    Ev { d: 3, h: 8, mi: 0, plus: Some(90), title: "Event A1", owner: "", uid: "", all_day: false },
    Ev { d: 3, h: 13, mi: 0, plus: Some(60), title: "Cable Pull", owner: "", uid: "", all_day: false },
    Ev { d: 4, h: 0, mi: 0, plus: None, title: "@T120@", owner: "", uid: "", all_day: true },
    Ev { d: 6, h: 6, mi: 45, plus: Some(30), title: "Hi", owner: "", uid: "", all_day: false },
    Ev { d: 7, h: 20, mi: 0, plus: Some(30), title: "Chore Timed", owner: "chore-wheel", uid: "", all_day: false },
    Ev { d: 8, h: 10, mi: 0, plus: Some(60), title: "Twin Event", owner: "", uid: "u-a", all_day: false },
    Ev { d: 8, h: 10, mi: 0, plus: Some(60), title: "Twin Event", owner: "", uid: "u-b", all_day: false },
    Ev { d: 10, h: 5, mi: 15, plus: Some(15), title: "Slot One", owner: "", uid: "", all_day: false },
    Ev { d: 10, h: 7, mi: 0, plus: Some(15), title: "Slot Two", owner: "", uid: "", all_day: false },
    Ev { d: 10, h: 9, mi: 45, plus: Some(15), title: "Slot Three", owner: "", uid: "", all_day: false },
    Ev { d: 10, h: 12, mi: 0, plus: Some(15), title: "Slot Four", owner: "", uid: "", all_day: false },
    Ev { d: 10, h: 15, mi: 30, plus: Some(15), title: "Slot Five", owner: "", uid: "", all_day: false },
    Ev { d: 10, h: 21, mi: 15, plus: Some(15), title: "Slot Six", owner: "", uid: "", all_day: false },
    Ev { d: 12, h: 0, mi: 0, plus: None, title: "@T120@", owner: "chore-wheel", uid: "", all_day: true },
    Ev { d: 15, h: 8, mi: 5, plus: Some(65), title: "Standup", owner: "", uid: "", all_day: false },
    Ev { d: 18, h: 23, mi: 55, plus: None, title: "Late Watch", owner: "", uid: "", all_day: false },
];

pub fn scene(z: &Zone, drop_day0: bool) -> Vec<AgendaEvent> {
    let t120 = t120();
    EVS.iter()
        .filter(|e| !(drop_day0 && e.d == 0))
        .map(|e| {
            let start = wall(z, e.d, e.h, e.mi);
            let end = if e.all_day {
                Some(wall(z, e.d, 23, 59)) // all-day runs to end of day in the JS scene
            } else {
                e.plus.map(|p| start + p * 60_000)
            };
            AgendaEvent {
                uid: e.uid.to_string(),
                id: String::new(),
                calendar_id: String::new(),
                cal_id: String::new(),
                start_ms: Some(start),
                end_ms: end,
                all_day: e.all_day,
                title: if e.title == "@T120@" { t120.clone() } else { e.title.to_string() },
                owner_raw: e.owner.to_string(),
            }
        })
        .collect()
}
