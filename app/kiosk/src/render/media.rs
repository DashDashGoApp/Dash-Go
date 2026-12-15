// Images (decoded at scene load), form values and inline SVG (resvg, rasterized once per svg + size).
use tiny_skia::*;

use super::scene::{ImgItem, ImgSrc, SvgItem};
use super::Replay;

impl Replay {
    /// The clip mask a bitmap/SVG blit needs, or `None` when the blit's own rect lies INSIDE
    /// `clip` — then nothing is cut, no mask is built, and the blit is byte-identical to the
    /// unclipped one. WebKit clips every descendant of an `overflow:hidden` box, and the item clip
    /// IS that box: an `<img>`/`<svg>` is no exception (`popups-alerts-maps.css:11-19` — `#pop` is
    /// the modal scroll root, so its whole body is clipped at the port). Before FX8f the blits
    /// ignored the clip, so a scrolled popup's hourly icons painted outside the panel.
    /// FX41 (R9): `None` = the mask cannot be allocated, so the caller SKIPS the blit (unclipped it
    /// would bleed outside the `overflow:hidden` box); `Some(None)` = no mask needed;
    /// `Some(Some(m))` = the clipping mask.
    fn blit_clip(&mut self, r: [f32; 4], clip: [f32; 4]) -> Option<Option<Mask>> {
        let inside = r[0] >= clip[0] && r[1] >= clip[1]
            && r[0] + r[2] <= clip[2] && r[1] + r[3] <= clip[3];
        if inside { return Some(None); }
        match self.clip_mask(clip) {
            super::cache::ClipKey::Refused => None,
            super::cache::ClipKey::None => Some(None),
            super::cache::ClipKey::Key(k) => self.local_clip_mask(k).map(Some),
        }
    }

    pub(crate) fn paint_img(&mut self, it: &ImgItem, op: f32, clip: [f32; 4]) {
        let r = it.r;
        let img = match &it.img {
            ImgSrc::Ok(p) => &**p,
            ImgSrc::NoData => { self.pc.img_nodata += 1; return; }
            ImgSrc::DecodeErr => { self.pc.img_decode_err += 1; return; }
        };
        let (sx, sy) = (r[2] / img.width() as f32, r[3] / img.height() as f32);
        let (dx, dy) = (r[0] - self.org.0 as f32, r[1] - self.org.1 as f32);
        let Some(ck) = self.blit_clip(r, clip) else { return super::fast::log_skip("clip mask") };
        // FX41 (R16): an unscaled, integer-translate, full-opacity, unclipped blit is a plain pixel
        // copy — `fast::blit_layer` (exactly `draw_pixmap` at Nearest, see its doc) instead of
        // tiny-skia's per-16-pixel pattern stage dispatch.
        let fast = self.exact_fast && op == 1.0 && ck.is_none() && sx == 1.0 && sy == 1.0 && is_int(dx) && is_int(dy);
        if fast {
            let Replay { pm, over_lut, pc, .. } = self;
            pc.blits_fast += 1;
            super::fast::blit_layer(pm, over_lut, true, dx as i32, dy as i32, img);
        } else if sx < 0.5 || sy < 0.5 {
            // FX48 (R8): a bitmap drawn at LESS than half size takes a box prefilter first. A
            // 4-tap bilinear reads only the two source pixels nearest each output centre, so at
            // 0.4x it drops 60 % of the source and a photo reads as aliased speckle; WebKit (Skia's
            // mip chain + a high-quality resample) averages the footprint instead. `box_mip`
            // area-averages each `mx x my` source block into one mip pixel and the blit then
            // bilinearly samples the mip at scale `s*mx >= 0.5`, where 4 taps cover the whole
            // footprint. Probes D1/D2 in tests/fx48_visual.rs are the WebKit-scored proof.
            match box_mip(img, mip_factor(sx), mip_factor(sy)) {
                Some(m) => {
                    let t = Transform::from_row(r[2] / m.width() as f32, 0.0, 0.0, r[3] / m.height() as f32, dx, dy);
                    let pp = PixmapPaint { opacity: op, quality: FilterQuality::Bilinear, ..Default::default() };
                    self.pm.draw_pixmap(0, 0, m.as_ref(), &pp, t, ck.as_ref());
                }
                // the mip could not be allocated: the plain bilinear blit is the old behaviour, and
                // a soft-but-aliased photo beats a hole in the frame
                None => {
                    let pp = PixmapPaint { opacity: op, quality: FilterQuality::Bilinear, ..Default::default() };
                    let t = Transform::from_row(sx, 0.0, 0.0, sy, dx, dy);
                    self.pm.draw_pixmap(0, 0, img.as_ref(), &pp, t, ck.as_ref());
                }
            }
        } else {
            let pp = PixmapPaint { opacity: op, quality: FilterQuality::Bilinear, ..Default::default() };
            let t = Transform::from_row(sx, 0.0, 0.0, sy, dx, dy);
            self.pm.draw_pixmap(0, 0, img.as_ref(), &pp, t, ck.as_ref());
        }
        if it.from_ref { self.pc.canvas_from_ref += 1 } else { self.pc.img += 1 }
    }
    // FX101: `paint_value` moved to `vrun.rs` (its placement is cached there).
}

