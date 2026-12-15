//! F22d — two seams the three Display bodies share: a run placed so its INK starts at the line box
//! top the capture reports (`scene_dump.js`'s glyph `y` is the line box, `Painter::run` centres on
//! ascent+descent), and a shaped run width for a flex item that sizes to its max-content text.
use crate::visual::styles::PaintStyle;

use super::control::Painter;

/// `(ascent + descent)` of the face `st` resolves to, in px.
fn ink(p: &mut Painter, text: &str, st: &PaintStyle) -> f64 {
    let weight = st.font.weight.parse::<u32>().unwrap_or(400);
    let m = p.rp.measure_cached(text, &st.font.family, weight, st.font.size as f32, st.font.letter_spacing as f32);
    (m.ascent + m.descent) as f64
}

/// One text run on a line box whose TOP is `line_top`: the run's rect is shifted up by the face's
/// own half-leading so the first glyph lands exactly on the reference's line top.
#[allow(clippy::too_many_arguments)]
pub(crate) fn line_run(p: &mut Painter, x: f64, line_top: f64, w: f64, lh: f64, text: &str, st: &PaintStyle, key: &str) {
    let gh = ink(p, text, st);
    let top = line_top - (lh - gh) / 2.0;
    p.run([x, top, w, lh], text, st, key);
}

/// One text run whose rect already IS a line box: the rect is shifted up by the face's half-leading
/// so the first glyph lands on the reference's line top. `Rect` is `[x, line_top, w, line_h]`.
pub(crate) fn run_rect(p: &mut Painter, r: [f64; 4], text: &str, st: &PaintStyle, key: &str) {
    let gh = ink(p, text, st);
    p.run([r[0], r[1] - (r[3] - gh) / 2.0, r[2], r[3]], text, st, key);
}

/// The shaped width of one run's text (caret end) — the flex head's / button's max-content box.
pub(crate) fn run_width(p: &mut Painter, text: &str, st: &PaintStyle) -> f64 {
    let weight = st.font.weight.parse::<u32>().unwrap_or(400);
    let m = p.rp.measure_cached(text, &st.font.family, weight, st.font.size as f32, st.font.letter_spacing as f32);
    m.caret.last().copied().unwrap_or(0.0) as f64
}

/// A centred single-line run on a line box whose top is `line_top` (`.cbtn` centres its label).
pub(crate) fn centred_line(p: &mut Painter, x: f64, w: f64, line_top: f64, lh: f64, text: &str, st: &PaintStyle, key: &str) {
    let gh = ink(p, text, st);
    let tw = run_width(p, text, st);
    p.run([x + (w - tw) / 2.0, line_top - (lh - gh) / 2.0, tw.max(1.0), lh], text, st, key);
}
