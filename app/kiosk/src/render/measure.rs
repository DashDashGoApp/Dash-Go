// Measure(text, face, px) — plan T2c: text measurement as a first-class result, never per frame.
//
// The web layout reads ~74 element-rect/style measurements (T2 font matrix §6) and every one of them
// is a function of (text, font stack, weight, px, letter-spacing). Here that function is first class:
// `Replay::measure` returns a `TextMetrics` (run width, ascent/descent/line_gap, and the caret x at
// every grapheme boundary) and `Replay::measure_cached` memoises it in a byte-budgeted LRU, so a
// widget measures once per text change and reads numbers afterwards.
//
// Measurement and painting cannot diverge: the per-character advances come from `Replay::run_advances`
// (textrun.rs) — the same primary-face pick, the same swash shaping with kerning on and liga/clig off,
// the same per-glyph fallback and the same +`bold_adv` synthetic-bold advance the placed runs use.
// What measurement does NOT share with painting is the reflow re-anchoring to WebKit's recorded glyph
// x (that is a capture-parity correction for the oracle, not a text metric) and rasterization at all:
// `measure` touches no pixmap, no glyph cache and no target.
//
// Graphemes: no segmentation crate is added (Cargo.lock is pinned). `grapheme_boundaries` implements
// the UAX#29 rules that matter here — a break between every pair of characters EXCEPT before a
// combining mark (Mn/Me/Mc, compact range table below), a variation selector or an emoji modifier;
// around ZWJ (never breaks, and the character after a ZWJ joins); between the two regional
// indicators of a pair; and for CR LF (one grapheme). Documented deviations from full UAX#29: no
// Prepend/ExtendOther/Gazelle emoji ZWJ-sequence tables, no Hangul L*V*T* jamo joining, and
// Control×LF/CR rules are simplified (a control always breaks). Consequence: a combining sequence in
// a script whose marks are outside the table, or a Hangul syllable typed as decomposed jamo, gets a
// caret per code point instead of per syllable. Nothing in Dash-Go's own UI strings or the OSK input
// modes (Latin/digits/punctuation, matrix §7) is affected; user CJK composes per code point, which
// still places the caret between visible glyphs — the same granularity the 1.5.26 web kiosk offered
// (it had no caret at all: append-at-end only, matrix §7/§8.1).
use std::sync::Arc;

use super::scene::hash_str;
use super::Replay;

/// One measured text run: `Measure(text, face, px)` as data (plan T2c).
///
/// All offsets are run-local (0 = the run's start pen position) and in CSS px. Single logical line:
/// measurement never wraps (wrapping is T3 layout's job; it calls `measure` per candidate line).
#[derive(Clone, Debug, PartialEq)]
pub struct TextMetrics {
    /// advance sum of every character plus letter-spacing after every character INCLUDING the last
    /// (CSS applies `letter-spacing` after each character; WebKit includes the trailing one in the
    /// inline box width, so the run's measured width does too — matrix §4 letter-spacing table).
    pub width: f32,
    /// ascent of the primary face (the face the run's first non-space character resolves to), scaled
    /// to `px`, unrounded. The paint path rounds these when centring a run in its WebKit content-area
    /// rect (textrun.rs `build_run`); measurement keeps the exact numbers for layout/caret use.
    pub ascent: f32,
    /// descent of the primary face, px, unrounded, positive below the baseline.
    pub descent: f32,
    /// default line gap of the primary face (hhea `lineGap`), px, unrounded.
    pub line_gap: f32,
    /// caret x at every grapheme boundary: `caret[0] == 0.0`, `caret[graphemes] == width`, strictly
    /// non-decreasing (zero-advance glyphs, e.g. a ZWJ-only cluster, share a position). Feeds the K1
    /// caret model (plan T4): draw at `caret[b]`, hit-test with [`hit_test`].
    pub caret: Vec<f32>,
    /// character index of every grapheme start (0 and the first character of every grapheme), same
    /// length as `caret`. Maps a text cursor position in characters (what an editor buffer holds) to
    /// a caret boundary: [`TextMetrics::boundary_at_char`].
    pub boundaries: Vec<u32>,
}

