//! T3 visual-gate pixel metrics — the shared MAD core (design doc Q3, plan §T3).
//!
//! This is `tests/oracle.rs::region_mad` (the 64px worst-region scan behind the cross-arch look
//! tolerance, `oracle.rs:79-95`) and `tests/inkparity.rs::measure` (full-frame MAD + the >30/255
//! pixel share + the masked text-only MAD, `inkparity.rs:83-104`) lifted out of those harnesses and
//! generalized to an arbitrary crop rect, so the golden oracle, the T2d paint harness and the T3
//! layout gate all score pixels with one implementation. The arithmetic is deliberately
//! bit-identical to the originals: `u64` integer accumulation over the three RGB channels, one
//! `f64` division at the end, first-max wins on region ties. `tests/visual_metrics.rs` asserts the
//! extracted core equals a verbatim copy of both originals on pseudo-random frames.
//!
//! Everything here works on RGBA8 in tiny-skia's layout (4 bytes per pixel, row-major, stride
//! `w * 4`) plus a [`Crop`], so the same code scores a `Pixmap`, a PNG-loaded frame, or a synthetic
//! image drawn in a test.

use tiny_skia::Pixmap;

/// Plan §T3 gate: mean-abs-diff per crop must stay at or below this (in 255ths).
pub const MAD_GATE: f64 = 6.0;
/// Channel difference above which a pixel is reported as a gross outlier (inkparity's `%px>30`).
pub const OVER_LIMIT: u32 = 30;

/// Rectangle in image coordinates. Metrics clamp it to the image; `w`/`h` stay > 0 when possible.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Crop {
    pub const fn new(x: u32, y: u32, w: u32, h: u32) -> Crop { Crop { x, y, w, h } }

    pub const fn is_empty(&self) -> bool { self.w == 0 || self.h == 0 }

    /// Clamped to a `w`×`h` image; empty when it no longer overlaps.
    pub fn clamp(&self, w: usize, h: usize) -> Crop {
        let (x, y) = ((self.x as usize).min(w), (self.y as usize).min(h));
        let (cw, ch) = ((self.w as usize).min(w - x), (self.h as usize).min(h - y));
        Crop { x: x as u32, y: y as u32, w: cw as u32, h: ch as u32 }
    }

    /// Union of two rects (image coordinates) — used to widen a bbox across a report.
    pub fn union(&self, o: &Crop) -> Crop {
        if self.is_empty() { return *o; }
        if o.is_empty() { return *self; }
        let (x0, y0) = (self.x.min(o.x), self.y.min(o.y));
        let (x1, y1) = ((self.x + self.w).max(o.x + o.w), (self.y + self.h).max(o.y + o.h));
        Crop { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
    }

    pub fn area(&self) -> usize { self.w as usize * self.h as usize }
}

/// RGBA8 view over an existing buffer (tiny-skia `Pixmap::data()` layout).
#[derive(Clone, Copy, Debug)]
pub struct Rgba<'a> {
    pub px: &'a [u8],
    pub w: usize,
    pub h: usize,
}

