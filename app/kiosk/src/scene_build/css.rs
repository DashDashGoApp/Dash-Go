//! `css` — the computed-style *value* parsers every scene builder shares: colour strings,
//! top-level comma splits, `box-shadow` lists, and vertical `linear-gradient(...)` stops.
//!
//! Split out of `scene_build/mod.rs` for the 400-line size guard. These are pure functions
//! (no `Builder` state, no module tree below them), so they move as one block and `mod.rs`
//! re-exports them — `scene_build::parse_color`, `split_top` and `grad_stops` keep working
//! for every existing caller.

use crate::render::grad::{self, Axis};
use crate::render::scene::Shadow;
use crate::render::Grad;

/// CSS colour → linear-ish RGBA the painters take (r,g,b 0..255, a 0..1). Supports `rgb()`,
/// `rgba()`, `#rrggbb`/`#rgb` and the transparent keyword; anything else paints transparent and
/// is reported once through [`Builder::unsupported`](super::Builder).
///
/// FX47 (P11): NO allocation on any path. `push_box` runs this five times per box (fill + four
/// border sides) on every build of every surface, and the two functional forms used to collect
/// their channels into a `Vec` first — one heap request per colour per box, ~1.5 K a Calendars
/// build for the strings alone. The channels are now read straight off a token iterator; the
/// results are bit-identical to [`parse_color_reference`] (the pre-FX47 body, kept as the
/// equivalence oracle in `tests/fx47_color_equiv.rs`), which is what the pixels were captured from.
pub fn parse_color(s: &str) -> [f32; 4] {
    let s = s.trim();
    if s.is_empty() || s == "transparent" { return [0.0, 0.0, 0.0, 0.0]; }
    // `color(srgb r g b / a)` — the computed form of a `color-mix()` (WebKit reports it); channels
    // 0..1, alpha optional. `render::util::color` has always accepted it; this clause keeps the
    // scene builder's own parse in step, so a themed Control token paints instead of going black.
    if let Some(inner) = s.strip_prefix("color(srgb ").and_then(|x| x.strip_suffix(')')) {
        let (rgb, a) = match inner.split_once('/') {
            Some((chars, a)) => (chars, a.trim().parse::<f32>().unwrap_or(1.0)),
            None => (inner, 1.0),
        };
        // Exactly three PARSEABLE channels or none (a fourth token falls through, as the old
        // `collect::<Vec<f32>>().len() == 3` test did).
        let (mut v, mut n) = ([0.0f32; 3], 0usize);
        for t in rgb.split_whitespace() {
            if let Ok(x) = t.parse::<f32>() {
                if n < 3 { v[n] = x; }
                n += 1;
            }
        }
        if n == 3 { return [v[0] * 255.0, v[1] * 255.0, v[2] * 255.0, a]; }
    }
    if let Some(inner) = s.strip_prefix("rgba(").or_else(|| s.strip_prefix("rgb(")).and_then(|x| x.strip_suffix(')')) {
        // Channel i of `,`/`/`-separated, trimmed, EMPTY-SKIPPED tokens; a missing or unparseable
        // one keeps its default (rgb 0/0/0, alpha 1).
        let mut p = inner.split([',', '/']).map(str::trim).filter(|x| !x.is_empty());
        let mut c = [0.0, 0.0, 0.0, 1.0];
        for slot in &mut c {
            match p.next() {
                Some(t) => { if let Ok(x) = t.parse::<f32>() { *slot = x; } }
                None => break,
            }
        }
        return c;
    }
    if let Some(h) = s.strip_prefix('#') {
        let rgb = |a: usize, b: usize| u8::from_str_radix(&h[a..b], 16).map(|v| v as f32).unwrap_or(0.0);
        if h.len() == 6 { return [rgb(0, 2), rgb(2, 4), rgb(4, 6), 1.0]; }
        if h.len() == 3 {
            let d = |i: usize| u8::from_str_radix(&h[i..i + 1], 16).map(|v| (v * 17) as f32).unwrap_or(0.0);
            return [d(0), d(1), d(2), 1.0];
        }
    }
    [0.0, 0.0, 0.0, 0.0]
}