/// The advance width a run is PAINTED at (FB1-A). `Builder::push_text` re-anchors a
/// uniform-pitch run on whole-px advances (WebKit hints the shipped mono face that way), so its
/// glyph pens end at `round(adv) * n`, not at the shaped `width`. Layout that must abut such a
/// run (the clock's `sup.ss` pen) has to use the same number the painter ends at.
pub fn painted_width(m: &TextMetrics, ls: f32) -> f32 {
    let caret = &m.caret;
    if caret.len() >= 3 {
        let adv = caret[1] - caret[0];
        let uniform = caret.windows(2).all(|w| ((w[1] - w[0]) - adv).abs() < 0.02);
        if uniform && (adv - ls - (adv - ls).round()).abs() > 0.01 {
            return ((adv - ls).round() + ls) * (caret.len() - 1) as f32;
        }
    }
    m.width
}

impl TextMetrics {
    /// Number of grapheme boundaries = caret positions minus the end position.
    pub fn graphemes(&self) -> usize { self.caret.len().saturating_sub(1) }
    /// Caret x for boundary `b` (clamped to the run).
    pub fn caret_x(&self, b: usize) -> f32 { self.caret[b.min(self.caret.len() - 1)] }
    /// The grapheme boundary holding character index `ci` (the caret before the grapheme that
    /// contains it). `ci` past the end clamps to the last boundary.
    pub fn boundary_at_char(&self, ci: usize) -> usize {
        self.boundaries.partition_point(|&b| (b as usize) <= ci).saturating_sub(1)
    }
    /// Content height of the run's line box from the primary face (ascent + descent).
    pub fn content_height(&self) -> f32 { self.ascent + self.descent }
}

/// Grapheme boundary indices over `chars` (UAX#29-lite, see the module header). Includes 0 and
/// `chars.len()`, strictly increasing.
pub fn grapheme_boundaries(chars: &[char]) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::with_capacity(chars.len() + 1);
    out.push(0);
    for i in 1..chars.len() {
        let (c, p) = (chars[i], chars[i - 1]);
        let mut brk = true;
        if c == '\u{200D}' || p == '\u{200D}' {
            brk = false; // ZWJ and the character after it never break
        } else if is_extend(c) {
            brk = false; // combining mark / variation selector / emoji modifier joins the base
        } else if is_ri(c) && is_ri(p) && out.last() == Some(&(i as u32 - 1)) {
            brk = false; // regional indicators pair up (one flag per two)
        } else if c == '\n' && p == '\r' {
            brk = false; // CRLF is one grapheme
        } else if is_control(c) || is_control(p) {
            brk = true; // controls and newlines break on both sides
        }
        if brk { out.push(i as u32); }
    }
    if !chars.is_empty() { out.push(chars.len() as u32); }
    out
}

/// Character attaches to the previous grapheme: combining marks (Mn/Me/Mc over the scripts Dash-Go
/// can realistically render — Latin/Greek/Cyrillic/Hebrew/Arabic/Indic/SE-Asian/Japanese, plus the
/// symbol and half-mark blocks), variation selectors U+FE00–FE0F and emoji modifiers U+1F3FB–1F3FF.
fn is_extend(c: char) -> bool {
    let u = c as u32;
    if (0xFE00..=0xFE0F).contains(&u) || (0x1F3FB..=0x1F3FF).contains(&u) { return true; }
    EXTEND_RANGES.binary_search_by(|&(lo, hi)| if hi < u { std::cmp::Ordering::Less } else if lo > u { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Equal }).is_ok()
}

