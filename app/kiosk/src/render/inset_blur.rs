//! FX71 (Q67) — the BLUR RADIUS of an `inset` box-shadow.
//!
//! An inset shadow paints the area inside the padding box but OUTSIDE the inset rect (the padding
//! box shrunk by the spread, offset by x/y), blurred with the same Gaussian as an outer shadow
//! (`sigma = blur / 2`) and clipped to the padding box through its border radius. Before this
//! chunk the renderer filled that area as a hard ring and never read the blur length (`boxes.rs`),
//! so every soft inner highlight shipped as a 1 px-hard edge. Outer shadows already had the
//! machinery (`blur_shadow`): one alpha layer, three box passes per axis at `box_width(sigma)`,
//! reduced resolution for a large sigma. This module reuses it — [`blur_alpha`] is the same ladder,
//! the same widths, the same order — and only changes what is IN the layer: instead of a shape on
//! an empty field, the shadow region is the whole field with the inset rect cleared out of it.
//!
//! Why the field, not a shrunk ring: the blur's input near the padding-box edge has to be the
//! region the shadow would cover if the clip were not there (full coverage), or the edge reads as
//! a soft ramp outward instead of solid. So the layer is padded by the blur's reach like an outer
//! shadow's is, filled solid, and the inset rect cleared from the middle; after the blur the layer
//! is cleared OUTSIDE the padding box, which is the clip the spec asks for.
//!
//! Like the outer path, the blurred layer is not clip-masked: the padding box already bounds it,
//! and `blur_shadow` has never taken the item's `clip` either, so both directions share one rule.
//!
//! `blur == 0` never reaches this module: `boxes.rs` keeps the old hard ring on its original code
//! path, byte for byte, because all 174 committed scenes carry inset shadows and every one of them
//! is blur 0.
use tiny_skia::*;

use super::boxstat;
use super::util::*;
use super::Replay;

impl Replay {
    /// Inset box-shadow with blur: fill the layer → clear the inset rect → 3× box blur (CSS
    /// `sigma = blur/2`) → colour → clip to the padding box (radius included) → composite.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn inset_shadow(&mut self, c: [f32; 4], g: [f32; 4], x0: f32, y0: f32, x1: f32, y1: f32, rad: [f32; 4], op: f32) {
        let (dx, dy, blur, sp) = (g[0], g[1], g[2], g[3]);
        let sigma = blur / 2.0;
        // the same reach and layer shape an outer shadow takes: the blur must see full coverage
        // outside the padding box, so the layer is padded past it and clipped back afterwards
        let pad = (sigma * 3.0).ceil() + 2.0;
        let (lx0, ly0) = ((x0 - pad).floor(), (y0 - pad).floor());
        let (lw, lh) = ((x1 - x0 + 2.0 * (pad + 1.0)).ceil() as u32, (y1 - y0 + 2.0 * (pad + 1.0)).ceil() as u32);
        if lw == 0 || lh == 0 || x1 <= x0 || y1 <= y0 { return; }
        // exact-bits key (the layer depends only on these: x0/y0 are integers after snapping);
        // slot 15 marks an INSET layer so it can never be served an outer shadow's
        let mut ckey = [0u32; 16];
        for (i, v) in [x1 - x0, y1 - y0].iter().chain(&g).chain(&rad).chain(&c).chain([op].iter()).enumerate() { ckey[i] = v.to_bits(); }
        ckey[15] = 1;
        if let Some(l) = self.shadow_cache.remove(&ckey) {
            let t = boxstat::on().then(|| boxstat::begin(boxstat::R_BLUR));
            self.draw_layer(lx0 as i32 - self.org.0, ly0 as i32 - self.org.1, &l);
            if let Some(t) = t { boxstat::end(boxstat::R_BLUR, t); }
            self.shadow_cache.insert(ckey, l); // re-insert re-touches it (LRU) and re-trims to budget
            *self.stats.entry("inset_blur_cached").or_default() += 1;
            return;
        }
        let Some(mut lay) = Pixmap::new(lw, lh) else { return; };
        // reduced resolution for a large sigma, the outer path's rule and factor
        let k = ((sigma / 4.0).floor() as u32).clamp(1, 8);
        let (sw, sh) = (lw.div_ceil(k), lh.div_ceil(k));
        let Some(mut small) = Pixmap::new(sw, sh) else { return; };
        let kf = k as f32;
        small.fill(Color::BLACK); // the shadow's field: full coverage everywhere
        // the inset rect: padding box shrunk by the spread, offset, radius reduced by the spread
        let (ix0, iy0) = ((x0 + sp + dx - lx0) / kf, (y0 + sp + dy - ly0) / kf);
        let (ix1, iy1) = ((x1 - sp + dx - lx0) / kf, (y1 - sp + dy - ly0) / kf);
        let irad = rad.map(|v| (v - sp).max(0.0));
        if ix1 > ix0 && iy1 > iy0
            && let Some(p) = rrect(ix0, iy0, ix1, iy1, irad.map(|v| v / kf))
        {
            let _ = small.fill_path(&p, &clear_paint(), FillRule::Winding, Transform::identity(), None);
        }
        let (w, h) = (sw as usize, sh as usize);
        let mut a: Vec<f32> = small.data().chunks_exact(4).map(|p| p[3] as f32 / 255.0).collect();
        super::boxes::blur_alpha(&mut a, w, h, sigma / kf);
        let ca = c[3] * op;
        {
            let px = small.data_mut();
            for (i, v) in a.iter().enumerate() {
                let al = (v * ca).clamp(0.0, 1.0);
                px[i * 4] = (c[0] * al) as u8; px[i * 4 + 1] = (c[1] * al) as u8; px[i * 4 + 2] = (c[2] * al) as u8; px[i * 4 + 3] = (al * 255.0) as u8;
            }
        }
        lay.draw_pixmap(0, 0, small.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_scale(kf, kf), None);
        // the clip: an inset shadow stops at the border box, arcs included. Even-odd over the
        // layer rect minus the rounded padding box clears exactly the outside.
        if let Some(inner) = rrect(x0 - lx0, y0 - ly0, x1 - lx0, y1 - ly0, rad)
            && let Some(full) = Rect::from_xywh(0.0, 0.0, lw as f32, lh as f32)
        {
            let mut pb = PathBuilder::new();
            pb.push_rect(full);
            pb.push_path(&inner);
            if let Some(p) = pb.finish() {
                let _ = lay.fill_path(&p, &clear_paint(), FillRule::EvenOdd, Transform::identity(), None);
            }
        }
        let tb = boxstat::on().then(|| boxstat::begin(boxstat::R_BLUR));
        self.draw_layer(lx0 as i32 - self.org.0, ly0 as i32 - self.org.1, &lay);
        if let Some(tb) = tb { boxstat::end(boxstat::R_BLUR, tb); }
        self.shadow_cache.insert(ckey, lay); // byte-budgeted LRU (cache.rs): eviction costs, never pixels
        *self.stats.entry("inset_blur").or_default() += 1;
    }
}

/// A `Clear` paint for cutting the layer back to the shadow's own region.
fn clear_paint() -> Paint<'static> {
    let mut p = Paint::default();
    p.blend_mode = BlendMode::Clear;
    p.anti_alias = true;
    p
}
