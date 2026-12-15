// Text placement: everything about a text item that does not depend on the pixels under it — face pick,
// shaped reflow of pen positions, ellipsis truncation, baseline/sub-pixel snapping — computed once per
// distinct item (keyed by its content hash) and replayed as plain glyph blits on every later paint.
use super::scene::TextItem;
use super::{snap_pen, Replay};

/// one glyph ready to blit: face, synthetic bold, glyph id, quarter-pixel phase, pen x (floored), baseline y
///
/// FX27d adds the glyph's COVERING BOX (`x0..x1` × `y0..y1`, frame coordinates): its advance span
/// plus a one-em margin on each side, which bounds the ink of every real glyph (a negative side
/// bearing, an italic overhang, a diacritic above the ascent). It is derived ONCE, here, from the
/// pens this run carries — never re-derived per blit — and is only read by the damage-band cull.
#[derive(Clone, Copy)]
pub(crate) struct Placed {
    pub fi: usize, pub bold: bool, pub gid: u16, pub sub: u8, pub x: i32, pub by: i32,
    pub x0: i32, pub x1: i32, pub y0: i32, pub y1: i32,
}
impl Placed {
    /// Does this glyph's covering box meet the integer rect `b`? Half-open, the rule every
    /// damage/blit test in the kiosk uses (`overpaint::meets`).
    pub(crate) fn meets(&self, b: [i32; 4]) -> bool {
        self.x1 > b[0] && self.x0 < b[2] && self.y1 > b[1] && self.y0 < b[3]
    }
}

pub(crate) struct TextRun {
    pub glyphs: Vec<Placed>,
    /// clip after ellipsis truncation
    pub clip: [f32; 4],
    pub missing: usize,
    pub reanchor: usize,
}

impl Replay {
    /// settings that change placement: a different value invalidates the run cache
    pub(crate) fn placement_key(&self) -> [u32; 8] {
        [self.reflow as u32, self.reflow_tol.to_bits(), self.bold_adv.to_bits(), self.xoff.to_bits(), self.yoff.to_bits(), self.subpx as u32, self.lig_fix as u32, self.subquant as u32]
    }

