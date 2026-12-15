//! `agenda` — `calendar-agenda.js` ported: the agenda list CONTENT (visible day count, per-day
//! event ORDER via `agendaEventComparator` incl. the `String.localeCompare` title/stable-key
//! tie-breaks through [`collate`], TODAY/TOMORROW/IN n DAYS day blocks, empty-day skipping,
//! timed/all-day row contents and the `data-agenda-key` strings). No box geometry (C6b scope);
//! scroll anchors/overscan (C6a) are out of the content model.
//! Equality proof: `tests/layout_agenda.rs` replays `fixtures/layout/agenda.json` (recorded from
//! the REAL bundle JS, pinned Date, TZ=America/Chicago) with zero tolerance, and gates the
//! collation table against `fixtures/layout/agenda_collate.json` (WebKit 2.52.6 / ICU 76.1 oracle).
use serde_json::{Value, json};

use crate::time::tz::Zone;

use super::cal_cells::build_day_index;
use super::cal_dates::{add_days, get_day, js_round, local_date_key, start_of_day};
use super::cal_sig::fmt_time;
use super::cal_spans::CalEvent;
use super::collate;

/// One agenda event as the agenda module reads it (`uid/id/calendarId/calId` fallback chain).
#[derive(Clone, Debug)]
pub struct AgendaEvent {
    pub uid: String,
    pub id: String,
    pub calendar_id: String,
    pub cal_id: String,
    pub start_ms: Option<i64>, // JS `ev.start` present -> Some(ms); missing/undefined -> None
    pub end_ms: Option<i64>,
    pub all_day: bool, // JS truthiness of `ev.allDay`, pre-evaluated
    pub title: String,
    pub owner_raw: String, // String(appOwner ?? cal.owner ?? "") — pre-trim/lower
}

impl AgendaEvent {
    /// `agendaEventStableKey(ev)` / the id slot of `agendaEventKey`.
    pub fn stable_key(&self) -> &str {
        for k in [&self.uid, &self.id, &self.calendar_id, &self.cal_id] {
            if !k.is_empty() {
                return k;
            }
        }
        ""
    }

    /// `appCalendarOwner(ev)`: trim().toLowerCase(), group key or "".
    pub fn owner_for_rank(&self) -> String {
        let o = self.owner_raw.trim().to_lowercase();
        match o.as_str() {
            "chore-wheel" | "maintenance" | "routines" => o,
            _ => String::new(),
        }
    }

    /// `cal_spans::CalEvent` view for the C5a day index (eventsOnDay). Events that reach
    /// renderAgenda always carry `start` (a start-less event throws inside rebuildDayIndex in the
    /// real app too); the index only reads start_ms/end_ms/all_day.
    fn as_cal_event(&self) -> CalEvent {
        CalEvent {
            start_ms: self.start_ms.unwrap_or(0),
            end_ms: self.end_ms,
            all_day: self.all_day,
            title: self.title.clone(),
            cal_tag: String::new(),
            cal_color: String::new(),
            uid_len: self.stable_key().chars().count(),
            cal_name_len: 0,
            owner_for_sig: self.owner_raw.clone(),
            owner_raw: self.owner_raw.clone(),
        }
    }
}

/// `agendaVisibleDays()`: weeks = max(1, Math.round(Number(wb) || 8)); returns weeks*7.
/// 1.5.26 treats an explicit `0` as falsy, so `0` silently means the 8-week default (a real
/// quirk, `calendar-agenda.js:62`). FX75 (Q11, owner-approved deliberate delta): `0` means
/// THIS WEEK ONLY (1 week) — the `Math.max(1, …)` floor — while a missing/invalid value keeps
/// the 8-week default.
pub fn visible_days(wb: &Value) -> i64 {
    let n = match wb {
        Value::Number(v) => v.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                f64::NAN // an empty setting is no value at all (the `||8` default, not 0 weeks)
            } else {
                t.parse::<f64>().unwrap_or(f64::NAN)
            }
        }
        _ => f64::NAN,
    };
    let weeks = if n.is_nan() { 8.0 } else { js_round(n).max(1.0) };
    (weeks as i64) * 7
}

