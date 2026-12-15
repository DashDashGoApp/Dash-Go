//! FX39 — per-CHARACTER pen positions for a measured text run.
//!
//! `TextMetrics.caret` holds one entry per GRAPHEME boundary (`render/measure.rs`: `caret.len() ==
//! graphemes + 1`), because that is the list the caret model indexes. `Builder::push_text` walks the
//! run's CHARS instead — one glyph box per char is what the painter blits — so its pens have to be
//! per-char. For a run that is one grapheme per character the two lists are the same numbers
//! (`caret[i]` IS the pen of char `i`, bit for bit) and [`char_pens`] hands `caret` back VERBATIM;
//! for a run that holds a multi-char grapheme — a combining mark, a variation selector, a flag's
//! regional-indicator pair, a ZWJ family — the old `caret[i]`/`caret[i + 1]` walk read past the end
//! of the caret list and panicked the frame loop. Those runs re-derive their pens from the SAME
//! shaped per-character advances `measure` summed (`run_advance_info().measured`), so a pen is
//! still measurement and not a second opinion (one extra shaping pass, only on a cluster run).
use std::borrow::Cow;

use crate::render::{Replay, TextMetrics};

/// Run-local pen x of every character plus the end pen: `chars.len() + 1` entries, `pens[0] == 0.0`
/// and `pens[chars.len()] ==` the run's measured width. `caret` is `TextMetrics.caret` as the
/// caller has it (a uniform-pitch run may already have re-anchored it, `push_text`'s hint path).
///
/// FX47 (P9): a cluster-free run — every run in the shipped UI — hands `caret` back BORROWED, so
/// the pen list costs no allocation and no copy. Only a multi-char grapheme run (one extra shaping
/// pass) and the caller-owned hint path allocate.
pub fn char_pens<'a>(rp: &mut Replay, m: &'a TextMetrics, caret: &'a [f32], chars: &[char], stack: &str, weight: u32, px: f32, ls: f32) -> Cow<'a, [f32]> {
    if caret.len() == chars.len() + 1 { return Cow::Borrowed(caret); }
    let (adv, _) = rp.run_advance_info(chars, stack, weight, px);
    if adv.measured.len() != chars.len() { return Cow::Owned(grapheme_pens(m, caret, chars)); }
    let mut acc = Vec::with_capacity(chars.len() + 1);
    acc.push(0.0);
    for i in 0..chars.len() { acc.push(acc[i] + adv.measured[i] + ls); }
    Cow::Owned(acc)
}

/// The PRE-FX47 pen list: always an owned `Vec` (kept for `Builder::push_text_reference`, the
/// equivalence oracle in `tests/fx47_scene_equiv.rs`).
pub fn char_pens_vec(rp: &mut Replay, m: &TextMetrics, caret: &[f32], chars: &[char], stack: &str, weight: u32, px: f32, ls: f32) -> Vec<f32> {
    if caret.len() == chars.len() + 1 { return caret.to_vec(); }
    let (adv, _) = rp.run_advance_info(chars, stack, weight, px);
    if adv.measured.len() != chars.len() { return grapheme_pens(m, caret, chars); }
    let mut acc = Vec::with_capacity(chars.len() + 1);
    acc.push(0.0);
    for i in 0..chars.len() { acc.push(acc[i] + adv.measured[i] + ls); }
    acc
}

/// Last resort, when the shaping pass disagrees with the char list (never the case today, but this
/// function must be total: a bad index here IS the crash this module exists to remove). Every char
/// of a grapheme keeps that grapheme's span: the characters inside it share its start pen, and the
/// grapheme's last character carries its end pen, so no width is ever negative.
fn grapheme_pens(m: &TextMetrics, _caret: &[f32], chars: &[char]) -> Vec<f32> {
    let g = m.graphemes();
    let mut pens = Vec::with_capacity(chars.len() + 1);
    let mut i = 0usize;
    while i < chars.len() {
        let b = m.boundary_at_char(i);
        // the grapheme's last character index (the next boundary, clamped to the run)
        let end = m.boundaries.get(b + 1).map_or(chars.len(), |&e| (e as usize).min(chars.len()));
        let (lo, hi) = (m.caret_x(b.min(g)), m.caret_x((b + 1).min(g)));
        for k in i..end { pens.push(if k + 1 == end { hi } else { lo }); }
        i = end.max(i + 1);
    }
    pens.push(m.caret_x(g));
    pens
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pen list is the caret list, verbatim, whenever the run has no cluster — the property the
    /// byte-identity gate in `tests/fx39_text_clusters.rs` asserts through the builder.
    #[test]
    fn a_one_grapheme_per_char_run_is_the_caret_list() {
        let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
        let mut rp = Replay::new(crate::render::load_faces(&dir));
        let stack = "\"Libre Franklin\", \"Libre Franklin Fallback\", system-ui, \"DejaVu Sans\", sans-serif";
        for text in ["55:81", "affairs official", "high 47\u{b0} low 31\u{b0}"] {
            let chars: Vec<char> = text.chars().collect();
            let m = rp.measure(text, stack, 400, 16.0, 0.0);
            let pens = char_pens(&mut rp, &m, &m.caret, &chars, stack, 400, 16.0, 0.0);
            assert_eq!(&pens[..], &m.caret[..], "{text:?}: a cluster-free run must keep its measured carets");
        }
    }

    /// A cluster run gets one pen per char, monotone, ending at the measured width.
    #[test]
    fn a_cluster_run_gets_one_pen_per_char() {
        let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
        let mut rp = Replay::new(crate::render::load_faces(&dir));
        let stack = "\"Libre Franklin\", \"Libre Franklin Fallback\", system-ui, \"DejaVu Sans\", sans-serif";
        for text in ["Caf\u{65}\u{301}", "I \u{2764}\u{fe0f} you", "\u{1F1EE}\u{1F1F9}"] {
            let chars: Vec<char> = text.chars().collect();
            let m = rp.measure(text, stack, 400, 16.0, 0.0);
            assert!(m.graphemes() < chars.len(), "{text:?}: the case must hold a cluster");
            let pens = char_pens(&mut rp, &m, &m.caret, &chars, stack, 400, 16.0, 0.0);
            assert_eq!(pens.len(), chars.len() + 1, "{text:?}");
            assert_eq!(pens[0], 0.0, "{text:?}");
            assert!((pens[chars.len()] - m.width).abs() < 1e-3, "{text:?}: end pen {} vs width {}", pens[chars.len()], m.width);
            assert!(pens.windows(2).all(|w| w[1] >= w[0]), "{text:?}: pens go backwards: {pens:?}");
        }
    }
}
