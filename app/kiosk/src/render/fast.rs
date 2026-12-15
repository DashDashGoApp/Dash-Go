// Exact fast compositing (plan T1 perf): byte-identical to tiny-skia 0.12's raster pipelines for the paints the
// kiosk uses most, without the per-16-pixel stage dispatch that costs ~40 ns/px on the Pi Zero 2 W.
//  * anti-aliased path fills with a solid colour or an evenly spaced 2-stop vertical gradient (lowp pipeline):
//    coverage comes from tiny-skia's own AA scan converter (`Mask::fill_path`, bounds-sized), the source colour
//    from the same uniform/gradient stages, and the blend is the lowp u16 math (`div255`, `lerp`) verbatim;
//  * `draw_pixmap` of a premultiplied layer at an integer offset, opacity 1, nearest (highp pipeline): f32
//    source-over with tiny-skia's 1/255 load, clamp and ties-even store.
// Anything else falls back to tiny-skia. `Replay::exact_fast = false` forces the fallback (A/B + tests).
use tiny_skia::*;

use super::util::{black_over_lut, int_rect, run_len, st, K};
use super::Replay;

/// FX46: the span kernels moved to their own file (this one is at the 400-line cap) — `span.rs` holds
/// the scalar body, the NEON body and the equivalence tests. `#[path]` keeps the hook to one line and
/// `render/mod.rs` (another lane's file, also at its cap) untouched.
#[path = "span.rs"]
mod span;
use span::{fill_span, over_span};

/// tiny-skia's SCALAR_NEARLY_ZERO (empty paths and h/v lines are not filled)
const NEARLY_ZERO: f32 = 1.0 / 4096.0;

/// FX28: one session-log line the first time a frame degrades for want of memory — the loop keeps
/// its last pixels instead of dying (same stdout channel as `SCENE`/`MSG`/`STATS`).
pub(crate) fn log_skip(what: &str) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ONCE: AtomicBool = AtomicBool::new(false);
    if ONCE.swap(true, Ordering::Relaxed) { return; }
    println!("PAINT skip {what} — allocation refused; the frame keeps its last pixels");
    let _ = std::io::Write::flush(&mut std::io::stdout());
}

#[inline(always)]
fn div255(v: u32) -> u32 { (v + 255) >> 8 }

/// tiny-skia's coverage → lowp scale: `from_float(alpha as f32 * (1/255))`
#[inline(always)]
fn cov(c: u32) -> u32 { ((c as f32 * (1.0 / 255.0)) * 255.0 + 0.5) as u32 }

/// lowp uniform colour: premultiplied channel * 255 + 0.5, truncated
fn lowp_rgba(c: PremultipliedColor) -> [u32; 4] {
    [(c.red() * 255.0 + 0.5) as u32, (c.green() * 255.0 + 0.5) as u32, (c.blue() * 255.0 + 0.5) as u32, (c.alpha() * 255.0 + 0.5) as u32]
}

impl Replay {
    /// `self.pm.fill_path(p, paint, rule, self.tf(), clip mask)`, composited exactly but fast where possible.
    /// `two_stop`: a linear-gradient shader built from exactly two stops along the VERTICAL axis
    /// (`Axis::Down`), where `t` depends on `y` alone — the fast path below samples one source
    /// colour per target ROW, so a horizontal ramp must never set it (FX26o).
    pub(crate) fn fill_exact(&mut self, p: &Path, paint: &Paint, rule: FillRule, ck: Option<[i32; 4]>, two_stop: bool) {
        self.fill_win(p, paint, rule, ck, two_stop, None)
    }

    /// FX101: can this paint take the fast fill path at all (the reference arm, an HQ paint, a shader
    /// the fast path does not implement and `two_stop == false` cannot)? `round.rs` checks it before
    /// it splits a rounded box into windowed corner fills — a corner that fell back to tiny-skia
    /// would paint the whole path once per corner.
    pub(crate) fn fast_fill_ok(&self, paint: &Paint, two_stop: bool) -> bool {
        self.exact_fast && paint.anti_alias && paint.blend_mode == BlendMode::SourceOver && !paint.force_hq_pipeline
            && match &paint.shader { Shader::SolidColor(_) => true, Shader::LinearGradient(_) => two_stop, _ => false }
    }