    pub(crate) fn build_run(&mut self, t: &TextItem, clip: [f32; 4]) -> TextRun {
        let (stack, weight, px) = (t.stack.as_str(), t.weight, t.px);
        let mut clip = clip;
        let mut reanchor = 0;
        let mut glyphs = t.glyphs.clone();
        // Engine range rects are integer-snapped in places; rebuild sub-pixel pen positions from
        // shaped advances (kerning on, like WebKit) + letter-spacing, anchored per line at the first glyph.
        if self.reflow && t.has_idx
            && let Some(chars) = &t.src {
                let (ls, idx) = (t.ls, &t.idx);
                let adv = self.run_advances(chars, stack, weight, px);
                let mut i = 0;
                while i < glyphs.len() {
                    let (y0, mut pen, mut ci) = (glyphs[i].2, glyphs[i].1, idx[i]);
                    let mut j = i;
                    while j < glyphs.len() && (glyphs[j].2 - y0).abs() < 0.5 {
                        while ci < idx[j] && ci < adv.len() { pen += adv[ci] + ls; ci += 1; }
                        if (pen - glyphs[j].1).abs() > self.reflow_tol { pen = glyphs[j].1; reanchor += 1; }
                        glyphs[j].1 = pen;
                        j += 1;
                    }
                    i = j;
                }
            }
        let mut ell_at: Option<(f32, f32, f32)> = None;
        if let Some(right) = t.ell {
            // text-overflow: ellipsis — keep glyphs that fit with "…", then draw "…"
            if let Some((fi, _)) = self.pick(stack, weight, '…') {
                let font = self.faces[fi].font;
                let gid = font.charmap().map('…');
                let ew = font.glyph_metrics(&[]).scale(px).advance_width(gid);
                let keep = glyphs.iter().take_while(|g| g.1 + g.3 <= right - ew + 0.5).count();
                let (nx, ny, nh) = if keep > 0 { let g = glyphs[keep - 1]; (g.1 + g.3, g.2, g.4) } else { (glyphs[0].1, glyphs[0].2, glyphs[0].4) };
                glyphs.truncate(keep);
                ell_at = Some((nx, ny, nh));
                clip[2] = clip[2].min(right + 1.0);
            }
        }
        if let Some((x, y, h)) = ell_at { glyphs.push(('…', x, y, 0.0, h)); }
        let mut out = Vec::with_capacity(glyphs.len());
        let mut missing = 0;
        // FX27d: the covering box's margin, one em on every side — wider than any side bearing or
        // ascent overshoot a real glyph has, so the band cull can only ever skip a glyph whose ink
        // misses the band, never one whose ink the frame would have kept.
        let em = px.ceil() as i32;
        for (ch, x, y, w, h) in glyphs {
            let Some((fi, bold)) = self.pick(stack, weight, ch) else { missing += 1; continue; };
            let font = self.faces[fi].font;
            let m = font.metrics(&[]).scale(px);
            let (asc, desc) = (m.ascent.round(), m.descent.round());
            // range rect = content area (ascent+descent of the *primary* font); centre ours in it
            let base = y + (h - (asc + desc)) / 2.0 + asc + self.yoff;
            let gid = font.charmap().map(ch);
            let x = x + self.xoff;
            let (xi, sub) = self.snap_pen(x);
            let by = base.round() as i32;
            out.push(Placed { fi, bold, gid, sub, x: xi, by,
                x0: xi - em, x1: xi + w.ceil() as i32 + em,
                y0: by - asc as i32 - em, y1: by + desc as i32 + em });
        }
        TextRun { glyphs: out, clip, missing, reanchor }
    }

    /// C-1 (G8 fit knob): pen x → (blit x, raster subpixel phase /4 px) under `subquant`
    /// (0 = quarter px — native default, the true phase; 1 = half px; 2 = whole px — pen rounded,
    /// phase always 0, the grid a bytecode-hinted integer-advance rasterizer lands on).
    /// `subpx = false` ignores `subquant` and rounds (the old parity comparison setting).
    pub(crate) fn snap_pen(&self, x: f32) -> (i32, u8) {
        snap_pen(self.subpx, self.subquant, x)
    }

    /// per-source-char advances: shaped with the primary face (kerning on), fallback faces for unmapped chars
    pub(crate) fn run_advances(&mut self, chars: &[char], stack: &str, weight: u32, px: f32) -> Vec<f32> {
        self.run_advance_info(chars, stack, weight, px).0.painted
    }

    /// One shaping pass, the per-character advance attribution the engine needs, plus the primary
    /// face index (the face the run's first non-space character resolved to — the face whose metrics
    /// define a run's ascent/descent/line_gap). Painting (`build_run`) and measurement (measure.rs)
    /// share this one font pick, one shaping pass and one synthetic-bold advance. Since T2d both
    /// attributions split multi-character clusters identically by default (`Replay.lig_fix`); the
    /// R0b first-character rule survives only behind `lig_fix = false` for the evidence harness.
    pub(crate) fn run_advance_info(&mut self, chars: &[char], stack: &str, weight: u32, px: f32) -> (RunAdvances, Option<usize>) {
        let plan = self.shape_plan(chars, stack, weight, px);
        (self.advances_from(&plan), plan.prim)
    }

    pub(crate) fn shape_plan(&mut self, chars: &[char], stack: &str, weight: u32, px: f32) -> ShapePlan {
        self.shape_plan_kern(chars, stack, weight, px, false)
    }

