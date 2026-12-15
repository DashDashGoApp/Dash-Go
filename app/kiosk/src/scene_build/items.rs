//! The display-list ITEM pushes (`push_box` / `push_img` / `push_svg*` / `push_text*`), the item
//! hash and the bbox clamp — split out of `mod.rs` for the 400-line guard (a verbatim move, plus
//! FX47's per-item allocation work: the borrow-based `push_text`, the pre-measured
//! [`Builder::push_text_measured`] and [`Builder::push_text_reference`], the pre-FX47 body kept as
//! the equivalence oracle).
//!
//! Item hash = identity (owner, tag, seq) + CONTENT (`content_salt`). The painter keys its caches
//! (placed text runs, rasters) by item hash, so a hash that ignored content would let a rebuilt
//! item with new text/rect/colour reuse the OLD run on the same `Replay` (G2: stale glyphs after a
//! data refresh). Identical content still hashes identically across builds.
use std::borrow::Cow;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use tiny_skia::Transform;

use crate::render::scene::{hash_str, BoxItem, ImgItem, ImgSrc, Item, Kind, SvgItem, TextItem};
use crate::render::{Replay, TextMetrics};
use crate::visual::styles::PaintStyle;

use super::salt::content_salt;
use super::{grad_stops, parse_color, parse_shadows, reanchor, split_top, text_pens, Builder, Quad, Rect};

impl Builder {
    fn next_hash(&mut self, owner: &str, tag: &str, salt: u64) -> u64 {
        self.seq += 1;
        let mut h = DefaultHasher::new();
        hash_str(&crate::scene_build::evuid::unmark(owner)).hash(&mut h);
        tag.hash(&mut h);
        (self.seq_base + self.seq).hash(&mut h);
        salt.hash(&mut h);
        h.finish()
    }

    fn clamp_bbox(&self, b: [f32; 4], clipped: bool) -> [f32; 4] {
        let b = if clipped {
            [b[0].max(self.clip.paint[0]), b[1].max(self.clip.paint[1]), b[2].min(self.clip.paint[2]), b[3].min(self.clip.paint[3])]
        } else { b };
        [b[0].max(0.0), b[1].max(0.0), b[2].min(self.vp[2]), b[3].min(self.vp[3])]
    }

    /// A box: background colour, background-image layers (axis-aligned linear gradients only),
    /// per-side border width/style/colour, four corner radii and box-shadows.
    pub fn push_box(&mut self, r: Rect, st: &PaintStyle, owner: &str) {
        if st.display == "none" || st.visibility == "hidden" { return; }
        let rect = [r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32];
        let mut bgi: Vec<Option<crate::render::Grad>> = Vec::new();
        if !st.background_image.is_empty() && st.background_image != "none" {
            // computed `background-image` lists the TOP layer first; the painter bottom-first.
            for layer in split_top(&st.background_image).iter().rev() {
                match grad_stops(layer) {
                    Some(s) if s.len() >= 2 => bgi.push(Some(s)),
                    _ => { self.note("background-image: only 2+-stop axis-aligned linear gradients paint"); }
                }
            }
        }
        let shadows = match parse_shadows(&st.box_shadow) {
            Some(s) => s,
            None => {
                if !st.box_shadow.trim().is_empty() && st.box_shadow != "none" { self.note("box-shadow form not painted"); }
                Vec::new()
            }
        };
        // Inset shadows paint inside the box (render/boxes.rs), so they never widen the bbox.
        let bw: Quad = [0, 1, 2, 3].map(|i| st.border_width[i] as f32);
        let bs_on = [0, 1, 2, 3].map(|i| {
            let w = st.border_width[i] > 0.0;
            let s: &str = &st.border_style[i];
            w && s != "none" && s != "hidden"
        });
        // FX47 (P11): a box's four border sides almost always name the SAME colour string (`style()`
        // writes one `border` value into all four). Parse the first and string-compare the rest
        // instead of re-parsing the same "rgb(67, 69, 79)" four times — byte-identical channels,
        // one parse per distinct side, and `parse_color` itself no longer allocates.
        let mut bc: [[f32; 4]; 4] = [[0.0; 4]; 4];
        bc[0] = parse_color(&st.border_color[0]);
        for i in 1..4 {
            bc[i] = if st.border_color[i] == st.border_color[0] { bc[0] } else { parse_color(&st.border_color[i]) };
        }
        let mut bbox = [rect[0] - 1.0, rect[1] - 1.0, rect[0] + rect[2] + 1.0, rect[1] + rect[3] + 1.0];
        for s in &shadows {
            if s.inset { continue; }
            let reach = s.g[3] + 1.5 * s.g[2] + 4.0;
            bbox = [bbox[0].min(bbox[0] + s.g[0] - reach), bbox[1].min(bbox[1] + s.g[1] - reach), bbox[2].max(bbox[2] + s.g[0] + reach), bbox[3].max(bbox[3] + s.g[1] + reach)];
        }
        if !st.outline.style.is_empty() && st.outline.style != "none" && st.outline.width > 0.0 {
            self.note("outline: not painted");
        }
        let bbox = self.clamp_bbox(bbox, true);
        let kind = Kind::Box(BoxItem {
            r: rect,
            rad: [0, 1, 2, 3].map(|i| st.border_radius[i] as f32),
            shadows,
            bg: parse_color(&st.background_color),
            bgi,
            bw,
            bs_on,
            bc,
        });
        let op = st.opacity as f32 * self.gop;
        let hash = self.next_hash(owner, "box", content_salt(&kind, bbox, self.clip.paint, op));
        self.items.push(Arc::new(Item { hash, bbox, op, clip: self.clip.paint, clip_c: self.clip.clip_c(), cy: self.clip.cy(r[1]), kind, xf: Transform::default(), gop: 1.0, owner: Some(owner.to_string()) }));
    }