    /// [`fill_exact`](Self::fill_exact) limited to the canvas rect `win`: the PATH is the whole one
    /// (so coverage near `win`'s edge is the whole path's), but only pixels inside `win` are blended
    /// and the AA coverage mask covers `win` (+ `COV_PAD`), not the path's box. `None` = the target.
    pub(crate) fn fill_win(&mut self, p: &Path, paint: &Paint, rule: FillRule, ck: Option<[i32; 4]>, two_stop: bool, win: Option<[i32; 4]>) {
        let eligible = self.fast_fill_ok(paint, two_stop);
        if !eligible || !self.try_fast_fill(p, paint, rule, ck, win) {
            // the reference path has no window: a windowed call here would paint the whole path once
            // per window (round.rs rules this out with `fast_fill_ok`; say so once if it ever happens)
            if win.is_some() { return log_skip("rrect window"); }
            // tiny-skia wants the mask aligned to the target's origin; the cache stores canvas-aligned
            // entries sized to their clip, so the reference path blits one into a target-local mask
            let lm = ck.and_then(|k| self.local_clip_mask(k));
            // FX28: a clipped paint whose mask cannot be allocated is SKIPPED, not painted unclipped
            // (that would bleed outside the `overflow:hidden` box) and never unwrapped.
            if ck.is_some() && lm.is_none() { return log_skip("clip mask"); }
            let t = self.tf();
            self.pm.fill_path(p, paint, rule, t, lm.as_ref());
        }
    }

    /// A target-size, target-local copy of the cached clip mask for `k` (reference fallback path).
    /// FX28: `None` when the mask cannot be allocated (a page-sized mask is ~2 MB on the device, and
    /// this is the OOM case the loop must survive) or when `k` is not in the cache — the caller
    /// then skips the paint. `Mask::new` refused is a real possibility, never an `unwrap()`.
    pub(crate) fn local_clip_mask(&mut self, k: [i32; 4]) -> Option<Mask> {
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
        let mut m = Mask::new(pw as u32, ph as u32)?;
        let e = &self.masks.map.get(&k)?.v;
        let (ox, oy) = (self.org.0, self.org.1);
        // the coverage region in target-local coords
        let (rx0, ry0, rx1, ry1) = match e.solid {
            Some(s) => (s[0] - ox, s[1] - oy, s[2] - ox, s[3] - oy),
            None => (e.bounds[0] - ox, e.bounds[1] - oy, e.bounds[2] - ox, e.bounds[3] - oy),
        };
        let (cx0, cy0) = (rx0.max(0), ry0.max(0));
        let (cx1, cy1) = (rx1.min(pw), ry1.min(ph));
        if cx0 >= cx1 || cy0 >= cy1 { return Some(m); } // region fully outside the target: all zero
        let dst = m.data_mut();
        match &e.mask {
            None => {
                // solid entry: every pixel of the (clipped) region is exactly 255
                for y in cy0..cy1 {
                    let o = (y as usize) * pw as usize + cx0 as usize;
                    dst[o..o + (cx1 - cx0) as usize].fill(255);
                }
            }
            Some(bmp) => {
                let (bw, src) = ((e.bounds[2] - e.bounds[0]) as usize, bmp.data());
                for y in cy0..cy1 {
                    let (so, o) = (((y - ry0) as usize) * bw + (cx0 - rx0) as usize, (y as usize) * pw as usize + cx0 as usize);
                    let n = (cx1 - cx0) as usize;
                    dst[o..o + n].copy_from_slice(&src[so..so + n]);
                }
            }
        }
        Some(m)
    }