    /// The raw materials of one shaping pass (C5d3c): the per-character standalone advances, the
    /// shaped clusters with their glyph identity, and the primary-face/synthetic-bold pick.
    /// [`Replay::advances_from`] turns a plan back into the [`RunAdvances`] the engine consumes —
    /// byte-for-byte what `run_advance_info` produced before the split — and
    /// `measure.rs`'s sibling `prefix_widths` reuses the SAME plan to derive every string-prefix
    /// width of the piece from it, which is only sound because both read this one pass.
    /// `kern_off` clears the `kern` GPOS/AAT feature: swash builds every shaped advance as
    /// `(GPOS pair offset + unscaled hmtx) * (px/upem)` in one f32 chain, so with the pair
    /// offset off, a cluster's advance is exactly what the same cluster measures when the run
    /// ENDS there (no right context to kern against) — bit-identical, same code path.
    pub(crate) fn shape_plan_kern(&mut self, chars: &[char], stack: &str, weight: u32, px: f32, kern_off: bool) -> ShapePlan {
        let n = chars.len();
        let prim = chars.iter().find(|c| !c.is_whitespace()).and_then(|c| self.pick(stack, weight, *c));
        let Some((pi, synth)) = prim else { return ShapePlan { n, base: vec![0.0; n], cl: Vec::new(), sk: Vec::new(), prim: None, synth: false }; };
        let font = self.faces[pi].font;
        let s: String = chars.iter().collect();
        // byte offset -> char index
        let mut b2c = vec![0usize; s.len() + 1];
        for (ci, (bi, _)) in s.char_indices().enumerate() { b2c[bi] = ci; }
        // standalone (unshaped, unkerned) advance of every character, from the face that would paint
        // it: the fallback for characters the primary shaping does not place, and the weight used to
        // split a ligature's advance over its components
        let mut base = vec![0.0f32; n];
        for (ci, ch) in chars.iter().enumerate() {
            if let Some((fi, _)) = self.pick(stack, weight, *ch) {
                let f2 = self.faces[fi].font;
                base[ci] = f2.glyph_metrics(&[]).scale(px).advance_width(f2.charmap().map(*ch));
            }
        }
        let mut sh = self.shp.builder(font).size(px);
        if kern_off {
            sh = sh.features([swash::Setting { tag: swash::tag_from_bytes(b"kern"), value: 0 }]);
        }
        let mut sh = sh.build();
        sh.add_str(&s);
        // shaped clusters: (first char, one past last char, summed advance); a cluster spanning
        // more than one character is a ligature. `sk` records the spans of clusters the primary
        // face could NOT shape (a glyph id 0 anywhere in the cluster): the fallback rule only
        // holds to the end of such a cluster (prefix_widths).
        let mut cl = Vec::with_capacity(n);
        let mut sk = Vec::new();
        sh.shape_with(|c| {
            let e = c.source.end as usize;
            let (lo, hi) = (b2c[(c.source.start as usize).min(s.len())], if e >= s.len() { n } else { b2c[e] });
            let hi = hi.max(lo + 1).min(n.max(lo + 1));
            if c.glyphs.iter().any(|g| g.id == 0) {
                sk.push((lo, hi)); // unmapped in the primary face -> fallback
                return;
            }
            let a: f32 = c.glyphs.iter().map(|g| g.advance).sum();
            cl.push(Cluster { lo, hi, a });
        });
        ShapePlan { n, base, cl, sk, prim: Some(pi), synth }
    }