/// An exact integer (and small enough to cast): the blit can skip bilinear sampling entirely.
fn is_int(v: f32) -> bool { v.is_finite() && v.fract() == 0.0 && v.abs() < 8_388_608.0 }

/// FX48 (R8): how many source pixels per mip pixel on one axis. A downscale below 0.5 takes the
/// smallest factor that lifts the REMAINING scale back to >= 0.5 (`m = ceil(0.5/s)`), because from
/// there a 4-tap bilinear covers a whole source pixel and adds no aliasing of its own; a 1:1 or
/// upscaled axis is left alone (`m = 1`), so an image scaled unevenly (`evmap`: 1.44x across,
/// 0.56x down) only pays the prefilter on the axis that needs it. Clamped to 32: past that the mip
/// is a few pixels and the extra factors change nothing visible.
fn mip_factor(s: f32) -> u32 {
    if !(s.is_finite() && s > 0.0) || s >= 0.5 { return 1; }
    ((0.5 / s).ceil() as u32).clamp(2, 32)
}

/// FX48 (R8): the area-averaged mip of `img` at `mx` x `my` source pixels per mip pixel — the
/// prefilter a high-quality downscale needs. tiny-skia's `Pixmap` is premultiplied RGBA, so a plain
/// channel mean over the block IS the correct area average (it is what a coverage-weighted box
/// filter computes). The source is CROPPED to a whole number of blocks first (`w2 = w - w % mx`),
/// so every mip pixel covers exactly `mx` x `my` source pixels and the caller's scale
/// `r[2] / mip.width()` maps the mip back onto the same destination rect to within the sub-pixel
/// remainder the crop dropped. `None` only when the mip pixmap cannot be allocated — the caller
/// then falls back to the plain bilinear blit.
///
/// Rebuilt per blit rather than cached: the mip is one pass of `mx*my` adds per source pixel it
/// keeps (<= 5 px at the sizes this kiosk draws) and it exists to replace a blit that reads the
/// same pixels anyway — on the device the prefilter is a fraction of the bilinear blit it feeds,
/// and an unbudgeted cache would be the only Replay raster store without a byte ceiling (T1).
fn box_mip(img: &Pixmap, mx: u32, my: u32) -> Option<Pixmap> {
    let (w, h) = (img.width(), img.height());
    let (w2, h2) = (w - w % mx, h - h % my);
    let (mw, mh) = (w2 / mx, h2 / my);
    if mw == 0 || mh == 0 { return None; }
    let mut out = Pixmap::new(mw, mh)?;
    let (src, dst) = (img.data(), out.data_mut());
    let n = mx * my;
    for y in 0..mh as usize {
        for x in 0..mw as usize {
            let (mut r, mut g, mut b, mut a) = (0u32, 0u32, 0u32, 0u32);
            for sy in 0..my as usize {
                let row = (y * my as usize + sy) * w as usize;
                for sx in 0..mx as usize {
                    let i = (row + x * mx as usize + sx) * 4;
                    r += src[i] as u32; g += src[i + 1] as u32; b += src[i + 2] as u32; a += src[i + 3] as u32;
                }
            }
            let o = (y * mw as usize + x) * 4;
            // rounded mean: +n/2 before the divide, so a flat block reproduces its own colour
            dst[o] = ((r + n / 2) / n) as u8; dst[o + 1] = ((g + n / 2) / n) as u8;
            dst[o + 2] = ((b + n / 2) / n) as u8; dst[o + 3] = ((a + n / 2) / n) as u8;
        }
    }
    Some(out)
}

