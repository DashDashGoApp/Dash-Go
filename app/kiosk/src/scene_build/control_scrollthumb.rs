//! FX96 item 7 — the compact tier's scroll AFFORDANCE.
//!
//! `#ctrlmain .ctrlpage` is `overflow-y:auto` with `::-webkit-scrollbar{width:10px}`
//! (`layout.css:62-82`), and the port reserves that 10 px gutter on a scrolling page (the page's
//! content column narrows by exactly 10 — see `build`'s measuring pass) but painted nothing in it.
//! At 1024x600 the Settings → Security card is 729 px tall inside a ~400 px port, so 45 % of the
//! console was reachable only by a drag gesture no one can see: the panel simply appeared to end.
//!
//! The thumb is WebKit's own geometry — a `(port² / content)`-tall rounded bar whose travel is
//! `scroll / (content - port)` — painted in `--ctrl-line-soft`, the colour the gutter's hairline
//! uses. It exists only while there is something to scroll (the same condition that reserved the
//! gutter), so a short page is unchanged.
use super::control::{font, style, Painter};
use super::Rect;

/// The bar's width: `::-webkit-scrollbar` is 10 px and the thumb keeps 1 px of air each side.
const THUMB_W: f64 = 8.0;
/// A thumb shorter than 24 px is not a target: WebKit floors its own at ~24 too.
const THUMB_MIN: f64 = 24.0;

/// The thumb's scroll ADDRESS: with these four numbers the console's in-place scroll lane can put
/// the bar where a rebuild would (`y(scroll) = page_y + (scroll / range) * (port_h - h)`), which a
/// uniform `dy` cannot: the bar travels `(port_h - h) / range` px per scrolled px, not 1:1.
#[derive(Clone, Copy, Debug)]
pub struct ThumbGeom {
    pub page_y: f64,
    pub port_h: f64,
    pub h: f64,
    pub range: f64,
}

impl ThumbGeom {
    /// The bar's top at `scroll` — the ONE formula `paint` and the scroll lane both use.
    pub fn y(&self, scroll: f64) -> f64 {
        let travel = self.port_h - self.h;
        let t = if self.range > 0.0 { (scroll / self.range).clamp(0.0, 1.0) } else { 0.0 };
        // On the PIXEL grid: a scrollbar is a device-space affordance, and a fractional top edge
        // would put the bar's AA row between two damage bands on every notch.
        (self.page_y + t * travel).floor()
    }
}

/// The bar's geometry for `page`/`content_h`, or `None` when the page does not overflow.
pub(crate) fn geom(page: Rect, content_h: f64) -> Option<ThumbGeom> {
    if content_h <= page[3] || page[3] <= 0.0 {
        return None;
    }
    Some(ThumbGeom { page_y: page[1], port_h: page[3], h: (page[3] * page[3] / content_h).max(THUMB_MIN).min(page[3]), range: content_h - page[3] })
}

/// Paint the thumb for `page` when `content_h` overflows it. Returns whether it painted.
pub(crate) fn paint(p: &mut Painter, page: Rect, content_h: f64, scroll: f64, key: &str) -> bool {
    if content_h <= page[3] || page[3] <= 0.0 {
        return false;
    }
    let Some(g) = geom(page, content_h) else { return false };
    let (h, y) = (g.h, g.y(scroll));
    // The gutter sits just past the CONTENT column (which already lost its 10 px to the scrollbar).
    let x = page[0] + page[2] + 1.0;
    let tok = p.t.clone();
    let st = style(tok.line_soft.as_str(), "", 0.0, tok.line.as_str(), 999.0, "", tok.fg.as_str(), font("Libre Franklin", 11.0, "400", 0.0));
    p.boxy([x, y, THUMB_W, h], &st, key);
    true
}
