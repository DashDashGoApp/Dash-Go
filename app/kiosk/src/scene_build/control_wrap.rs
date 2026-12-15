//! FX16 — the Control console's TEXT WRAP, split out of `scene_build/control_overview.rs` (400-line
//! guard) and made cheap: memoised per BUILD, and every candidate measured through the memoising
//! `measure_cached` instead of the uncached `measure`.
//!
//! The old loop re-shaped the WHOLE growing candidate line for every word (`O(words^2)` shaping,
//! every candidate a fresh `String` so the measurement cache could never hit) and the page's
//! measure-then-paint structure called it 4-8 times per description (`act_h` + `act`, dry pass +
//! paint pass, card frame + body). On the device's real Calendars page (14 rows) one build took
//! 158 ms on the rig release build — ~1.2 s on the Pi Zero 2 W — and a drag-scroll rebuilds the
//! console per motion event, which is what froze the device.
//!
//! Two changes, no layout change:
//! * [`wrap_text`] memoises each `(text, face, size, avail)` result on the painter, so the dry
//!   measuring pass, the paint pass, the card's frame measurement and `act_h`+`act` all share ONE
//!   wrap. One build of the 14-row page: 158 ms -> 12.9 ms, byte-identical display list.
//! * [`wrap_uncached`] keeps the ORIGINAL greedy rule verbatim (shape the real candidate, break
//!   when it is wider than `avail`), so break decisions cannot move; it only routes the measure
//!   through the per-build measurement cache.
//!
//! An additive-pen rewrite (measure each word once and add a space advance — the shape the FX16
//! brief suggested) was implemented and REJECTED: it does not reproduce the same breaks.
//! `measure(text).width` is the sum of the run's per-character advances, but a space's shaping is
//! context dependent — a run that STARTS with an out-of-face glyph shapes its next space as 9.88 px
//! at 15 px instead of 3.22 px — so a line drifts by up to 6.7 px and real breaks move (pinned by
//! `control_wrap_tests::a_naive_additive_pen_would_move_real_breaks`). Against the exact path with
//! the per-build memo in place the pen saved 1 ms of a 13 ms build, so there was nothing to buy.
use super::control::Painter;

/// Greedy word wrap: the lines 1.5.26's inline flow produces for `text` in `avail`.
pub(crate) fn wrap_text(p: &mut Painter, text: &str, family: &str, weight: u32, px: f64, avail: f64) -> Vec<String> {
    let key = wrap_key(text, family, weight, px, avail);
    if let Some(hit) = p.wrap_memo.get(&key) {
        return hit.clone();
    }
    let out = wrap_uncached(p, text, family, weight, px, avail);
    p.wrap_memo.insert(key, out.clone());
    out
}

/// The memo key: text + face + size + avail width (`hash_str` identity, the same assumption the
/// measurement cache makes).
pub(crate) fn wrap_key(text: &str, family: &str, weight: u32, px: f64, avail: f64) -> [u64; 4] {
    [
        crate::render::scene::hash_str(text),
        crate::render::scene::hash_str(family),
        (weight as u64) << 32 | f64::to_bits(px),
        f64::to_bits(avail),
    ]
}

/// [`wrap_text`] without the per-build memo: the original greedy rule, one CACHED measure per
/// candidate line.
pub(crate) fn wrap_uncached(p: &mut Painter, text: &str, family: &str, weight: u32, px: f64, avail: f64) -> Vec<String> {
    let mut out = Vec::new();
    if avail <= 1.0 {
        out.push(text.to_string());
        return out;
    }
    let mut line = String::new();
    for word in text.split(' ') {
        if line.is_empty() {
            line.push_str(word);
            continue;
        }
        let mut probe = String::with_capacity(line.len() + word.len() + 1);
        probe.push_str(&line);
        probe.push(' ');
        probe.push_str(word);
        let w = p.rp.measure_cached(&probe, family, weight, px as f32, 0.0).width as f64;
        if w > avail {
            out.push(std::mem::take(&mut line));
            line.push_str(word);
        } else {
            line = probe;
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}