    /// An inline SVG in `r`: the same item the V3 captures carry (`k:"s"`), so the painter
    /// rasterizes it through resvg exactly as it does a captured icon. SVG blits are NOT clipped
    /// by the item clip (the painter blits them unclipped, like the captured ones), so the bbox is
    /// the rect itself clamped to the viewport.
    /// A decoded bitmap in `r` (the captured `k:"i"` item): `paint_img` paints it with the same
    /// bilinear filter `#pop .eventmap img` gets from WebKit's `object-fit:contain` blit, and the
    /// bbox is the rect itself (a bitmap never paints outside its box).
    /// OT7: an image at an explicit OPACITY — the radar's 180 ms cross-fade draws the incoming
    /// frame's picture at `op < 1` over the outgoing one (`touch-radar.css:25-27`). Identical to
    /// [`push_img`] at `op == 1.0`.
    pub fn push_img_op(&mut self, r: Rect, px: std::sync::Arc<tiny_skia::Pixmap>, own_op: f32, owner: &str) {
        let rect = [r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32];
        let bbox = self.clamp_bbox([rect[0], rect[1], rect[0] + rect[2], rect[1] + rect[3]], true);
        let kind = Kind::Img(ImgItem { r: rect, img: ImgSrc::Ok(px), from_ref: false });
        let op = own_op * self.gop;
        let hash = self.next_hash(owner, "img", content_salt(&kind, bbox, self.clip.paint, op));
        self.items.push(Arc::new(Item { hash, bbox, op, clip: self.clip.paint, clip_c: self.clip.clip_c(), cy: self.clip.cy(r[1]), kind, xf: Transform::default(), gop: 1.0, owner: Some(owner.to_string()) }));
    }

    pub fn push_img(&mut self, r: Rect, px: std::sync::Arc<tiny_skia::Pixmap>, owner: &str) {
        let rect = [r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32];
        let bbox = self.clamp_bbox([rect[0], rect[1], rect[0] + rect[2], rect[1] + rect[3]], true);
        let kind = Kind::Img(ImgItem { r: rect, img: ImgSrc::Ok(px), from_ref: false });
        let op = self.gop;
        let hash = self.next_hash(owner, "img", content_salt(&kind, bbox, self.clip.paint, op));
        self.items.push(Arc::new(Item { hash, bbox, op, clip: self.clip.paint, clip_c: self.clip.clip_c(), cy: self.clip.cy(r[1]), kind, xf: Transform::default(), gop: 1.0, owner: Some(owner.to_string()) }));
    }

    pub fn push_svg(&mut self, r: Rect, svg: &str, owner: &str) {
        self.push_svg_op(r, svg, 1.0, owner);
    }

    /// The same SVG item at a CSS `opacity` other than 1. The painter blits the rasterized layer
    /// with `PixmapPaint::opacity` (`render/media.rs:68`), i.e. GROUP opacity — exactly what the
    /// browser does for the flat decor art (`control-visual-style.css:16`, `.46`/`.30`).
    pub fn push_svg_op(&mut self, r: Rect, svg: &str, op: f32, owner: &str) {
        let rect = [r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32];
        let bbox = self.clamp_bbox([rect[0], rect[1], rect[0] + rect[2], rect[1] + rect[3]], false);
        let kind = Kind::Svg(SvgItem { r: rect, svg: svg.to_string(), svg_hash: hash_str(svg) });
        let op = op * self.gop;
        let hash = self.next_hash(owner, "svg", content_salt(&kind, bbox, self.clip.paint, op));
        self.items.push(Arc::new(Item { hash, bbox, op, clip: self.clip.paint, clip_c: self.clip.clip_c(), cy: self.clip.cy(r[1]), kind, xf: Transform::default(), gop: 1.0, owner: Some(owner.to_string()) }));
    }

