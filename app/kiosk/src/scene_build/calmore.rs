//! The `.more` ("+N more") row's paint: one run on the row under the evlist's visible chips
//! (`calendar.css:138` `.more{padding:2px 6px;font:700 16px/1.2 var(--mono);color:var(--dim);
//! white-space:nowrap;overflow:hidden;text-overflow:ellipsis}`). Split out of `calendar` for the
//! 400-line guard.
//!
//! Q9 (owner D52): 1.5.26's font size is a fixed 16px; here the run takes
//! `16px + --dash-calendar-event-size-offset` (`cal_chip::more_font_px`), the same setting the
//! chip titles follow, and its line box comes from the face measured at that size.
use super::keys::seg;
use super::{Builder, Rect};
use crate::layout::calendar::cal_chip::{normal_box, EV_PAD_H, EVLIST_GAP};
use crate::layout::calendar::cal_wx_geom::FaceAt;
use crate::render::Replay;
use crate::visual::styles::StyleTable;

/// Paint the `+N more` row of one evlist. `el` is the evlist's box, `heights`/`vis` the autofit's
/// chip heights and per-chip visibility, `text` the fitted label, `px0` the scroll offset.
#[allow(clippy::too_many_arguments)]
pub fn paint_more(
    b: &mut Builder,
    rp: &mut Replay,
    table: &StyleTable,
    missing: &mut Vec<String>,
    more_px: f64,
    face: &FaceAt,
    evlist_key: &str,
    el: [f64; 4],
    heights: &[f64],
    vis: &[bool],
    text: &str,
    px0: f64,
) {
    let vis_h: f64 = heights.iter().zip(vis).filter(|(_, v)| **v).map(|(h, _)| h + EVLIST_GAP).sum();
    let my = el[1] + vis_h;
    let n_chips = vis.iter().filter(|v| **v).count();
    let mk = format!("{evlist_key}>{}", seg("div", &["more"], None, n_chips));
    if let Some(s) = super::calprof::timed_style(table, &mk, "div", &["more"], missing) {
        let mut s = s.clone();
        s.font.size = more_px;
        let r: Rect = [px0 + el[0] + EV_PAD_H, my + 2.0, el[2] - 12.0, normal_box(face)];
        b.push_text(r, text, &s, rp, &mk);
    }
}