/// FX41 (R3): the process's one `usvg::Options` (see `paint_svg`).
fn svg_options() -> &'static resvg::usvg::Options<'static> {
    static OPT: std::sync::OnceLock<resvg::usvg::Options<'static>> = std::sync::OnceLock::new();
    OPT.get_or_init(resvg::usvg::Options::default)
}

#[cfg(test)]
mod tests {
    /// FX41 (R3): the SVG parser options are ONE process-wide value — a per-miss
    /// `usvg::Options::default()` was an `Arc<fontdb::Database>` + String + Vec allocation on the
    /// first paint of every icon, and its identity is what makes that allocation disappear.
    /// FX41 (R9): a raster the allocator refuses (a 600 M px wide box: tiny-skia's row-byte check
    /// fails before any allocation is attempted) SKIPS the icon — the base `Pixmap::new(..).unwrap()`
    /// panicked here, mid-frame, on a painter that must never die.
    #[test]
    fn an_unallocatable_svg_raster_skips_the_icon() {
        let sc = super::super::Scene::from_json(&serde_json::json!({
            "bodyBg": "rgb(10,10,13)",
            "items": [{ "k": "s", "r": [10.0, 10.0, 600_000_000.0, 20.0],
                        "svg": "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\"><rect width=\"20\" height=\"20\"/></svg>" }]
        }));
        let mut r = super::Replay::new(vec![]);
        r.paint(&sc);
        assert_eq!(r.counts().svg_err, 1, "the refused raster is counted as a skipped icon");
        let bg = sc.bg_bytes();
        assert!(r.pm.data().chunks_exact(4).all(|p| p == bg), "the refused icon painted nothing: the frame is the page background");
    }

    /// FX48 (R8): the prefilter rung. Below half size the mip factor lifts the remaining scale
    /// back to >= 0.5 (one source pixel per output pixel, so a 4-tap bilinear adds nothing);
    /// at 0.5 and above there is no mip at all, and an upscaled axis is never touched.
    #[test]
    fn mip_factor_is_the_rung_that_gets_the_scale_back_to_a_half() {
        assert_eq!((1, 1, 2), (super::mip_factor(1.0), super::mip_factor(0.5), super::mip_factor(0.34)));
        assert_eq!((2, 2, 5), (super::mip_factor(0.4), super::mip_factor(0.25), super::mip_factor(0.1)));
        assert_eq!(32, super::mip_factor(0.001), "the factor is clamped");
        assert_eq!((1, 1, 1), (super::mip_factor(0.0), super::mip_factor(-1.0), super::mip_factor(f32::NAN)));
    }

    /// FX48 (R8): the mip is an AREA mean over whole blocks, cropped to a whole number of blocks
    /// (5x3 at 2x2 -> 2x1, the dropped column/row being the sub-pixel remainder the caller's
    /// scale absorbs), and a flat block reproduces its own colour exactly.
    #[test]
    fn box_mip_averages_whole_blocks() {
        let mut src = tiny_skia::Pixmap::new(5, 3).expect("src");
        {
            let d = src.data_mut();
            for y in 0..3usize {
                for x in 0..5usize {
                    let i = (y * 5 + x) * 4;
                    let v = (x * 10) as u8;
                    d[i] = v; d[i + 1] = v; d[i + 2] = v; d[i + 3] = 255;
                }
            }
        }
        let m = super::box_mip(&src, 2, 2).expect("mip");
        assert_eq!((m.width(), m.height()), (2, 1), "5x3 cropped to whole 2x2 blocks");
        assert_eq!(&m.data()[..4], &[5, 5, 5, 255], "block x=0..1 averages to 5");
        assert_eq!(&m.data()[4..8], &[25, 25, 25, 255], "block x=2..3 averages to 25");
    }