/// The PRE-FX47 body of [`parse_color`], kept verbatim as the equivalence oracle: the captured
/// pixels were produced through it, so `tests/fx47_color_equiv.rs` asserts the allocation-free
/// parse answers the same `[f32; 4]` for every colour string in the captured style tables plus an
/// adversarial set (empty/malformed/over-long channel lists, `%` units, `nan`/`inf`, odd spacing).
#[allow(dead_code)]
pub fn parse_color_reference(s: &str) -> [f32; 4] {
    let s = s.trim();
    if s.is_empty() || s == "transparent" { return [0.0, 0.0, 0.0, 0.0]; }
    if let Some(inner) = s.strip_prefix("color(srgb ").and_then(|x| x.strip_suffix(')')) {
        let (rgb, a) = match inner.split_once('/') {
            Some((chars, a)) => (chars, a.trim().parse::<f32>().unwrap_or(1.0)),
            None => (inner, 1.0),
        };
        let v: Vec<f32> = rgb.split_whitespace().filter_map(|x| x.parse::<f32>().ok()).collect();
        if v.len() == 3 { return [v[0] * 255.0, v[1] * 255.0, v[2] * 255.0, a]; }
    }
    if let Some(inner) = s.strip_prefix("rgba(").or_else(|| s.strip_prefix("rgb(")).and_then(|x| x.strip_suffix(')')) {
        let p: Vec<&str> = inner.split([',', '/']).map(str::trim).filter(|x| !x.is_empty()).collect();
        let n = |i: usize, d: f32| p.get(i).and_then(|v| v.parse::<f32>().ok()).unwrap_or(d);
        return [n(0, 0.0), n(1, 0.0), n(2, 0.0), n(3, 1.0)];
    }
    if let Some(h) = s.strip_prefix('#') {
        let rgb = |a: usize, b: usize| u8::from_str_radix(&h[a..b], 16).map(|v| v as f32).unwrap_or(0.0);
        if h.len() == 6 { return [rgb(0, 2), rgb(2, 4), rgb(4, 6), 1.0]; }
        if h.len() == 3 {
            let d = |i: usize| u8::from_str_radix(&h[i..i + 1], 16).map(|v| (v * 17) as f32).unwrap_or(0.0);
            return [d(0), d(1), d(2), 1.0];
        }
    }
    [0.0, 0.0, 0.0, 0.0]
}

/// Top-level comma split, parentheses respected (CSS value lists).
pub(crate) fn split_top(s: &str) -> Vec<String> {
    let mut depth = 0i32;
    let (mut cur, mut out) = (String::new(), Vec::new());
    for ch in s.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => { out.push(cur.trim().to_string()); cur.clear(); continue; }
            _ => {}
        }
        cur.push(ch);
    }
    out.push(cur.trim().to_string());
    out
}

/// `box-shadow` string → shadows, in CSS paint order. Unknown forms are dropped by the caller's
/// feature report (`Builder::push_box` sees an empty parse of a non-empty string).
pub(crate) fn parse_shadows(s: &str) -> Option<Vec<Shadow>> {
    if s.trim().is_empty() || s.trim() == "none" { return None; }
    let mut out = Vec::new();
    for part in split_top(s) {
        if part.is_empty() || part == "none" { continue; }
        let (col, rest) = match part.find(')') {
            Some(i) => (&part[..=i], &part[i + 1..]),
            None => ("rgb(0,0,0)", part.as_str()),
        };
        let inset = rest.contains("inset");
        let n: Vec<f32> = rest.split_whitespace().filter_map(|t| t.trim_end_matches("px").parse().ok()).collect();
        let g = [n.first().copied().unwrap_or(0.0), n.get(1).copied().unwrap_or(0.0), n.get(2).copied().unwrap_or(0.0), n.get(3).copied().unwrap_or(0.0)];
        out.push(Shadow { inset, c: parse_color(col), g });
    }
    if out.is_empty() { None } else { Some(out) }
}

/// Stops of a `linear-gradient(...)` plus its AXIS (`render::Grad`). FX26o: an axis-aligned
/// direction token (`0/90/180/270deg`, `to right/left/top/bottom`) is consumed and mapped; `to top` /
/// `to left` come back REVERSED on the matching raster axis. Any other direction, or another
/// gradient form (`radial-`, `conic-`, `at …`), is `None` and the caller reports it unsupported.
pub(crate) fn grad_stops(layer: &str) -> Option<Grad> {
    let l = layer.trim();
    if l.is_empty() || l == "none" { return None; }
    let inner = l.strip_prefix("linear-gradient(")?.strip_suffix(')')?;
    let mut parts: Vec<String> = split_top(inner);
    let first = parts.first()?.trim().to_string();
    let (axis, flip) = match grad::direction(&first) {
        Some(d) => { parts.remove(0); d }
        None if grad::is_direction(&first) || first.starts_with("at ") => return None,
        None => (Axis::Down, false),
    };
    // A stop is `<color> [<position>]`; the colour is the whole leading function/keyphrase. Do
    // NOT split on whitespace: table colours are the spaced form `rgba(0, 0, 0, 0)` and the first
    // token of that is `rgba(0,`, which `parse_color` reads as transparent.
    let g = Grad::new(parts.iter().map(|p| {
        // Only a LEADING colour function keeps its spaces (`rgba(0, 0, 0, 0) 40%`); a position
        // like `#000 calc(100% - 22px)` must not swallow the colour token.
        let p = p.trim();
        let col = if p.starts_with(|c: char| c.is_ascii_alphabetic()) && p.split_whitespace().next().is_some_and(|t| t.contains('(')) {
            match p.find(')') { Some(e) => &p[..=e], None => p }
        } else {
            p.split_whitespace().next().unwrap_or("")
        };
        parse_color(col)
    }).collect(), axis);
    Some(if flip { g.flipped() } else { g })
}
