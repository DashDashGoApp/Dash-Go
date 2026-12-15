// Text: face pick (CSS stack + fallback), hinted glyph cache, synthetic bold, cached placed runs.
use std::sync::Arc;

use swash::scale::{Render, Source};
use swash::zeno::{Format, Vector};
use tiny_skia::Pixmap;

use super::scene::TextItem;
use super::Replay;

impl Replay {
    /// FX41 (R14): memoised (see `render::pickcache`) — `fontreg::pick` re-parsed and lowercased the
    /// CSS stack and rescanned the registry for EVERY CHARACTER of every run.
    pub(crate) fn pick(&self, stack: &str, weight: u32, ch: char) -> Option<(usize, bool)> {
        self.picks.borrow_mut().resolve(&self.faces, stack, weight, ch)
    }

    /// rasterize (once) and return the cache key of a glyph.
    /// key = (face, 1/64 px, gid, subpx, bold | hint<<1) — the hint bit is fontconfig's device
    /// decision (fc_rules, C-2) and MUST be in the key: a hinted and an unhinted raster of the
    /// same size/gid are different pixels and may never share a cache entry.
    pub(crate) fn glyph(&mut self, fi: usize, px: f32, gid: u16, sub: u8, bold: bool) -> (usize, u32, u16, u8, u8) {
        let hint = super::fc_rules::fontconfig_hinting(self.hint, self.faces[fi].name, px);
        let key = (fi, (px * 64.0) as u32, gid, sub, (bold as u8) | ((hint as u8) << 1));
        // FX27 attribution: a glyph blit from the cache (the cheap path) vs a fresh raster.
        // FX41 (R6): a counter, not a `HashMap<&str>` probe per glyph (this is the hottest probe in
        // the paint: three SipHashes per glyph per frame before).
        let hot = self.gc.touch(&key);
        if hot { self.pc.glyph_hits += 1 } else { self.pc.glyph_misses += 1 }
        if !hot {
            let font = self.faces[fi].font;
            let mut sc = self.scl.builder(font).size(px).hint(hint).build();
            let mut r = Render::new(&[Source::Outline]);
            r.format(Format::Alpha).offset(Vector::new(sub as f32 / 4.0, 0.0));
            if bold && self.embolden_div > 0.0 { r.embolden(px / self.embolden_div); }
            if bold && self.embolden_div < 0.0 {
                // Skia fake bold: stroke width = size * lerp(1/24 @9px → 1/32 @36px); outset = half of it
                let t = ((px - 9.0) / 27.0).clamp(0.0, 1.0);
                let ratio = 1.0 / 24.0 + (1.0 / 32.0 - 1.0 / 24.0) * t;
                r.embolden(px * ratio * (-self.embolden_div));
            }
            let g = match r.render(&mut sc, gid) {
                Some(img) => (img.placement.left, img.placement.top, img.placement.width as i32, img.placement.height as i32, img.data),
                None => (0, 0, 0, 0, vec![]),
            };
            self.gc.insert(key, g);
        }
        key
    }

