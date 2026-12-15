// Boxes: backgrounds, gradients, borders, radii, blurred box-shadows (all colours/shadows pre-parsed).
use std::time::Instant;

use tiny_skia::*;

use super::boxstat;
use super::scene::{BoxItem, Item, Kind};
use super::util::*;
use super::Replay;

impl Item {
    /// A text run's FIRST glyph box `[x, glyph-top, w, h]` and the run's characters — the capture
    /// witness a parity gate joins (`TextItem::glyphs`); `None` for every other kind. Lives here,
    /// beside `box_geom`, so `scene.rs` stays inside the 400-line guard.
    pub fn text_geom(&self) -> Option<([f32; 4], String)> {
        match &self.kind {
            Kind::Text(t) => {
                let g0 = t.glyphs.first()?;
                let txt: String = t.glyphs.iter().map(|g| g.0).collect();
                Some(([g0.1, g0.2, g0.3, g0.4], txt))
            }
            _ => None,
        }
    }

    /// The box geometry the builder PLACED: `[x, y, w, h]` CSS border box, the four corner radii,
    /// the four border widths and the four border colours, in T-R-B-L order. `Item.bbox` is the
    /// conservative damage bounds (1 px snap pad + outer-shadow reach), never this rect (F3c-1).
    pub fn box_geom(&self) -> Option<([f32; 4], [f32; 4], [f32; 4], [[f32; 4]; 4])> {
        match &self.kind {
            Kind::Box(b) => Some((b.r, b.rad, b.bw, b.bc)),
            _ => None,
        }
    }
}

/// FX48 (R7): the width of each of the THREE box passes that approximate a CSS shadow's Gaussian.
///
/// Two properties, both measured against WebKit (`tests/fx48_visual.rs` probes A/F/G/H):
/// * the three-pass variance is `3*(d^2-1)/12`, so the width that carries the CSS sigma is
///   `d ~= sqrt(4*sigma^2+1)`. The old `sigma*3*sqrt(2pi)/4` form (Blink's box-blur width) is that
///   expression's large-sigma asymptote and it rounds DOWN to a ~12 % too-narrow blur at the
///   sigma/4 ladder's intermediate rungs;
/// * `d` must be ODD. `util::box_blur` averages the `d` samples `k-d/2 ..= k+d/2-1`, a window whose
///   centroid is `-0.5` px when `d` is even, so three passes displace the whole shadow by 1.5 px in
///   x and in y (the old shadow sat down-right of its box). An odd width is exactly centred.
///
/// So: the CSS sigma's ideal width, then the nearer of the two ODD widths on either side of it.
/// No calibration constant is fitted: WebKit's own effective sigma measures ~8 % below `blur/2` on
/// these probes, but a 0.92 factor only wins on one of the four and loses on the blur-8 rung.
fn box_width(sigma: f32) -> usize {
    let ideal = (4.0 * sigma * sigma + 1.0).sqrt().max(1.0);
    let eff = |d: u32| (((d * d) as f32 - 1.0) / 4.0).sqrt();
    let (lo, hi) = ((ideal as u32) | 1, ((ideal as u32) + 2) | 1);
    let d = if (eff(lo) - sigma).abs() <= (eff(hi) - sigma).abs() { lo } else { hi };
    d.max(1) as usize
}

/// FX71: the 3 + 3 box-blur ladder both shadow directions share — one horizontal and one vertical
/// pass per axis, at the odd width that carries `sigma` (`box_width`). Extracted from `blur_shadow`
/// unchanged, so an outer shadow's bytes do not move; `inset_blur.rs` blurs its own layer with it.
pub(super) fn blur_alpha(a: &mut [f32], w: usize, h: usize, sigma: f32) {
    let d = box_width(sigma);
    for _ in 0..3 { box_blur(a, w, h, d, true); }
    for _ in 0..3 { box_blur(a, w, h, d, false); }
}

impl Replay {
    /// FX64: the frame-space rect this paint's target covers (`pm` at `org`) — the only pixels a fill
    /// inside a paint WINDOW can reach. A full frame reports the whole frame.
    fn target_rect(&self) -> [i32; 4] {
        [self.org.0, self.org.1, self.org.0 + self.pm.width() as i32, self.org.1 + self.pm.height() as i32]
    }

    /// Is `(the target, grown by `slack`) wholly inside the integer box `[x0, y0, x1, y1]`?
    fn target_in(&self, x0: f32, y0: f32, x1: f32, y1: f32, slack: i32) -> bool {
        let w = self.target_rect();
        (w[0] - slack) as f32 >= x0 && (w[1] - slack) as f32 >= y0 && (w[2] + slack) as f32 <= x1 && (w[3] + slack) as f32 <= y1
    }

