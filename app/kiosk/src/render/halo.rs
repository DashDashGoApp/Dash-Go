//! FX100 — the blurred outer-shadow LAYER's ink is a RING, and only the ring is blitted.
//!
//! `boxes.rs::blur_shadow` blurs the shape into a layer and then CLEARS the box's own rounded area
//! (`lay.fill_path(rrect(box), Clear)`), so every pixel inside the panel/card is transparent: a
//! Control panel's 1480x920 box sits inside a 1651x1091 layer, and 76 % of that layer can never
//! change a destination pixel. The whole-layer blit nevertheless walked all of it — 7.2 MB per paint,
//! +22.5 ms on the dev device's warm Control open, +3.7 ms on a scroll step whose window lies wholly
//! INSIDE the panel (all-transparent rows scanned to discover they are transparent), and the reason
//! the step's damage rect "intersects" the halo at all.
//!
//! [`ink_spans`] names the four layer-local rects that can hold ink, from the geometry the blit
//! already has: the band above the box, the band below it (both full layer width) and the two margins
//! left and right of it, each widened by the largest corner radius (+1 px, so a corner arc's last
//! partially-covered pixel and the AA-residual ink just inside a cleared edge are inside the span).
//! Everything else is transparent BY CONSTRUCTION, and `ink_covers` proves it on layers built by the
//! shipped blur, over every shadow geometry the app uses.
//!
//! The blit arithmetic is untouched: each span goes through the same `fast::blit_layer_sub` body the
//! whole-layer blit uses, so a span and the whole layer write the same bytes at the same pixels
//! (`tests/halo_ink.rs` compares frames; `DASHGO_HALO_FULL=1` / [`set_spans`]`(None|Some(false))`
//! restores the whole-layer arm as the oracle).
use tiny_skia::Pixmap;

use super::Replay;

/// Is the ink-span blit on? **Default ON.** `DASHGO_HALO_FULL=1` (any value but `0`/`off`/`false`/
/// empty) blits the whole cached layer instead — the oracle the pixel gate compares against.
pub fn spans_on() -> bool {
    match SPANS.load(std::sync::atomic::Ordering::Relaxed) {
        1 => true,
        0 => false,
        _ => *SPANS_ENV.get_or_init(|| {
            !std::env::var("DASHGO_HALO_FULL").is_ok_and(|v| !matches!(v.as_str(), "0" | "off" | "false" | ""))
        }),
    }
}

/// Gate seam: `Some(true|false)` pins the lever for the rest of the process, `None` restores the
/// env/default decision — one binary runs both arms of the equivalence gate.
pub fn set_spans(on: Option<bool>) {
    SPANS.store(match on { Some(true) => 1, Some(false) => 0, None => -1 }, std::sync::atomic::Ordering::Relaxed);
}

static SPANS: std::sync::atomic::AtomicI8 = std::sync::atomic::AtomicI8::new(-1);
static SPANS_ENV: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// The four layer-local rects a blurred box-shadow LAYER can hold ink in.
///
/// `(x0, y0, x1, y1)` is the box the layer's interior was CLEARED with (snapped integers, as
/// `blur_shadow` uses), `rad` its corner radii, `(lx0, ly0)` the layer's frame position and
/// `(lw, lh)` its size. Rows above/below the box are spanned full width; the rows the box covers are
/// spanned only outside `x0 + rad` / `x1 - rad`.
#[allow(clippy::too_many_arguments)]
pub fn ink_spans(x0: f32, y0: f32, x1: f32, y1: f32, rad: [f32; 4], lx0: f32, ly0: f32, lw: u32, lh: u32) -> [[i32; 4]; 4] {
    let (lw, lh) = (lw as i32, lh as i32);
    // the box's own edges in layer-local coordinates (x0/y0 are integers after snapping; lx0/ly0 are
    // floored, so the difference is exact for the shipped geometries and rounded otherwise)
    let bx0 = (x0 - lx0).round() as i32;
    let by0 = (y0 - ly0).round() as i32;
    let bx1 = (x1 - lx0).round() as i32;
    let by1 = (y1 - ly0).round() as i32;
    // the corner arc can leave ink up to `rad` inside the box along each edge, and the Clear that
    // drops the interior is anti-aliased, so one partially-cleared pixel just inside the edge keeps
    // ink: widen by ceil(max EFFECTIVE rad) + 1. `rrect` clamps each radius to half the short side
    // (`rad: 999` is a pill), and the spans must use that clamped value: the raw 999 would push both
    // margins past each other, the two strips would overlap and the middle rows would be composited
    // TWICE (found on the day fixture's `rad:999` card, +220 px).
    let lim = (x1 - x0).min(y1 - y0) / 2.0;
    let mut mm = 0.0f32;
    for v in rad { mm = mm.max(v.min(lim).max(0.0)); }
    let m = mm.ceil() as i32 + 1;
    let top = by0.clamp(0, lh);
    let bot = by1.clamp(0, lh);
    let l = (bx0 + m).clamp(0, lw);
    let r = (bx1 - m).clamp(0, lw);
    // disjoint by construction: the margins must not cross (a box narrower than 2m gets one band)
    let (l, r) = if r > l { (l, r) } else { (lw, lw) };
    [
        [0, 0, lw, top],
        [0, bot, lw, lh],
        [0, top, l, bot.max(top)],
        [r, top, lw, bot.max(top)],
    ]
}

/// Blit a cached shadow layer's ink at `(sx, sy)` (frame coordinates of the layer's top-left corner).
///
/// With the lever off this is exactly the old whole-layer `draw_layer` call; with it on, the ink
/// spans are blitted one at a time — a span that misses the paint window costs one rect compare, so a
/// repaint whose window sits inside the panel (a Control scroll step's port) skips the halo entirely.
pub(crate) fn blit_ink(r: &mut Replay, sx: i32, sy: i32, lay: &Pixmap, spans: &[[i32; 4]; 4]) {
    // the reference arm (`exact_fast == false`) has no sub-rect blit — ONE whole-layer draw, exactly
    // what it did before: four windowed `draw_pixmap`s would composite the ink four times
    if !spans_on() || !r.exact_fast {
        r.draw_layer(sx, sy, lay);
        return;
    }
    for s in spans {
        if s[2] <= s[0] || s[3] <= s[1] { continue; }
        // the sub-rect is layer-local, so it already carries the offset: pass the LAYER's origin
        r.draw_layer_sub(sx, sy, lay, *s);
    }
}

#[cfg(test)]
#[path = "halo_tests.rs"]
mod halo_tests;
