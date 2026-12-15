//! OT7 (P1) — the base radar's stage PICTURE: the 3×3 mosaic composited ONCE per source frame into
//! a stage-sized bitmap, off the frame loop, so a Play tick is a 1:1 blit (+ the cross-fade) instead
//! of nine 960 px bilinear stretches.
//!
//! # What it replaces (OT4, measured on the device)
//! The base overlay blitted its nine composed 256 px tiles at `tilePx = 960` **on every paint**:
//! 8.29 Mp of bilinear sampling for a 1.78 Mp stage, measured at **313 ms of the device's 481 ms
//! frame** (96 % of the 500 ms cadence). The stage damage was the ONLY damage a tick made, so the
//! whole cost was paid per frame for a picture that changes only when the frame does.
//!
//! # The picture
//! [`upscale`] renders one composed tile into its own `rect`-sized bitmap (the worker half);
//! [`blit`] copies such a tile into the picture at 1:1 (the loop half). The two together are
//! **byte-identical** to the old per-paint blit, and here is why: `paint_img` draws a tile with
//! `Transform::from_row(sx, 0, 0, sy, dx, dy)`, `sx = r[2]/img.width()`, `dx = r[0] - org.0`; drawing
//! the same tile into a `rect`-sized bitmap uses the same `sx`/`sy` at `(0, 0)`, i.e. the same
//! transform translated by the INTEGER `(r[0], r[1])`. A translation by a whole number of pixels maps
//! every destination pixel centre to the same source sample, so the pixels are equal; the 1:1 copy is
//! a premultiplied RGBA `memcpy` of the same bytes (what `paint_img`'s own integer fast path does).
//! Gate: `tests/ot7_radar_stage_pic.rs` paints the frame both ways and compares every byte.
//!
//! # Slots that cannot be seen
//! The 3×3 grid is two `tilePx` wide and tall, so the corner slots hang off the stage: [`visible`]
//! is false for them, they contribute no pixel (the old paint clipped them away too), and the worker
//! skips their requests. That is a request-count win with a byte-identical picture.
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

/// `#radarstage{background:#1b2a35}` (`touch-radar.css:25`) — the stage's own colour, i.e. what
/// shows through where no tile covers it.
pub const STAGE_BG: [u8; 3] = [0x1b, 0x2a, 0x35];

#[path = "radar_blend.rs"]
pub mod blend;

/// The picture's box: the stage rect snapped outward to whole pixels, `((origin_x, origin_y), (w, h))`.
/// The origin is an INTEGER and the box IS the stage, so the overlay's single picture item sits
/// exactly inside its `#radarstage` clip — which is what lets `paint_img` take its integer 1:1 fast
/// path (a masked blit of the same area measured 76 ns/px on the device; the copy is 1.1 ns/px).
pub fn picture_box(stage: [f64; 4]) -> ((f64, f64), (u32, u32)) {
    let x = stage[0].floor();
    let y = stage[1].floor();
    let w = ((stage[0] + stage[2]).ceil() - x).max(1.0) as u32;
    let h = ((stage[1] + stage[3]).ceil() - y).max(1.0) as u32;
    ((x, y), (w, h))
}

