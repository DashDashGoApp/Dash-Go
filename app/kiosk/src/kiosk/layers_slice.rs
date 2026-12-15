//! FX95 — HOW MUCH of a region goes into its raster: the whole content when the byte budget can
//! hold it, one viewport when it cannot.
//!
//! FX95's owner regression (no chips, the current week's day numbers gone, the grid a row off its
//! port) was a region raster of the WRONG BUILD: the calendar's full-content layer (1561x3209,
//! 20.0 MB) could not be funded next to the agenda's (404x8681, 14.0 MB) on the 28 MiB shared
//! budget — the agenda's horizon is the user's `weeksBelow` (FX79) — so the previous build's
//! layer, the no-events placeholder taken before the first data load, was blitted as if current.
//!
//! The budget cannot grow to fit both (the device's free RAM is the constraint), so a region that
//! cannot be afforded in full gets a SLICE: the port's own height of content, taken at the live
//! scroll top (`slice_top`). It is a tenth of the calendar's layer, it always fits, and it is
//! re-taken when the top moves (`layers::settle`) instead of ever being stale.
//!
//! Both shapes are the same raster: the items are re-clipped from the port to the content bottom
//! (a port clip would clip every row below the fold away) and painted into a pixmap whose origin
//! is the region's top at `top`, with the canvas widened to the pixmap's own extent.
use tiny_skia::{Color, Pixmap};

use super::layers::{int_rect, Layer, PAD};
use super::regions::{self, Region};
use crate::render::{Replay, Scene};

/// Desired geometry for a FULL-content layer: `(rect, content_h, w, h, bytes)`.
pub(super) fn desire(g: &Region, vp: [i32; 2]) -> Option<([i32; 4], usize, u32, u32, usize)> {
    let rect = int_rect(g.rect, vp)?;
    let (w, h) = (rect[2] - rect[0], rect[3] - rect[1]);
    let want = if g.content_h.is_finite() && g.content_h > 0.0 { g.content_h.ceil() as usize } else { h as usize };
    let content_h = want.max(h as usize);
    let (lw, lh) = ((w + 2 * PAD) as u32, (content_h as u32) + (2 * PAD) as u32);
    Some((rect, content_h, lw, lh, (lw as usize) * (lh as usize) * 4))
}

/// Desired geometry for a VIEWPORT-SLICE layer: `(rect, w, h, bytes)` — the port's height only.
pub(super) fn slice(g: &Region, vp: [i32; 2]) -> Option<([i32; 4], u32, u32, usize)> {
    let rect = int_rect(g.rect, vp)?;
    let (w, h) = (rect[2] - rect[0], rect[3] - rect[1]);
    let (lw, lh) = ((w + 2 * PAD) as u32, (h + 2 * PAD) as u32);
    Some((rect, lw, lh, (lw as usize) * (lh as usize) * 4))
}

/// The region's whole content, if `budget` holds it. `None` = take a [`sliced`] one instead.
pub(super) fn full(sc: &Scene, g: &Region, vp: [i32; 2], bg: [u8; 4], rp: &mut Replay, budget: &mut usize) -> Option<Layer> {
    let (rect, content_h, lw, lh, bytes) = desire(g, vp)?;
    if bytes > *budget {
        return None;
    }
    let l = paint(sc, g, rect, lw, lh, content_h, bg, rp, 0.0, false)?;
    *budget = budget.saturating_sub(l.bytes());
    Some(l)
}

/// The port's height of content, taken at content top `top`. A viewport raster always fits
/// (a 1920x1080 port is 6.0 MB), so this is the fallback that keeps the frame correct.
pub(super) fn sliced(sc: &Scene, g: &Region, vp: [i32; 2], bg: [u8; 4], rp: &mut Replay, top: f64) -> Option<Layer> {
    let (rect, lw, lh, _) = slice(g, vp)?;
    paint(sc, g, rect, lw, lh, (lh as usize) - 2 * PAD as usize, bg, rp, top, true)
}

/// A layer that covers nothing (a degenerate region, or an allocation the machine could not give).
/// It keeps `Layers.v` index-aligned with the regions; `blit` skips it.
pub(super) fn none(g: &Region, vp: [i32; 2], bg: [u8; 4]) -> Layer {
    Layer { rect: int_rect(g.rect, vp).unwrap_or([0, 0, 0, 0]), content_h: 0, bg, pm: Pixmap::new(1, 1).expect("1x1 layer"), slice_top: Some(0.0) }
}

/// Paint `g` into a `lw`x`lh` pixmap whose row `PAD` is content y = `rect[1] + top`.
#[allow(clippy::too_many_arguments)]
fn paint(sc: &Scene, g: &Region, rect: [i32; 4], lw: u32, lh: u32, content_h: usize, bg: [u8; 4], rp: &mut Replay, top: f64, slice: bool) -> Option<Layer> {
    // A port clip (the item's clip bottom is the viewport bottom) is widened to the content
    // bottom: this is the fix for the blank calendar. Inner clips (weather chip, cell) stay.
    // A slice holds content [top, top + content_h): its port clip must reach THAT bottom (FX99:
    // the port's own bottom clipped every row past the first viewport away).
    let bottom = (rect[1] as f64 + top.round() + content_h as f64) as f32;
    let items: Vec<_> = sc.items.iter()
        .filter(|it| regions::owns(it, g.owner) && !is_fade(it))
        .map(|it| {
            let c = it.clip;
            let clip = if (c[3] - rect[3] as f32).abs() < 1.5 { [c[0], c[1], c[2], bottom] } else { c };
            std::sync::Arc::new(it.with_clip(clip))
        })
        .collect();
    let sub = sc.with_items(items);
    let mut pm = Pixmap::new(lw, lh)?;
    pm.fill(Color::from_rgba8(bg[0], bg[1], bg[2], 255));
    // The proven region paint: target swapped in, integer origin, every item painted.
    let full = std::mem::replace(&mut rp.pm, pm);
    // Pixmap row PAD is content y = rect[1] + top, so the origin moves DOWN by `top` (FX99: it moved
    // up, painting the content ABOVE the port — the blank the owner scrolled into).
    rp.org = (rect[0] - PAD, rect[1] - PAD + top.round() as i32);
    // The layer is TALLER than the page: clips must be rasterized against the layer's extent,
    // not the 1920x1080 viewport, or every row below the fold is clipped away (the blank
    // calendar). Restored below so the frame path keeps the page canvas.
    let page = rp.canvas;
    rp.canvas = [rp.org.0 as f32, rp.org.1 as f32, (rp.org.0 + lw as i32) as f32, (rp.org.1 + lh as i32) as f32];
    rp.paint_items(&sub, None);
    rp.canvas = page;
    rp.org = (0, 0);
    pm = std::mem::replace(&mut rp.pm, full);
    Some(Layer { rect, content_h: content_h as i32, bg, pm, slice_top: slice.then_some(top) })
}

/// True for WebKit `::after` fade items — they never belong inside a scroll layer raster (B12:
/// in WebKit they are pinned to the pane, not to the scrolled content; `Scene::fades` carries
/// them and `paint_fades` paints them after every blit).
fn is_fade(it: &crate::render::scene::Item) -> bool {
    it.owner.as_deref().is_some_and(|o| o.ends_with("::after"))
}