    /// FX64: the fill a rounded box's flat body takes inside a paint window.
    ///
    /// `None` — the window cannot see any of the box's ink (its snapped rect misses the window
    /// entirely): the fill cannot change a pixel, so it is not issued at all.
    ///
    /// `Some(rect path)` — the window lies INSIDE the radius-inset interior, where every pixel is
    /// covered exactly once (coverage 255). A rounded path and an integer rect are then the same
    /// bytes (fast.rs blends a 255-coverage run and a solid rect with the same span kernel), and the
    /// rect keeps the whole coverage-mask allocation + AA raster off the step: a 40-row strip over a
    /// 1350 px-wide panel used to mask 54 k px per fill to paint a flat colour.
    ///
    /// `Some(rrect path)` — the window straddles an edge or a corner: paint it the ordinary way.
    fn solid_fill(&self, x0: f32, y0: f32, x1: f32, y1: f32, rad: [f32; 4]) -> Option<Path> {
        if !boxstat::lever_on() {
            return rrect(x0, y0, x1, y1, rad); // the oracle arm: byte-identical, mask and all
        }
        let (w, s) = (self.target_rect(), 1);
        if (w[2] + s) as f32 <= x0 || (w[0] - s) as f32 >= x1 || (w[3] + s) as f32 <= y0 || (w[1] - s) as f32 >= y1 {
            return None;
        }
        if rad.iter().all(|v| *v <= 0.0) {
            return rrect(x0, y0, x1, y1, rad);
        }
        // the conservative interior: in from each edge by the larger of the two radii that meet it,
        // plus 1 px so a corner arc's last partially-covered pixel is never claimed as solid
        let inset = [rad[0].max(rad[3]).ceil() + 1.0, rad[0].max(rad[1]).ceil() + 1.0,
                     rad[1].max(rad[2]).ceil() + 1.0, rad[2].max(rad[3]).ceil() + 1.0];
        if self.target_in(x0 + inset[3], y0 + inset[0], x1 - inset[1], y1 - inset[2], 0) {
            let r = [w[0].max(x0 as i32), w[1].max(y0 as i32), w[2].min(x1 as i32), w[3].min(y1 as i32)];
            return Rect::from_ltrb(r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32).map(PathBuilder::from_rect);
        }
        rrect(x0, y0, x1, y1, rad)
    }

    /// FX64: the fill a RING (outer rrect minus inner rrect — a border, a flat shadow) takes inside a
    /// paint window. `None` when the window lies inside the inner rounded rect's own interior (the
    /// hole: coverage 0 in every pixel, so the ring cannot change one) or misses the outer box.
    ///
    /// A ring is edge ink only, but the AA mask it used to raster cost the WHOLE window: the panel's
    /// 1 px border paid a 54 k px mask per strip to composite ~40 px of it.
    pub(super) fn ring_fill(&self, o: [f32; 4], orad: [f32; 4], i: [f32; 4], irad: [f32; 4]) -> Option<Path> {
        if !boxstat::lever_on() {
            let (Some(outer), Some(inner)) = (rrect(o[0], o[1], o[2], o[3], orad), rrect(i[0], i[1], i[2], i[3], irad)) else { return None };
            let mut pb = PathBuilder::new();
            pb.push_path(&outer);
            pb.push_path(&inner);
            return pb.finish(); // the oracle arm: byte-identical, mask and all
        }
        let (w, s) = (self.target_rect(), 1);
        if (w[2] + s) as f32 <= o[0] || (w[0] - s) as f32 >= o[2] || (w[3] + s) as f32 <= o[1] || (w[1] - s) as f32 >= o[3] {
            return None; // outside the ring's own box
        }
        let inse = [irad[0].max(irad[3]).ceil() + 1.0, irad[0].max(irad[1]).ceil() + 1.0,
                    irad[1].max(irad[2]).ceil() + 1.0, irad[2].max(irad[3]).ceil() + 1.0];
        if self.target_in(i[0] + inse[3], i[1] + inse[0], i[2] - inse[1], i[3] - inse[2], 0) {
            return None; // inside the hole: nothing to paint
        }
        let (Some(outer), Some(inner)) = (rrect(o[0], o[1], o[2], o[3], orad), rrect(i[0], i[1], i[2], i[3], irad)) else { return None };
        let mut pb = PathBuilder::new();
        pb.push_path(&outer);
        pb.push_path(&inner);
        pb.finish()
    }