/// The part of a tile the stage can show, in SCREEN coordinates, snapped OUTWARD (within the tile)
/// to a whole number of [`step`] destination pixels.
///
/// Two things it buys, both measured on the device: the upscale only renders the ~1.78 Mp the stage
/// shows instead of the plan's 8.29 Mp (the 3×3 grid is two `tilePx` wide by design, so 4.7× of the
/// old resample was thrown away), and a snapped offset keeps the resample's source phase on a whole
/// source pixel (`step / (tilePx/256) = 64`), so the pixels stay the full-tile draw's up to
/// tiny-skia's fixed-point translation.
pub fn visible_tile(rect: [f64; 4], stage: [f64; 4], step: f64) -> Option<[f64; 4]> {
    let step = if step.is_finite() && step >= 1.0 { step } else { 1.0 };
    let (tx0, ty0) = (rect[0], rect[1]);
    let (tx1, ty1) = (rect[0] + rect[2], rect[1] + rect[3]);
    let (x0, y0) = (tx0.max(stage[0]), ty0.max(stage[1]));
    let (x1, y1) = (tx1.min(stage[0] + stage[2]), ty1.min(stage[1] + stage[3]));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let down = |v: f64, o: f64| o + ((v - o) / step).floor().max(0.0) * step;
    let up = |v: f64, o: f64, end: f64| o + ((v - o) / step).ceil().min(((end - o) / step).max(0.0)) * step;
    let sx0 = down(x0, tx0).max(tx0);
    let sy0 = down(y0, ty0).max(ty0);
    let sx1 = up(x1, tx0, tx1).min(tx1).max(sx0);
    let sy1 = up(y1, ty0, ty1).min(ty1).max(sy0);
    if sx1 <= sx0 || sy1 <= sy0 {
        return None;
    }
    Some([sx0, sy0, sx1 - sx0, sy1 - sy0])
}

/// [`visible_tile`]'s step for a plan with `tile_px`-sized slots: a quarter tile, i.e. exactly 64
/// SOURCE pixels (`tile_px / 4 / (tile_px / 256)`).
pub fn tile_step(tile_px: f64) -> f64 {
    (tile_px / 4.0).floor().max(1.0)
}

/// Refill a picture buffer with the stage colour, KEEPING its allocation: the radar reuses the
/// outgoing frame's buffer for the next build (OT7-7), so a Play loop allocates exactly two stage
/// pictures for its whole life.
pub fn refill(mut px: Pixmap) -> Pixmap {
    px.fill(tiny_skia::Color::from_rgba8(STAGE_BG[0], STAGE_BG[1], STAGE_BG[2], 255));
    px
}

/// A stage-sized picture pre-filled with the stage colour: a slot with no tile shows exactly what
/// the old paint left there.
pub fn blank(w: u32, h: u32) -> Option<Pixmap> {
    let mut p = Pixmap::new(w, h)?;
    p.fill(tiny_skia::Color::from_rgba8(STAGE_BG[0], STAGE_BG[1], STAGE_BG[2], 255));
    Some(p)
}

/// The worker half: one composed 256 px tile upscaled into its own `rect`-sized bitmap, with the
/// exact transform `paint_img` uses for it.
pub fn upscale(rect: [f64; 4], img: &Pixmap) -> Option<Pixmap> {
    let w = (rect[2].ceil().max(1.0)) as u32;
    let h = (rect[3].ceil().max(1.0)) as u32;
    if img.width() == 0 || img.height() == 0 {
        return None;
    }
    let mut out = Pixmap::new(w, h)?;
    let (sx, sy) = (rect[2] as f32 / img.width() as f32, rect[3] as f32 / img.height() as f32);
    let pp = PixmapPaint { opacity: 1.0, quality: FilterQuality::Bilinear, ..Default::default() };
    out.draw_pixmap(0, 0, img.as_ref(), &pp, Transform::from_row(sx, 0.0, 0.0, sy, 0.0, 0.0), None);
    Some(out)
}

/// [`upscale`] of the part of a tile that lands at `local` (the tile-local destination offset of
/// [`visible_tile`]) into a `size` buffer — the shipped worker path.
pub fn upscale_part(local: (f64, f64), size: (u32, u32), rect: [f64; 4], img: &Pixmap) -> Option<Pixmap> {
    if img.width() == 0 || img.height() == 0 || size.0 == 0 || size.1 == 0 {
        return None;
    }
    let mut out = Pixmap::new(size.0, size.1)?;
    let (sx, sy) = (rect[2] as f32 / img.width() as f32, rect[3] as f32 / img.height() as f32);
    let pp = PixmapPaint { opacity: 1.0, quality: FilterQuality::Bilinear, ..Default::default() };
    let t = Transform::from_row(sx, 0.0, 0.0, sy, -(local.0 as f32), -(local.1 as f32));
    out.draw_pixmap(0, 0, img.as_ref(), &pp, t, None);
    Some(out)
}

