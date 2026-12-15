//! F3g-wxscroll — the WEATHER DAY POPUP's scroll extent: `#pop` is the ONE native modal scroll
//! root (`popups-alerts-maps.css:11-21`: `#pop{max-height:82vh;min-height:0;overflow-y:auto;
//! overflow-x:hidden;scrollbar-width:none;touch-action:pan-y;overscroll-behavior:contain}`, with
//! `:280` `#pop.weatherpop{max-height:86vh}` on the wide tier) and `#pophead` is sticky
//! (`:24-25` `position:sticky;top:0;z-index:2`). `#popbody` (`:39`, `padding:18px 24px 24px`) has
//! NO overflow rule of its own — the `#popbody` scroller is the Day Timeline's override
//! (`day-timeline-popup.css:9-15`); the generic event/weather/message popup scrolls the PANEL
//! (`:16-19`). So the panel clamps and the body content travels under the sticky head.
//!
//! What the builder already bakes: the panel stops at the clamp (`Plan::new`), the head is painted
//! with an owner key OUTSIDE `#popbody` (so `popscroll::painted` leaves it fixed, which is what
//! `position:sticky` does), and every body item carries the body port as its clip. The one number
//! this module adds is the EXTENT the body content may travel.
//!
//! `scrollHeight` is `content_h + padding-bottom`. The body's TOP padding is deliberately not part
//! of the extent: the native build bakes it into the port's origin (`content[1]` is the first row's
//! top, the 18 px top padding already applied), so nothing above that origin can travel. The
//! `#pophead` height and the panel's 1 px border sit outside the port too.
use super::Plan;

/// `#popbody{padding:18px 24px 24px}` — the bottom padding is part of `scrollHeight`
/// (`popups-alerts-maps.css:39`; `18px 22px 24px` on the wide tier, `:281`, same bottom).
pub const BODY_PAD_BOTTOM: f64 = 24.0;

/// One view's `#popbody` viewport and the content height `scrollTop` clamps against.
pub struct ScrollGeom {
    /// The port `[x, y, w, h]`: the panel's INNER width (the body spans the whole padding box)
    /// from the first content row down to the bottom padding edge. The paint clip is the narrower
    /// content column; the port is what a wheel/drag test hits.
    pub body: [f64; 4],
    /// `scrollHeight` seen from that port: the content plus the bottom padding.
    pub content_h: f64,
    /// Owner path of the scrolled content (`#popbody`) — what `popscroll::painted` translates.
    pub key: String,
}

/// The port and extent of ONE built view. A panel that did not reach the clamp needs no special
/// case: its extent is not greater than its port, so `ScrollBox::max` is 0 and nothing can move.
pub(super) fn geom(p: &Plan, key: String) -> ScrollGeom {
    let [px, _, pw, _] = p.panel;
    let [_, top, _, h] = p.content;
    ScrollGeom { body: [px + 1.0, top, pw - 2.0, h], content_h: p.content_h + BODY_PAD_BOTTOM, key }
}
