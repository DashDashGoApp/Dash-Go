//! FX23 — the OPEN SURFACE is painted ONCE per frame.
//!
//! The loop's step path composes the frame (`overlay::compose_over`: base + the slot's surface),
//! paints the damaged rects from that composed scene (`layers::paint_damage`), and then repaints
//! the surface over the same rects again (`overpaint::repaint_over`) because a scroll-region blit
//! can land on top of it. The first pass therefore rastered the whole surface — its panel, its
//! sticky head, and its entire scrolled body — and the second one threw those pixels away:
//! on the dev device a weather-popup `Show hourly` drag paid ~156 ms of raster for a 1017x577 px port,
//! about 40 % of it in the pass that never showed.
//!
//! [`base_scene`] hands the base pass the composed frame WITHOUT the slot's items (they are the
//! list's tail: `compose_over` appends `painted() ++ above`). Everything the surface covers inside
//! the damage is painted by `overpaint::repaint_over` afterwards, over a window that starts from
//! the frame's own pixels — so dropping the first pass changes no pixel, and the frame stays
//! byte-identical to a full paint (gate: `tests/fx23_single_paint.rs`).
use std::borrow::Cow;

use super::layers::{self, Layers};
use super::overlay::{self, OverlaySlot};
use super::regions::Region;
use super::{alertbar, overpaint, snapback};
pub use super::overpaint::occluded; // FX64: the bench seam (step_paint's own cut, one line)
use crate::render::{Replay, Scene};

/// One STEP of the loop's paint: base pass over the damage, the alert bar, then the surface.
/// `frame.rs` and the pixel gates both call THIS, so a gate cannot drift from the loop: it is the
/// loop's own call sequence, not a replay of it.
pub fn step_paint(r: &mut Replay, cur: &Scene, ov: &OverlaySlot, lyr: &mut Layers, regs: &[Region],
                  painted: &mut Vec<f64>, damage: Vec<[i32; 4]>, tops: &[f64]) -> Vec<[i32; 4]> {
    // FX64: name the damage the open surface replaces OPAQUELY — the base pass skips it (the blit,
    // fade and present sets are untouched; only pixels that cannot be seen go unpainted).
    overpaint::occluded(&damage, ov);
    let dmg = layers::paint_damage(r, &base_scene(cur, ov), lyr, regs, painted, damage, tops, moved(ov));
    alertbar::repaint_over(r, cur, &dmg); // F1: a region blit can cover the bar's rows
    overlay::repaint_over(r, cur, ov, &dmg); // F3g-blitclip: undo the blit over an open surface
    dmg
}

/// One FULL frame of the loop's paint (the rebuild path): the composed scene, every scroll layer
/// at its live top, the screen-space fades, then the surface over all of it.
///
/// A full paint of a composed scene is `Replay::paint` — that is the frame's definition and what
/// every pixel gate compares against. This pass adds the three steps the loop needs when a REGION
/// moved (re-blit each layer at its live top, fades, re-paint the surface over the frame); with no
/// region scrolled they re-apply what `paint` already did, and they are not byte-redundant in
/// exactly one place: where the surface is TRANSLUCENT (the panel's rounded bottom corners over the
/// scrim, ~1.2 k px of a 1920x1080 frame), the layer blit shows instead of the direct paint. That
/// is pre-existing (FX23 records the same artifact), identical with the shift on and off, and it is
/// why the gates' reference is `paint`, not this function.
pub fn full_paint(r: &mut Replay, cur: &Scene, ov: &OverlaySlot, lyr: &mut Layers, regs: &[Region], painted: &mut Vec<f64>,
                  tops: &[f64], full: &[[i32; 4]]) {
    let bare = snapback::bare_button(cur, Vec::new(), regs); // OT10: the fade pass is #snapback's only painter
    r.paint(&bare.0);
    layers::settle(lyr, cur, regs, tops, r); // FX95: a sliced region holds one viewport
    layers::blit_all(lyr, regs, painted, tops, &mut r.pm, moved(ov));
    painted.resize(tops.len(), 0.0);
    painted.copy_from_slice(tops);
    let b = if bare.2.is_empty() { full } else { &bare.2[..] };
    layers::paint_fades(r, cur, full, b); // B12: fades last, in screen space
    overpaint::repaint_over(r, cur, ov, full); // F3g-blitclip: the surface is topmost, over fades
}

/// The region name whose layer must not be blitted while `ov` holds its moved source.
fn moved(ov: &OverlaySlot) -> Option<&'static str> {
    ov.moved().map(|m| m.region)
}

/// The scene to paint UNDER the open surface: `cur` without the slot's items. Borrowed — no copy
/// at all — when no surface is open, so a closed slot paints exactly the frame it painted before
/// this module existed.
///
/// F23-3: a surface that MOVED a node out of the dashboard (the fit dock sheet) also means the base
/// paints none of that node's items — 1.5.26's `body.replaceChildren(source)` takes the element out
/// of the sidebar, so the vacated rect is the page's own background and not a second copy of the
/// rows the sheet now shows.
pub fn base_scene<'a>(cur: &'a Scene, slot: &OverlaySlot) -> Cow<'a, Scene> {
    if slot.active().is_none() {
        return Cow::Borrowed(cur);
    }
    let tail = slot.active().map_or(0, |o| o.items().len()) + slot.above().len(); // FX45: `painted()` maps 1:1
    let keep = cur.items.len().saturating_sub(tail);
    let moved = slot.moved();
    if keep == cur.items.len() && moved.is_none() {
        return Cow::Borrowed(cur);
    }
    let mut items = cur.items[..keep].to_vec();
    if let Some(m) = moved {
        items.retain(|it| !it.owner.as_deref().is_some_and(|o| o.contains(m.owner)));
    }
    Cow::Owned(cur.with_items(items))
}
