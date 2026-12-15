//! DST: the day popup lists exactly the events of its own civil day, on both sides of the
//! spring-forward change (the truncated ms offset collided Mar 14 with Mar 15).
use super::daypop::day_payload;
use super::actions::Date;
use crate::data::model::{CalendarEvent, EventsCache};
use crate::data::DashboardData;
use crate::time::tz::Zone;

fn ev(title: &str, start_ms: i64) -> CalendarEvent {
    CalendarEvent {
        id: title.into(), title: title.into(), desc: String::new(), location: String::new(),
        start_ms, end_ms: Some(start_ms + 3_600_000), all_day: false, uid: title.into(), app_owner: String::new(),
        cal_name: "Family".into(), cal_color: String::new(), cal_owner: String::new(), raw: serde_json::json!({}),
    }
}

#[test]
fn the_day_popup_after_spring_forward_lists_only_its_own_day() {
    let z = Zone::load_named("America/Chicago");
    let today = z.start_of_day_ms(z.utc_from_local(2027, 3, 1, 12, 0, 0));
    let mut d = DashboardData::default();
    let mut c = EventsCache::default();
    c.version = 11;
    c.events = (13..=16).map(|day| ev(&format!("Mar {day}"), z.utc_from_local(2027, 3, day, 10, 0, 0))).collect();
    d.events = c;
    for day in 13u8..=16 {
        let p = day_payload(&d, &z, Date { y: 2027, m: 3, d: day }, today);
        let titles: Vec<&str> = p.day["events"].as_array().unwrap().iter().map(|e| e["title"].as_str().unwrap()).collect();
        assert_eq!(titles, vec![format!("Mar {day}").as_str()], "day popup for Mar {day}");
        assert_eq!(p.day["d"], i64::from(day) - 1, "offset of Mar {day} from Mar 1");
    }
}
