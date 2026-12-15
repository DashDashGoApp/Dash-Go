//! FX101 — a value item's PLACEMENT is computed once, not on every paint.
//!
//! `paint_value` (form values, the clock, the rotating-message lane lines) re-derived the whole run on
//! every paint: a full swash SHAPING pass (`run_advances`), a face pick + metrics read + cmap lookup
//! per character, and for cap-referenced runs two extra `'0'` raster probes per character. The lane
//! is repainted ~47 times per message fade, the clock every second, with identical text each time —
//! only the colour and opacity move. On the dev device that was most of a fade step's "items" phase.
//!
//! [`VRuns`] keeps the placed glyphs — face, glyph id, subpixel phase, bold flag and the integer
//! pen/baseline — keyed by EVERY input the placement reads: the item's text, stack, weight, size,
//! letter spacing, box and alignment, plus the Replay's placement settings (`placement_key`), its
//! hinting switch and synthetic-bold divisor. A face swap clears it (`flush_face_caches`), the same
//! rule as the glyph and run caches. A paint then probes the glyph cache (`glyph`, which re-rasters
//! an evicted glyph exactly as before) and blits — the same calls, with the same arguments, in the
//! same order as the uncached body, so every pixel is the one it was. Gate:
//! `vrun::tests` (cached == uncached over colours, opacities, alignments and cap references).
use std::sync::Arc;

use super::scene::ValueItem;
use super::Replay;

/// One placed glyph: `(face, gid, subpixel phase, bold)` plus the blit origin.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct VGlyph { pub(super) fi: usize, pub(super) gid: u16, pub(super) sub: u8, pub(super) bold: bool, pub(super) x: i32, pub(super) by: i32 }

#[derive(PartialEq)]
struct Key { text: Vec<char>, stack: String, weight: u32, px: u32, ls: u32, r: [u32; 4], ta: Option<String>, pk: [u32; 8], hint: bool, emb: u32 }

impl Key {
    fn of(it: &ValueItem, r: &Replay) -> Key {
        Key { text: it.text.clone(), stack: it.stack.clone(), weight: it.weight, px: it.px.to_bits(), ls: it.ls.to_bits(),
            r: it.r.map(f32::to_bits), ta: it.ta.clone(), pk: r.placement_key(), hint: r.hint, emb: r.embolden_div.to_bits() }
    }
    fn matches(&self, it: &ValueItem, r: &Replay) -> bool {
        self.px == it.px.to_bits() && self.weight == it.weight && self.ls == it.ls.to_bits()
            && self.r == it.r.map(f32::to_bits) && self.text == it.text && self.stack == it.stack
            && self.ta == it.ta && self.pk == r.placement_key() && self.hint == r.hint && self.emb == r.embolden_div.to_bits()
    }
}

/// Most-recently-used first; a handful of value runs are live at once (clock runs, lane lines,
/// the open form's fields), so a short list beats any map.
#[derive(Default)]
pub(crate) struct VRuns { v: Vec<(Key, Arc<[VGlyph]>)> }

const CAP: usize = 48;

impl VRuns {
    pub(crate) fn clear(&mut self) { self.v.clear(); }
}

impl Replay {
    /// <input>/<textarea> value or placeholder: single line, vertically centred in the content box, text-align honoured.
    /// `ta` may carry a cap-top reference after a `|` (`"right|cap:y,h,px"`, FX2/D48): the run's
    /// baseline is then placed so its CAP top equals the cap top of a run of `px` laid out by this
    /// same rule in a box at `y` of height `h` — the clock's seconds top-align with `HH:MM`.
    pub(crate) fn paint_value(&mut self, it: &ValueItem, op: f32, clip: [f32; 4]) {
        let glyphs = self.value_glyphs(it);
        for g in glyphs.iter() {
            let key = self.glyph(g.fi, it.px, g.gid, g.sub, g.bold);
            self.blit_glyph(key, g.x, g.by, it.c, op, clip);
            self.pc.input_glyphs += 1;
        }
    }