/// (lo, hi) inclusive Mn/Me/Mc ranges, sorted and non-overlapping. Deliberately compact (plan T2c:
/// no dependency); see the module header for what is left out.
static EXTEND_RANGES: &[(u32, u32)] = &[
    (0x0300, 0x036F), (0x0483, 0x0489), (0x048D, 0x048F), (0x0591, 0x05BD), (0x05BF, 0x05BF),
    (0x05C1, 0x05C2), (0x05C4, 0x05C5), (0x05C7, 0x05C7), (0x0610, 0x061A), (0x064B, 0x065F),
    (0x0670, 0x0670), (0x06D6, 0x06DC), (0x06DF, 0x06E4), (0x06E7, 0x06E8), (0x06EA, 0x06ED),
    (0x0711, 0x0711), (0x0730, 0x074A), (0x07A6, 0x07B0), (0x0829, 0x082E), (0x0859, 0x085B),
    (0x0900, 0x0903), (0x093A, 0x094F), (0x0951, 0x0957), (0x0962, 0x0963), (0x0981, 0x0983),
    (0x09BC, 0x09BC), (0x09BE, 0x09CD), (0x09D7, 0x09D7), (0x09E2, 0x09E3), (0x0A01, 0x0A03),
    (0x0A3C, 0x0A51), (0x0A70, 0x0A71), (0x0A75, 0x0A75), (0x0A81, 0x0A83), (0x0ABC, 0x0ACD),
    (0x0AE2, 0x0AE3), (0x0B01, 0x0B03), (0x0B3C, 0x0B5C), (0x0B62, 0x0B63), (0x0B82, 0x0B82),
    (0x0BBE, 0x0BCD), (0x0BD7, 0x0BD7), (0x0C00, 0x0C03), (0x0C3C, 0x0C4D), (0x0C55, 0x0C56),
    (0x0C62, 0x0C63), (0x0C81, 0x0C83), (0x0CBC, 0x0CCD), (0x0CE2, 0x0CE3), (0x0D00, 0x0D03),
    (0x0D3B, 0x0D4D), (0x0D57, 0x0D57), (0x0D62, 0x0D63), (0x0D81, 0x0D83), (0x0DCA, 0x0DDF),
    (0x0DF2, 0x0DF3), (0x0E31, 0x0E31), (0x0E34, 0x0E3A), (0x0E47, 0x0E4E), (0x0EB1, 0x0EB1),
    (0x0EB4, 0x0EBC), (0x0EC8, 0x0ECD), (0x0F71, 0x0F84), (0x0F86, 0x0F87), (0x102B, 0x103E),
    (0x1056, 0x1059), (0x135D, 0x135F), (0x1712, 0x1714), (0x17B4, 0x17D3), (0x180B, 0x180D),
    (0x1AB0, 0x1AFF), (0x1DC0, 0x1DFF), (0x20D0, 0x20F0), (0x2CEF, 0x2CF1), (0x2D7F, 0x2D7F),
    (0x302A, 0x302F), (0x3099, 0x309C), (0xA66F, 0xA672), (0xFB1E, 0xFB1E), (0xFE20, 0xFE2F),
    (0x101FD, 0x101FD), (0x1D165, 0x1D169), (0x1D16D, 0x1D182), (0x1D185, 0x1D18B),
    (0x1D1AA, 0x1D1AD), (0xE0100, 0xE01EF),
];

fn is_ri(c: char) -> bool { (0x1F1E6..=0x1F1FF).contains(&(c as u32)) }
fn is_control(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{000B}' | '\u{000C}' | '\u{0085}') || (c as u32) < 0x20 || (0x7F..=0x9F).contains(&(c as u32))
}

/// x → the grapheme boundary nearest `x`, for tap-to-caret (plan T4 K1: "tap → caret to nearest
/// glyph boundary"). The boundary index is in 0..=graphemes.
///
/// Ties go RIGHT: a click exactly at the midpoint between two carets lands after the glyph, because
/// the left half of a glyph means x strictly before the midpoint — so a click that is not strictly in
/// the left half goes after it. This matches WebKit/Skia caret placement on a click (their hit
/// testing walks runs comparing `x` against successive glyph edges), and it makes the K1
/// delete-backward gesture behave: a tap in the left half of the last glyph puts the caret before it,
/// so ⌫ removes that glyph.
///
/// Outside the run the caret clamps: `x <= caret[0]` → 0 (leading letter-spacing and negative x both
/// place the caret at the start), `x >= width` → the end position.
pub fn hit_test(m: &TextMetrics, x: f32) -> usize {
    let c = &m.caret;
    if c.len() < 2 { return 0; }
    if x <= c[0] { return 0; }
    let last = c.len() - 1;
    if x >= c[last] { return last; }
    // first boundary whose caret x is strictly greater than x (>= 1 here)
    let hi = c.partition_point(|&v| v <= x);
    if hi >= c.len() { return last; }
    if x - c[hi - 1] >= c[hi] - x { hi } else { hi - 1 }
}