    /// FX64: `fill`, timed under a `boxstat` role when the attribution is armed (no-op otherwise).
    #[inline]
    pub(super) fn bx(&mut self, role: u8, p: &Path, paint: &Paint, ck: Option<[i32; 4]>) {
        if boxstat::on() {
            let t = boxstat::begin(role);
            self.fill(p, paint, ck);
            boxstat::end(role, t);
        } else {
            self.fill(p, paint, ck);
        }
    }

    /// [`bx`](Self::bx) for a gradient layer (`fill_exact` with its two-stop fast flag).
    #[inline]
    fn bxx(&mut self, role: u8, p: &Path, paint: &Paint, ck: Option<[i32; 4]>, fast: bool) {
        if boxstat::on() {
            let t = boxstat::begin(role);
            self.fill_exact(p, paint, FillRule::Winding, ck, fast);
            boxstat::end(role, t);
        } else {
            self.fill_exact(p, paint, FillRule::Winding, ck, fast);
        }
    }

    /// FX101: one sub-fill of a decomposed rounded box — the solid body (`bx`, EvenOdd) or a
    /// background layer (`bxx`, Winding + its 2-stop flag), so `round::fill_round` can paint the
    /// straight bands and the corner quarters with the SAME fill call the whole path would use.
    pub(super) fn sub_fill(&mut self, role: u8, p: &Path, paint: &Paint, ck: Option<[i32; 4]>, grad: Option<bool>) {
        match grad {
            Some(fast) => self.bxx(role, p, paint, ck, fast),
            None => self.bx(role, p, paint, ck),
        }
    }

    /// [`sub_fill`](Self::sub_fill) for a corner: the whole rrect path, blended only inside `win`
    /// (canvas coords) with the coverage mask over `win` + `COV_PAD` (`fast::fill_win`).
    pub(super) fn sub_fill_win(&mut self, role: u8, p: &Path, paint: &Paint, ck: Option<[i32; 4]>, grad: Option<bool>, win: [i32; 4]) {
        let rule = if grad.is_some() { FillRule::Winding } else { FillRule::EvenOdd };
        let fast = grad.unwrap_or(false);
        if boxstat::on() {
            let t = boxstat::begin(role);
            self.fill_win(p, paint, rule, ck, fast, Some(win));
            boxstat::end(role, t);
        } else {
            self.fill_win(p, paint, rule, ck, fast, Some(win));
        }
    }

