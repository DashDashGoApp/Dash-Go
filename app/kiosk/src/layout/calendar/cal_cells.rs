//! `cal_cells` — `calendar-span-helpers.js:appCalendarOwner/calendarCellDisplayRows`: normal
//! events keep feed order; app-owned feeds collapse into one group row each, ranked last by
//! calendarRank then owner name. Also the day index (`data-core.js:rebuildDayIndex`) the grid's
//! `eventsOnDay` reads: all-day events are indexed on every day they cover; timed events span
//! [startDay .. startOfDay(end-1)] (end exclusive at exact midnight, malformed ends clamped).
use crate::time::tz::Zone;

use super::cal_dates::{add_days, local_date_key, start_of_day};
use super::cal_spans::CalEvent;
use std::collections::HashMap;

/// `DASH_APP_CALENDAR_GROUPS` — label/action/calendarRank.
pub struct GroupInfo {
    pub label: &'static str,
    pub action: &'static str,
    pub rank: i32,
}

pub fn group_info(owner: &str) -> Option<(&'static str, GroupInfo)> {
    match owner {
        // calendarRank 10/20/30; the owners' relative order here is also the localeCompare
        // order for these three ASCII keys ("chore-wheel" < "maintenance" < "routines").
        "chore-wheel" => Some(("chore-wheel", GroupInfo { label: "Chores", action: "Open Chore Wheel", rank: 10 })),
        "maintenance" => Some(("maintenance", GroupInfo { label: "Maintenance", action: "Open Maintenance Tracker", rank: 20 })),
        "routines" => Some(("routines", GroupInfo { label: "Routines", action: "Open Routines", rank: 30 })),
        _ => None,
    }
}

/// `appCalendarOwner(ev)`: String(appOwner ?? cal.owner ?? "").trim().toLowerCase(); group key
/// or "". JS trim() trims Unicode WhiteSpace — Rust's trim+to_lowercase over the app's ASCII
/// metadata matches for every input the fixtures exercise (" Maintenance " -> "maintenance").
pub fn app_calendar_owner(ev: &CalEvent) -> String {
    let o = ev.owner_raw.trim().to_lowercase();
    group_info(&o).map(|(k, _)| k.to_string()).unwrap_or_default()
}

pub enum RowRef {
    Event(usize),
    Group { owner: String, label: &'static str, rank: i32, count: usize, color: String },
}

impl RowRef {
    pub fn group_color(&self) -> &str {
        match self {
            RowRef::Group { color, .. } => color,
            RowRef::Event(_) => "",
        }
    }
}

/// `calendarCellDisplayRows(events)` over event indices; `color_of(i)` supplies `ev.cal.color`.
pub fn cell_display_rows(events: &[CalEvent], ev_indices: &[usize], color_of: &dyn Fn(usize) -> String) -> Vec<RowRef> {
    let mut normal: Vec<RowRef> = Vec::new();
    let mut groups: Vec<(String, usize, &'static str, i32, String)> = Vec::new(); // owner,count,label,rank,color
    for &ei in ev_indices {
        let ev = &events[ei];
        let owner = app_calendar_owner(ev);
        let info = group_info(&owner);
        let Some((key, info)) = info else {
            normal.push(RowRef::Event(ei));
            continue;
        };
        let color = {
            let c = color_of(ei);
            if c.is_empty() {
                "var(--accent)".to_string()
            } else {
                c
            }
        };
        match groups.iter_mut().find(|(o, ..)| *o == key) {
            Some(g) => g.1 += 1,
            None => groups.push((key.to_string(), 1, info.label, info.rank, color)),
        }
    }
    // sort: rank asc, then owner.localeCompare — locale order for the three fixed ASCII keys
    // equals byte order (no case/space variants exist among them).
    groups.sort_by(|a, b| a.3.cmp(&b.3).then(a.0.as_bytes().cmp(b.0.as_bytes())));
    normal.extend(groups.into_iter().map(|(owner, count, label, rank, color)| RowRef::Group { owner, label, rank, count, color }));
    normal
}

/// `appCalendarGroupTitle`: `"${label} · ${count}"` (U+00B7 middle dot, as in the JS template).
pub fn group_title(label: &str, count: usize) -> String {
    format!("{} · {}", label, count)
}

/// Local-day -> event-indices index (insertion order preserved), mirroring `rebuildDayIndex`.
pub fn build_day_index(z: &Zone, events: &[CalEvent]) -> HashMap<String, Vec<usize>> {
    let mut idx: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, ev) in events.iter().enumerate() {
        let s_day = start_of_day(z, ev.start_ms);
        if ev.all_day {
            let mut last_day = match ev.end_ms {
                Some(e) => {
                    let end_day = start_of_day(z, e);
                    let end_at_midnight = e == end_day;
                    let l = if end_at_midnight { add_days(z, end_day, -1) } else { end_day };
                    if l < s_day {
                        s_day
                    } else {
                        l
                    }
                }
                None => s_day,
            };
            if last_day < s_day {
                last_day = s_day;
            }
            let mut d = s_day;
            while d <= last_day {
                idx.entry(local_date_key(z, d)).or_default().push(i);
                d = add_days(z, d, 1);
            }
        } else {
            let e = ev.end_ms.unwrap_or(ev.start_ms);
            let mut d = s_day;
            let mut stop = start_of_day(z, e - 1); // end exclusive at exact midnight
            if stop < d {
                stop = d; // malformed end<start: keep start day
            }
            while d <= stop {
                idx.entry(local_date_key(z, d)).or_default().push(i);
                d = add_days(z, d, 1);
            }
        }
    }
    idx
}