    /// The item's placed glyphs: the cached placement (moved to the front, most-recently-used
    /// first) or a fresh one. FX103: the fade's ink map makes the same lookup per step, so the list's
    /// order is the one `paint_value` would leave, and a cleared list (a face swap) hands back a NEW
    /// `Arc` — the identity the ink map is keyed by.
    pub(crate) fn value_glyphs(&mut self, it: &ValueItem) -> Arc<[VGlyph]> {
        let hit = self.vruns.v.iter().position(|(k, _)| k.matches(it, self));
        match hit {
            Some(i) => {
                let e = self.vruns.v.remove(i);
                let g = e.1.clone();
                self.vruns.v.insert(0, e);
                g
            }
            None => {
                let g: Arc<[VGlyph]> = self.place_value(it).into();
                self.vruns.v.insert(0, (Key::of(it, self), g.clone()));
                self.vruns.v.truncate(CAP);
                g
            }
        }
    }

    /// The pre-FX101 body of `paint_value` with the blit taken out: every glyph it would have blitted,
    /// in order, with the exact arguments.
    pub(crate) fn place_value(&mut self, it: &ValueItem) -> Vec<VGlyph> {
        let r = it.r;
        let (stack, weight, px, ls) = (it.stack.as_str(), it.weight, it.px, it.ls);
        let text = &it.text;
        let adv = self.run_advances(text, stack, weight, px);
        let total: f32 = adv.iter().map(|a| a + ls).sum();
        let (ta, cap_ref) = super::media::split_ta(it.ta.as_deref());
        let mut pen = match ta { Some("center") => r[0] + (r[2] - total) / 2.0, Some("right") | Some("end") => r[0] + r[2] - total, _ => r[0] };
        let mut out = Vec::with_capacity(text.len());
        for (i, ch) in text.iter().enumerate() {
            if !ch.is_whitespace()
                && let Some((fi, bold)) = self.pick(stack, weight, *ch) {
                    let font = self.faces[fi].font;
                    let m = font.metrics(&[]).scale(px);
                    let base = match cap_ref {
                        Some([ry, rh, rpx]) => {
                            // digit '0' raster tops (px above the baseline) in this face, both sizes:
                            // DejaVu's OS/2 v1 table carries no capHeight, so the ink is the measure
                            let mr = font.metrics(&[]).scale(rpx);
                            let rb = (ry + (rh - (mr.ascent.round() + mr.descent.round())) / 2.0 + mr.ascent.round()).round();
                            let g0 = font.charmap().map('0');
                            let (kr, ko) = (self.glyph(fi, rpx, g0, 0, bold), self.glyph(fi, px, g0, 0, bold));
                            // FX41 (R9): no `map[&key]` panic — a raster a 1-byte budget evicted
                            // falls back to the plain centred baseline below.
                            match (self.gc.map.get(&kr).map(|e| e.v.1), self.gc.map.get(&ko).map(|e| e.v.1)) {
                                (Some(tr), Some(to)) => rb - tr as f32 + to as f32,
                                _ => r[1] + (r[3] - (m.ascent.round() + m.descent.round())) / 2.0 + m.ascent.round(),
                            }
                        }
                        None => r[1] + (r[3] - (m.ascent.round() + m.descent.round())) / 2.0 + m.ascent.round(),
                    };
                    let gid = font.charmap().map(*ch);
                    let xi = pen.floor(); let sub = ((pen - xi) * 4.0).round() as u8;
                    let (xi, sub) = if sub == 4 { (xi + 1.0, 0) } else { (xi, sub) };
                    out.push(VGlyph { fi, gid, sub, bold, x: xi as i32, by: base.round() as i32 });
                }
            pen += adv[i] + ls;
        }
        out
    }
}

#[cfg(test)]
#[path = "vrun_tests.rs"]
mod tests;
