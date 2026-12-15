//! DST: day offsets are counted on civil dates. `kiosk::scene::chip_events` used to compute an
//! event's day as `(start_of_day(event) - today) / 86_400_000`, which TRUNCATES across the 23 h
//! spring-forward day: with today before the change, every event after it landed one day early on
//! the calendar grid (Mar 15 drew on Mar 14, Mar 16 on Mar 15). 1.5.26 counts calendar days
//! (`addDays`), so the native port must too.
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache};
use dashgo_kiosk::kiosk::scene::chip_events;
use dashgo_kiosk::layout::calendar::cal_dates::day_diff;
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::cal_events;

fn ev(title: &str, start_ms: i64, all_day: bool) -> CalendarEvent {
    CalendarEvent {
        id: title.into(), title: title.into(), desc: String::new(), location: String::new(),
        start_ms, end_ms: Some(start_ms + 3_600_000), all_day, uid: title.into(), app_owner: String::new(),
        cal_name: "Family".into(), cal_color: "#8fc4a6".into(), cal_owner: String::new(), raw: serde_json::json!({}),
    }
}

/// (today, events) -> each event's rebuilt local (month, day).
fn rebuilt(z: &Zone, now: i64, evs: Vec<CalendarEvent>) -> Vec<(String, u32, u32)> {
    let mut d = DashboardData::default();
    let mut c = EventsCache::default();
    c.version = 11;
    c.events = evs;
    d.events = c;
    let rows = chip_events(&d, z, now);
    let out = cal_events(z, z.start_of_day_ms(now), &rows);
    rows.iter().zip(out.iter()).map(|(r, e)| {
        let l = z.local(e.start_ms);
        (r["title"].as_str().unwrap().to_string(), l.month as u32, l.day as u32)
    }).collect()
}

#[test]
fn events_after_spring_forward_keep_their_day() {
    let z = Zone::load_named("America/Chicago");
    // Today Mon 2027-03-01 (CST); DST starts Sun 2027-03-14 02:00.
    let now = z.utc_from_local(2027, 3, 1, 12, 0, 0);
    let evs = vec![
        ev("Sat 13", z.utc_from_local(2027, 3, 13, 10, 0, 0), false),
        ev("Sun 14", z.utc_from_local(2027, 3, 14, 10, 0, 0), false),
        ev("Mon 15 all-day", z.utc_from_local(2027, 3, 15, 0, 0, 0), true),
        ev("Mon 15", z.utc_from_local(2027, 3, 15, 10, 0, 0), false),
        ev("Tue 16", z.utc_from_local(2027, 3, 16, 10, 0, 0), false),
    ];
    let got = rebuilt(&z, now, evs);
    let want = [("Sat 13", 13), ("Sun 14", 14), ("Mon 15 all-day", 15), ("Mon 15", 15), ("Tue 16", 16)];
    for (t, day) in want {
        let g = got.iter().find(|(gt, ..)| gt == t).expect(t);
        assert_eq!((g.1, g.2), (3, day), "{t} must stay on Mar {day}: {got:?}");
    }
}

#[test]
fn events_before_spring_forward_seen_from_after_keep_their_day() {
    let z = Zone::load_named("America/Chicago");
    // Today Wed 2027-03-17 (CDT), looking back across the change (weeksAbove).
    let now = z.utc_from_local(2027, 3, 17, 12, 0, 0);
    let got = rebuilt(&z, now, vec![
        ev("Fri 12", z.utc_from_local(2027, 3, 12, 10, 0, 0), false),
        ev("Sat 13", z.utc_from_local(2027, 3, 13, 23, 30, 0), false),
    ]);
    assert_eq!(got.iter().map(|g| g.2).collect::<Vec<_>>(), vec![12, 13], "{got:?}");
}

#[test]
fn fall_back_and_ordinary_days_are_unchanged() {
    let z = Zone::load_named("America/Chicago");
    // DST ends Sun 2026-11-01; ordinary December.
    let a = z.utc_from_local(2026, 10, 28, 12, 0, 0);
    assert_eq!(day_diff(&z, a, z.utc_from_local(2026, 11, 5, 0, 0, 0)), 8);
    assert_eq!(day_diff(&z, z.utc_from_local(2026, 11, 5, 12, 0, 0), z.utc_from_local(2026, 10, 30, 23, 0, 0)), -6);
    let dec = z.utc_from_local(2026, 12, 14, 9, 0, 0);
    assert_eq!(day_diff(&z, dec, z.utc_from_local(2026, 12, 21, 23, 59, 0)), 7);
    assert_eq!(day_diff(&z, dec, z.utc_from_local(2026, 12, 14, 0, 0, 0)), 0);
}