    /// A text run: `r` is the run's LINE BOX (`[x, line-top, available-width, line-height]`).
    /// Glyph boxes come from the T2 measurements (caret positions), so measurement and painting
    /// cannot diverge; the run is handed to the painter with its source characters, which rebuilds
    /// sub-pixel pens from the SAME shaped advances (kerning on) anchored at `r.x`.
    /// `text-overflow: ellipsis` truncates at `r.x + r.w` (the painter appends `…`).
    ///
    /// FX47 (P9/P12): measures ONCE (`measure_cached`) and hands the metrics straight to
    /// [`push_text_measured`](Self::push_text_measured). A caller that already has the metrics (a
    /// centred run, a fitted label) must call `push_text_measured` itself — a run measured twice
    /// pays two text+stack hashes and two cache probes for the same numbers.
    pub fn push_text(&mut self, r: Rect, text: &str, st: &PaintStyle, rp: &mut Replay, owner: &str) {
        if text.is_empty() || st.display == "none" || st.visibility == "hidden" { return; }
        let m = rp.measure_cached(text, &st.font.family, st.font.weight_num(), st.font.size as f32, st.font.letter_spacing as f32);
        self.push_text_measured(r, text, st, rp, &m, owner);
    }

    /// The same run, already measured. `m` must be the `measure_cached` result for exactly this
    /// `(text, family, weight, px, letter-spacing)` — the caller's guarantee, the same one
    /// `measure_cached` documents.
    ///
    /// FX47 (P9): the per-run heap churn is gone where `TextItem` allows it. The caret list is
    /// BORROWED from the metrics (it was cloned per run only to be re-anchored on the mono-hint
    /// path, which is the one case that still copies), the pen list is borrowed from the caret list
    /// on a cluster-free run, and the weight is read off the style once (no `parse` per run). The
    /// remaining allocations are the ones the item OWNS: `stack`, `src` (chars), `glyphs`, `idx`.
    pub fn push_text_measured(&mut self, r: Rect, text: &str, st: &PaintStyle, rp: &mut Replay, m: &TextMetrics, owner: &str) {
        if text.is_empty() || st.display == "none" || st.visibility == "hidden" { return; }
        let stack = st.font.family.clone();
        let weight = st.font.weight_num();
        let px = st.font.size as f32;
        let ls = st.font.letter_spacing as f32;
        let chars: Vec<char> = text.chars().collect();
        // WebKit hints a UNIFORM-PITCH face's advances to whole CSS px, while the shaped caret
        // positions carry the sub-pixel advances: on a mono run the two drift by up to a pixel
        // per character. Re-anchor such a run on rounded advances and let the painter place the
        // glyphs at those pens (`has_idx` off disables its shaped reflow).
        let mut caret: Cow<[f32]> = Cow::Borrowed(&m.caret[..]);
        let mut hinted = false;
        if caret.len() >= 3 {
            let adv = caret[1] - caret[0]; // first grapheme advance, letter-spacing included
            let uniform = caret.windows(2).all(|w| ((w[1] - w[0]) - adv).abs() < 0.02);
            if uniform && (adv - ls - (adv - ls).round()).abs() > 0.01 {
                let step = (adv - ls).round() + ls;
                let mut own = caret.into_owned();
                for (k, c) in own.iter_mut().enumerate() { *c = k as f32 * step; }
                caret = Cow::Owned(own);
                hinted = true;
            }
        }
        // WebKit puts a run on its LINE-BOX baseline: lineTop + halfLeading + the face's *unrounded*
        // ascent, rounded once. The painter centres the run in its rect using the ROUNDED
        // ascent/descent, so a rect of exactly those metrics (or the CSS line box) can land 1px
        // off. The rule is shared with the scroll shift (`reanchor::line_h`), which re-asks it at
        // the run's new y instead of keeping the height this build chose.
        let lh = r[3] as f32;
        let rh = reanchor::line_h(r[1], r[3], m.ascent, m.descent);
        // FX39: `caret` is one entry per GRAPHEME boundary, so it cannot be indexed per CHAR (a
        // combining mark / VS16 / flag / ZWJ cluster has more chars than carets and used to panic
        // here). A cluster-free run gets its carets back verbatim, bit for bit.
        let pen = text_pens::char_pens(rp, m, &caret, &chars, &stack, weight, px, ls);
        let mut glyphs = Vec::with_capacity(chars.len());
        let mut idx = Vec::with_capacity(chars.len());
        for (i, ch) in chars.iter().enumerate() {
            let x = r[0] as f32 + pen[i];
            let w = pen[i + 1] - pen[i];
            glyphs.push((*ch, x, r[1] as f32, w, rh));
            idx.push(i);
        }
        let ell = if st.font.text_overflow == "ellipsis" && m.width > r[2] as f32 { Some(r[0] as f32 + r[2] as f32) } else { None };
        let pad = px.max(8.0);
        let mut u = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for &(_, x, y, w, h) in &glyphs {
            u = [u[0].min(x - pad), u[1].min(y - pad), u[2].max(x + w + pad), u[3].max(y + h + pad)];
        }
        let bbox = self.clamp_bbox(u, true);
        let kind = Kind::Text(TextItem {
            stack, weight, px, ls,
            c: parse_color(&st.color),
            glyphs, idx, has_idx: !hinted, src: Some(chars), ell, lh, asc: m.ascent, desc: m.descent,
        });
        let op = st.opacity as f32 * self.gop;
        let hash = self.next_hash(owner, "text", content_salt(&kind, bbox, self.clip.paint, op));
        self.items.push(Arc::new(Item { hash, bbox, op, clip: self.clip.paint, clip_c: self.clip.clip_c(), cy: self.clip.cy(r[1]), kind, xf: Transform::default(), gop: 1.0, owner: Some(owner.to_string()) }));
    }

