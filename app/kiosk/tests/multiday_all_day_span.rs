//! All-day MULTI-DAY events must span their days. `kiosk::scene::chip_events` wrote `allDay`
//! but dropped the event's end (no `dur`), so `visual::feed::cal_events` gave the event
//! `end_ms = None` and `cal_spans::span_range` fell to its `None => s_day` arm: every all-day
//! event collapsed to ONE day. "Lake cabin weekend" (Dec 18-21) drew only its Friday cell.
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache};
use dashgo_kiosk::kiosk::scene::chip_events;
use dashgo_kiosk::layout::calendar::cal_spans::span_range;
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::cal_events;

/// 2026-11-25T12:00:00-06:00 (Wed) — local noon.
const NOW: i64 = 1_795_629_600_000;

fn all_day(id: &str, start_ms: i64, end_ms: Option<i64>) -> CalendarEvent {
    CalendarEvent {
        id: id.into(),
        title: "Lake cabin weekend".into(),
        desc: String::new(),
        location: String::new(),
        start_ms,
        end_ms,
        all_day: true,
        uid: "family-lake-weekend".into(),
        app_owner: String::new(),
        cal_name: "Family".into(),
        cal_color: "#8fc4a6".into(),
        cal_owner: String::new(),
        raw: serde_json::json!({}),
    }
}

#[test]
fn an_all_day_event_carries_its_end_and_spans_its_days() {
    let z = Zone::load_named("America/Chicago");
    let day0 = z.start_of_day_ms(NOW); // Wed Nov 25
    // Fri Nov 27 -> Mon Nov 30 (DTEND-exclusive): Fri, Sat, Sun.
    let start = day0 + 2 * 86_400_000;
    let end = start + 3 * 86_400_000;
    let mut d = DashboardData::default();
    let mut c = EventsCache::default();
    c.version = 11;
    c.events = vec![all_day("cabin", start, Some(end))];
    d.events = c;

    let rows = chip_events(&d, &z, NOW);
    let row = rows.iter().find(|r| r["title"] == "Lake cabin weekend").expect("the all-day event reaches the chip rows");
    assert_eq!(row["allDay"], true);
    assert_eq!(row["dur"], 3 * 24 * 60, "an all-day row must carry its length in minutes: {row}");

    let ev = cal_events(&z, day0, &rows);
    assert_eq!(ev.len(), 1);
    let r = span_range(&z, &ev[0]);
    assert_eq!(r.days, 3, "spanRange covers Fri, Sat and Sun");
}

#[test]
fn a_single_day_all_day_event_keeps_its_span_length() {
    let z = Zone::load_named("America/Chicago");
    let day0 = z.start_of_day_ms(NOW);
    // One all-day date: DTSTART Nov 27, DTEND Nov 28 (exclusive).
    let start = day0 + 2 * 86_400_000;
    let mut d = DashboardData::default();
    let mut c = EventsCache::default();
    c.version = 11;
    c.events = vec![all_day("one", start, Some(start + 86_400_000))];
    d.events = c;
    let rows = chip_events(&d, &z, NOW);
    let ev = cal_events(&z, day0, &rows);
    assert_eq!(span_range(&z, &ev[0]).days, 1);
}