    /// Rasterize (once) AND composite a glyph — FX41 (R6): ONE glyph-cache probe per glyph per
    /// frame. `glyph()` + `blit_glyph()` hashed the same 24-byte key twice (plus the stats probe
    /// this chunk deleted), on every glyph of every frame.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint_glyph(&mut self, fi: usize, px: f32, gid: u16, sub: u8, bold: bool, x: i32, by: i32, c: [f32; 4], op: f32, clip: [f32; 4]) {
        let hint = super::fc_rules::fontconfig_hinting(self.hint, self.faces[fi].name, px);
        let key = (fi, (px * 64.0) as u32, gid, sub, (bold as u8) | ((hint as u8) << 1));
        let embolden_div = self.embolden_div;
        let Replay { gc, scl, faces, pm, lut, org, pc, .. } = self;
        let (g, hot) = gc.touch_or_build(key, || {
            let font = faces[fi].font;
            let mut sc = scl.builder(font).size(px).hint(hint).build();
            let mut r = Render::new(&[Source::Outline]);
            r.format(Format::Alpha).offset(Vector::new(sub as f32 / 4.0, 0.0));
            if bold && embolden_div > 0.0 { r.embolden(px / embolden_div); }
            if bold && embolden_div < 0.0 {
                // Skia fake bold: stroke width = size * lerp(1/24 @9px → 1/32 @36px); outset = half of it
                let t = ((px - 9.0) / 27.0).clamp(0.0, 1.0);
                let ratio = 1.0 / 24.0 + (1.0 / 32.0 - 1.0 / 24.0) * t;
                r.embolden(px * ratio * (-embolden_div));
            }
            match r.render(&mut sc, gid) {
                Some(img) => (img.placement.left, img.placement.top, img.placement.width as i32, img.placement.height as i32, img.data),
                None => (0, 0, 0, 0, vec![]),
            }
        });
        if hot { pc.glyph_hits += 1 } else { pc.glyph_misses += 1 }
        blit_mask(pm, *org, lut, x + g.0, by - g.1, g.2, g.3, &g.4, c, op, clip);
        gc.trim_after_use();
    }

    /// composite a cached glyph's coverage at (x + left, by - top) in `c` × `op`, clipped
    pub(crate) fn blit_glyph(&mut self, key: (usize, u32, u16, u8, u8), x: i32, by: i32, c: [f32; 4], op: f32, clip: [f32; 4]) {
        let Replay { gc, pm, lut, org, .. } = self;
        // FX41 (R9): an entry the byte budget evicted between raster and blit is a skipped glyph,
        // never a `map[&key]` panic.
        let Some(g) = gc.map.get(&key).map(|e| &e.v) else { return super::fast::log_skip("glyph raster") };
        blit_mask(pm, *org, lut, x + g.0, by - g.1, g.2, g.3, &g.4, c, op, clip);
    }

    pub(crate) fn paint_text(&mut self, hash: u64, t: &TextItem, op: f32, clip: [f32; 4]) {
        let pk = self.placement_key();
        if pk != self.runs_key { self.runs.clear(); self.runs_key = pk; }
        let run = if self.runs.touch(&hash) {
            // FX27: a run cache HIT is the cheap path (replay placed glyphs, no shaping).
            self.pc.run_hits += 1;
            self.runs.map[&hash].v.clone()
        } else {
            self.pc.run_misses += 1;
            let r = Arc::new(self.build_run(t, clip));
            self.runs.insert(hash, r.clone());
            r
        };
        let mut bolds = 0;
        // FX27d: on a BAND-LIMITED pass (only `overpaint::window_paint` sets `band`, and only to the
        // rect it will copy back) a glyph whose covering box misses the band cannot change a pixel
        // that survives, so skip it BEFORE the cache probe and the blit dispatch. The pens are the
        // ones the run carries — the box is `Placed`'s, computed once at build time — so a surviving
        // glyph blits at the identical (x, by, sub) a full paint uses: same bytes, fewer calls.
        let band = self.band;
        for g in &run.glyphs {
            if let Some(b) = band
                && !g.meets(b) { self.glyph_culled += 1; continue; }
            self.paint_glyph(g.fi, t.px, g.gid, g.sub, g.bold, g.x, g.by, t.c, op, run.clip);
            self.glyph_blits += 1;
            self.glyph_blits_band += band.is_some() as u64;
            bolds += g.bold as usize;
        }
        // FX41 (R6): counters, not four `HashMap` probes per text item.
        self.pc.glyphs += run.glyphs.len() as u64;
        self.pc.synthetic_bold += bolds as u64;
        self.pc.missing_glyph += run.missing as u64;
        self.pc.reanchor += run.reanchor as u64;
    }
}

/// `m as f32 / 255.0` for every mask byte: the divisor the per-pixel loop evaluates inline, hoisted
/// into a table so a blit pays one multiply per mask byte instead of a float divide per pixel.
/// (A float divide is a non-pipelined 14-cycle instruction on the A53.)
const D255: [f32; 256] = {
    let mut t = [0f32; 256];
    let mut i = 0;
    while i < 256 { t[i] = i as f32 / 255.0; i += 1; }
    t
};

/// FX46: `v.round() as u8`, exactly, in integer instructions. AArch64 has no `round` instruction
/// before v8.5, so `.round()` compiles to a `roundf` libcall (~30 cycles each, three per glyph
/// pixel). `v * 2.0` is exact (an exponent bump), `as u32` is a saturating truncation, and
/// `(t + 1) >> 1` then rounds half away from zero — the same byte `round() as u8` gives for every
/// f32, including NaN/inf/negative inputs (`tests` pins the whole byte domain).
#[inline(always)]
pub(crate) fn rnd_u8(v: f32) -> u8 {
    let t = (v * 2.0) as u32;
    ((t.saturating_add(1) >> 1).min(255)) as u8
}

/// The clipped geometry of one mask blit: the visible span in mask coordinates (`i0..i1` across,
/// `j0..j1` down) plus the pen and target origin the destination offset is derived from.
#[derive(Clone, Copy)]
pub(crate) struct Geom { pub ox: i32, pub oy: i32, pub tw: i32, pub x: i32, pub y: i32, pub w: i32, pub i0: i32, pub i1: i32, pub j0: i32, pub j1: i32 }