    /// FX101: does the paint WINDOW cover `[x0,y0,x1,y1]` entirely? (the rounded-fill split's
    /// precondition: a window that is only part of the box keeps `solid_fill`'s cheaper rect lever)
    pub(super) fn window_covers(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> bool {
        let w = self.target_rect();
        (w[0] as f32) <= x0 && (w[1] as f32) <= y0 && (w[2] as f32) >= x1 && (w[3] as f32) >= y1
    }

    pub(crate) fn paint_box(&mut self, it: &BoxItem, op: f32, clip: [f32; 4]) {
        let tall = boxstat::on().then(Instant::now);
        self.paint_box_in(it, op, clip);
        if let Some(t) = tall { boxstat::box_done(t); }
    }

    fn paint_box_in(&mut self, it: &BoxItem, op: f32, clip: [f32; 4]) {
        let r = it.r;
        // browsers pixel-snap box geometry (snappedIntRect: round edges)
        let (x0, y0, x1, y1) = (r[0].round(), r[1].round(), (r[0] + r[2]).round(), (r[1] + r[3]).round());
        let rad = it.rad;
        // FX41 (R9): a clip mask that cannot be allocated SKIPS the box — an unclipped box bleeds
        // outside its `overflow:hidden` box, and a panic would kill the kiosk mid-frame.
        let ck = match self.clip_mask(clip) {
            super::cache::ClipKey::None => None,
            super::cache::ClipKey::Key(k) => Some(k),
            super::cache::ClipKey::Refused => return,
        };
        // outer spread shadows (Chrome serialization: "color Xpx Ypx Bpx Spx [inset]")
        for s in &it.shadows {
            let (c, g) = (s.c, s.g);
            if s.inset { continue; }
            let sp = g[3];
            let rr = rad.map(|v| if v > 0.0 { v + sp } else { 0.0 });
            if g[2] > 0.0 {
                // FX41 (R6): the clock read only when the µs attribution is armed.
                let tb = self.stats_on.then(std::time::Instant::now);
                self.blur_shadow(c, g, x0, y0, x1, y1, rad, op);
                if let Some(tb) = tb { *self.stats.entry("us_blur").or_default() += tb.elapsed().as_micros() as usize; }
                continue;
            }
            // FX64: a spread shadow is a RING — off the window entirely when the window sits in its hole
            let (o, i) = ([x0 - sp + g[0], y0 - sp + g[1], x1 + sp + g[0], y1 + sp + g[1]], [x0, y0, x1, y1]);
            match self.ring_fill(o, rr, i, rad) {
                Some(p) => self.bx(boxstat::R_SHADOW, &p, &paint_rgba(c, op), ck),
                None => boxstat::skip(),
            }
        }
        if it.bg[3] > 0.0 {
            let role = if rad.iter().any(|v| *v > 0.0) { boxstat::R_BG_RAD } else { boxstat::R_BG_RECT };
            let paint = paint_rgba(it.bg, op);
            // FX101: a box the window covers, with one integer radius, paints as five exact rects +
            // four corner quarters — no box-sized AA coverage mask (round.rs)
            if !super::round::fill_round(self, role, x0, y0, x1, y1, rad, &paint, ck, None) {
                match self.solid_fill(x0, y0, x1, y1, rad) {
                    Some(p) => self.bx(role, &p, &paint, ck),
                    None => boxstat::skip(),
                }
            }
        }
        // CSS background layers, already in paint order (first listed is on top). FX26o: each layer
        // carries its AXIS; the exact-fast path is the two-stop VERTICAL ramp only (its per-row
        // source table assumes `t` depends on `y` alone — see `fast.rs::try_fast_fill`), so a
        // horizontal or 3+-stop ramp takes tiny-skia's own raster, which is byte-identical to it.
        for layer in &it.bgi {
            let fast = layer.as_ref().is_some_and(|g| g.axis == Axis::Down && g.stops.len() == 2);
            match layer.as_ref().and_then(|g| linear_gradient(&g.stops, g.axis, x0, y0, x1, y1, op).map(|sh| (sh, fast))) {
                Some((sh, fast)) => {
                    let mut pt = Paint::default(); pt.shader = sh; pt.anti_alias = true;
                    if !super::round::fill_round(self, boxstat::R_GRAD, x0, y0, x1, y1, rad, &pt, ck, Some(fast)) {
                        if let Some(p) = self.solid_fill(x0, y0, x1, y1, rad) {
                            self.bxx(boxstat::R_GRAD, &p, &pt, ck, fast);
                        } else {
                            boxstat::skip();
                        }
                    }
                }
                None => { *self.stats.entry("bgi_unhandled").or_default() += 1; }
            }
        }
        // FX88: borders live in `border.rs` (annular sectors, corners included)
        super::border::paint(self, it, [x0, y0, x1, y1], ck, op);
        for s in &it.shadows {
            let (c, g) = (s.c, s.g);
            if !s.inset { continue; }
            let sp = g[3];
            // FX71 (Q67): a blurred inset shadow is the same ring with the blur painted (inset_blur.rs);
            // blur 0 — every committed scene — keeps the hard ring below, on its original path.
            if g[2] > 0.0 {
                self.inset_shadow(c, g, x0, y0, x1, y1, rad, op);
                continue;
            }
            let inner = [x0 + sp + g[0], y0 + sp + g[1], x1 - sp + g[0], y1 - sp + g[1]];
            match self.ring_fill([x0, y0, x1, y1], rad, inner, rad.map(|v| (v - sp).max(0.0))) {
                Some(p) => self.bx(boxstat::R_INSET, &p, &paint_rgba(c, op), ck),
                None => boxstat::skip(),
            }
        }
    }

    /// The layer geometry a blurred outer shadow's cached pixmap has, from the paint's own box:
    /// `(lx0, ly0, lw, lh)` in frame coordinates / pixels. `pad` is the blur's 3-sigma reach, so the
    /// layer holds every pixel the blur can touch. Shared with `halo.rs` (which needs the box's
    /// position inside the layer to name the layer's ink) and its invariant test.
    pub(super) fn layer_geom(g: [f32; 4], x0: f32, y0: f32, x1: f32, y1: f32) -> (f32, f32, u32, u32) {
        let (dx, dy, blur, sp) = (g[0], g[1], g[2], g[3]);
        let pad = (blur / 2.0 * 3.0).ceil() + 2.0;
        let (lx0, ly0) = ((x0 - sp + dx - pad).floor(), (y0 - sp + dy - pad).floor());
        let (lw, lh) = ((x1 - x0 + 2.0 * (sp + pad) + 2.0).ceil() as u32, (y1 - y0 + 2.0 * (sp + pad) + 2.0).ceil() as u32);
        (lx0, ly0, lw, lh)
    }

    /// outer box-shadow with blur: shape → layer → 3× box blur (CSS: sigma = blur/2) → clear inside the box → composite
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn blur_shadow(&mut self, c: [f32; 4], g: [f32; 4], x0: f32, y0: f32, x1: f32, y1: f32, rad: [f32; 4], op: f32) {
        let (dx, dy, blur, sp) = (g[0], g[1], g[2], g[3]);
        let sigma = blur / 2.0;
        let (lx0, ly0, lw, lh) = Self::layer_geom(g, x0, y0, x1, y1);
        // FX100: the box's interior is CLEARED, so the cached layer's ink is a ring; blit the ring's
        // spans, never the whole 7.2 MB layer (halo.rs).
        let spans = super::halo::ink_spans(x0, y0, x1, y1, rad, lx0, ly0, lw, lh);
        // exact-bits key (the layer depends only on these: x0/y0 are integers after snapping)
        let mut ckey = [0u32; 16];
        for (i, v) in [x1 - x0, y1 - y0].iter().chain(&g).chain(&rad).chain(&c).chain([op].iter()).enumerate() { ckey[i] = v.to_bits(); }
        if let Some(l) = self.shadow_cache.remove(&ckey) {
            let t = boxstat::on().then(|| boxstat::begin(boxstat::R_BLUR));
            let (ox, oy) = (lx0 as i32 - self.org.0, ly0 as i32 - self.org.1);
            super::halo::blit_ink(self, ox, oy, &l, &spans);
            if let Some(t) = t { boxstat::end(boxstat::R_BLUR, t); }
            self.shadow_cache.insert(ckey, l); // re-insert re-touches it (LRU) and re-trims to budget
            *self.stats.entry("blur_shadow_cached").or_default() += 1;
            return;
        }
        let Some(mut lay) = Pixmap::new(lw, lh) else { return; };
        // blur at reduced resolution for large sigma (visually identical for soft shadows, ~k² cheaper)
        let k = ((sigma / 4.0).floor() as u32).clamp(1, 8);
        let (sw, sh) = (lw.div_ceil(k), lh.div_ceil(k));
        let Some(mut small) = Pixmap::new(sw, sh) else { return; };
        let rr = rad.map(|v| if v > 0.0 { (v + sp).max(0.0) } else { 0.0 });
        let kf = k as f32;
        if let Some(p) = rrect((x0 - sp + dx - lx0) / kf, (y0 - sp + dy - ly0) / kf, (x1 + sp + dx - lx0) / kf, (y1 + sp + dy - ly0) / kf, rr.map(|v| v / kf)) {
            small.fill_path(&p, &paint_rgba([0.0, 0.0, 0.0, 1.0], 1.0), FillRule::Winding, Transform::identity(), None);
        }
        let (w, h) = (sw as usize, sh as usize);
        let mut a: Vec<f32> = small.data().chunks_exact(4).map(|p| p[3] as f32 / 255.0).collect();
        let s2 = sigma / kf;
        blur_alpha(&mut a, w, h, s2);
        let ca = c[3] * op;
        {
            let px = small.data_mut();
            for (i, v) in a.iter().enumerate() {
                let al = (v * ca).clamp(0.0, 1.0);
                px[i * 4] = (c[0] * al) as u8; px[i * 4 + 1] = (c[1] * al) as u8; px[i * 4 + 2] = (c[2] * al) as u8; px[i * 4 + 3] = (al * 255.0) as u8;
            }
        }
        lay.draw_pixmap(0, 0, small.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_scale(kf, kf), None);
        if let Some(p) = rrect(x0 - lx0, y0 - ly0, x1 - lx0, y1 - ly0, rad) {
            let mut clr = Paint::default(); clr.blend_mode = BlendMode::Clear; clr.anti_alias = true;
            lay.fill_path(&p, &clr, FillRule::Winding, Transform::identity(), None);
        }
        let tb = boxstat::on().then(|| boxstat::begin(boxstat::R_BLUR));
        let (ox, oy) = (lx0 as i32 - self.org.0, ly0 as i32 - self.org.1);
        super::halo::blit_ink(self, ox, oy, &lay, &spans);
        if let Some(tb) = tb { boxstat::end(boxstat::R_BLUR, tb); }
        self.shadow_cache.insert(ckey, lay); // byte-budgeted LRU (cache.rs): eviction costs, never pixels
        *self.stats.entry("blur_shadow").or_default() += 1;
    }
}