//! S3b — small paint helpers shared by the sidebar/agenda/weather/chrome builders.
//!
//! Every helper resolves paint through the S2 table by the V2 owner key (the same key the V3
//! display list uses) and places text on its CSS line box, vertically centring the FACE's glyph
//! box inside that line box — WebKit's half-leading. That one rule is what puts the clock digits
//! 12 px above their `line-height:1` box (the `#ctime{contain:layout}` overlap) and the 24 px
//! agenda rows exactly on their `.agday` grid.
use serde_json::Value;
use std::borrow::Cow;

use crate::render::Replay;
use crate::visual::styles::{PaintStyle, StyleTable};

use super::keys::{style};
use super::{Builder, Rect};

/// Style lookup + background/border paint; `false` when the table has no entry.
pub(crate) fn paint_box(b: &mut Builder, table: &StyleTable, key: &str, tag: &str, classes: &[&str], r: Rect, missing: &mut Vec<String>) -> bool {
    match style(table, key, tag, classes, missing) {
        Some(s) => {
            b.push_box(r, s, key);
            true
        }
        None => false,
    }
}

/// True when a style paints anything at all (a transparent, borderless box adds no pixels and
/// the V3 list does not carry one either — e.g. `.agev`).
pub(crate) fn paints(s: &PaintStyle) -> bool {
    let alpha = |c: &str| super::parse_color(c)[3] > 0.0;
    alpha(&s.background_color)
        || !s.background_image.is_empty() && s.background_image != "none"
        || !s.box_shadow.is_empty() && s.box_shadow != "none"
        || (0..4).any(|i| s.border_width[i] > 0.0 && s.border_style[i] != "none" && alpha(&s.border_color[i]))
}

/// Same lookup, but skips fully transparent boxes (structural containers).
pub(crate) fn paint_box_if_visible(b: &mut Builder, table: &StyleTable, key: &str, tag: &str, classes: &[&str], r: Rect, missing: &mut Vec<String>) -> bool {
    match style(table, key, tag, classes, missing) {
        Some(s) if paints(s) => {
            b.push_box(r, s, key);
            true
        }
        Some(_) => true,
        None => false,
    }
}

/// The same half-leading rule with an already-resolved style (F3b-4b: a settings override —
/// `caltype_paint::etitle_style` — applied by the caller before painting). Identical maths to
/// `paint_run`, just without the table lookup.
pub(crate) fn paint_run_style(b: &mut Builder, s: &PaintStyle, key: &str, r: Rect, line_h: f64, text: &str, rp: &mut Replay) {
    let w = s.font.weight.parse::<u32>().unwrap_or(400);
    let m = rp.measure_cached(text, &s.font.family, w, s.font.size as f32, s.font.letter_spacing as f32);
    let gh = (m.ascent + m.descent) as f64;
    let y = r[1] + (line_h - gh) / 2.0;
    b.push_text([r[0], y, r[2].max(1.0), gh.max(1.0)], text, s, rp, key);
}

/// Greedy word wrap (`overflow-wrap` off) at `width`, every candidate measured whole — the same
/// rule `sidebar_wx::wrap_count` applies; this variant also returns the strings.
pub(crate) fn wrap_lines(text: &str, width: f64, w_of: &mut dyn FnMut(&str) -> f64) -> Vec<String> {
    let words: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for wd in words {
        let cand = if cur.is_empty() { wd.to_string() } else { format!("{cur} {wd}") };
        if cur.is_empty() || w_of(&cand) <= width {
            cur = cand;
        } else {
            out.push(std::mem::take(&mut cur));
            cur = wd.to_string();
        }
    }
    out.push(cur);
    out
}

/// CSS `text-overflow:ellipsis` for ONE line: the text itself when it fits `width`, else the
/// longest prefix (trailing spaces trimmed) plus `…` (U+2026) that fits. An ellipsis that cannot
/// fit on its own paints nothing — the same empty box a clipped single glyph leaves.
/// Borrowed when the text fits (the common case: no allocation, the caller only reads it).
pub(crate) fn ellipsize<'a>(text: &'a str, width: f64, w_of: &mut dyn FnMut(&str) -> f64) -> Cow<'a, str> {
    if w_of(text) <= width {
        return Cow::Borrowed(text);
    }
    let chars: Vec<char> = text.chars().collect();
    // Longest prefix that fits WITH the ellipsis appended. Width is monotone in the prefix
    // length (each extra glyph only adds advance), so binary search the cut.
    let (mut lo, mut hi, mut best) = (0usize, chars.len(), 0usize);
    while lo <= hi {
        let mid = (lo + hi) / 2;
        let mut cand: String = chars[..mid].iter().collect();
        while cand.ends_with(' ') {
            cand.pop();
        }
        cand.push('\u{2026}');
        if w_of(&cand) <= width {
            best = mid;
            lo = mid + 1;
        } else if mid == 0 {
            break;
        } else {
            hi = mid - 1;
        }
    }
    let mut out: String = chars[..best].iter().collect();
    while out.ends_with(' ') {
        out.pop();
    }
    if best == 0 && w_of("\u{2026}") > width {
        return Cow::Borrowed("");
    }
    out.push('\u{2026}');
    Cow::Owned(out)
}

// --- content-tree helpers (the C6b/C7b trees: `{c|cls, t|txt, kids}`) -------------------------

/// Concatenated text of a tree node (`t` is the C6b text key, `txt` the C7b one).
pub(crate) fn txt(n: &Value) -> String {
    if let Some(t) = n.get("t").and_then(Value::as_str) {
        return t.to_string();
    }
    if let Some(t) = n.get("txt").and_then(Value::as_str) {
        return t.to_string();
    }
    let mut s = String::new();
    for k in n.get("kids").and_then(Value::as_array).into_iter().flatten() {
        s.push_str(&txt(k));
    }
    s
}

/// Class list of a tree node (C6b writes `cls`, C7b writes `c`).
pub(crate) fn cls_of(n: &Value) -> String {
    n.get("cls").or_else(|| n.get("c")).and_then(Value::as_str).unwrap_or("").to_string()
}

pub(crate) fn kids(n: &Value) -> Vec<Value> {
    n.get("kids").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// First descendant carrying `cls` in its class list.
pub(crate) fn find_cls<'a>(n: &'a Value, cls: &str) -> Option<&'a Value> {
    if cls_of(n).split_whitespace().any(|t| t == cls) {
        return Some(n);
    }
    n.get("kids").and_then(Value::as_array)?.iter().find_map(|k| find_cls(k, cls))
}