/// The loop half: copy an upscaled tile into the picture at 1:1, clipped to the picture's bounds.
/// False = the call did not fit the contract (a non-integer offset or a size mismatch) and nothing
/// was written; the caller paints the stage colour there instead of guessing.
pub fn blit(dst: &mut Pixmap, origin: (f64, f64), rect: [f64; 4], img: &Pixmap) -> bool {
    let (fx, fy) = (rect[0] - origin.0, rect[1] - origin.1);
    if fx.fract() != 0.0 || fy.fract() != 0.0 {
        return false;
    }
    if rect[2] as u32 != img.width() || rect[3] as u32 != img.height() {
        return false;
    }
    let (dx, dy) = (fx as i64, fy as i64);
    let (dw, dh) = (dst.width() as i64, dst.height() as i64);
    let (sw, sh) = (img.width() as i64, img.height() as i64);
    // The visible intersection of the tile and the picture.
    let x0 = dx.max(0);
    let y0 = dy.max(0);
    let x1 = (dx + sw).min(dw);
    let y1 = (dy + sh).min(dh);
    if x1 <= x0 || y1 <= y0 {
        return true; // wholly outside: nothing to copy, and that is correct
    }
    let cols = (x1 - x0) as usize;
    let stride_d = dw as usize * 4;
    let stride_s = sw as usize * 4;
    let src = img.data();
    let out = dst.data_mut();
    for y in y0..y1 {
        let so = ((y - dy) as usize * stride_s) + (x0 - dx) as usize * 4;
        let at = (y as usize * stride_d) + x0 as usize * 4;
        out[at..at + cols * 4].copy_from_slice(&src[so..so + cols * 4]);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(seed: u8) -> Pixmap {
        let mut p = Pixmap::new(8, 8).expect("tile");
        for (i, px) in p.data_mut().chunks_exact_mut(4).enumerate() {
            px.copy_from_slice(&[seed.wrapping_add(i as u8), (i * 3) as u8, seed, 255]);
        }
        p
    }

    /// The picture IS the stage box, on whole pixels — the item then sits inside its own clip.
    #[test]
    fn the_picture_box_is_the_stage_box() {
        let ((x, y), (w, h)) = picture_box([0.0, 68.5, 1920.0, 929.0]);
        assert_eq!((x, y), (0.0, 68.0), "the origin floors to a whole pixel");
        assert_eq!((w, h), (1920, 930), "and the box covers the whole stage");
        assert_eq!(picture_box([0.0, 69.0, 1920.0, 929.0]), ((0.0, 69.0), (1920, 929)));
    }

    /// The visible part of a slot: only what the stage shows, snapped outward to `step` dest px, so
    /// a tile hanging off the stage costs only its visible strip.
    #[test]
    fn the_visible_part_is_the_stage_strip() {
        // A slot at (-405, -1182) 960 px square: only its bottom-right corner reaches a stage that
        // starts at y = 69. Its visible rows are [-222, 69) — none — and [-222, 738) is the next
        // slot; here the tile's own bottom is -222 so it is NOT visible at all.
        assert_eq!(visible_tile([-405.0, -1182.0, 960.0, 960.0], [0.0, 69.0, 1920.0, 929.0], 240.0), None);
        // A slot at (-405, 738): visible x 0..555, y 738..998; snapped outward to 240s from the
        // tile's own origin: x -240..720 → clipped to the tile 0..555 becomes -240..720 ∩ stage…
        let v = visible_tile([-405.0, 738.0, 960.0, 960.0], [0.0, 69.0, 1920.0, 929.0], 240.0).expect("visible");
        assert_eq!(&v[..2], &[-165.0, 738.0], "snapped OUTWARD from the tile's own origin: {v:?}");
        assert!(v[0] + v[2] >= 555.0 && v[1] + v[3] >= 998.0, "covers the visible part: {v:?}");
        assert!(v[2] <= 960.0 && v[3] <= 960.0, "and never grows past the tile: {v:?}");
        // the offset within the tile is a whole `step`, i.e. 64 source px
        assert_eq!(((v[0] + 405.0) % 240.0, (v[1] - 738.0) % 240.0), (0.0, 0.0));
    }

    /// A strip rendered on its own is the full upscale's crop: the offset is a whole number of
    /// SOURCE pixels, so the resample's phase is the full draw's.
    #[test]
    fn a_strip_is_the_full_upscales_crop() {
        let t = tile(30);
        let rect = [0.0, 0.0, 16.0, 16.0];
        let full = upscale(rect, &t).expect("full");
        let part = upscale_part((4.0, 4.0), (8, 8), rect, &t).expect("part");
        let at = |p: &Pixmap, x: usize, y: usize| p.data()[(y * p.width() as usize + x) * 4];
        let mut worst = 0i32;
        for y in 0..8usize {
            for x in 0..8usize {
                let d = (at(&part, x, y) as i32 - at(&full, x + 4, y + 4) as i32).abs();
                worst = worst.max(d);
            }
        }
        assert!(worst <= 1, "a strip is the full upscale's crop (worst {worst})");
    }

    /// A recycled buffer is the fresh buffer: `refill` restores exactly what `blank` produced, so a
    /// picture composed into it is byte-identical (mutation: skip the refill and it is not).
    #[test]
    fn a_recycled_buffer_is_a_fresh_one() {
        let t = tile(7);
        let rect = [3.0, 5.0, 8.0, 8.0];
        let fresh = blank(24, 20).expect("fresh");
        let mut dirty = blank(24, 20).expect("dirty");
        for (i, px) in dirty.data_mut().chunks_exact_mut(4).enumerate() {
            px.copy_from_slice(&[i as u8, 0x40, 0x80, 255]); // a different picture's leftovers
        }
        let mut a = fresh;
        let mut b = refill(dirty);
        assert!(blit(&mut a, (0.0, 0.0), rect, &t));
        assert!(blit(&mut b, (0.0, 0.0), rect, &t));
        assert_eq!(a.data(), b.data(), "a refilled buffer paints the fresh picture byte for byte");
        // MUTATION: the same comparison without the refill must differ.
        let mut c = Pixmap::new(24, 20).expect("mut");
        for (i, px) in c.data_mut().chunks_exact_mut(4).enumerate() {
            px.copy_from_slice(&[i as u8, 0x40, 0x80, 255]);
        }
        assert!(blit(&mut c, (0.0, 0.0), rect, &t));
        assert_ne!(a.data(), c.data(), "mutation: an un-refilled buffer keeps its leftovers");
    }

    /// A 1:1 blit at an integer offset is a byte copy, and the clip keeps the visible part only.
    #[test]
    fn blit_copies_the_visible_intersection() {
        let t = tile(10);
        let mut pic = blank(20, 20).expect("pic");
        assert!(blit(&mut pic, (0.0, 0.0), [-4.0, 6.0, 8.0, 8.0], &t));
        // inside the picture: x 0..4 (cols 4..8 of the tile), y 6..14
        let at = |p: &Pixmap, x: usize, y: usize| p.data()[(y * p.width() as usize + x) * 4];
        assert_eq!(at(&pic, 0, 6), 14, "the tile's pixel (4, 0) is 10 + 4");
        assert_eq!(at(&pic, 0, 0), STAGE_BG[0], "outside the tile's rows: the stage colour");
        assert!(!blit(&mut pic, (0.0, 0.0), [1.5, 0.0, 8.0, 8.0], &t), "a fractional offset is refused");
        assert!(!blit(&mut pic, (0.0, 0.0), [0.0, 0.0, 9.0, 8.0], &t), "a size mismatch is refused");
    }
}