    fn try_fast_fill(&mut self, p: &Path, paint: &Paint, rule: FillRule, ck: Option<[i32; 4]>, win: Option<[i32; 4]>) -> bool {
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
        // same path transform as Pixmap::fill_path (translate by -org), then shift into the coverage box
        let tf = self.tf();
        let pt = if tf.is_identity() { p.clone() } else { match p.clone().transform(tf) { Some(v) => v, None => return true } };
        let b = pt.bounds();
        if b.width().abs() <= NEARLY_ZERO || b.height().abs() <= NEARLY_ZERO { return true; } // tiny-skia skips these too
        let (x0, y0) = (b.left().floor() as i32 - 1, b.top().floor() as i32 - 1);
        let (x1, y1) = (b.right().ceil() as i32 + 1, b.bottom().ceil() as i32 + 1);
        // AA coverage is translation-invariant only for the SAME raster-box anchor: a full frame rasterizes
        // the path in its bbox box (clamped to the canvas), and a path reaching an edge is rasterized in a
        // box anchored at that edge's origin. tiny-skia anchors to the TARGET, so its own output differs
        // between the full-frame and partial-paint contexts for canvas-interior path edges — an anchor
        // mismatch, not a coverage difference. Our invariant is repaint == full paint, so the box is
        // computed in CANVAS coordinates (identical in every context, org is only a view offset) and the
        // blend span below is what gets clamped to the target.
        let org = self.org;
        // The canvas this paint is anchored in: the PAGE (a fixed `scene::W`x`scene::H`) or a target
        // that reaches past it — a scroll region's content LAYER is `content_h` tall, i.e. far taller
        // than the screen (`kiosk/layers.rs`). Clamping to the page constants alone dropped every
        // fill whose box crossed the screen edge once the target was taller: on the dev device that was the
        // `.ev` chip wash (a ROUNDED rrect, so it takes this box path) for every week row below the
        // first viewport, while plain integer-rect fills — the row stripe, the borders — and glyph
        // blits (which clamp to the target, `text.rs::blit_mask`) still painted (owner FX19).
        // `max` keeps the page's own anchoring byte-identical: a partial repaint on the page
        // (`org` + a damage-sized target) is still measured in page coordinates.
        let (cw, ch) = ((org.0 + pw).max(super::scene::W as i32), (org.1 + ph).max(super::scene::H as i32));
        let (mut x0c, mut y0c) = (x0 + org.0, y0 + org.1);
        let (mut x1c, mut y1c) = (x1 + org.0, y1 + org.1);
        if x0c < 0 || y0c < 0 || x1c > cw || y1c > ch { x0c = 0; y0c = 0; }
        x1c = x1c.min(cw);
        y1c = y1c.min(ch);
        let (x0, y0) = (x0c - org.0, y0c - org.1);
        let (x1, y1) = (x1c - org.0, y1c - org.1);
        if x0 >= x1 || y0 >= y1 { return true; }
        // source colour per target row. t depends on y only (vertical gradient: the x coefficient is
        // exactly 0): render the paint into a 1-px column with the SAME transform; a full-coverage store
        // onto transparent is the lowp source. The column covers rows y0..y1 (which may reach outside
        // the target: the blend below indexes rows absolutely) — NOT 0..y1: y1 is the box end, and a
        // region window can be far shorter than the box (from_ltrb rejects negative/empty spans).
        // FX41 (R11): the per-row source table and the 1-px column it is rendered in are REUSED
        // (`grad_rows`/`grad_strip`): a 2-stop ramp used to allocate both on every fill, and a
        // repaint of a gradient panel re-fills it per frame. Same bytes: the table is a pure
        // function of the paint, and the strip is cleared before every render.
        let mut rows = std::mem::take(&mut self.grad_rows);
        rows.clear();
        let opaque: bool = match &paint.shader {
            Shader::SolidColor(c) => { rows.push(lowp_rgba(c.premultiply())); c.is_opaque() }
            _ => {
                let Some(r) = Rect::from_ltrb(self.org.0 as f32, (self.org.1 + y0) as f32, self.org.0 as f32 + 1.0, (self.org.1 + y1) as f32) else { return true };
                let h = (y1 - y0) as u32;
                if self.grad_strip.width() != 1 || self.grad_strip.height() != h {
                    let Some(pm) = Pixmap::new(1, h) else { return false };
                    self.grad_strip = pm;
                }
                // clear first: the strip is reused, and `fill_path` composites over whatever is there
                self.grad_strip.fill(Color::TRANSPARENT);
                // the rect is in canvas coordinates (the shader's user space); its transform only places
                // it at pixmap rows 0..y1-y0
                let stf = Transform::from_translate(-(self.org.0 as f32), -(self.org.1 + y0) as f32);
                self.grad_strip.fill_path(&PathBuilder::from_rect(r), paint, FillRule::Winding, stf, None);
                rows.extend(self.grad_strip.pixels().iter().map(|c| [c.red() as u32, c.green() as u32, c.blue() as u32, c.alpha() as u32]));
                paint.shader.is_opaque()
            }
        };
        let solid = rows.len() == 1;
        // coverage: exact 255 box for integer rects, else tiny-skia's AA rasterizer into a mask.
        // PERF: the mask is the box ∩ (target + COV_PAD) WINDOW, not the whole box — a 40 px
        // damage over a 1900x1060 rounded panel used to allocate + raster a 2 MB coverage mask
        // per fill (22 ms per chalk move on the device). The path keeps the SAME canvas-space
        // translate, so a pixel's coverage is unchanged; the window edges sit COV_PAD px outside
        // every pixel that is read, so the rasterizer's clip chop never reaches a stored pixel.
        let rect = int_rect(&pt);
        const COV_PAD: i32 = 8;
        // FX101: a windowed fill's mask covers `win` (grown by COV_PAD so the rasterizer's chop never
        // reaches a blended pixel) instead of the path's whole box
        let (ax0, ay0, ax1, ay1) = match win {
            Some(w) => (w[0] - org.0 - COV_PAD, w[1] - org.1 - COV_PAD, w[2] - org.0 + COV_PAD, w[3] - org.1 + COV_PAD),
            None => (-COV_PAD, -COV_PAD, pw + COV_PAD, ph + COV_PAD),
        };
        let (wx0, wy0, wx1, wy1) = (x0.max(ax0), y0.max(ay0), x1.min(ax1), y1.min(ay1));
        if wx0 >= wx1 || wy0 >= wy1 { return true; }
        let ww = (wx1 - wx0) as usize;
        let covm = if rect.is_some() { None } else {
            let Some(mut m) = Mask::new(ww as u32, (wy1 - wy0) as u32) else { return false };
            // ONE translate from the canvas-space path: (org, then box) would round the sub-pixel path
            // differently for two regions with different org, and 1 ulp moves AA coverage by a byte
            let shifted = match p.clone().transform(Transform::from_translate(-(wx0 + org.0) as f32, -(wy0 + org.1) as f32)) {
                Some(v) => v,
                None => return true,
            };
            m.fill_path(&shifted, rule, true, Transform::identity());
            Some(m)
        };
        let (mut cx0, mut cy0, mut cx1, mut cy1) = (x0, y0, x1, y1);
        if let Some(r) = rect { cx0 = r[0].max(0); cy0 = r[1].max(0); cx1 = r[2].min(pw); cy1 = r[3].min(ph); }
        if let Some(w) = win { // FX101: blend only inside the window
            cx0 = cx0.max(w[0] - org.0); cy0 = cy0.max(w[1] - org.1);
            cx1 = cx1.min(w[2] - org.0); cy1 = cy1.min(w[3] - org.1);
        }
        // clip mask (budgeted cache.rs): canvas-aligned, usually a plain solid rectangle. Intersect the
        // paint span with the covered region — pixels outside carry mask coverage 0, which leaves the
        // destination unchanged, exactly what the old full-frame mask's zero rows/columns did
        let mut cm = None; // (mask bytes, row stride, origin x/y in target-local coords); a solid
        // rect needs no bytes: coverage is 255 across the (clamped) span, i.e. exactly mrow = all 255
        if let Some(k) = ck {
            // FX28: an uncached clip key means the fast path cannot know the coverage — fall back to
            // the exact path, never index the cache and panic on a hole.
            let Some(e) = self.masks.map.get(&k).map(|e| &e.v) else { return false };
            let (rx0, ry0) = match e.solid {
                Some(s) => (s[0] - org.0, s[1] - org.1),
                None => (e.bounds[0] - org.0, e.bounds[1] - org.1),
            };
            let (rx1, ry1) = match e.solid {
                Some(s) => (s[2] - org.0, s[3] - org.1),
                None => (e.bounds[2] - org.0, e.bounds[3] - org.1),
            };
            cx0 = cx0.max(rx0); cy0 = cy0.max(ry0);
            cx1 = cx1.min(rx1); cy1 = cy1.min(ry1);
            if e.solid.is_none() {
                // FX28: `solid: None` means a coverage bitmap is there; if it is not, say so by
                // falling back instead of unwrapping into a panic mid-frame.
                let Some(m) = e.mask.as_ref() else { return false };
                cm = Some((m.data(), (e.bounds[2] - e.bounds[0]) as usize, rx0, ry0));
            }
        }
        // clamp the blend span to the target (the coverage box may hang outside the region; that
        // part of the raster simply isn't stored — the same pixels a full frame leaves untouched)
        let (cx0, cy0, cx1, cy1) = (cx0.max(0), cy0.max(0), cx1.min(pw), cy1.min(ph));
        if cx0 >= cx1 || cy0 >= cy1 { return true; }
        // FX64: the attribution's two px numbers — what the blend body will touch, and what the AA
        // coverage raster had to allocate/clear/scan for it (a ring pays the mask of its whole box).
        if self.stats_on {
            super::boxstat::blend((cx1 - cx0) as u64 * (cy1 - cy0) as u64);
            if covm.is_some() {
                super::boxstat::mask(ww as u64 * (wy1 - wy0) as u64);
            }
        }
        // tiny-skia strength-reduces SourceOver → Source only when there is no clip mask at all; a solid
        // 255 mask still runs the lerp path (different rounding than the Source blend on partial coverage)
        let source_mode = opaque && ck.is_none();
        let d = self.pm.data_mut();
        let n = (cx1 - cx0) as usize;
        for y in cy0..cy1 {
            let s = if solid { rows[0] } else { rows[(y - y0) as usize] };
            let row = (y * pw) as usize;
            let crow = covm.as_ref().map(|m| { let o = (y - wy0) as usize * ww + (cx0 - wx0) as usize; &m.data()[o..o + n] });
            let mrow = cm.map(|(md, mw, mx, my)| { let o = ((y - my) as usize) * mw + (cx0 - mx) as usize; &md[o..o + n] });
            let drow = &mut d[(row + cx0 as usize) * 4..(row + cx1 as usize) * 4];
            // runs where coverage and clip are both 255 reduce to one vectorizable span op; zero coverage is skipped
            let mut i = 0;
            while i < n {
                if let Some(cr) = crow && cr[i] == 0 { i += run_len(cr, i, 0); continue; }
                let e = crow.map_or(n, |c| i + run_len(c, i, 255)).min(mrow.map_or(n, |m| i + run_len(m, i, 255)));
                if e > i {
                    let span = &mut drow[i * 4..e * 4];
                    if source_mode { fill_span(span, s) } else { over_span(span, s) }
                    i = e;
                    continue;
                }
                let c = crow.map_or(255, |c| c[i] as u32);
                if c != 0 {
                    let px = &mut drow[i * 4..i * 4 + 4];
                    if source_mode {
                        let c = cov(c);
                        for k in 0..4 { px[k] = div255(px[k] as u32 * (255 - c) + s[k] * c) as u8; }
                    } else {
                        let mut sv = s;
                        if let Some(m) = mrow { let mv = m[i] as u32; sv = sv.map(|v| div255(v * mv)); }
                        if c < 255 { let c = cov(c); sv = sv.map(|v| div255(v * c)); }
                        let ia = 255 - sv[3];
                        for k in 0..4 { px[k] = (sv[k] + div255(px[k] as u32 * ia)) as u8; }
                    }
                }
                i += 1;
            }
        }
        self.grad_rows = rows; // hand the reused table back (R11)
        true
    }