thread_local! {
    /// FX47 (P12): `measure_cached` calls on this thread. A per-thread `Cell` add (~1 ns) against a
    /// call that hashes the text and the font stack, and the witness the repeated-measure gate
    /// reads (`Replay` has no counter field of its own — `PaintCounts` must stay untouched by
    /// measure/prewarm, `tests/prewarm.rs`, `tests/measure.rs`).
    static MEASURE_CALLS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// FX47 (P12): how many `measure_cached` calls THIS thread has made since the counter was cleared.
pub fn measure_call_count() -> u64 { MEASURE_CALLS.with(|c| c.get()) }

/// FX47 (P12): reset [`measure_call_count`].
pub fn clear_measure_call_count() { MEASURE_CALLS.with(|c| c.set(0)); }

/// Measurement cache key: text content hash + stack hash + (weight, px, ls) bits.
///
/// The text identity is a 64-bit hash (same identity assumption the frame oracle already makes for
/// item hashes in scene.rs): a collision would hand back another string's metrics. At the kiosk's
/// working set (thousands of live strings) the birthday risk is ~1e-12 and the cost is one wrong
/// measurement until the entry is evicted, never a wrong pixel (measurement never paints).
pub(crate) fn measure_key(text: &str, stack: &str, weight: u32, px: f32, ls: f32) -> [u64; 4] {
    [hash_str(text), hash_str(stack), (weight as u64) << 32 | f32::to_bits(px) as u64, f32::to_bits(ls) as u64]
}

impl Replay {
    /// Measure a text run: font pick + shaping exactly as painting does them (shared `run_advances`,
    /// textrun.rs), no rasterization, no target, no state change. Pure with respect to the frame: it
    /// uses the shaping context only (a pure function of its inputs).
    ///
    /// `stack`/`weight` are the CSS font-family stack and font-weight, `px` the font size in px and
    /// `ls` the letter-spacing in px (CSS em values must be converted by the caller: `em * px`).
    /// The run is one logical line (no wrapping, no `text-transform` — the caller measures the text
    /// it is about to paint, after applying any transform itself).
    pub fn measure(&mut self, text: &str, stack: &str, weight: u32, px: f32, ls: f32) -> TextMetrics {
        let chars: Vec<char> = text.chars().collect();
        // the cluster-split attribution: a measured width is the sum of the run's actual glyphs
        let (adv, prim) = self.run_advance_info(&chars, stack, weight, px);
        let adv = adv.measured;
        let mut acc = vec![0.0f32; chars.len() + 1];
        for i in 0..chars.len() { acc[i + 1] = acc[i] + adv[i] + ls; }
        let boundaries = grapheme_boundaries(&chars);
        let caret: Vec<f32> = boundaries.iter().map(|&b| acc[b as usize]).collect();
        let width = acc[chars.len()];
        // Metrics family: the run's primary face; for a run with no non-space character (empty or
        // whitespace-only text — an empty field still needs a caret height) fall back to the family
        // the stack resolves for '0', which every face in the chain maps, i.e. the stack's own family.
        let face = prim.or_else(|| self.pick(stack, weight, '0').map(|p| p.0));
        let (ascent, descent, line_gap) = match face {
            // swash names hhea lineGap `leading`
            Some(fi) => { let m = self.faces[fi].font.metrics(&[]).scale(px); (m.ascent, m.descent, m.leading) }
            None => (px, 0.0, 0.0),
        };
        TextMetrics { width, ascent, descent, line_gap, caret, boundaries }
    }

    /// `measure` memoised in the byte-budgeted measurement cache (cache.rs). Call this from widgets;
    /// `measure` directly only in tests (a reference pen) — since FX53 EVERY page-builder site is a
    /// `measure_cached` call: a page rebuilds with the same strings every frame/second/minute, so
    /// the second build is all hash lookups, and a fit search measures a size it will not ask for
    /// again only in tests. A cache hit is a hash lookup; a miss shapes once and stores.
    ///
    /// Deterministic: an evicted entry rebuilds byte-identically (the cache is a cost, never a look),
    /// so a measurement is a function of its key and of `bold_adv` — the one placement setting that
    /// changes advances; changing it drops the cache (same rule as the placed-run cache).
    pub fn measure_cached(&mut self, text: &str, stack: &str, weight: u32, px: f32, ls: f32) -> Arc<TextMetrics> {
        MEASURE_CALLS.with(|c| c.set(c.get() + 1));
        let mk = self.bold_adv.to_bits() as u64;
        if mk != self.measures_key { self.measures.clear(); self.measures_key = mk; }
        let key = measure_key(text, stack, weight, px, ls);
        // FX47 (P12): ONE probe. `touch` + `map[&key]` hashed the same key twice per hit, and a
        // page build asks this for every text run 2-3 times (`Painter::centred` -> `run` ->
        // `push_text`); the metrics now travel down instead (`push_text_measured`), so the call
        // itself is once per run as well.
        if let Some(m) = self.measures.get_touched(&key) { return m; }
        let m = Arc::new(self.measure(text, stack, weight, px, ls));
        self.measures.insert(key, m.clone());
        m
    }

    /// Measurement cache usage: (name, bytes held, entries, evictions so far).
    pub fn measure_cache_usage(&self) -> (&'static str, usize, usize, usize) {
        (self.measures.name, self.measures.bytes(), self.measures.map.len(), self.measures.evictions)
    }
    /// Forget measured runs (font/setting change: every measurement depends on the face list).
    pub fn drop_measurements(&mut self) { self.measures.clear(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Measurement and painting come from ONE shaping pass (textrun.rs `run_advance_info`): the
    /// measured width is the cluster-split advance sum plus letter-spacing after every character.
    /// Since T2d the painted pen uses the SAME split attribution by default (`Replay.lig_fix`); the
    /// R0b double count it replaces is asserted on behind the knob, so the old divergence stays on
    /// record and the new default is asserted not to carry it.
    #[test]
    fn measure_width_is_the_run_advance_sum() {
        let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
        let mut r = Replay::new(crate::render::load_faces(&dir));
        let mono = "\"DM Mono\", \"DM Mono Fallback\", \"DejaVu Sans Mono\", ui-monospace, monospace";
        let sans = "\"Libre Franklin\", \"Libre Franklin Fallback\", system-ui, \"DejaVu Sans\", sans-serif";
        for (text, stack) in [("55:81", mono), ("Work - Alex", mono), ("\u{2191} TODAY", mono), ("", mono), ("   ", mono), ("affairs official", sans)] {
            for (weight, px, ls) in [(600u32, 21.0f32, 1.155f32), (700, 23.0, 0.0), (400, 15.0, 0.0)] {
                let chars: Vec<char> = text.chars().collect();
                let m = r.measure(text, stack, weight, px, ls);
                let (adv, _) = r.run_advance_info(&chars, stack, weight, px);
                let sum: f32 = adv.measured.iter().sum::<f32>() + chars.len() as f32 * ls;
                assert!((m.width - sum).abs() < 1e-3, "{text:?} @{px}px ls {ls}: measure {} vs shaped {sum}", m.width);
                assert_eq!(m.graphemes(), chars.len(), "{text:?}: ASCII has one boundary per char");
                assert!((m.caret[m.graphemes()] - m.width).abs() < 1e-6, "{text:?}: last caret is the width");
                // even a run with no non-space character keeps the field's caret height
                assert!(m.ascent > 0.5 * px, "{text:?} @{px}px ascent {}", m.ascent);
            }
        }
        // the ligature: "ffi" is one glyph. At the T2d default the painted attribution splits the
        // cluster like the measured one (no double count); with the knob off, the superseded R0b
        // rule over-counts it by the two component advances the fallback adds.
        let text = "affairs";
        let chars: Vec<char> = text.chars().collect();
        let (adv, _) = r.run_advance_info(&chars, sans, 400, 15.0);
        let (p, m): (f32, f32) = (adv.painted.iter().sum(), adv.measured.iter().sum());
        assert!((p - m).abs() < 1e-4, "ligature double count survived the default (painted {p} measured {m})");
        assert!((r.measure(text, sans, 400, 15.0, 0.0).width - p).abs() < 1e-3, "measure and paint must agree at the default");
        r.lig_fix = false;
        let (old, _) = r.run_advance_info(&chars, sans, 400, 15.0);
        let po = old.painted.iter().sum::<f32>();
        assert!(po > m + 3.0, "R0b knob no longer reproduces the double count (painted {po} measured {m})");
        r.lig_fix = true;
    }
}
