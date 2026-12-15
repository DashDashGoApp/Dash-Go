//! F22i — the Messages page's FORM model: the shared editor every section opens.
//!
//! 1.5.26 builds one editor per section out of the same three widgets
//! (`control-content-osk.js:48-54,90-100`): `msgField(label, oskInput(...), detail)` for each
//! text field, a `msgWeightPicker`/`msgPresetPicker` grid of `caction` buttons, and one
//! `msgfieldgrid` for the four schedule fields. Every field is an `input.oskfield` that opens the
//! on-screen keyboard (`showOSKFor`, `:97-98`), so the model here is the native `TextField`
//! (`kiosk/textfield.rs`) plus the picker values the JS keeps in closure variables.
use crate::kiosk::textfield::{Mode, TextField};

/// One open editor. `sec` is the Messages card it belongs to (0 personal, 1 temporary,
/// 2 scheduled, 3 birthdays, 4 celebrations, 6 pulled items); `id` is the row being edited.
#[derive(Clone, Debug)]
pub struct Form {
    pub sec: usize,
    pub id: Option<i64>,
    pub fields: Vec<TextField>,
    /// `msgWeightPicker`'s value (`MSG_WEIGHT_PRESETS`, `control-content-osk.js:1-7`).
    pub weight: i64,
    /// `msgPresetPicker`'s duration in minutes (temporary messages, `control-message-schedules.js:14`).
    pub dur: i64,
    /// The schedule's recurrence key (`control-message-schedules.js:92`).
    pub rec: String,
    /// The seven weekday toggles (`MSG_DAYS`, `control-content-osk.js:68`).
    pub days: [bool; 7],
    pub iw: i64,
    pub im: i64,
}

/// `MSG_WEIGHT_PRESETS` — `(label, value)` in the JS's order (`control-content-osk.js:1-7`).
pub const WEIGHTS: [(&str, i64); 5] =
    [("Normal", 1), ("Often", 5), ("Priority", 25), ("Spotlight", 100), ("Dominant", 500)];

/// `msgWeightLabel(v)` (`control-content-osk.js:8-11`): the nearest preset's label for an exact
/// hit, else `Custom <n>`.
pub fn weight_label(v: i64) -> String {
    let n = if v == 0 { 1 } else { v };
    let mut best = WEIGHTS[0];
    for w in WEIGHTS {
        if (w.1 - n).abs() < (best.1 - n).abs() {
            best = w;
        }
    }
    if best.1 == n {
        best.0.to_string()
    } else {
        format!("Custom {n}")
    }
}

/// The temporary-message duration presets (`control-message-schedules.js:14`).
pub const DURATIONS: [(i64, &str); 6] = [(30, "30 min"), (60, "1 hr"), (120, "2 hr"), (360, "6 hr"), (720, "12 hr"), (1440, "24 hr")];

/// The recurrence keys + labels (`control-message-schedules.js:92`).
pub const RECURRENCE: [(&str, &str); 8] = [
    ("once", "One time"),
    ("daily", "Daily"),
    ("weekly", "Weekly"),
    ("biweekly", "Bi-weekly"),
    ("xweeks", "Every X weeks"),
    ("monthly", "Monthly"),
    ("xmonths", "Every X months"),
    ("yearly", "Yearly"),
];

/// `MSG_DAYS` (`control-content-osk.js:68`).
pub const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/// `localDateISO` / `localTimeHM` for the schedule editor's defaults. The caller passes the local
/// wall clock (`now_ms` through the kiosk's zone), so a pinned test clock decides them.
pub fn local_date(now_ms: i64) -> String {
    let l = crate::time::tz::Zone::load_default().local(now_ms);
    format!("{:04}-{:02}-{:02}", l.year, l.month, l.day)
}

fn hm(hour: u32) -> String {
    format!("{hour:02}:00")
}

/// `dayFromISO` (`control-content-osk.js:63-67`) — the weekday of a `YYYY-MM-DD`, else today's.
fn day_from_iso(s: &str, now_ms: i64) -> usize {
    let b = s.as_bytes();
    if b.len() == 10 && b[4] == b'-' && b[7] == b'-'
        && let (Ok(y), Ok(m), Ok(d)) = (s[0..4].parse::<i64>(), s[5..7].parse::<i64>(), s[8..10].parse::<i64>()) {
            let z = crate::time::civil::days_from_civil(y, m, d);
            return crate::time::civil::weekday_of_epoch_day(z) as usize % 7;
        }
    // `new Date().getDay()`
    let days = now_ms.div_euclid(86_400_000);
    crate::time::civil::weekday_of_epoch_day(days) as usize % 7
}

impl Form {
    fn new(sec: usize, id: Option<i64>, fields: Vec<TextField>) -> Form {
        Form { sec, id, fields, weight: 1, dur: 120, rec: "once".into(), days: [false; 7], iw: 3, im: 2 }
    }