impl Geom {
    /// `(first visible destination byte of row j, its offset into the mask)`
    #[inline]
    pub(crate) fn row(&self, j: i32) -> (usize, usize) {
        let py = self.y + j;
        ((((py - self.oy) * self.tw + self.x + self.i0 - self.ox) * 4) as usize, (j * self.w) as usize)
    }
    /// visible pixels per row
    #[inline]
    pub(crate) fn n(&self) -> usize { (self.i1 - self.i0) as usize }
}

/// Clip to the RUN's clip, intersected with this target's own extent (`org` + `pm`): a full frame is
/// the page, an offscreen content layer (kiosk/layers.rs) is taller than it. `None` when the glyph
/// box misses the clip entirely.
pub(super) fn visible(pm: &Pixmap, org: (i32, i32), x: i32, y: i32, w: i32, h: i32, clip: [f32; 4]) -> Option<Geom> {
    let (ox, oy, tw) = (org.0, org.1, pm.width() as i32);
    let cx0 = (clip[0].floor() as i32).max(ox);
    let cy0 = (clip[1].floor() as i32).max(oy);
    let cx1 = (clip[2].ceil() as i32).min(ox + tw);
    let cy1 = (clip[3].ceil() as i32).min(oy + pm.height() as i32);
    // visible span of the glyph box (same pixels the per-pixel bounds test admitted)
    let (i0, i1) = ((cx0 - x).max(0), (cx1 - x).min(w));
    let (j0, j1) = ((cy0 - y).max(0), (cy1 - y).min(h));
    if i0 >= i1 || j0 >= j1 { return None; }
    Some(Geom { ox, oy, tw, x, y, w, i0, i1, j0, j1 })
}

/// source-over of an alpha mask in a solid colour (gamma LUT on coverage), clipped to `clip` and the target;
/// `org` is the target's screen origin
///
/// FX46: the same arithmetic in the same order as the pre-FX46 body (kept in `text_tests.rs` as
/// `blit_mask_fx45` and pinned byte for byte), shaped so the A53's NEON unit runs it: coverage and
/// its complement come from per-blit tables and the rounding is `rnd_u8`.
/// FX56: on aarch64 the rows go through `glyphneon::rows` (8 pixels a group); everywhere else — and
/// with the A/B lever `glyphneon::set_glyph_neon(false)` — through `rows_scalar`, the FX46 body
/// verbatim, which is also `blit_mask_reference`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn blit_mask(pm: &mut Pixmap, org: (i32, i32), lut: &[u8; 256], x: i32, y: i32, w: i32, h: i32, a: &[u8], c: [f32; 4], op: f32, clip: [f32; 4]) {
    let Some(g) = visible(pm, org, x, y, w, h, clip) else { return };
    let ca = c[3] * op;
    // FX56: the NEON path derives `1 - cov` in a register (`vsubq_f32` is the same f32 subtraction
    // `inft[m]` holds, same rounding), so it builds only the coverage table — 2 KB of table and 256
    // subtractions per glyph that a 10 px box never earns back otherwise.
    // FX100: the tables are a pure function of (`lut`, `ca`), and every glyph of a run shares both
    // — so they are built once per run instead of once per glyph (256 multiplies a glyph).
    COV.with(|m| {
        let mut m = m.borrow_mut();
        let t = m.get(lut, ca);
        #[cfg(target_arch = "aarch64")]
        {
            if glyph_neon() {
                return super::glyphneon::rows(pm.data_mut(), a, c, &t.covt, g);
            }
        }
        rows_scalar(pm.data_mut(), a, c, &t.covt, &t.inft, g);
    })
}

/// FX100: the last coverage tables built, keyed by exactly what [`tables`] reads.
struct CovMemo { ca: u32, lut: [u8; 256], covt: [f32; 256], inft: [f32; 256], live: bool }

impl CovMemo {
    fn get(&mut self, lut: &[u8; 256], ca: f32) -> &CovMemo {
        if !(self.live && self.ca == ca.to_bits() && self.lut == *lut) {
            (self.covt, self.inft) = tables(lut, ca);
            (self.ca, self.lut, self.live) = (ca.to_bits(), *lut, true);
        }
        self
    }
}

thread_local! {
    static COV: std::cell::RefCell<Box<CovMemo>> =
        std::cell::RefCell::new(Box::new(CovMemo { ca: 0, lut: [0; 256], covt: [0.0; 256], inft: [0.0; 256], live: false }));
}

