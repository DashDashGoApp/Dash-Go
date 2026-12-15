//! F4b/FX8c — the BUILT event popup's own type, split out of `popup_event` for the crate's
//! 400-line guard: the display list plus the rects the slot's tap seam reads back from it, and the
//! `#pop.eventpop` scroll root those rects live in.
//!
//! `event-popup-compact.css:1-7` is explicit — "The popup itself owns the only scroll root" —
//! `#pop.eventpop{max-width:min(760px,94vw);max-height:calc(100vh - 24px)}` scrolled by the generic
//! `#pop{overflow-y:auto;overscroll-behavior:contain}` (`popups-alerts-maps.css:11-19`). The head
//! is NOT sticky (`#pophead` carries no `position`), so it travels with the body, `.eventmap`
//! included: a popup taller than the viewport scrolls as ONE column, exactly like 1.5.26.
use std::sync::Arc;

use crate::kiosk::popscroll::ScrollBox;
use crate::render::Item;

/// The built overlay: paint items in paint order plus the rects read back off them.
pub struct EventPopup {
    pub items: Vec<Arc<Item>>,
    pub panel: [f64; 4], // `#pop` border box — the future slot's tap-outside test
    pub close: Option<[f64; 4]>, // `#popclose` — the future slot's dismiss control
    /// The writeback action buttons' boxes (0 = Manage event, 1 = Delete event), when painted.
    pub hits: Vec<(u16, [f64; 4])>,
    /// The map block's own top-left and inner width, when the popup painted one — the toolbar
    /// buttons' screen rects are derived from these (`event_map::hits`), never guessed.
    pub map_origin: Option<[f64; 2]>,
    pub map_inner_w: f64,
    /// F21: the `.locbtn` box (screen space) when `showInteractiveMaps` painted the location as
    /// the full-screen map's trigger (`event-popup.js:39-42`).
    pub locbtn: Option<[f64; 4]>,
    /// `#pop.eventpop`'s OWN scroll root. `None` when the content fits the clamped panel (a
    /// `scrollHeight` that cannot exceed `clientHeight` is not a scroller).
    pub scroll: Option<ScrollBox>,
    pub boxes: usize,
    pub runs: usize,
}

/// The popup's scroll port for `total_h` of content in a `panel_h`-high panel. `panel` is the
/// panel's PAINTED border box; the port is its padding box (`1 px` border on each side), which is
/// also the clip every item below `panel_key` carries — `popscroll::painted` moves them and leaves
/// that clip alone, so it has to be the port.
pub fn event_scroll(panel_key: String, panel: [f64; 4], panel_h: f64, total_h: f64) -> Option<ScrollBox> {
    let content_h = (total_h - 2.0).max(0.0) as f32;
    let port_h = (panel_h - 2.0).max(0.0) as f32;
    (content_h > port_h + 0.01).then(|| ScrollBox {
        body: [(panel[0] + 1.0) as f32, (panel[1] + 1.0) as f32, (panel[2] - 2.0).max(0.0) as f32, port_h],
        content_h,
        base: 0.0,
        offset: 0.0,
        key: panel_key,
    })
}