    /// `oskSetSubmit(input, label, fn)`'s label, applied to every field the form owns: `Add` for a
    /// new row, `Save` when the form edits one (`control-content-osk.js:174-175`,
    /// `control-message-schedules.js:139`, `control-special-feeds.js:60,100`).
    fn labelled(mut self) -> Form {
        let l = if self.id.is_some() { "Save" } else { "Add" };
        for f in self.fields.iter_mut() {
            f.submit_label = l.to_string();
        }
        self
    }

    /// `editor(null)` / `editor(c)` for one card, with the JS's own placeholders and defaults.
    /// `row` is the item being edited (`serde_json::Value`, empty for a new one).
    pub fn build(sec: usize, row: &serde_json::Value, now_ms: i64) -> Form {
        let s = |k: &str| row.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let id = row.get("id").and_then(|v| v.as_i64());
        let mut f = match sec {
            // `control-content-osk.js:156-160`
            0 => {
                let mut f = Form::new(0, id, vec![
                    TextField::new("message text", &s("text"), Mode::Text),
                    // `oskInput("date MM-DD (…)" )`: the placeholder carries `mm-dd`, so
                    // `showOSKFor` puts the field on the dash-inserting number pad
                    // (`control-content-osk.js:92-96`).
                    TextField::new("date MM-DD (optional — shows only that day)", &s("date"), Mode::Mmdd),
                ]);
                f.weight = row.get("weight").and_then(|v| v.as_i64()).filter(|w| *w != 0).unwrap_or(1);
                f
            }
            // `control-message-schedules.js:12`
            1 => Form::new(1, id, vec![TextField::new("temporary message text", "", Mode::Text)]),
            // `control-message-schedules.js:75-79` — the date/time defaults are `localDateISO()`/08:00/
            // 21:00 for a NEW row and the row's own values for an edit.
            2 => {
                let start = if s("startDate").is_empty() { local_date(now_ms) } else { s("startDate") };
                let mut f = Form::new(2, id, vec![
                    TextField::new("scheduled message text", &s("text"), Mode::Text),
                    TextField::new("start date YYYY-MM-DD", &start, Mode::Date),
                    TextField::new("start time HH:MM", &if s("startTime").is_empty() { hm(8) } else { s("startTime") }, Mode::Time),
                    TextField::new("end time HH:MM", &if s("endTime").is_empty() { hm(21) } else { s("endTime") }, Mode::Time),
                    TextField::new("optional end date YYYY-MM-DD", &s("endDate"), Mode::Date),
                ]);
                f.rec = if s("recurrence").is_empty() { "once".into() } else { s("recurrence") };
                let days: Vec<i64> = row.get("days").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|d| d.as_i64()).collect()).unwrap_or_default();
                if days.is_empty() {
                    f.days[day_from_iso(&start, now_ms)] = true;
                } else {
                    for d in days {
                        if (0..7).contains(&d) {
                            f.days[d as usize] = true;
                        }
                    }
                }
                f.iw = row.get("intervalWeeks").and_then(|v| v.as_i64()).unwrap_or(3);
                f.im = row.get("intervalMonths").and_then(|v| v.as_i64()).unwrap_or(2);
                f.weight = row.get("weight").and_then(|v| v.as_i64()).filter(|w| *w != 0).unwrap_or(25);
                f
            }
            // `control-special-feeds.js:44-47`
            3 => {
                let mut f = Form::new(3, id, vec![
                    TextField::new("name", &s("name"), Mode::Text),
                    TextField::new("MM-DD", &s("date"), Mode::Mmdd),
                ]);
                f.weight = 30;
                f
            }
            // `control-special-feeds.js:88-89`
            4 => {
                let date = s("date");
                let mode = if date.len() >= 5 && date.as_bytes()[4] == b'-' { Mode::Date } else { Mode::Mmdd };
                Form::new(4, id, vec![
                    TextField::new("celebration label", &s("label"), Mode::Text),
                    TextField::new("MM-DD or YYYY-MM-DD", &date, mode),
                ])
            }
            // `control-special-feeds.js:233-235`
            _ => {
                let mut f = Form::new(6, id, vec![TextField::new("feed item text", &s("text"), Mode::Text)]);
                f.weight = row.get("weight").and_then(|v| v.as_i64()).filter(|w| *w != 0).unwrap_or(1);
                f
            }
        };
        if sec == 1 {
            f.weight = 500;
        }
        f.labelled()
    }

    pub fn value(&self, i: usize) -> String {
        self.fields.get(i).map(|f| f.value().to_string()).unwrap_or_default()
    }

    pub fn trimmed(&self, i: usize) -> String {
        self.value(i).trim().to_string()
    }
}
