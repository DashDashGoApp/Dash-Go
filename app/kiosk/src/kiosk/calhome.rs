//! `#snapback`'s home target — the current week row's top in `#calscroll` content coordinates.
//!
//! 1.5.26 keeps this in `CALENDAR_SCROLL_HOME.top`: `setCalendarScrollHomeTop(#currentweek.offsetTop)`
//! (`settings-idle-scroll.js:8`), refreshed from `cw.offsetTop` on every grid build
//! (`calendar-grid-rows.js:24-25,149`). `offsetTop` is the row's BORDER-box top relative to the
//! scroll content, i.e. exactly the offset that puts the row's top edge flush with the port's top
//! edge. Boot (`boot.js:134`), the TODAY button (`:241` → `scrollTo(home)`) and the idle return
//! (`:130-139`) all scroll to this one number.
//!
//! FB1-B (owner: "a bit of the previous week's row shows at the top"): native derived it as
//! `bbox(today row) - bbox(first row)` from `Item::bbox`. A box's bbox is the box RECT grown by
//! the 1 px AA margin and then CLIPPED to the clip rect, so the first row loses its margin at the
//! port top while the today row keeps it — home came out exactly 1 px short at 1920x1080 with
//! `weeksAbove 2`, leaving the previous week's bottom border as a 1 px line at the port top. The
//! row tops must come from the row boxes' LAYOUT rects (`Kind::Box.r[1]`).
use crate::render::scene::Kind;
use crate::render::Scene;

use super::actions::{idx_of, today_cell, today_pos};
use super::scene_index::{self, TODAY, WEEKROW};

/// The top of the current week's row in content coordinates (what 1.5.26's
/// `#currentweek.offsetTop` is). 0 when the grid has no today row.
///
/// FX100: the idle loop asks this of the same base scene twice per frame (`IdleReturn::pump`,
/// `snapback::set_away`); the week rows and today's cell come from `scene_index`'s memo instead
/// of a string walk over every item. Same items, same order, same arithmetic as
/// [`calendar_home_top_scan`], which stays the oracle (`tests/fx100_scene_index.rs`).
pub fn calendar_home_top(scene: &Scene) -> f64 {
    let (rows, today) = scene_index::with_flags(scene, |fl| {
        let mut rows = Vec::new();
        let mut today = None;
        for (i, f) in fl.iter().enumerate() {
            if f & WEEKROW != 0 { rows.extend(week_row(&scene.items[i])); }
            if today.is_none() && f & TODAY != 0 { today = today_pos(&scene.items[i]); }
        }
        (rows, today)
    });
    home_from(rows, today)
}

/// The pre-FX100 body: every item walked. Kept as the memo's equivalence oracle.
pub fn calendar_home_top_scan(scene: &Scene) -> f64 {
    let rows = scene.items.iter().filter_map(|it| week_row(it)).collect();
    home_from(rows, today_cell(scene))
}

/// One item's answer: `(row top, row index)` when it is a `.weekrow` box inside `#calscroll`.
pub(crate) fn week_row(it: &crate::render::Item) -> Option<(f32, Option<usize>)> {
    let o = it.owner.as_deref()?;
    // Only the `.weekrow` boxes themselves: a CHILD item (`.spanbar`, decor, a day cell)
    // carries the row's segment as an ancestor too, and some of them sit above the row's top.
    let own = o.rsplit('>').next().unwrap_or("");
    if !own.starts_with("div.weekrow") || !o.split('>').any(|s| s.contains("calscroll")) {
        return None;
    }
    let top = match &it.kind {
        Kind::Box(b) => b.r[1],
        _ => it.bbox[1],
    };
    Some((top, idx_of(own)))
}

fn home_from(mut rows: Vec<(f32, Option<usize>)>, today: Option<(usize, usize)>) -> f64 {
    // The content origin is `#calscroll`'s content top: the first row box's own top (`#calhead`
    // sits outside the scroller; row 0 is the content's first child).
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let Some(first) = rows.first().map(|r| r.0) else {
        return 0.0;
    };
    let today_row = today.map(|(r, _)| r);
    match rows.iter().find(|(_, i)| *i == today_row) {
        Some((y, _)) => ((y - first) as f64).max(0.0),
        None => 0.0,
    }
}
