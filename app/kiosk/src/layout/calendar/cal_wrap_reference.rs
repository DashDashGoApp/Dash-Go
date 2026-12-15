//! `cal_wrap_reference` — the C5d2/C5d3a line breaker kept VERBATIM as the reference the C5d3b
//! performance path is proven against. This is `cal_wrap::wrap_title` as it shipped in C5d3a
//! (every candidate line measured by re-walking the T2 measures of its string prefixes, i.e.
//! O(piece length) full shaping passes per probe and O(len²) per title). It is the definition of
//! the layout result, not a fallback: `tests/layout_cal_wrap_equiv.rs` asserts the fast path in
//! `cal_wrap` returns bit-identical line starts and quantized widths on the whole C5d2 corpus and
//! the C5d3a scene. DO NOT optimise, refactor or "fix" anything here — a change here silently
//! deletes the gate. See `cal_wrap_cache` for why the table arithmetic is the same arithmetic.
use std::collections::HashMap;

use super::cal_wrap::{break_after, Run};
use super::cal_wrap::Measure;

/// End index with trailing hanging spaces removed (`e2 >= s`).
fn trim_trailing_spaces(chars: &[char], s: usize, e: usize) -> usize {
    let mut e2 = e;
    while e2 > s && chars[e2 - 1] == ' ' {
        e2 -= 1;
    }
    e2
}

/// Greedy-fill line breaker — the C5d3a reference (see the module header). Same contract as
/// `cal_wrap::wrap_title`: returns the TITLE's line start character indices, always starting
/// with `0`.
pub fn wrap_title_reference(runs: &[Run], budget: f64, measure: Measure) -> Vec<usize> {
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
        prefix_w += r.width(measure).max(0.0) + r.margin_right;
    }
    let mut cache: HashMap<(usize, usize), f64> = HashMap::new();
    let mut rawpref: HashMap<(usize, usize), f64> = HashMap::new(); // T2(chars[s..k]) memo
    let mut start = 0usize;
    let mut line = 0usize;
    loop {
        if start >= n || line > n {
            break; // `line > n` is unreachable (every iteration advances >= 1 char); guard anyway
        }
        let line_budget = if line == 0 { budget - prefix_w } else { budget };
        let mut fits = |s: usize, e: usize| -> bool {
            let t = trim_trailing_spaces(&chars, s, e);
            piece_w(title, &chars, s, t, &mut cache, &mut rawpref, &mut *measure) <= line_budget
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

/// Title-slice width `chars[s..e]`, memoised in `cache` (the breaker repeats the same slices
/// across the fits probes of one chip).
fn piece_w(
    title: &Run,
    chars: &[char],
    s: usize,
    e: usize,
    cache: &mut HashMap<(usize, usize), f64>,
    rawpref: &mut HashMap<(usize, usize), f64>,
    measure: &mut dyn FnMut(&str, &str, u32, f32, f32) -> f64,
) -> f64 {
    if let Some(v) = cache.get(&(s, e)) {
        return *v;
    }
    let mut raw = |meas: &mut dyn FnMut(&str, &str, u32, f32, f32) -> f64, a: usize, b: usize| -> f64 {
        if let Some(v) = rawpref.get(&(a, b)) {
            return *v;
        }
        let piece: String = chars[a..b].iter().collect();
        let w = meas(&piece, title.stack, title.weight, title.px, title.ls);
        rawpref.insert((a, b), w);
        w
    };
    let mut pen = 0.0f64;
    for k in s..e {
        let d = if k == s {
            raw(&mut *measure, s, s + 1)
        } else {
            raw(&mut *measure, s, k + 1) - raw(&mut *measure, s, k)
        };
        pen += d.round() + f64::from(title.ls);
    }
    cache.insert((s, e), pen);
    pen
}