/// The same blit through the scalar body only: the FX46 loop, kept reachable as the byte-for-byte
/// reference the NEON kernel and the equivalence tests are pinned against.
#[cfg_attr(not(test), allow(dead_code))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn blit_mask_reference(pm: &mut Pixmap, org: (i32, i32), lut: &[u8; 256], x: i32, y: i32, w: i32, h: i32, a: &[u8], c: [f32; 4], op: f32, clip: [f32; 4]) {
    let Some(g) = visible(pm, org, x, y, w, h, clip) else { return };
    let (covt, inft) = tables(lut, c[3] * op);
    rows_scalar(pm.data_mut(), a, c, &covt, &inft, g);
}

/// coverage per mask byte: `lut[m] as f32 / 255.0 * ca`, left to right as the loop wrote it. 256
/// multiplies per blit against the ~130 cycles/pixel it removes. (`from_fn` — not a zeroed array then
/// a fill — because the zeroing was 2 KB of memset per glyph.)
#[inline]
pub(super) fn cov_table(lut: &[u8; 256], ca: f32) -> [f32; 256] {
    std::array::from_fn(|m| D255[lut[m] as usize] * ca)
}

/// the coverage table and its complement (`1.0 - cov`, the FX46 body's `inft`)
#[inline]
fn tables(lut: &[u8; 256], ca: f32) -> ([f32; 256], [f32; 256]) {
    let covt = cov_table(lut, ca);
    let inft = covt.map(|cov| 1.0 - cov);
    (covt, inft)
}

/// The FX46 per-pixel body (shipped until FX56): one glyph pixel per iteration.
fn rows_scalar(d: &mut [u8], a: &[u8], c: [f32; 4], covt: &[f32; 256], inft: &[f32; 256], g: Geom) {
    for j in g.j0..g.j1 {
        let (o, mo) = g.row(j);
        let row = &a[mo..mo + g.w as usize];
        let drow = &mut d[o..o + g.n() * 4];
        // FX12-A: the mask's zero pixels (the bulk of every glyph box, coverage 0) leave the target
        // untouched — neither the colour nor the alpha byte is written — exactly as the reference's
        // `continue` does.
        for (px, &m) in drow.chunks_exact_mut(4).zip(row[g.i0 as usize..g.i1 as usize].iter()) {
            let cov = covt[m as usize];
            if cov <= 0.0 { continue; }
            let inv = inft[m as usize];
            let mut out = [0u8; 4];
            for k in 0..3 { out[k] = rnd_u8(c[k] * cov + px[k] as f32 * inv); }
            out[3] = 255;
            px.copy_from_slice(&out);
        }
    }
}

/// FX56 A/B lever, the shape of FX27's `set_glyph_cull`: `set_glyph_neon(false)` — or
/// `DASHGO_FX56_SCALAR=1` in the environment — routes every glyph blit through
/// `blit_mask_reference`, so a device run can blame the kernel without a rebuild. Resolved once
/// (relaxed), default ON. Lives here (not in `glyphneon`) so it exists on every target.
static GLYPH_NEON: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);

#[cfg_attr(not(test), allow(dead_code))]
pub fn set_glyph_neon(on: Option<bool>) {
    use std::sync::atomic::Ordering::Relaxed;
    GLYPH_NEON.store(match on { Some(true) => 1, Some(false) => 0, None => 2 }, Relaxed);
}

/// FX56: the kernel is on unless the lever says otherwise. `#[cfg]`-gated by the caller, so on a
/// non-aarch64 target this is dead code — kept for symmetry, not for the paint path.
#[cfg_attr(not(target_arch = "aarch64"), allow(dead_code))]
fn glyph_neon() -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    match GLYPH_NEON.load(Relaxed) {
        0 => false,
        1 => true,
        _ => {
            let on = !std::env::var("DASHGO_FX56_SCALAR").is_ok_and(|v| !matches!(v.as_str(), "0" | "off" | "false" | ""));
            GLYPH_NEON.store(on as u8, Relaxed);
            on
        }
    }
}

#[cfg(test)]
#[path = "text_tests.rs"]
mod text_tests;

#[cfg(test)]
mod tests {
    use super::Replay;

    /// FX41 (R9): blitting a key the byte budget evicted between raster and blit used to index
    /// `gc.map[&key]` and PANIC mid-frame. It is a skipped glyph now (logged once). The key here was
    /// never inserted, which is exactly the shape a 1-byte budget produces.
    #[test]
    fn blitting_an_uncached_glyph_is_skipped_not_a_panic() {
        let mut r = Replay::new(vec![]);
        let before = r.pm.data().to_vec();
        r.blit_glyph((0, 12 * 64, 36, 0, 0), 10, 20, [1.0, 1.0, 1.0, 1.0], 1.0, [0.0, 0.0, 1920.0, 1080.0]);
        assert_eq!(r.pm.data(), &before[..], "an uncached glyph must not paint anything");
    }
}
