//! `cal_wrap` — T3(C5d2) native port of the event-title LINE BREAKER used by calendar chips:
//! greedy fill at break opportunities, `overflow-wrap:break-word` mid-word fallback, and the
//! `.t` time run that never wraps. Gate: `tests/layout_cal_wrap.rs` against two sanitized
//! WebKitGTK 2.52.6 captures of 160 synthetic generated titles each
//! (`fixtures/layout/webkit_cal_wrap_{1920x1080,1024x600}.json`, `tools/capture/capture_cal_wrap.sh`),
//! comparing the natural line count and every line START character offset per chip.
//!
//! Rules, per spec §3 + the CSS (`app/ui/css/dashboard/`), capture-gated at 1920x1080 base and
//! 1024x600 compact:
//! * `hyphens:auto` on `.etitle` (`calendar.css:137`) is a NO-OP on the dev device: the device has
//!   `libhyphen0` but no `hyph_*.dic` dictionary anywhere, so WebKit's `canHyphenate()` is false
//!   (`HyphenationLibHyphen.cpp:53-68,109-114`) and `RenderText` never enters the hyphenation
//!   path (`RenderText.cpp:1271-1277`). No hyphenation engine, no dictionary — proven two ways
//!   in the spec; keep a parity flag: installing `hyphen-en-us` on the device would diverge.
//! * Break opportunities (UAX#14, restricted to what the synthetic corpus exercises):
//!   (1) after a space — the space itself HANGS at the line end (CSS Text: trailing spaces are
//!       not counted against the line width), so the greedy width check measures the line with
//!       trailing spaces trimmed;
//!   (2) after `-` (HY) when the next character is a letter/digit (never BEFORE one: LB21) —
//!       every hyphenated token that reaches a line edge breaks right after its '-' in the
//!       rect-fixed capture; see [`break_after`] for the chip ids and the fixture-bug lesson;
//!   (3) nowhere else — punctuation stays glued to its word (the generator only emits
//!       punctuation FOLLOWED by a space, where the space break is the furthest break anyway).
//! * `overflow-wrap:break-word` (`responsive.css:161` on `.ev`, `calendar.css:137` on
//!   `.etitle`): when the first word up to the next opportunity does not fit even a fresh line,
//!   cut it at the pen edge = the LAST character whose pen-after width fits the line (the cut
//!   character itself never overflows; C5d2 per-character geometry); a word that only fails to
//!   fit in the line's REMAINING space moves whole to the next line (that is what "the last
//!   fitting break opportunity" does). Mid-word lines always carry >= 1 character.
//! * `white-space:nowrap` on `.ev .t` (`calendar.css:136`): the time run is never broken. In
//!   wide mode it is the FIRST run of line 1 and consumes `width(.t) + margin-right 5px`
//!   (`calendar.css:136`; the dead `margin-right:0` media rule is overridden — C5d1) from the
//!   line-1 budget; in `@media (max-width:1500px)` mode `.t` is `display:block`
//!   (`calendar.css:20`) and the title flows in its own lines at the full content width.
//! * Soft hyphens (U+00AD) break normally in WebKit but the app NEVER emits them (spec §3), so
//!   this breaker treats them as ordinary non-breaking characters by omission.
//!
//! C5d3b (performance, results frozen): measuring every candidate line by re-walking the T2
//! measures of its string PREFIXES is O(len²) shaping per title — ~20 s (base) / ~40 s (compact)
//! for the whole-calendar chip pass on the dev device. `wrap_title` now reads each line's width from a
//! quantized ADVANCE TABLE (one rounded prefix difference per character, once per line start,
//! memoised by `cal_wrap_cache::WrapCache`) and answers the whole-remainder check from a width
//! bracket. The table is the reference arithmetic: the C5d3a code lives verbatim in
//! [`wrap_title_reference`] and `tests/layout_cal_wrap_equiv.rs` proves the two bit-identical.
//! Measured on the 460-chip autofit scene (`tests/bench_cal_autofit`, the dev device, kiosk running):
//! the whole-calendar chip pass goes 20.1 s -> 2.64 s p50 cold (base viewport) and 40.3 s -> 3.29 s
//! (compact), and 20.0 s / 41.4 s warm -> **1.14 ms / 1.17 ms p50** (1.16 / 1.20 ms p95): a warm
//! render answers every chip from the height memo and shapes no glyph at all.
use super::cal_wrap_cache::WrapCache;
pub use super::cal_wrap_reference::wrap_title_reference;

