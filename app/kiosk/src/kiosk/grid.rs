//! F23-2 — the LIVE app grid: `#calwrap`/`#calhead`/`#calscroll` derived from the `#app` grid
//! (`layout::app_grid`) for the resolved dock/stack classes.
//!
//! The two templates are cited in `layout::app_grid`: the plain two-column grid
//! (`app/ui/css/dashboard/base.css:116-131`) and `#app.fit-stack`'s
//! `"clock" "calendar" "compliment"` rows (`responsive.css:214-218`). Which one applies is the
//! dock decision (`dashboard-fit.js:143-156`, lite blank state `:178-209`) as resolved by the
//! sidebar geometry pass — this module only turns that into rects.
use crate::data::geomtype::GeomType;
use crate::layout::app_grid::{lane_token, AppGrid};
use crate::layout::calendar::cal_wx_geom::{FaceAt, head_boxes};
use crate::layout::sidebar_geom::sb_sizes;
use crate::render::Replay;
use crate::scene_build::keys::CalChrome;
use crate::visual::styles::StyleTable;

/// The app grid's calendar column and scroll port in the PLAIN template: `#calwrap` = the frame
/// minus the sidebar and the compliment lane, the port under `#calhead` whose height comes from
/// the same header box model `build_calendar` paints with.
///
/// F3b-4d: the sidebar width comes from the RESOLVED preference, not the shipped constant. 1.5.26
/// lays the two columns out as `grid-template-columns:minmax(0,1fr) var(--sidebarwidth)`
/// (`base.css:118`) with `gap:3px` — the calendar column is the `1fr`, i.e.
/// `vw - sidebar - APP_GRID_GAP`, so a widened sidebar takes width FROM the calendar instead of
/// sliding under its last day column.
pub fn chrome_for(table: &StyleTable, rp: &mut Replay, vw: f64, vh: f64, geom: &GeomType) -> CalChrome {
    let sz = sb_sizes(vw, vh, geom.sidebar_width_px);
    let wrap = AppGrid::plain(vw, vh, sz.sw, lane_token(&sz.fit, vh), 0.0).wrap;
    chrome_of(wrap, head_height(table, rp, wrap[2], &sz.fit))
}

/// The `fit-stack` grid (`responsive.css:214-218`) for an already-resolved strip: row 1 is
/// `#clock` (border box = `strip_ch + 1`), row 2 the calendar, row 3 the compliment lane, each pair
/// separated by the 3 px grid gap. The header is re-measured because the calendar column is now
/// the full frame width.
pub fn stack_chrome(table: &StyleTable, rp: &mut Replay, vw: f64, vh: f64, lane: f64, strip_ch: f64, fit: &str) -> CalChrome {
    let g = AppGrid::stack(vw, vh, lane, strip_ch);
    chrome_of(g.wrap, head_height(table, rp, g.wrap[2], fit))
}

/// `CalChrome` from a calendar-column rect + the measured header height.
fn chrome_of(wrap: [f64; 4], head_h: f64) -> CalChrome {
    CalChrome {
        wrap,
        port: [wrap[0], wrap[1] + head_h, wrap[2], (wrap[3] - head_h).max(1.0)],
        head_h,
        snapback: true,
        row0_top: wrap[1] + head_h,
    }
}

/// FB3: the header height is the CELL's box model — `#calhead>div{padding:8px 10px}`
/// (`calendar.css:10`) plus the `.dow-full` line box plus `border-bottom:1px`. Neither key may be
/// read with a bare `for_signature`: `span.dow-full` is filed only as `~hash` variants (its colour
/// differs per weekday), and the old `.ok()?` turned that into the tier fallback — 41 px instead of
/// 45, a 4 px-short header under EVERY theme. `div.dow-sun` also inherits the same font/size as
/// the label, so the face is measured from either.
pub fn head_height(table: &StyleTable, rp: &mut Replay, wrap_w: f64, fit: &str) -> f64 {
    table.for_signature_family("div.dow-sun").ok().and_then(|cell| {
        let span = table.for_signature_family("span.dow-full").unwrap_or(cell);
        let m = rp.measure("0", &span.font.family, span.font.weight.parse().unwrap_or(600), span.font.size as f32, 0.0);
        let face = FaceAt { adv: m.width, ascent: m.ascent, descent: m.descent, line_gap: m.line_gap };
        let labels = vec![String::new(); 7];
        Some(head_boxes(wrap_w, &face, span.font.size, &labels).head.h)
    }).unwrap_or(if fit == "xl" { 45.0 } else { 41.0 })
}