    /// The two advance attributions of a [`ShapePlan`], exactly the arithmetic `run_advance_info`
    /// has always used (kept verbatim by the C5d3c split so every width stays bit-stable).
    pub(crate) fn advances_from(&self, plan: &ShapePlan) -> RunAdvances {
        let n = plan.n;
        let mut out = RunAdvances::new(n);
        let cl = &plan.cl;
        let base = &plan.base;
        let synth = plan.synth;
        // `painted` keeps the R0b rule: only the cluster's first character is marked as shaped, so a
        // ligature's components keep their own advance too (the double count the goldens are blessed
        // under). `measured` marks every character the cluster covers as shaped and splits `a` over
        // them, which is what makes a measured width the sum of the run's actual glyphs.
        // `Replay.lig_fix` (T2d experiment knob) makes `painted` use the split attribution too,
        // removing the double count from painted pen positions.
        let (mut got_p, mut got_m) = (vec![false; n], vec![false; n]);
        for c in cl.iter() {
            let (lo, hi, a) = (c.lo, c.hi, c.a);
            if lo >= n { continue; }
            let span = lo..hi.min(n);
            let w: f32 = span.clone().map(|ci| base[ci]).sum();
            let split = |v: &mut Vec<f32>| {
                if w > 0.0 { for ci in span.clone() { v[ci] += a * base[ci] / w; } }
                else { let k = span.clone().count().max(1) as f32; for ci in span.clone() { v[ci] += a / k; } }
            };
            if self.lig_fix { split(&mut out.painted); for ci in span.clone() { got_p[ci] = true; } }
            else { out.painted[lo] += a; got_p[lo] = true; }
            split(&mut out.measured);
            for ci in span { got_m[ci] = true; }
        }
        for ci in 0..n {
            if !got_p[ci] { out.painted[ci] = base[ci]; }
            if !got_m[ci] { out.measured[ci] = base[ci]; }
        }
        if synth { for v in out.painted.iter_mut().chain(out.measured.iter_mut()) { *v += self.bold_adv; } }
        out
    }
}

/// One shaped cluster of a [`ShapePlan`]: the character span it covers and its summed advance.
pub(crate) struct Cluster { pub lo: usize, pub hi: usize, pub a: f32 }

/// The raw materials of one shaping pass (see [`Replay::shape_plan`]): everything
/// [`Replay::advances_from`] needs for the engine's two attributions, plus what
/// `measure.rs`'s `prefix_widths` needs to derive per-string-prefix widths from the SAME pass:
/// the per-character paint-face standalone advance `base` and its charmap glyph `gid0` (a lone
/// cluster glyph that is not the charmap glyph was made by GSUB, so its end-of-run advance is
/// not `base`), and `synth` (the synthetic-bold advance every measured char pays).
pub(crate) struct ShapePlan {
    pub n: usize,
    pub base: Vec<f32>,
    pub cl: Vec<Cluster>,
    /// spans of clusters the primary face could not shape (fallback attribution)
    pub sk: Vec<(usize, usize)>,
    pub prim: Option<usize>,
    pub synth: bool,
}

/// Per-character advances from one shaping pass (`run_advance_info`), in the two attributions the
/// engine history carries. A multi-character cluster (a ligature: swash applies the font's default
/// GSUB set, which includes `liga`/`clig`, as WebKit's `font-variant-ligatures: common` does) has one
/// advance for several characters, and the two views split it differently.
pub(crate) struct RunAdvances {
    /// Painted pen advances. At the T2d default (`Replay.lig_fix = true`) this is the cluster-split
    /// attribution identical to `measured`: every character the cluster covers is charged its share,
    /// so a painted pen never pays a ligature twice — WebKit pixel evidence with reflow snap
    /// disabled (tests/inkparity.rs: grocery txtMAD 2.024 vs 2.476 at 15 px). At `lig_fix = false`
    /// it keeps the superseded R0b rule: only the cluster's first character is marked as shaped, so
    /// a ligature's components keep their own advance too — a double count that the reflow snap
    /// masked in fixtures and that made `affairs` at 15 px ~3.5 px too wide at 15 px.
    pub painted: Vec<f32>,
    /// Cluster advance split over the characters it spans, proportional to their standalone advances:
    /// every shaped character is charged its own share, so the run's width is exactly the sum of its
    /// glyphs and a caret inside a ligature lands on the interpolated cluster position WebKit uses.
    /// Measurement (measure.rs) uses this; widths are correct by construction.
    pub measured: Vec<f32>,
}

impl RunAdvances {
    fn new(n: usize) -> Self { RunAdvances { painted: vec![0.0; n], measured: vec![0.0; n] } }
}
