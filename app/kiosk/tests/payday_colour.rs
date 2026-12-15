//! FX1-B — the payday event's CALENDAR COLOUR (owner: "the payday event is missing it's color").
//!
//! 1.5.26 paints every event chip / span bar with its own calendar's colour:
//! `bar.style.borderLeftColor = it.ev.cal.color || "var(--accent)"`
//! (`app/ui/js/calendar-grid-rows.js:62`, rows `:108`), and the `.spanbar.pay` /
//! `.ev.pay` class only carries the BACKGROUND — the inline colour always wins. A managed-schedule
//! event ("payday") is an ordinary cache event carrying `cal:{name,color,tag,…}` and
//! `managedSchedule:{…}`, so it gets the same treatment.
//!
//! The kiosk's events buffer keeps that colour (`data::model::EventsCache::from_value` →
//! `CalendarEvent::cal_color`), but `kiosk::scene::chip_events` — the payload rows the whole
//! calendar build reads — never copied it, so every live event reached `cal_plan` with an empty
//! `cal_color` and fell back to `var(--accent)`. Synthetic data only.
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache, Weather};
use dashgo_kiosk::kiosk::{LiveScene, SceneSource, scene::chip_events};
use dashgo_kiosk::render::{Replay, load_faces};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{Value, json};

/// 2026-11-25T12:00:00-06:00 — local noon inside the shipped light window.
const NOW: i64 = 1_795_629_600_000;
/// The synthetic calendar's colour (`cal.color` on the cache row).
const CAL: &str = "#9a8fb0";
const RGB: [u32; 3] = [0x9a, 0x8f, 0xb0];

fn payday(start: i64) -> CalendarEvent {
    CalendarEvent {
        id: "id-payday".into(),
        title: "Payday".into(),
        desc: String::new(),
        location: String::new(),
        start_ms: start,
        end_ms: None,
        all_day: true,
        uid: "uid-payday".into(),
        app_owner: String::new(),
        cal_name: "Household".into(),
        cal_color: CAL.into(),
        cal_owner: String::new(),
        raw: json!({
            "id": "id-payday", "uid": "uid-payday", "title": "Payday", "allDay": true,
            "start": start, "end": Value::Null,
            "cal": { "name": "Household", "color": CAL, "tag": "local", "url": "/cals/household.ics" },
            "managedSchedule": { "ruleId": "r1", "nominalDate": "2026-11-25", "actualDate": "2026-11-25", "type": "payday", "reason": "" }
        }),
    }
}

fn data() -> DashboardData {
    let z = Zone::load_named("America/Chicago");
    let day = z.start_of_day_ms(NOW);
    let dates: Vec<String> = (0..14).map(|i| { let l = z.local(day + i as i64 * 86_400_000); format!("{:04}-{:02}-{:02}", l.year, l.month, l.day) }).collect();
    let mut d = DashboardData::default();
    d.settings.raw = json!({ "timezone": "America/Chicago", "clock24": true, "firstDayOfWeek": 0,
        "showIsoWeekNumbers": true, "weeksAbove": 2, "weeksBelow": 10, "staleCalHours": 48 });
    d.settings.first_day_of_week = 0;
    d.settings.show_iso_week_numbers = true;
    d.settings.weeks_above = 2;
    d.settings.weeks_below = 10;
    d.weather = Weather::from_value(&json!({
        "current": { "temperature_2m": 66.6, "apparent_temperature": 64.0, "wind_speed_10m": 3.0, "relative_humidity_2m": 40.0, "weather_code": 1 },
        "daily": { "time": dates, "weather_code": [1,2,3], "temperature_2m_max": [70.0,71.0,72.0], "temperature_2m_min": [50.0,51.0,52.0], "uv_index_max": [2.0,3.0,4.0] }
    }));
    let mut c = EventsCache::default();
    c.version = 11;
    c.events = vec![payday(day)];
    d.events = c;
    d
}

fn px(d: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    let o = (y * w + x) * 4;
    [d[o], d[o + 1], d[o + 2], d[o + 3]]
}

/// (1) The payload row the calendar build reads carries the event's colour (1.5.26 keeps it on the
/// event itself; nothing looks a calendar up by name/url for it).
#[test]
fn a_managed_schedule_row_carries_its_calendar_colour() {
    let z = Zone::load_named("America/Chicago");
    let d = data();
    let rows = chip_events(&d, &z, NOW);
    let row = rows.iter().find(|r| r["title"] == "Payday").expect("the payday event reaches the chip rows");
    assert_eq!(row["color"], CAL, "the chip row must carry `cal.color` (1.5.26 borderLeftColor): {row}");
}

/// (2) Painted: the payday chip's left border is the calendar's colour, not the accent. A one-day
/// all-day payday is a day-cell `.ev` chip (`calendar-grid-rows.js:108`); a multi-day one would be
/// a `.spanbar` on the same rule (`:62`) — both read the plan's `blc`.
#[test]
fn the_payday_chip_paints_its_calendar_colour() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual");
    let mut src = LiveScene::load((1920, 1080), &fixtures).expect("live scene source");
    let (sc, _) = src.build(&data(), NOW);

    let bar = dashgo_kiosk::scene_build::box_items(&sc)
        .into_iter()
        .find(|(o, _)| (o.contains("spanbar") || o.contains("evlist")) && o.contains(".pay"))
        .map(|(o, r)| (o, r))
        .expect("the payday event paints a `.ev.pay` chip (or a `.spanbar.pay` bar)");
    let (r, _) = (bar.1, bar.0);

    let mut rp = Replay::new(load_faces(&fdir));
    rp.paint(&sc);
    let (w, h) = (rp.pm.width() as usize, rp.pm.height() as usize);
    // 3 px border-left (`EV_BORDER_L`), sampled at its middle on the bar's centre row.
    let x = (r[0] + 1.0) as usize;
    let y = (r[1] + r[3] / 2.0) as usize;
    assert!(x < w && y < h, "the chip {r:?} is on the {w}x{h} frame");
    let got = px(rp.pm.data(), w, x, y);
    for (i, want) in RGB.iter().enumerate() {
        assert!(
            (got[i] as i32 - *want as i32).abs() <= 6,
            "the payday chip's border-left is {:?}, not the calendar colour {CAL} ({RGB:?}) — 1.5.26 sets `borderLeftColor = ev.cal.color` (chip {r:?}, sample ({x},{y}))",
            &got[..3]
        );
    }
}