    /// The PRE-FX47 `push_text` body, kept verbatim as the equivalence oracle for
    /// `tests/fx47_scene_equiv.rs`: same item hash, same bbox, same glyphs — it clones the caret
    /// list, re-parses the weight and collects the pens instead of borrowing them.
    pub fn push_text_reference(&mut self, r: Rect, text: &str, st: &PaintStyle, rp: &mut Replay, owner: &str) {
        if text.is_empty() || st.display == "none" || st.visibility == "hidden" { return; }
        let stack = st.font.family.clone();
        let weight = st.font.weight.parse::<u32>().unwrap_or(400);
        let px = st.font.size as f32;
        let ls = st.font.letter_spacing as f32;
        let m = rp.measure_cached(text, &stack, weight, px, ls);
        let chars: Vec<char> = text.chars().collect();
        let mut caret = m.caret.clone();
        let mut hinted = false;
        if caret.len() >= 3 {
            let adv = caret[1] - caret[0];
            let uniform = caret.windows(2).all(|w| ((w[1] - w[0]) - adv).abs() < 0.02);
            if uniform && (adv - ls - (adv - ls).round()).abs() > 0.01 {
                let step = (adv - ls).round() + ls;
                for (k, c) in caret.iter_mut().enumerate() { *c = k as f32 * step; }
                hinted = true;
            }
        }
        let lh = r[3] as f32;
        let rh = reanchor::line_h(r[1], r[3], m.ascent, m.descent);
        let pen = text_pens::char_pens_vec(rp, &m, &caret, &chars, &stack, weight, px, ls);
        let mut glyphs = Vec::with_capacity(chars.len());
        let mut idx = Vec::with_capacity(chars.len());
        for (i, ch) in chars.iter().enumerate() {
            let x = r[0] as f32 + pen[i];
            let w = pen[i + 1] - pen[i];
            glyphs.push((*ch, x, r[1] as f32, w, rh));
            idx.push(i);
        }
        let ell = if st.font.text_overflow == "ellipsis" && m.width > r[2] as f32 { Some(r[0] as f32 + r[2] as f32) } else { None };
        let pad = px.max(8.0);
        let mut u = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for &(_, x, y, w, h) in &glyphs {
            u = [u[0].min(x - pad), u[1].min(y - pad), u[2].max(x + w + pad), u[3].max(y + h + pad)];
        }
        let bbox = self.clamp_bbox(u, true);
        let kind = Kind::Text(TextItem {
            stack, weight, px, ls,
            c: parse_color(&st.color),
            glyphs, idx, has_idx: !hinted, src: Some(chars), ell, lh, asc: m.ascent, desc: m.descent,
        });
        let op = st.opacity as f32 * self.gop;
        let hash = self.next_hash(owner, "text", content_salt(&kind, bbox, self.clip.paint, op));
        self.items.push(Arc::new(Item { hash, bbox, op, clip: self.clip.paint, clip_c: self.clip.clip_c(), cy: self.clip.cy(r[1]), kind, xf: Transform::default(), gop: 1.0, owner: Some(owner.to_string()) }));
    }

    /// Consume the builder, handing back the painted items in paint order (a caller merging this
    /// region into a larger display list — `build_dashboard`).
    pub fn into_items(self) -> Vec<Arc<Item>> { self.items }

    /// Finish the display list. `body_bg` is the raw computed `background-color` of the page.
    pub fn finish(self, body_bg: &str) -> crate::render::Scene {
        crate::render::Scene { bg_raw: Some(body_bg.to_string()), bg: parse_color(body_bg), items: self.items, fades: Vec::new() }
    }
}