/// `--mono` (`base.css:44`) — the stack `.ev .t` uses via `var(--mono)` (`calendar.css:136`).
/// NOTE: this is the base.css `--mono` variable, NOT `FONT_PRESETS.default.mono`
/// (`settings-runtime.js:26`): the CSS var has two extra fallback families.
pub const MONO_VAR_STACK: &str = "'DM Mono','DM Mono Fallback','DejaVu Sans Mono','Noto Sans Mono',ui-monospace,Menlo,Consolas,monospace";

/// `.ev .t` `margin-right:5px` (`calendar.css:136`) consumed between the time run and the title.
pub const T_MARGIN_R: f64 = super::cal_chip::T_MARGIN_R;

/// One inline run of a wrapping line: text measured with `stack`/`weight`/`px`/`ls`
/// (the T2 `Replay::measure` seam arguments), unbreakable when `nowrap`, followed by
/// `margin_right` px of inline margin before the next run.
#[derive(Clone, Debug)]
pub struct Run<'a> {
    pub text: &'a str,
    pub stack: &'a str,
    pub weight: u32,
    pub px: f32,
    pub ls: f32,
    pub nowrap: bool,
    pub margin_right: f64,
}

impl<'a> Run<'a> {
    /// The `.t` time run: `--mono` at `--event-time-size`, `font-weight:600`
    /// (`calendar.css:136`), `white-space:nowrap`, `margin-right:5px`.
    pub fn time(text: &'a str, px: f64) -> Self {
        Run { text, stack: MONO_VAR_STACK, weight: 600, px: px as f32, ls: 0.0, nowrap: true, margin_right: T_MARGIN_R }
    }
    /// The `.etitle` title run: inherits `.ev`'s `--dash-calendar-event-font` — the default
    /// preset `.sans` stack (`settings-runtime.js:26`) — at the computed `.etitle` size
    /// (`cal_chip::chip_sizes().etitle`, capture-confirmed 19/17px at base/compact) and the
    /// device `calendarTextWeight` 700 (the dev device settings.json; the CSS is `font-weight:inherit`
    /// from `.ev`'s `--dash-calendar-event-weight`).
    pub fn title(text: &'a str, stack: &'a str, px: f64, weight: u32) -> Self {
        Run { text, stack, weight, px: px as f32, ls: 0.0, nowrap: false, margin_right: 0.0 }
    }
    /// WebKit-visible run width on the T2 Measure seam. Sans/proportional runs are the raw
    /// measured width; `--mono` runs use WebKit's whole-CSS-px advance rounding (C5b capture
    /// rule: DM Mono 0.6em 9.6->10, 8.4->8 — T2's raw f32 sum 48 is NOT what WebKit lays the
    /// line with, proven by the `.t` Range widths 50/40 in the C5d2 fixtures) — the face is
    /// uniform-pitch, so `n * round(advance) + n * letter-spacing`.
    pub fn width(&self, measure: Measure) -> f64 {
        let n = self.text.chars().count() as f64;
        if self.stack == MONO_VAR_STACK {
            if self.text.is_empty() {
                return 0.0;
            }
            let adv = measure("0", self.stack, self.weight, self.px, 0.0);
            return (adv.round() + f64::from(self.ls)) * n;
        }
        quantized_width(self.text, self.stack, self.weight, self.px, self.ls, measure)
    }

    /// [`Run::width`] through a [`WrapCache`] (C5d3b): identical numbers — the mono run's `0`
    /// advance is the cache's raw memo of a one-character string, and a proportional run's width
    /// is its own quantized table at full length, i.e. `quantized_width`'s arithmetic.
    pub fn width_cached(&self, measure: Measure, cache: &mut WrapCache) -> f64 {
        let n = self.text.chars().count() as f64;
        if self.stack == MONO_VAR_STACK {
            if self.text.is_empty() {
                return 0.0;
            }
            let adv = cache.raw("0", self.stack, self.weight, self.px, 0.0, measure);
            return (adv.round() + f64::from(self.ls)) * n;
        }
        let l = self.text.chars().count();
        cache.pen(self.text, self.stack, self.weight, self.px, self.ls, l, measure)
    }
}