    /// `self.pm.draw_pixmap(x, y, lay, &PixmapPaint::default(), Transform::identity(), None)`, exactly.
    pub(crate) fn draw_layer(&mut self, x: i32, y: i32, lay: &Pixmap) {
        let Replay { pm, over_lut, exact_fast, .. } = self;
        blit_layer(pm, over_lut, *exact_fast, x, y, lay);
    }

    /// [`draw_layer`](Self::draw_layer) restricted to a layer-local sub-rect (`sub` in the layer's own
    /// coordinates) — the ring-ink blit of a blurred shadow layer (halo.rs). Same body, same per-pixel
    /// math: the sub-rect only skips rows/pixels the caller has proven transparent, so the pixels it
    /// does write are the ones a whole-layer blit writes.
    pub(crate) fn draw_layer_sub(&mut self, x: i32, y: i32, lay: &Pixmap, sub: [i32; 4]) {
        let Replay { pm, over_lut, exact_fast, .. } = self;
        blit_layer_sub(pm, over_lut, *exact_fast, x, y, lay, Some(sub));
    }
}

/// The body of [`Replay::draw_layer`] as a free fn: a caller that holds a cache entry by borrow
/// (`render/media.rs` blits an SVG raster out of `svgs`) cannot also borrow `Replay` for the method.
///
/// `exact_fast == false` is tiny-skia's own `draw_pixmap` — the reference arm the parity tests use.
pub(crate) fn blit_layer(pm: &mut Pixmap, over_lut: &mut Vec<u8>, exact_fast: bool, x: i32, y: i32, lay: &Pixmap) {
    blit_layer_sub(pm, over_lut, exact_fast, x, y, lay, None)
}

