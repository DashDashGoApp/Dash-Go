//! B12 — the dashboard's scroll-edge fades: how WebKit 1.5.26 makes each one (verified against
//! the CSS sources, cited line-by-line below), and what the native builder paints so the pixels
//! match at the dashboard's actual colours.
//!
//! * Calendar (`app/ui/css/dashboard/calendar.css:207-216`): a static OVERLAY, not a mask —
//!   `#calwrap::after{content:"";position:absolute;left:0;right:0;bottom:0;height:26px;z-index:2;
//!   pointer-events:none;background:linear-gradient(to bottom,rgba(0,0,0,0),var(--bg))}`. Each
//!   band pixel is source-over composited with the gradient (`--bg` = `#0a0a0d` = `rgb(10, 10, 13)`,
//!   base.css:28). Both tiers paint it; the comment at :200-206 explains why a mask was rejected on
//!   the Pi (`WEBKIT_DISABLE_COMPOSITING_MODE=1` turns a scroller mask into a full-subtree
//!   re-raster).
//! * Agenda + 14-day, base tier (`sidebar-weather-messages.css:206-208`):
//!   `#agendalist`/`#wx14` carry `-webkit-mask-image:linear-gradient(to bottom,#000 calc(100% -
//!   22px),rgba(0,0,0,0))` (plain `mask-image` too) — a MASK: the content's alpha is multiplied by
//!   the ramp and the PANEL behind shows through; nothing is painted on top, so the base style
//!   table carries no `::after` row for them (verified: `fixtures/visual/styles_1024x600.json`
//!   has only the calwrap `::after`).
//! * Agenda + 14-day, lite tier (`lite-dashboard.css:27-49`): the mask is switched off (`:34-35`)
//!   and replaced by a `::after` overlay identical in shape to the calendar's — bottom-pinned,
//!   22 px, `background:linear-gradient(to bottom,rgba(0,0,0,0),var(--bg))` (`:38-49`). Lite does
//!   NOT drop the fades — it swaps the mechanism (the comment at :27-31 says so outright: "a
//!   static gradient overlay gives the same edge at near-zero repaint cost"), and the lite table
//!   carries all three `::after` gradient rows (`styles_1920x1080.json`, verified).
//!
//! Equivalence — why one native mechanism serves all three cases: the panel behind each pane is
//! `section#agenda` / `section#weather` = `rgb(10, 10, 13)` at alpha 1 in BOTH style tables
//! (element rows of `fixtures/visual/styles_1920x1080.json` / `styles_1024x600.json`). For an
//! opaque panel `P` and ramp alpha `a`: `mask(c) = c*(1-a) + P*a == overlay(c) = c*(1-a) + bg*a`
//! — pixel-equal whenever `P` equals the gradient's end colour, which the style table proves for
//! both panes today. `mask_fade` therefore fades toward the panel's own background (read from the
//! table, asserted opaque), so the mask path stays correct even if a panel colour diverges.
//!
//! All three are screen-space-fixed in WebKit (a viewport-fixed mask; an absolutely positioned
//! pseudo pinned to its pane's bottom), so no native fade ever rides inside a scroll layer: the
//! builders route every fade into `Scene::fades`, `kiosk::layers::one` keeps any `::after` box
//! out of the region rasters, and `paint_fades` paints the fades after every layer blit — the
//! fade pixels stay on the same screen rows while content scrolls under them.
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use tiny_skia::Transform;

use super::{parse_color, Rect};
use crate::render::scene::{BoxItem, Item, Kind, Scene};
use crate::render::Grad;
use crate::visual::styles::PaintStyle;

/// Agenda/`#wx14` fade height in px: the `calc(100% - 22px)` ramp (`sidebar-weather-messages.css
/// :207-208`) and the lite `:after`'s `height:22px` (`lite-dashboard.css:45`).
pub(crate) const AGENDA_FADE_H: f64 = 22.0;

/// Calendar fade height in px: `#calwrap::after`'s `height:26px` (`calendar.css:208`).
pub(crate) const CAL_FADE_H: f64 = 26.0;

/// A compositor fade box over `r` (x, y, w, h): one gradient layer `stops` and its axis (top -> bottom), the
/// WebKit paint of a bottom-pinned `::after` overlay. `owner` ends in `::after`; the item lands
/// in `Scene::fades` and `kiosk::layers::paint_fades` paints it after every layer blit.
pub(crate) fn edge_fade(vp: [f32; 4], r: Rect, stops: Grad, owner: &str) -> Arc<Item> {
    let rr = [r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32];
    let mut h = DefaultHasher::new();
    owner.hash(&mut h);
    // f32 is not Hash; hash the bit patterns (what the paint actually depends on).
    for v in rr { v.to_bits().hash(&mut h); }
    for s in &stops.stops { for v in s { v.to_bits().hash(&mut h); } }
    let kind = Kind::Box(BoxItem {
        r: rr,
        rad: [0.0; 4],
        shadows: Vec::new(),
        bg: [0.0; 4],
        // One background-image layer — the same structure `push_box` builds (FX26o: it keeps the
        // axis it was parsed with; the masks/overlays are vertical today).
        bgi: vec![Some(stops)],
        bw: [0.0; 4],
        bs_on: [false; 4],
        bc: [[0.0; 4]; 4],
    });
    let bbox = [rr[0], rr[1], rr[0] + rr[2], rr[1] + rr[3]];
    Arc::new(Item { hash: h.finish(), bbox, op: 1.0, clip: vp, clip_c: None, cy: None, kind, xf: Transform::identity(), gop: 1.0, owner: Some(owner.to_string()) })
}

/// The fade item for a captured `::after` style (lite agenda/`#wx14`, calendar in both tiers):
/// the gradient stops straight out of the style table's `background-image`.
pub(crate) fn fade_from_style(vp: [f32; 4], r: Rect, st: &PaintStyle, owner: &str) -> Option<Arc<Item>> {
    let layer = super::split_top(&st.background_image).pop()?;
    let stops = super::grad_stops(&layer)?;
    Some(edge_fade(vp, r, stops, owner))
}

/// The base-tier agenda/`#wx14` mask expressed as its overlay-equivalent (module header): the
/// ramp `transparent -> panel_bg` over the pane's bottom 22 px. `None` unless `panel_bg` is
/// fully opaque — the mask/overlay equivalence needs that; the caller reports and skips it then.
pub(crate) fn mask_fade(vp: [f32; 4], r: Rect, panel_bg: &str, owner: &str) -> Option<Arc<Item>> {
    let bg = parse_color(panel_bg);
    if (bg[3] - 1.0).abs() > 1e-6 {
        return None;
    }
    Some(edge_fade(vp, r, Grad::down(vec![[0.0, 0.0, 0.0, 0.0], bg]), owner))
}

/// Every fade the scene draws, for tests: `(owner, box rect, gradient stops top -> bottom)`.
pub fn fade_boxes(sc: &Scene) -> Vec<(String, [f32; 4], Vec<[f32; 4]>)> {
    let mut v: Vec<(String, [f32; 4], Vec<[f32; 4]>)> = Vec::new();
    for it in sc.fades.iter() {
        let Kind::Box(b) = &it.kind else { continue };
        let Some(o) = it.owner.as_deref() else { continue };
        let Some(Some(s)) = b.bgi.first() else { continue };
        v.push((o.to_string(), b.r, s.stops.clone()));
    }
    v
}
