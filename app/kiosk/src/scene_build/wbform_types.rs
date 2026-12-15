//! F18 — the calendar-writeback form's MODEL types and the ids its painted boxes carry (field /
//! button tables the router hit-tests). Split from `wbform.rs` for the 400-line size guard; every
//! constant is the id the router's `press` switch and `Values` accessor agree on.
use std::sync::Arc;

use crate::render::scene::Item;
pub const F_TITLE: u16 = 1;
pub const F_START_DATE: u16 = 2;
pub const F_START_TIME: u16 = 3;
pub const F_END_DATE: u16 = 4;
pub const F_END_TIME: u16 = 5;
pub const F_LOCATION: u16 = 6;
pub const F_NOTES: u16 = 7;
/// Buttons: `B_TIMED`/`B_ALLDAY` are the mode pair, `B_CHIP0 + n` the quick chips (start row then
/// length row), `B_CANCEL`/`B_SAVE` the actions, `B_MORE` the details summary.
pub const B_TIMED: u16 = 20;
pub const B_ALLDAY: u16 = 21;
pub const B_CHIP0: u16 = 30; // 30..38: −1 hr, −15 min, +15 min, +1 hr, Now, 30 min, 1 hr, 90 min, 2 hr, 4 hr
pub const B_CANCEL: u16 = 40;
pub const B_SAVE: u16 = 41;
pub const B_MORE: u16 = 42;
/// Confirm mode's two buttons.
pub const B_KEEP: u16 = 50;
pub const B_DELETE: u16 = 51;

pub const CAL_START_CHIPS: [(&str, i64); 5] = [("−1 hr", -60), ("−15 min", -15), ("+15 min", 15), ("+1 hr", 60), ("Now", 0)];
pub const CAL_LENGTH_CHIPS: [(&str, i64); 5] = [("30 min", 30), ("1 hr", 60), ("90 min", 90), ("2 hr", 120), ("4 hr", 240)];

/// The seven inputs' values, exactly as the form holds them (the JS reads `.value` on save).
#[derive(Clone, Default, Debug)]
pub struct Values {
    pub title: String,
    pub start_date: String,
    pub start_time: String,
    pub end_date: String,
    pub end_time: String,
    pub location: String,
    pub notes: String,
}

impl Values {
    pub fn get(&self, id: u16) -> &str {
        match id {
            F_TITLE => &self.title,
            F_START_DATE => &self.start_date,
            F_START_TIME => &self.start_time,
            F_END_DATE => &self.end_date,
            F_END_TIME => &self.end_time,
            F_LOCATION => &self.location,
            F_NOTES => &self.notes,
            _ => "",
        }
    }
    pub fn get_mut(&mut self, id: u16) -> Option<&mut String> {
        Some(match id {
            F_TITLE => &mut self.title,
            F_START_DATE => &mut self.start_date,
            F_START_TIME => &mut self.start_time,
            F_END_DATE => &mut self.end_date,
            F_END_TIME => &mut self.end_time,
            F_LOCATION => &mut self.location,
            F_NOTES => &mut self.notes,
            _ => return None,
        })
    }
    pub fn entries(&self) -> [(u16, &str); 7] {
        [(F_TITLE, &self.title), (F_START_DATE, &self.start_date), (F_START_TIME, &self.start_time), (F_END_DATE, &self.end_date), (F_END_TIME, &self.end_time), (F_LOCATION, &self.location), (F_NOTES, &self.notes)]
    }
}

/// One form's text. `cal_fixed` paints the 52 px `.calendar-writeback-calendar-fixed` row (an
/// existing event, a single writable calendar, or an unavailable calendar); otherwise the picker
/// trigger plus its option list, which the router opens by rebuilding with `options_open`.
pub struct Spec {
    pub title: String,
    pub when: String,
    pub note: String,
    pub cal_name: String,
    pub cal_meta: String,
    pub cal_help: String,
    pub cal_unavailable: bool,
    /// The picker paints the 52 px fixed row instead of a trigger + options: an existing event or
    /// a single writable calendar (`const fixed=!!event||choices.length===1`).
    pub cal_fixed: bool,
    pub options_open: bool,
    /// `(name, meta, selected)` for every choice, when the picker is not fixed.
    pub options: Vec<(String, String, bool)>,
    pub values: Values,
    pub all_day: bool,
    /// `details.calendar-writeback-more` is open: the Location/Notes body is painted and its two
    /// fields are hit-testable (the summary's own tap toggles this).
    pub more_open: bool,
    pub save: String,
    pub error: Option<String>,
}

/// The built surface: items, the panel/close rects read back off them, plus the field and button
/// boxes as PAINTED.
pub struct WbForm {
    pub items: Vec<Arc<Item>>,
    pub panel: [f64; 4],
    pub close: Option<[f64; 4]>,
    pub fields: Vec<(u16, [f64; 4])>,
    pub buttons: Vec<(u16, [f64; 4])>,
    pub content_h: f64,
}

impl WbForm {
    pub fn field_at(&self, x: f64, y: f64) -> Option<u16> {
        self.fields.iter().find(|(_, r)| within(*r, x, y)).map(|(id, _)| *id)
    }
    pub fn button_at(&self, x: f64, y: f64) -> Option<u16> {
        self.buttons.iter().find(|(_, r)| within(*r, x, y)).map(|(id, _)| *id)
    }
}

pub fn within(r: [f64; 4], x: f64, y: f64) -> bool {
    x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]
}