/// [`blit_layer`] with an optional LAYER-LOCAL sub-rect: only the rows/columns inside `sub` are
/// visited. Callers use it for pixels they have proven transparent (a blurred shadow layer's ink is a
/// ring, halo.rs); the pixels inside `sub` take exactly the arithmetic of the whole-layer body.
///
/// `sub` is ignored by the reference arm (`exact_fast == false`, tiny-skia's own `draw_pixmap`): the
/// oracle must stay the oracle, and compositing a transparent pixel there is a no-op anyway.
pub(crate) fn blit_layer_sub(pm: &mut Pixmap, over_lut: &mut Vec<u8>, exact_fast: bool, x: i32, y: i32, lay: &Pixmap, sub: Option<[i32; 4]>) {
    if !exact_fast {
        pm.draw_pixmap(x, y, lay.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        return;
    }
    let (pw, ph) = (pm.width() as i32, pm.height() as i32);
    let (lw, lh) = (lay.width() as i32, lay.height() as i32);
    let s = sub.unwrap_or([0, 0, lw, lh]);
    let (sx0, sy0) = (s[0].max(0), s[1].max(0));
    let (sx1, sy1) = (s[2].min(lw), s[3].min(lh));
    let (cx0, cy0, cx1, cy1) = ((x + sx0).max(0), (y + sy0).max(0), (x + sx1).min(pw), (y + sy1).min(ph));
    if cx0 >= cx1 || cy0 >= cy1 { return; }
    let n = (cx1 - cx0) as usize * 4;
    if over_lut.is_empty() { *over_lut = black_over_lut(); }
    let (src, d, lut) = (lay.data(), pm.data_mut(), &*over_lut);
    for py in cy0..cy1 {
        let so = (((py - y) * lw + cx0 - x) * 4) as usize;
        let o = ((py * pw + cx0) * 4) as usize;
        let (srow, drow) = (&src[so..so + n], &mut d[o..o + n]);
        let mut i = 0;
        while i < n {
            let z = run_len(srow, i, 0) & !3; // transparent pixels: d*K*1 + 0 → d exactly (see fast_tests)
            if z > 0 { i += z; continue; }
            // FX109b: a run of OPAQUE pixels is one row copy — exactly the `255` arm below, per
            // pixel (an OSM tile is opaque end to end: 40 of them per map frame on the Pi).
            let mut e = i;
            while e < n && srow[e + 3] == 255 { e += 4; }
            if e - i >= 16 { drow[i..e].copy_from_slice(&srow[i..e]); i = e; continue; }
            let (s, px) = (&srow[i..i + 4], &mut drow[i..i + 4]);
            match s[3] {
                255 => px.copy_from_slice(s), // d*K*0 + s*K → s exactly
                a if s[..3] == [0, 0, 0] => {
                    // black (shadow) pixel: the f32 result depends only on (a, d) — tabulated with the same math
                    let t = a as usize * 256;
                    for k in 0..3 { px[k] = lut[t + px[k] as usize]; }
                    px[3] = lut[65536 + t + px[3] as usize];
                }
                a => {
                    let ia = 1.0 - a as f32 * K;
                    for k in 0..4 { px[k] = st(px[k] as f32 * K * ia + s[k] as f32 * K); }
                }
            }
            i += 4;
        }
    }
}

#[cfg(test)]
#[path = "fast_tests.rs"]
mod fast_tests;
