//! Owner keys + style lookup shared by the scene builders.
//!
//! An owner key is the V2 path (`tag.class[..]#id[index]>…`, `index` counting SAME-TAG siblings) —
//! the identity the S2 style table and the V3 display list both use, so a built item resolves the
//! same paint style as the captured one. [`style`] falls back to the class signature (any `~hash`
//! variant with the same tag and class list, picked in stable order) so a renamed element still
//! paints instead of silently going colourless; a genuine miss is recorded by the caller.
use crate::layout::calendar::cal_wx_geom::FaceAt;
use crate::render::Replay;
use crate::visual::styles::{PaintStyle, StyleTable};

use super::Rect;

/// The measured app-shell seams plus the state the shell owns.
#[derive(Clone)]
pub struct CalChrome {
    /// `#calwrap` border box (the app grid's calendar column).
    pub wrap: Rect,
    /// The scroll port under `#calhead`: `[x, y, w, h]` (the manifest's crop 1).
    pub port: Rect,
    /// Height taken by `#calhead` (rows start here).
    pub head_h: f64,
    /// `#snapback` is shown.
    pub snapback: bool,
    /// First rendered row's top in page coordinates (WebKit scrollTop is runtime state).
    pub row0_top: f64,
}

pub struct CalBuild {
    pub scene: crate::render::Scene,
    pub unsupported: Vec<&'static str>,
    /// Owner keys the S2 table has no entry for (must stay empty for a full build).
    pub missing_style: Vec<String>,
    /// Elements built (boxes + text runs) — the non-vacuity count.
    pub boxes: usize,
    pub runs: usize,
}

/// The V2 owner-key path builder: `tag.class[..]#id[index]` where `index` counts SAME-TAG siblings.
pub(crate) fn seg(tag: &str, classes: &[&str], id: Option<&str>, idx: usize) -> String {
    let mut s = tag.to_string();
    for c in classes.iter().filter(|c| !c.is_empty()) { s.push('.'); s.push_str(c); }
    if let Some(id) = id.filter(|i| !i.is_empty()) { s.push('#'); s.push_str(id); }
    s.push_str(&format!("[{idx}]"));
    s
}

/// Style by owner key; on a miss, the class signature (any `~hash` variant with the same tag and
/// class list) — a renamed element must not paint with no colour at all.
pub(crate) fn style<'a>(t: &'a StyleTable, owner: &str, tag: &str, classes: &[&str], missing: &mut Vec<String>) -> Option<&'a PaintStyle> {
    if let Ok(s) = t.for_owner(owner) { return Some(s); }
    // A class signature is the tag plus the SORTED class tokens (visual/styles.rs module docs):
    // `div.weekrow.alt` files under `div.alt.weekrow`, so compare order-insensitively — an index
    // past the capture's rows (weeksBelow 10 plans 13 rows, the capture pinned 5) must still
    // resolve its paint style.
    let mut want: Vec<String> = classes.iter().filter(|c| !c.is_empty()).map(|c| c.to_string()).collect();
    want.sort();
    let mut keys: Vec<&String> = t.signatures.iter().filter(|(_, s)| {
        let mut have = s.classes.clone();
        have.sort();
        s.tag == tag && have == want
    }).map(|(k, _)| k).collect();
    keys.sort(); // variants (`~hash`) are picked in a stable order, never HashMap order
    let hit = keys.first().map(|k| &t.signatures[*k]);
    if hit.is_none() && !missing.iter().any(|m| m == owner) { missing.push(owner.to_string()); }
    hit
}

/// Face metrics the box model needs beyond size arithmetic (T2 `Replay::measure` of "0").
pub(crate) fn face(rp: &mut Replay, stack: &str, weight: u32, px: f64) -> FaceAt {
    let m = rp.measure_cached("0", stack, weight, px as f32, 0.0);
    FaceAt { adv: m.width, ascent: m.ascent, descent: m.descent, line_gap: m.line_gap }
}