/// WebKit-DOM quantized text width (the C5d2 width-seam finding): WebKitGTK lays text out with
/// PER-GLYPH hinted advances — every captured pen position in the REAL `.etitle` context is a
/// whole CSS px at every prefix (19px/700: `F2031 3.14159` pen = 12,24,37,50,60,64,77,82,92,
/// 105,115,128,141 — integer end to end) — while the raw T2 f32 string sum drifts up to ~2.7px
/// off 20-char strings (139.65 vs 141.0; 196.10 vs 193.35) and mis-decides break lines.
/// Model (exact on every non-kerned captured pen position of the 10 boundary fragments in
/// tests/layout_cal_wrap_widths.rs): pen at prefix k = pen(k−1) + `round(T2(text[0..k]) −
/// T2(text[0..k−1]))`, first glyph `round(T2(text[0..1]))` — hinted advances are `round(raw)`
/// at kiosk px sizes (line-start pens are whole-px: pref[0]=12 for T2 11.989). The advance
/// MUST be the string-prefix difference, not a `measure(p+c) − measure(p)` pair probe: the T2
/// seam measures a lone space glyph as width 0.0 (and a trailing space as 0), so pair probes
/// around spaces re-charge the space (+4px drift) — verified against the captures.
/// Residual: GPOS pair kerns WebKit applies and the T2 seam does not shape (e.g. `It|em`
/// −0.32, `|ha` −0.70, `l|i` −0.59): ≤1px per string — the C4b band, gate-annotated.
pub fn quantized_width(text: &str, stack: &str, weight: u32, px: f32, ls: f32, measure: Measure) -> f64 {
    let mut pen = 0.0f64;
    let mut cur = String::new();
    let mut prev_raw = 0.0f64;
    let mut first = true;
    for c in text.chars() {
        cur.push(c);
        let raw = measure(&cur, stack, weight, px, ls);
        pen += if first {
            first = false;
            raw
        } else {
            raw - prev_raw
        }
        .round()
            + f64::from(ls);
        prev_raw = raw;
    }
    pen
}

/// Width measure: exactly the `Replay::measure` seam's signature, returning the run width in
/// CSS px (`TextMetrics.width`). The gate closes it over `Replay::measure`; kept abstract so
/// the breaker's rule logic is testable with a synthetic width function.
pub type Measure<'m> = &'m mut dyn FnMut(&str, &str, u32, f32, f32) -> f64;

/// True where a break MAY follow character index `i` (break position = `i + 1`).
///
/// Spaces, and `-` (HY) when followed by a letter/digit: UAX#14 LB21 forbids the break BEFORE a
/// hyphen, and WebKitGTK 2.52.6 (GTK uses ICU `UBRK_LINE`; there is no SimpleLineBreaker on this
/// platform — libicu `ubrk` LINE on `"well-known"` = break at 5, on `"12-ounce"` = 3, on
/// `"A-7-b"` = after the 2nd '-') takes the break AFTER one. CAPTURE-CONFIRMED (C5d2, rect-fixed
/// fixtures): every hyphenated token in the corpus that reaches a line edge breaks right after
/// its '-': `done! E9 B7 4-|gat` w022, `alpha-|bravo` w060, `8675309 well-|known` w092,
/// `[grid] niño run-|time` w036, `12-|ounce` w052, `x-|9` family w094. (The FIRST C5d2 fixture
/// revision claimed the opposite — a capture bug: `Range.getClientRects()[0]` is an empty ghost
/// at the previous line's end for the first char after a break, shifting those starts +1; see
/// wk_cal_wrap.py. Never trust a fixture over per-character geometry.)
/// Punctuation is glued to its word (corpus: punctuation is always followed by a space, so the
/// space candidate is at least as far; the gate would flag any other behavior).
pub fn break_after(chars: &[char], i: usize) -> bool {
    match chars[i] {
        ' ' => true,
        '-' => matches!(chars.get(i + 1), Some(c) if c.is_alphanumeric()),
        _ => false,
    }
}

/// End index with trailing hanging spaces removed (`e2 >= s`).
pub(crate) fn trim_trailing_spaces(chars: &[char], s: usize, e: usize) -> usize {
    let mut e2 = e;
    while e2 > s && chars[e2 - 1] == ' ' {
        e2 -= 1;
    }
    e2
}

/// Greedy-fill line breaker (C5d3b fast path; the C5d3a definition of the result is
/// [`wrap_title_reference`]). `runs` flow in order as one inline line sequence; every run before
/// the LAST one must be `nowrap` (the `.t` time run), the last run is the breakable title (a lone
/// title run = the all-day chip). `budget` is the fractional content width
/// (`cal_chip::chip_content_w`) — the line-1 budget is further reduced by the prefix runs.
/// Returns the TITLE's line start character indices, always starting with `0` (the count is the
/// title's natural line count). `budget <= 0` yields one line; an empty title is one line by CSS.
///
/// The walk is the reference's, line for line — each decision compares the same quantized pen
/// against the same budget, so the offsets are identical. Only the measurement is faster: the pen
/// comes from the quantized advance table of the line's tail (one shaping pass per character,
/// once per line start instead of once per probe), and a probe far past that table is
/// answered by `cal_wrap_cache::line_fits` from a raw-measure width bracket. [`wrap_title_cached`] takes a
/// [`WrapCache`] that survives across chips and renders — the calendar's titles repeat, so a
/// warm whole-calendar pass shapes nothing at all.
pub fn wrap_title(runs: &[Run], budget: f64, measure: Measure) -> Vec<usize> {
    let mut scratch = WrapCache::new();
    wrap_impl(runs, budget, measure, &mut scratch)
}