impl<'a> Rgba<'a> {
    /// Panics when the buffer is not exactly `w * h * 4` — every metric indexes by `w`, so a
    /// mismatched stride would silently compare the wrong pixels.
    pub fn new(px: &'a [u8], w: usize, h: usize) -> Rgba<'a> {
        assert_eq!(px.len(), w * h * 4, "Rgba: expected {} bytes for a {w}x{h} RGBA buffer, got {}", w * h * 4, px.len());
        Rgba { px, w, h }
    }

    pub fn from_pixmap(pm: &'a Pixmap) -> Rgba<'a> {
        Rgba::new(pm.data(), pm.width() as usize, pm.height() as usize)
    }

    #[inline]
    pub fn idx(&self, x: usize, y: usize) -> usize { (y * self.w + x) * 4 }

    /// Rec. 601 luma in integer form (weights 77/150/29, sum 256) → 0..=255. Alpha is ignored:
    /// both frames being scored are painted onto an opaque page background.
    #[inline]
    pub fn luma(&self, x: usize, y: usize) -> i32 {
        let i = self.idx(x, y);
        (77 * self.px[i] as i32 + 150 * self.px[i + 1] as i32 + 29 * self.px[i + 2] as i32) >> 8
    }
}

/// Mean-abs-diff over the RGB channels of a set of pixels, plus the gross-outlier share.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Diff {
    /// mean |A−B| per RGB channel of the scored pixels, in 255ths
    pub mad: f64,
    /// pixels whose max-channel |A−B| exceeds [`OVER_LIMIT`]
    pub over30: usize,
    /// `over30` as a percent of the scored pixels (inkparity's `%px` column)
    pub over30_pct: f64,
    /// pixels actually scored (mask-filtered crop area)
    pub pixels: usize,
}

const NO_PIXELS: Diff = Diff { mad: 0.0, over30: 0, over30_pct: 0.0, pixels: 0 };

/// MAD of `a` vs `b` inside `crop` (`inkparity.rs:86-92` generalized from full-frame to a rect).
pub fn crop_mad(a: Rgba, b: Rgba, crop: Crop) -> Diff {
    crop_mad_masked(a, b, crop, &[])
}

/// [`crop_mad`] restricted to the pixels where `mask` is true. An empty mask scores every pixel.
/// The mask is indexed in image coordinates (`y * a.w + x`), as built by `inkparity.rs:140-152`.
pub fn crop_mad_masked(a: Rgba, b: Rgba, crop: Crop, mask: &[bool]) -> Diff {
    assert_eq!((a.w, a.h), (b.w, b.h), "crop_mad: size mismatch {}x{} vs {}x{}", a.w, a.h, b.w, b.h);
    if !mask.is_empty() {
        assert_eq!(mask.len(), a.w * a.h, "crop_mad: mask has {} entries for a {}x{} image", mask.len(), a.w, a.h);
    }
    let c = crop.clamp(a.w, a.h);
    if c.is_empty() { return NO_PIXELS; }
    let (mut sum, mut over, mut n, mut seen) = (0u64, 0usize, 0usize, 0usize);
    for y in (c.y as usize)..(c.y as usize + c.h as usize) {
        for x in (c.x as usize)..(c.x as usize + c.w as usize) {
            if !mask.is_empty() && !mask[y * a.w + x] { continue; }
            let i = a.idx(x, y);
            let d0 = (a.px[i] as i32 - b.px[i] as i32).unsigned_abs();
            let d1 = (a.px[i + 1] as i32 - b.px[i + 1] as i32).unsigned_abs();
            let d2 = (a.px[i + 2] as i32 - b.px[i + 2] as i32).unsigned_abs();
            sum += (d0 + d1 + d2) as u64;
            n += 3;
            seen += 1;
            if d0.max(d1).max(d2) > OVER_LIMIT { over += 1; }
        }
    }
    if n == 0 { return NO_PIXELS; }
    Diff { mad: sum as f64 / n as f64, over30: over, over30_pct: 100.0 * over as f64 / seen as f64, pixels: seen }
}

/// Worst axis-aligned `region`×`region` tile of the whole image: `(MAD, (x, y))` of the tile.
///
/// Verbatim behaviour of `oracle.rs:79-95` (tiles start at multiples of `region`, the last tile in
/// each row/column is clipped to the image, ties keep the first tile found) so the golden oracle's
/// reported numbers cannot move when it switches to this call.
pub fn worst_region_mad(a: Rgba, b: Rgba, region: usize) -> (f64, (u32, u32)) {
    assert_eq!((a.w, a.h), (b.w, b.h), "worst_region_mad: size mismatch");
    let (w, h) = (a.w, a.h);
    assert!(region > 0, "worst_region_mad: region must be > 0");
    let mut worst = (0.0f64, (0u32, 0u32));
    for ry in (0..h).step_by(region) {
        for rx in (0..w).step_by(region) {
            let (mut sum, mut n) = (0u64, 0u64);
            for y in ry..(ry + region).min(h) {
                for x in rx..(rx + region).min(w) {
                    let i = a.idx(x, y);
                    for ch in 0..3 {
                        sum += (a.px[i + ch] as i32 - b.px[i + ch] as i32).unsigned_abs() as u64;
                        n += 1;
                    }
                }
            }
            let m = sum as f64 / n as f64;
            if m > worst.0 { worst = (m, (rx as u32, ry as u32)); }
        }
    }
    worst
}

/// Per-region MAD for every tile, for gate reports that want the whole grid, not just the worst.
pub fn region_mads(a: Rgba, b: Rgba, region: usize) -> Vec<(u32, u32, f64)> {
    assert_eq!((a.w, a.h), (b.w, b.h), "region_mads: size mismatch");
    assert!(region > 0, "region_mads: region must be > 0");
    let mut out = vec![];
    for ry in (0..a.h).step_by(region) {
        for rx in (0..a.w).step_by(region) {
            let c = Crop::new(rx as u32, ry as u32, region as u32, region as u32).clamp(a.w, a.h);
            out.push((rx as u32, ry as u32, crop_mad(a, b, c).mad));
        }
    }
    out
}
