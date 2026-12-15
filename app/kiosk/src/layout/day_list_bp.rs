//! F23-5 — the day popup's LIST-view breakpoint table
//! (`app/ui/css/dashboard/day-timeline-popup.css:161-180`): the card's content lines at the
//! wide tier, under `@media (max-width:900px)` (`.dt-list-title{font-size:17px}`,
//! `.dt-list-time{font-size:12px}`) and under `@media (max-width:640px)` (the title/time column
//! stack plus `.dt-card-cal{font-size:11px}`).
//!
//! Split out of `day_boxes` for the 400-line guard; `day_boxes` re-exports every item, so the
//! `day_boxes::list_*` paths the builders and the capture gates use are unchanged.
use super::launcher::LPU;

/// WebKit LayoutUnit truncation (`lu(x) = int(x * 64)`), the rule the whole day popup uses.
fn lu(x: f64) -> i64 { (x * 64.0) as i64 }

/// LIST view card content line (`floor(19 x 1.18)`, the C1 rule): `.dt-list-title` is 19px/1.18
/// (`day-timeline-popup.css:116`) and is the tallest item of the `.dt-list-top` flex row.
pub fn list_title_h() -> i64 { 22 * LPU }
/// The `.dt-list-meta` row's line box: `.dt-card-cal` is mono 12px/1.25 (`:49-52`), i.e. 15 px,
/// and it is the row's tallest item (the 8 px `.dt-card-dot`, `:54`). The row's height is the
/// LINE BOX, not the calendar name, so it is reproducible without a name.
pub fn list_meta_h() -> i64 { 15 * LPU }

/// One `button.dt-list-card` border box: 1px border + `padding:12px 13px` on each side + the
/// title line (`:107-116`) + `.dt-list-meta` (`margin-top:6px`, `:118`). `dtBuildListCard`
/// appends that row for every event whose `cal` is known (`dtCalendarMeta`,
/// `event-popup.js:253-261`) — and the kiosk's own event source always knows one
/// (`data::model::EventsCache` keeps `cal.name` per event), so a real list card is 69 px:
/// `26 + 22 + 21`. Both committed List captures agree (`daylist`/`dayallday` cards are
/// `[489, …, 942, 69]` at a 79 px pitch), as does the live household capture `fixtures/day.json`.
pub fn list_card_h() -> i64 { 2 * LPU + 24 * LPU + list_title_h() + 6 * LPU + list_meta_h() }

/// `.dt-list-time`'s line box under `@media(max-width:640px)`: mono 13 px inheriting
/// `#popbody`'s 1.35 leading (`day-timeline-popup.css:13`) = `floor(17.55 * 64)/64`.
pub fn list_time_lh() -> i64 { lu(13.0 * 1.35) }

/// `.dt-card-cal{font-size:11px}` at <=640 (`:179`); 11 x 1.25 = 13.75.
pub fn list_meta_h_compact() -> i64 { lu(11.0 * 1.25) }

/// [`list_card_h`] at a viewport. Below 640 px `.dt-list-top{flex-direction:column;gap:5px}`
/// (`day-timeline-popup.css:176`) stacks the time under the title, so the card grows by the
/// time's line box + the 5 px gap, and the meta line shrinks to the 11 px calendar label
/// (`:179`).
pub fn list_card_h_at(vw: f64) -> i64 {
    if list_compact(vw) {
        2 * LPU + 24 * LPU + list_title_h_at(vw) + 5 * LPU + list_time_lh_at(vw) + 6 * LPU + list_meta_h_compact()
    } else {
        2 * LPU + 24 * LPU + list_title_h_at(vw) + 6 * LPU + list_meta_h()
    }
}

/// `.dt-list-title{font-size:19px}` (`:116`) / `17px` under `@media (max-width:900px)`
/// (`:172`); `line-height:1.18` in both, floored per the C1 rule.
pub fn list_title_h_at(vw: f64) -> i64 {
    if vw <= 900.0 { lu(17.0 * 1.18) } else { list_title_h() }
}
/// `.dt-list-title`'s font size at `vw` (`:116`, `:172`).
pub fn list_title_fs(vw: f64) -> f64 { if vw <= 900.0 { 17.0 } else { 19.0 } }
/// `.dt-list-time{font-size:13px}` (`:117`) / `12px` (`:173`).
pub fn list_time_fs(vw: f64) -> f64 { if vw <= 900.0 { 12.0 } else { 13.0 } }
/// The time's line box at `vw` (13 px above 900, 12 px below it, both on `#popbody`'s 1.35).
pub fn list_time_lh_at(vw: f64) -> i64 { lu(list_time_fs(vw) * 1.35) }

/// The day popup's LIST-view small-screen branch (`@media (max-width:640px)`,
/// `day-timeline-popup.css:175-180`). Inclusive, like the CSS.
pub fn list_compact(vw: f64) -> bool { vw <= 640.0 }
