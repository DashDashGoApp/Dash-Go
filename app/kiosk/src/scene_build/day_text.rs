//! `day_text` — the STRINGS of the day popup, which the C3 day model deliberately does not carry
//! (`popup_day`'s doc comment calls them "the named text gap").
//!
//! Every string here is a port of the live dashboard's own formatter, not a fixture literal:
//! - `#poptitle` = `FMT.dayLong.format(day)` (`day-popup.js:148`, `data-core.js:85`):
//!   `{weekday:"long", month:"long", day:"numeric"}` at the frozen `en-US` locale —
//!   "Thursday, November 19".
//! - `#popwhen` = `evs.length + (evs.length===1 ? " event" : " events")` (`day-popup.js:148`) over
//!   the WHOLE payload day, including the rows the viewport cannot fit.
//! - `div.dt-event-title` / `div.dt-event-time` = `dtAddEventContents` (`event-popup.js:216-224`)
//!   and `dtTimeRangeText` (`:154-157`): the raw title, the `realStart – realEnd` wall range with
//!   an EN DASH, or — on a `tiny` card — `title + " · " + FMT.time(realStart)`.
//!
//! `FMT.time` is `{hour:"numeric", minute:"2-digit"}` with the 12/24-hour setting; the kiosk
//! config is `clock24`, which en-US renders as zero-padded `09:00` (the capture's string).
use crate::layout::calendar::cal_head::WEEKDAY_LONG;
use crate::layout::day_timeline::{day_segment, list_order};
use crate::time::civil::{days_from_civil, weekday_of_epoch_day};
use crate::time::tz::Zone;
use serde_json::Value;

/// `Intl` long month names at `en-US` (`FMT.dayLong`'s `month:"long"`).
const MONTHS_LONG: [&str; 12] = [
    "January", "February", "March", "April", "May", "June",
    "July", "August", "September", "October", "November", "December",
];

/// The payload facts the day model cannot spell: the day's own `events` rows (the model only
/// carries their indices), the day's wall instant, and the zone both are read in.
pub struct DayText<'a> {
    pub events: &'a [Value],
    pub day_ms: i64,
    pub zone: &'a Zone,
}

impl<'a> DayText<'a> {
    /// Wrap a `{pin, day}` payload's `day` object. `day_ms` is the pinned day's local midnight
    /// plus the object's `d` day offset (the same instant `build_day_model` receives).
    pub fn of(day: &'a Value, day_ms: i64, zone: &'a Zone) -> DayText<'a> {
        DayText { events: day["events"].as_array().map(|v| v.as_slice()).unwrap_or(&[]), day_ms, zone }
    }

    /// `FMT.dayLong.format(day)` — "Thursday, November 19".
    pub fn title(&self) -> String {
        let l = self.zone.local(self.day_ms);
        let dow = weekday_of_epoch_day(days_from_civil(l.year, l.month as i64, l.day as i64)) as usize;
        format!("{}, {} {}", WEEKDAY_LONG[dow], MONTHS_LONG[l.month as usize - 1], l.day)
    }

    /// `evs.length + " event(s)"` over the whole payload day.
    pub fn when(&self) -> String {
        format!("{} event{}", self.events.len(), if self.events.len() == 1 { "" } else { "s" })
    }

    /// `dtBuildAllDayCard`'s `span.dt-card-title` (`event-popup.js:272`): the raw title,
    /// `(no title)` when the row has none — an all-day card carries no time run.
    pub fn all_day_title(&self, ev_idx: usize) -> String {
        self.events
            .get(ev_idx)
            .and_then(|e| e["title"].as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("(no title)")
            .to_string()
    }

    /// `dtEventColor` (`event-popup.js:229`): the payload row's calendar colour, `""` when it has
    /// none (the card then falls back to `var(--accent)`, `popup_tint`).
    pub fn cal_color(&self, ev_idx: usize) -> String {
        self.events.get(ev_idx).and_then(|e| e["color"].as_str()).unwrap_or("").to_string()
    }

    /// `FMT.time.format(ms)` — zero-padded `HH:MM` at 24-hour.
    fn clock(&self, ms: i64) -> String {
        let l = self.zone.local(ms);
        format!("{:02}:{:02}", l.hour, l.min)
    }

    /// `dtTimeRangeText(dtDaySegment(day,ev))` (`event-popup.js:154-157`): the `realStart –
    /// realEnd` wall range with an EN DASH.
    pub fn range_text(&self, ev_idx: usize) -> String {
        let ev = &self.events[ev_idx];
        let start = ev["startMs"].as_i64().unwrap_or(self.day_ms);
        let (_, _, real_start, real_end) = day_segment(self.zone, self.day_ms, start, ev["endMs"].as_i64());
        format!("{} \u{2013} {}", self.clock(real_start), self.clock(real_end))
    }

    /// `dtBuildListCard`'s rows (`event-popup.js:277-303`) in `dtBuildListView`'s order
    /// (`:308-314`, `day_timeline::list_order`): `(payload index, dt-list-title,
    /// dt-list-time)` per event — all-day first, then start, end and title. The time text is
    /// `"All day"` for an all-day row, else the day-segment range. No `.dt-list-meta` children:
    /// the kiosk's day rows carry no `cal`/`location` (same posture as the all-day card).
    pub fn list_rows(&self) -> Vec<(usize, String, String)> {
        let rows: Vec<(i64, Option<i64>, bool, &str)> = self
            .events
            .iter()
            .map(|e| {
                (
                    e["startMs"].as_i64().unwrap_or(self.day_ms),
                    e["endMs"].as_i64(),
                    e["allDay"].as_bool().unwrap_or(false),
                    e["title"].as_str().unwrap_or(""),
                )
            })
            .collect();
        list_order(&rows)
            .into_iter()
            .map(|i| {
                let time = if rows[i].2 { "All day".to_string() } else { self.range_text(i) };
                (i, self.all_day_title(i), time)
            })
            .collect()
    }

    /// One card's `(dt-event-title, dt-event-time)` text for payload event index `ev_idx`.
    /// `mode` is `timeline_card`'s tiny/compact/normal; `tiny` cards carry no time run (the start
    /// time is folded into the title, `event-popup.js:219`).
    pub fn card(&self, ev_idx: usize, mode: &str) -> (String, String) {
        let ev = &self.events[ev_idx];
        let title = ev["title"].as_str().unwrap_or("(no title)");
        let start = ev["startMs"].as_i64().unwrap_or(self.day_ms);
        let (_, _, real_start, _) = day_segment(self.zone, self.day_ms, start, ev["endMs"].as_i64());
        if mode == "tiny" {
            return (format!("{title} \u{b7} {}", self.clock(real_start)), String::new());
        }
        (title.to_string(), self.range_text(ev_idx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn formats_the_captured_strings() {
        let z = Zone::load_named("America/Chicago");
        let day_ms = z.utc_from_local_pick(2026, 11, 19, 0, 0, 0, false);
        let day = json!({ "d": 0, "events": [
            { "startMs": 1795100400000i64, "endMs": 1795105800000i64, "title": "Event B0" },
            { "startMs": 1795125600000i64, "endMs": 1795127400000i64, "title": "Event B4" },
        ]});
        let t = DayText::of(&day, day_ms, &z);
        assert_eq!(t.title(), "Thursday, November 19");
        assert_eq!(t.when(), "2 events");
        assert_eq!(t.card(0, "normal"), ("Event B0".to_string(), "09:00 \u{2013} 10:30".to_string()));
        assert_eq!(t.card(1, "tiny").0, "Event B4 \u{b7} 16:00");
        assert_eq!(t.card(1, "tiny").1, "");
    }
}