    #[test]
    fn svg_options_is_a_process_constant() {
        assert!(std::ptr::eq(super::svg_options(), super::svg_options()), "svg options were rebuilt");
    }
}

/// Split a value item's `ta` into the alignment keyword and an optional cap-top reference
/// `[y, h, px]` (`"right|cap:y,h,px"`, see `paint_value`). A malformed reference is ignored.
pub(crate) fn split_ta(ta: Option<&str>) -> (Option<&str>, Option<[f32; 3]>) {
    let Some(s) = ta else { return (None, None) };
    let (a, rest) = s.split_once('|').unwrap_or((s, ""));
    let v: Vec<f32> = rest.strip_prefix("cap:").unwrap_or("").split(',').filter_map(|x| x.trim().parse().ok()).collect();
    let a = if a.is_empty() { None } else { Some(a) };
    (a, if v.len() == 3 { Some([v[0], v[1], v[2]]) } else { None })
}

impl Replay {
    pub(crate) fn paint_svg(&mut self, it: &SvgItem, op: f32, clip: [f32; 4]) {
        let r = it.r;
        let key = (it.svg_hash, r[2].to_bits(), r[3].to_bits());
        if !self.svgs.touch(&key) {
            // the layer depends only on the markup and the box size; the position is a translate on the blit
            // FX41 (R3): ONE `usvg::Options` for the process — building it per miss allocated an
            // `Arc<fontdb::Database>` (a lazily scanned full system font set) plus a family String and
            // a languages Vec (usvg-0.50.0/src/parser/options.rs:110-131) on the first paint of every
            // icon. FX41 (R9): a raster the frame cannot allocate is a skipped icon (logged once),
            // never an `unwrap()` panic mid-frame.
            let lay = resvg::usvg::Tree::from_str(&it.svg, svg_options()).ok().and_then(|tree| {
                let (w, h) = (r[2].ceil().max(1.0) as u32, r[3].ceil().max(1.0) as u32);
                let mut lay = match Pixmap::new(w, h) {
                    Some(p) => p,
                    None => { super::fast::log_skip("svg raster"); return None; }
                };
                let ts = tree.size();
                let t = Transform::from_scale(r[2] / ts.width(), r[3] / ts.height());
                resvg::render(&tree, t, &mut lay.as_mut());
                Some(lay)
            });
            self.svgs.insert(key, lay); // byte-budgeted LRU (cache.rs): eviction costs, never pixels
        }
        // The blit is clipped like every other box: `None` when the icon sits wholly inside its
        // clip (the common case — zero cost, byte-identical), a target-local mask when it does not.
        let Some(ck) = self.blit_clip(r, clip) else { return super::fast::log_skip("clip mask") };
        let Replay { svgs, pm, org, pc, over_lut, exact_fast, .. } = self;
        // FX41 (R9): a budget of one byte may evict this raster between insert and blit — the icon
        // is skipped (counted), never a panic.
        match svgs.map.get(&key).map(|e| &e.v) {
            Some(Some(lay)) => {
                let (dx, dy) = (r[0] - org.0 as f32, r[1] - org.1 as f32);
                // FX41 (R16): the raster is already box-sized and the blit is only ever a translate,
                // so with an INTEGER origin, full opacity and no clip mask tiny-skia's pattern
                // pipeline is a plain pixel copy (`is_translate` forces Nearest,
                // tiny-skia-0.12.0/src/shaders/pattern.rs:112). Take the exact integer path instead
                // of the per-16-pixel stage dispatch — byte-identical, proven in fast_tests.
                if *exact_fast && op == 1.0 && ck.is_none() && is_int(dx) && is_int(dy) {
                    pc.blits_fast += 1;
                    super::fast::blit_layer(pm, over_lut, true, dx as i32, dy as i32, lay);
                } else {
                    // sub-pixel origin via a translate on the blit
                    let pp = PixmapPaint { opacity: op, quality: FilterQuality::Bilinear, ..Default::default() };
                    pm.draw_pixmap(0, 0, lay.as_ref(), &pp, Transform::from_translate(dx, dy), ck.as_ref());
                }
                pc.svg += 1;
            }
            _ => { pc.svg_err += 1; }
        }
    }
}