/// [`wrap_title`] on a caller-owned table cache (see [`WrapCache`]).
pub fn wrap_title_cached(runs: &[Run], budget: f64, measure: Measure, cache: &mut WrapCache) -> Vec<usize> {
    wrap_impl(runs, budget, measure, cache)
}

/// The breaker: [`wrap_title_reference`]'s control flow, table-backed widths.
fn wrap_impl(runs: &[Run], budget: f64, measure: Measure, cache: &mut WrapCache) -> Vec<usize> {
    assert!(!runs.is_empty(), "wrap_title needs at least the title run");
    let title = &runs[runs.len() - 1];
    assert!(!title.nowrap, "the last run must be the breakable title");
    let chars: Vec<char> = title.text.chars().collect();
    let n = chars.len();
    let mut offsets = vec![0usize];
    if n == 0 {
        return offsets;
    }
    // line-1 budget consumed by the nowrap prefix runs (time text + their inline margins).
    let mut prefix_w = 0.0f64;
    for r in &runs[..runs.len() - 1] {
        assert!(r.nowrap, "prefix runs must be nowrap (.t); got a breakable run");
        prefix_w += r.width_cached(measure, cache).max(0.0) + r.margin_right;
    }
    // char index -> byte offset: every probe and tail is a subslice of the title text, so the
    // table measures prefixes without building a String per probe.
    let mut bytes: Vec<u32> = Vec::with_capacity(n + 1);
    bytes.push(0);
    for c in &chars {
        bytes.push(bytes[bytes.len() - 1] + c.len_utf8() as u32);
    }
    let mut start = 0usize;
    let mut line = 0usize;
    loop {
        if start >= n || line > n {
            break; // `line > n` is unreachable (every iteration advances >= 1 char); guard anyway
        }
        let line_budget = if line == 0 { budget - prefix_w } else { budget };
        // How far the CURRENT line start's table reaches (`line_fits` grows it; a new line start
        // is a new piece, so it is armed per line).
        let mut grown = 0usize;
        let mut fits = |s: usize, e: usize| -> bool {
            crate::layout::calendar::cal_wrap_cache::line_fits(title, &chars, &bytes, s, e, line_budget, &mut grown, cache, &mut *measure)
        };
        if fits(start, n) {
            break; // the whole remainder fits this line: wrapping ends here
        }
        // Greedy fill: walk break opportunities LEFT TO RIGHT and stop at the first that does
        // not fit (WebKit's breaker takes the LAST fitting one — same answer; a trailing-space
        // candidate that overflows only by its hanging space still "fits" via the trim).
        let mut chosen = 0usize;
        for i in start..n {
            if !break_after(&chars, i) {
                continue;
            }
            if fits(start, i + 1) {
                chosen = i + 1;
            } else {
                break;
            }
        }
        if chosen > start {
            offsets.push(chosen);
            start = chosen;
            line += 1;
            continue;
        }
        // No break opportunity fits -> the first word (up to the next opportunity or the end)
        // overflows even a fresh line: overflow-wrap:break-word cuts it at the pen edge — the
        // LAST character whose pen-after still fits (WebKit never advances past a character
        // that overflowed: capture w046 "electroenceph" pen-after 138.1 fits the 140.5625 line
        // while the full 15-char prefix 147.497 does not; w026 16 chars 139.226 / 140.5625).
        // Minimum one character per line (pen(start)=0): if even one char overflows, cut 1.
        let word_end = (start..n).find(|&i| break_after(&chars, i)).map_or(n, |i| i + 1);
        let mut k = start; // on failure exit, chars[start..k] all fit and k does not
        while k < word_end && fits(start, k + 1) {
            k += 1;
        }
        let cut = k.max(start + 1); // end index = first non-fitting character; min 1 char
        if cut >= n {
            break; // the forced cut consumed the last characters: no phantom trailing line
        }
        offsets.push(cut);
        start = cut;
        line += 1;
    }
    offsets
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Synthetic measure: title-stack chars are 10px, spaces 5px, `--mono` chars 8px.
    fn m(text: &str, stack: &str, _w: u32, _px: f32, _ls: f32) -> f64 {
        if stack == MONO_VAR_STACK {
            return text.chars().count() as f64 * 8.0;
        }
        text.chars().map(|c| if c == ' ' { 5.0 } else { 10.0 }).sum()
    }

    fn tr(t: &str) -> Run<'_> {
        Run::title(t, "sans-test", 10.0, 700)
    }

    #[test]
    fn break_after_rules() {
        // Spaces and '-'-before-alphanumeric (see break_after docs); nothing else.
        let c: Vec<char> = "a-9 well,known x-,y".chars().collect();
        assert!(break_after(&c, 1)); // '-' followed by a digit (the 12-ounce/A-7-b capture family)
        assert!(break_after(&c, 3)); // space
        assert!(!break_after(&c, 8)); // ',' glued to its word
        assert!(!break_after(&c, 16)); // '-' followed by ',' is NOT a break (no alnum after)
        let d: Vec<char> = "x-".chars().collect();
        assert!(!break_after(&d, 1)); // '-' at text end: nothing follows, no opportunity needed
    }

    #[test]
    fn trailing_space_hangs() {
        // budget 25: line 1 "ab" = 20 with the space hanging (not counted); "cd" = 20 fits
        // the next line -> the cut lands after the space at index 3.
        let o = wrap_title(&[tr("ab cd")], 25.0, &mut m);
        assert_eq!(o, vec![0, 3]);
    }

    #[test]
    fn hyphen_is_a_break_opportunity() {
        // budget 55: the '-' opportunity fits ("well-" = 50), the whole word (100) does not ->
        // break after the hyphen; "known" (50) fits line 2. Capture w022/w060/w092/w036.
        assert_eq!(wrap_title(&[tr("well-known")], 55.0, &mut m), vec![0, 5]);
        // budget 45: even "well-" (50) does not fit -> break-word at the pen edge (40 <= 45 < 50
        // for "well-"). Line 2 is then "-known": the '-' stands at its head (breakword moved the
        // boundary there) and offers its own opportunity, so line 2 = "-", line 3 "known" (50 >
        // 45) is pen-edge cut at "know" (40) / "n".
        assert_eq!(wrap_title(&[tr("well-known")], 45.0, &mut m), vec![0, 4, 5, 9]);
    }

    #[test]
    fn break_word_mid_word_fallback() {
        // 10px chars, budget 25: pen-after 10,20 fit, 30 does not -> lines take 2 chars:
        // "ab"/"cd"/"ef"/"gh" (the last remainder fits outright).
        assert_eq!(wrap_title(&[tr("abcdefgh")], 25.0, &mut m), vec![0, 2, 4, 6]);
        // a char wider than the whole budget still leaves >= 1 character per line.
        assert_eq!(wrap_title(&[tr("aa")], 5.0, &mut m), vec![0, 1]);
    }

    #[test]
    fn quantized_width_uses_pair_local_hinted_advances() {
        // raw advance 7.7/char plus a T2 pair kern of -0.45 on 'x'->'a' only.
        let mv = |t: &str, _s: &str, _w: u32, _p: f32, _l: f32| -> f64 {
            let cs: Vec<char> = t.chars().collect();
            let mut v = cs.len() as f64 * 7.7;
            for i in 1..cs.len() {
                if cs[i - 1] == 'x' && cs[i] == 'a' {
                    v -= 0.45;
                }
            }
            v
        };
        let mut mv = mv;
        assert_eq!(quantized_width("a", "s", 700, 10.0, 0.0, &mut mv), 8.0); // round(7.7)
        assert_eq!(quantized_width("xa", "s", 700, 10.0, 0.0, &mut mv), 15.0); // 8 + round(7.25) = 8+7
        assert_eq!(quantized_width("ba", "s", 700, 10.0, 0.0, &mut mv), 16.0); // pair-local: no kern
        assert_eq!(quantized_width("", "s", 700, 10.0, 0.0, &mut mv), 0.0);
    }

    #[test]
    fn nowrap_time_consumes_line_one() {
        // time "09:00" = 5*8 = 40 + 5 margin = 45; budget 95 -> title sees 50 on line 1:
        // "aa bb" = 45 <= 50 (the space after 'bb' hangs), adding 'c' -> 60 > 50 -> line 1
        // ends after "bb ", the cut is the space candidate at 6.
        assert_eq!(wrap_title(&[Run::time("09:00", 10.0), tr("aa bb c")], 95.0, &mut m), vec![0, 6]);
        // block-time mode (compact <=1500px): the title flows at the FULL budget (no prefix):
        // the whole 60px title fits one line.
        assert_eq!(wrap_title(&[tr("aa bb c")], 95.0, &mut m), vec![0]);
    }
}