/// `agendaOwnerRank(ev)`: 10 Chores / 20 Maintenance / 30 Routines / 1000 everyone else.
pub fn owner_rank(ev: &AgendaEvent) -> i32 {
    match ev.owner_for_rank().as_str() {
        "chore-wheel" => 10,
        "maintenance" => 20,
        "routines" => 30,
        _ => 1000,
    }
}

/// `agendaEventComparator(left,right)`: rank delta, all-day first, start ms (missing -> 0),
/// title localeCompare, then stable-key localeCompare.
pub fn event_comparator(left: &AgendaEvent, right: &AgendaEvent) -> i32 {
    let rank = owner_rank(left) - owner_rank(right);
    if rank != 0 {
        return rank;
    }
    if left.all_day != right.all_day {
        return if left.all_day { -1 } else { 1 };
    }
    let ls = left.start_ms.unwrap_or(0);
    let rs = right.start_ms.unwrap_or(0);
    if ls != rs {
        return if ls < rs { -1 } else { 1 };
    }
    let t = collate::js_compare(&left.title, &right.title);
    if t != 0 {
        return t as i32;
    }
    collate::js_compare(left.stable_key(), right.stable_key()) as i32
}

/// `agendaOrderedEvents(events)` — indices in sorted order (V8 sort is stable, like `sort_by`).
pub fn ordered_events(events: &[AgendaEvent]) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..events.len()).collect();
    if events.len() > 1 {
        idx.sort_by(|&a, &b| event_comparator(&events[a], &events[b]).cmp(&0));
    }
    idx
}

/// `agendaDayKey(day)` — same shape as localDateKey (zero-padded month/day).
pub fn day_key(z: &Zone, day_ms: i64) -> String {
    local_date_key(z, day_ms)
}

/// `agendaEventKey(ev, dayKey, ordinal)` — `[dayKey, id, +start, +end, title, ordinal].join("|")`.
pub fn event_key(ev: &AgendaEvent, day_key: &str, ordinal: usize) -> String {
    let start = ev.start_ms.map(|m| m.to_string()).unwrap_or_default();
    let end = ev.end_ms.map(|m| m.to_string()).unwrap_or_default();
    format!("{}|{}|{}|{}|{}|{}", day_key, ev.stable_key(), start, end, ev.title, ordinal)
}

/// `agendaAllDayLabel` + the aria label `agendaAllDayNode` adds ("all day" has none).
fn all_day_row(owner: &str) -> (&'static str, &'static str) {
    match owner {
        "chore-wheel" => ("Chore", "All-day chore assignment"),
        "maintenance" => ("Maint", "All-day maintenance task"),
        "routines" => ("Routine", "All-day routine schedule"),
        _ => ("all day", ""),
    }
}

/// `FMT.agDay.format(day)` — Intl en-US {weekday:long, month:short, day:numeric} =
/// "Saturday, Nov 21" (comma+space, non-padded day; byte-pinned by every render case).
fn ag_day(z: &Zone, ms: i64) -> String {
    const WD: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    let l = z.local(ms);
    let d = crate::time::civil::days_from_civil(l.year, l.month as i64, l.day as i64);
    let dow = crate::time::civil::weekday_of_epoch_day(d) as usize;
    format!("{}, {} {}", WD[dow], super::cal_sig::month_short(l.month), l.day)
}

fn obj(pairs: &[(&str, Value)]) -> Value {
    let mut m = serde_json::Map::new();
    for (k, v) in pairs {
        m.insert((*k).to_string(), v.clone());
    }
    Value::Object(m)
}

