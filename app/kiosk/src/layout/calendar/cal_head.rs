//! `cal_head` — T3(C5b) weekday header (`renderCalHead`, `calendar-span-helpers.js:62-78`) and
//! the per-cell `dnum` chrome with its weather chip (`calendar-grid-rows.js:76-89`), layered on
//! C5a's `build_calendar_plan` tree. Proof: `tests/layout_cal_wx.rs` (kinds `labels`, `head`,
//! `planwx`).
//!
//! `LOCALE` is the frozen const "en-US" (`config-defaults.js:6`); no setting reassigns it, so the
//! `FMT.weekday`/`FMT.weekdayS` tables below are the only labels the app can print. The recorder
//! asserts the const, and the `labels` cases replay `Intl.DateTimeFormat` for every weekday.
use serde_json::{json, Value};

use crate::time::tz::Zone;

use super::cal_dates::{add_days, get_day, start_of_day, start_of_week};
use super::cal_plan::PlanConfig;
use super::cal_wx::{chip_json, wx_chip, Wx};

pub const WEEKDAY_LONG: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
pub const WEEKDAY_SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/// Header column class: `dow-sat` for Saturday, `dow-sun` for Sunday, else none.
pub fn head_class(dow: usize) -> &'static str {
    match dow {
        6 => "dow-sat",
        0 => "dow-sun",
        _ => "",
    }
}

/// `renderCalHead()`: seven columns from `startOfWeek(today)` stepped by calendar days (the
/// 1.5.23 DST fix — ms stepping printed "Sunday Sunday" on a fall-back week).
pub fn render_cal_head(z: &Zone, today_ms: i64, first_day_of_week: i64) -> Vec<Value> {
    let base = start_of_week(z, today_ms, first_day_of_week);
    (0..7)
        .map(|i| {
            let dow = get_day(z, add_days(z, base, i)) as usize;
            json!({ "cls": head_class(dow), "tags": ["SPAN", "SPAN"],
                "kids": [format!("dow-full:{}", WEEKDAY_LONG[dow]), format!("dow-abbr:{}", WEEKDAY_SHORT[dow])] })
        })
        .collect()
}

/// The `dnum` row of one day cell: the `dwrap` span (day number + iso badge live inside it),
/// then the chip when `wxChip(day)` is truthy (FX75/Q6: no chip without a finite hi+lo).
pub fn dnum_json(z: &Zone, wx: &Wx, day_ms: i64) -> Value {
    match wx_chip(z, wx, day_ms) {
        None => json!({ "cls": "dnum", "tags": ["SPAN"], "kids": ["dwrap:"], "chip": null }),
        Some((hi, lo)) => json!({ "cls": "dnum", "tags": ["SPAN", "SPAN"], "kids": ["dwrap:", "wx:"], "chip": chip_json(hi, lo) }),
    }
}

/// `renderCalendar` with WX installed: C5a's tree plus each cell's `dnum` and the header.
/// Cells are visited in the same row-major day walk `build_calendar_plan` uses.
pub fn decorate_plan_with_wx(mut plan: Value, z: &Zone, today_ms: i64, cfg: &PlanConfig, wx: &Wx) -> Value {
    let today = start_of_day(z, today_ms);
    let first_week = add_days(z, start_of_week(z, today, cfg.first_day_of_week), -cfg.weeks_above * 7);
    let rows = plan["rows"].as_array_mut().expect("plan rows");
    for (w, row) in rows.iter_mut().enumerate() {
        let week_start = add_days(z, first_week, (w as i64) * 7);
        let cells = row["cells"].as_array_mut().expect("plan cells");
        assert_eq!(cells.len(), 7, "a week row has seven day cells");
        for (i, cell) in cells.iter_mut().enumerate() {
            cell["dnum"] = dnum_json(z, wx, add_days(z, week_start, i as i64));
        }
    }
    plan["head"] = Value::Array(render_cal_head(z, today_ms, cfg.first_day_of_week));
    plan
}