/// `renderAgenda()` content tree for one state: `{"days":[agday blocks...]}` in the recorder
/// dump shape ({cls, kids|t, data, aria}) so the fixture compares deep-equal. `agendaEvid`
/// counts rows across the WHOLE render (it is `list._agendaEvents.push(ev)-1` in the JS).
pub fn render_agenda(z: &Zone, clock24: bool, today_ms: i64, weeks_below: &Value, events: &[AgendaEvent]) -> Value {
    let today = start_of_day(z, today_ms);
    let idx_events: Vec<CalEvent> = events.iter().map(|e| e.as_cal_event()).collect();
    let index = build_day_index(z, &idx_events);
    let mut days: Vec<Value> = Vec::new();
    let total = visible_days(weeks_below);
    let mut evid = 0usize;
    for i in 0..total {
        let day = add_days(z, today, i);
        let dk = day_key(z, day);
        let dow = get_day(z, day);
        let mut cls_toks: Vec<&str> = vec!["agday"];
        if i == 0 {
            cls_toks.push("today");
        }
        cls_toks.push(if dow == 6 { "sat" } else if dow == 0 { "sun" } else { "" });
        // The recorder's CLS dump sorts class tokens; JSON compare is order-sensitive.
        cls_toks.retain(|t| !t.is_empty());
        cls_toks.sort_unstable();
        let cls = cls_toks.join(" ");
        let rel = match i {
            0 => "TODAY".to_string(),
            1 => "TOMORROW".to_string(),
            n => format!("IN {n} DAYS"),
        };
        let mut kids: Vec<Value> = vec![obj(&[("cls", json!("lbl")), ("t", json!(format!("{rel} · {}", ag_day(z, day))))])];
        let ids: Vec<usize> = match index.get(&dk) {
            Some(list) => {
                let evs: Vec<AgendaEvent> = list.iter().map(|&ci| events[ci].clone()).collect();
                ordered_events(&evs).into_iter().map(|k| list[k]).collect()
            }
            None => Vec::new(),
        };
        if ids.is_empty() {
            if i != 0 {
                continue; // empty future days are skipped; today always renders
            }
            kids.push(obj(&[
                ("cls", json!("agev empty")),
                ("t", json!("nothing scheduled")),
                ("data", obj(&[("agendaKey", json!(format!("empty:{dk}")))])),
            ]));
        }
        for (ordinal, ev_i) in ids.iter().enumerate() {
            let ev = &events[*ev_i];
            let mut row_kids: Vec<Value> = Vec::new();
            if !ev.all_day {
                let st = ev.start_ms.expect("agenda render event carries start");
                let mut times: Vec<Value> = vec![obj(&[("cls", json!("start")), ("t", json!(fmt_time(z, clock24, st)))])];
                if let Some(end) = ev.end_ms
                    && Some(end) != ev.start_ms {
                        times.push(obj(&[("cls", json!("end")), ("t", json!(fmt_time(z, clock24, end)))]));
                    }
                row_kids.push(obj(&[("cls", json!("at")), ("kids", json!(times))]));
            } else {
                let (label, aria) = all_day_row(&ev.owner_for_rank());
                let mut node = vec![("cls", json!("allday at")), ("t", json!(label))];
                if !aria.is_empty() {
                    node.push(("aria", json!(aria)));
                }
                row_kids.push(obj(node.as_slice()));
            }
            let title = if ev.title.is_empty() { "(no title)" } else { ev.title.as_str() };
            row_kids.push(obj(&[("cls", json!("agtitle")), ("t", json!(title))]));
            let key = format!("event:{}", event_key(ev, &dk, ordinal));
            let row = obj(&[
                ("cls", json!("agev")),
                ("kids", json!(row_kids)),
                ("data", obj(&[("agendaEvid", json!(evid.to_string())), ("agendaKey", json!(key))])),
            ]);
            evid += 1;
            kids.push(row);
        }
        days.push(obj(&[
            ("cls", json!(cls)),
            ("kids", json!(kids)),
            ("data", obj(&[("agendaDay", json!(dk)), ("agendaKey", json!(format!("day:{dk}")))])),
        ]));
    }
    json!({"days": days})
}
