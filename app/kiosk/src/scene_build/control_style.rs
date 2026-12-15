//! The Control console's shared style + geometry primitives, split out of `scene_build/control.rs`
//! for the 400-line guard (a verbatim move: every citation lives in `control.rs`).
use crate::render::Replay;
use crate::visual::styles::{FontStyle, Outline, PaintStyle};

/// FX96 item 3 — the console's BODY type scale: 11 / 12 / 13 / 14 / 16 / 18 px, plus 24 for the
/// panel title (the FX90 Control cleanup, item 3). The seven FRACTIONAL sizes the
/// captures carried (12.0 `.cm`/`.themegrouphead`, 13.0 `.ct`/`.themeintrosub`, 13.0
/// `.wxhealthdetail`, 14.0 `.people-state`, 15.0 `.wxhealthname`, 15.0 `.people-impact`, 15.0
/// `.people-inbox-state`) were `rem`/`em` leftovers, and a 13.0 px line beside a 13 px one
/// rasterises a different stem weight on the same panel.
pub const TYPE_SCALE: [f64; 7] = [11.0, 12.0, 13.0, 14.0, 16.0, 18.0, 24.0];

/// The console's two CONTROL-LABEL metrics (`.cbtn` 17 px, `.ctrlrow.compact .cbtn` 15 px) and its
/// display/glyph sizes (badge pill 10, carets/keys 19-22, state headline 26/27, PIN dots 30). They
/// are not body copy, so item 3's six steps do not apply: each is pinned by the element that names
/// it, and snapping them would move a label by more than the item's 0.5 px promise.
pub const TYPE_OTHER: [f64; 9] = [10.0, 15.0, 17.0, 19.0, 20.0, 21.0, 22.0, 26.0, 27.0];

/// The PIN pad's dots — the one size outside both lists (a 30 px glyph run, `control-overlay.css:109`).
pub const TYPE_GLYPH: f64 = 30.0;

/// Snap a size onto the console's type: a FRACTIONAL size rounds to the nearest whole px, so no
/// `rem`/`em` leftover can reach the pen. Integral sizes pass through untouched.
pub fn snap_size(px: f64) -> f64 {
    if px.fract() == 0.0 { px } else { px.round() }
}

pub(crate) fn font(family: &str, size: f64, weight: &str, ls: f64) -> FontStyle {
    let size = snap_size(size);
    FontStyle {
        family: family.to_string(),
        size,
        weight: weight.to_string(),
        style: "normal".into(),
        letter_spacing: ls,
        line_height: "normal".into(),
        text_transform: "none".into(),
        text_align: "start".into(),
        white_space: "normal".into(),
        text_overflow: "clip".into(),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn style(bg: &str, bgi: &str, bw: f64, border: &str, rad: f64, sh: &str, color: &str, f: FontStyle) -> PaintStyle {
    PaintStyle {
        sig: String::new(),
        tag: String::new(),
        classes: Vec::new(),
        background_color: bg.into(),
        background_image: bgi.into(),
        color: color.into(),
        opacity: 1.0,
        border_width: [bw; 4],
        border_style: [(); 4].map(|_| if bw > 0.0 { "solid".into() } else { "none".into() }),
        border_color: [(); 4].map(|_| border.to_string()),
        border_radius: [rad; 4],
        box_shadow: sh.into(),
        outline: Outline { width: 0.0, style: "none".into(), color: String::new(), offset: 0.0 },
        font: f,
        padding: [0.0; 4],
        visibility: "visible".into(),
        display: "block".into(),
    }
}

/// FX43 — the `PaintStyle` [`super::control_painter::Painter::boxy`] paints a box with, WITHOUT
/// copying the caller's 21-`String` style when nothing changes.
///
/// `boxy` cloned that style for every single box so it could override the resolved fill/border and
/// clear an `.on` button's shadow — 13 % of a Calendars-manager build's allocations, and the border
/// override wrote four identical `String`s into a fresh array. The scratch copy is `clone_from`ed
/// (which reuses its own buffers) and each colour `String` is rewritten in place, so a page's 200
/// boxes stop re-allocating the same values. With neither override the CALLER's style is borrowed
/// straight through — zero copies. Byte-identical: the same values reach `Builder::push_box`.
pub(crate) fn boxed_style<'a>(scratch: &'a mut Option<PaintStyle>, st: &'a PaintStyle, fill: Option<(&str, &str)>, clear_shadow: bool) -> &'a PaintStyle {
    if !clear_shadow && fill.is_none() {
        return st;
    }
    let s = scratch.get_or_insert_with(|| st.clone());
    s.clone_from(st);
    if clear_shadow {
        s.box_shadow.clear();
    }
    if let Some((bg, bc)) = fill {
        set_in_place(&mut s.background_color, bg);
        for c in &mut s.border_color {
            set_in_place(c, bc);
        }
    }
    s
}

/// FX43 — [`super::control_painter::Painter::run`]'s ink override: the caller's style borrowed
/// straight through when the run keeps its own colour, else the scratch copy with `color` rewritten
/// in place. Same rule as [`boxed_style`]: never copy a 21-`String` style to change one field.
pub(crate) fn inked_style<'a>(scratch: &'a mut Option<PaintStyle>, st: &'a PaintStyle, ink: Option<&str>) -> &'a PaintStyle {
    let Some(ink) = ink else { return st };
    let s = scratch.get_or_insert_with(|| st.clone());
    s.clone_from(st);
    set_in_place(&mut s.color, ink);
    s
}

/// `dst` = `v` without dropping `dst`'s allocation (`clone_from`'s buffer reuse, one level down).
fn set_in_place(dst: &mut String, v: &str) {
    if dst.as_str() != v {
        dst.clear();
        dst.push_str(v);
    }
}

/// `line-height:normal` box = `round(ascent)+round(descent)+round(line_gap)` of the used face.
///
/// FX26e: the probe is always the same `"Xg"`, so this is ONE shape per (face, weight, px,
/// letter-spacing) — the four axes it varies on — and it now goes through
/// [`Replay::measure_cached`] (`render/measure.rs:225`) instead of a fresh `measure` per call. The
/// Control pages call it ~40 times per build (once per call site, once per tile/day cell: the
/// `850/14px/.075em` title style alone is a `lh_normal` at six sites), all with the same handful of
/// keys. The shared cache is the documented deterministic memo (`measure.rs:218-233`) and its key
/// already carries all four axes plus the text, so a second per-build `HashMap` here would repeat
/// the same family-string hash + bucket lookup for no bookkeeping win — and duplicating a cache is
/// what task 1 of this chunk forbids. `drop_measurements` (`measure.rs:240`) is the invalidation
/// hook for a face list change. Deterministic: an evicted "Xg" entry (cost ~120 B against the cache's
/// 1 MiB budget, `render/cache.rs`) reshapes to the same numbers.
pub(crate) fn lh_normal(rp: &mut Replay, family: &str, weight: u32, px: f64, ls: f64) -> f64 {
    let m = rp.measure_cached("Xg", family, weight, px as f32, ls as f32);
    (m.ascent.round() + m.descent.round() + m.line_gap.round()) as f64
}

/// An explicit `line-height` FLOORS to whole px (`floor(fs*lh)`).
pub(crate) fn lh_explicit(px: f64, mult: f64) -> f64 {
    (px * mult).floor()
}

/// `fr` tracks with WebKit's carried leftover (1/64 px truncation per track).
pub(crate) fn fr_tracks(total: f64, n: usize) -> Vec<f64> {
    let share = total / n as f64;
    let mut left = 0.0f64;
    (0..n)
        .map(|_| {
            let f = share + left;
            let t = (f * 64.0).trunc() / 64.0;
            left = (f - t).max(0.0);
            t
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{load_faces, Replay};

    /// The styles the six Control pages actually ask for (a `grep lh_normal` over
    /// `scene_build/control*.rs`), as `(family, weight, px, ls)`.
    const STYLES: [(&str, u32, f64, f64); 8] = [
        ("Libre Franklin", 850, 14.0, 0.07 * 14.0),
        ("Libre Franklin", 800, 13.0, 0.0),
        ("Libre Franklin", 700, 16.0, 0.0),
        ("Libre Franklin", 400, 13.0, 0.0),
        ("Libre Franklin", 400, 15.0, 0.0),
        ("DM Mono", 500, 12.0, 0.0),
        ("DM Mono", 500, 12.0, 0.12 * 12.0),
        ("DejaVu Sans", 400, 24.0, 0.0),
    ];

    fn replay() -> Replay {
        let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
        Replay::new(load_faces(&dir))
    }

    /// The uncached truth: the probe shaped by `measure` itself (which never consults the cache).
    fn uncached(rp: &mut Replay, family: &str, weight: u32, px: f64, ls: f64) -> f64 {
        let m = rp.measure("Xg", family, weight, px as f32, ls as f32);
        (m.ascent.round() + m.descent.round() + m.line_gap.round()) as f64
    }

    /// FX26e: `lh_normal` is ONE shape per (face, weight, px, letter-spacing) — 40 calls across the
    /// eight styles occupy exactly eight measurement-cache entries, and every call returns the same
    /// number the uncached probe does.
    #[test]
    fn lh_normal_shapes_once_per_style_and_never_drifts() {
        let mut rp = replay();
        rp.drop_measurements();
        let before = rp.measure_cache_usage().2;
        for (family, weight, px, ls) in STYLES {
            let want = uncached(&mut rp, family, weight, px, ls);
            // The pages repeat each style many times per build (tile/day cells, per call site).
            for _ in 0..5 {
                assert_eq!(lh_normal(&mut rp, family, weight, px, ls), want, "{family} {weight} {px} ls {ls}");
            }
        }
        let grew = rp.measure_cache_usage().2 - before;
        assert_eq!(grew, STYLES.len(), "one entry per style, not per call: {grew} entries for {} styles", STYLES.len());
    }

    /// The (face, weight, px, letter-spacing) axes are all IN the key: changing any one of them is a
    /// new shape that returns its OWN uncached value. A memo that dropped an axis would answer the
    /// first style's number for the second — the staleness the chunk's mutation test injects.
    #[test]
    fn every_lh_normal_key_axis_is_its_own_shape() {
        let mut rp = replay();
        let base = ("Libre Franklin", 400u32, 24.0f64, 0.0f64);
        // Same family/weight/px at a different face, weight, size and tracking: each must agree with
        // its own uncached probe (a dropped axis makes it repeat the base value).
        let variants = [("DejaVu Sans", 400u32, 24.0f64, 0.0f64), ("Libre Franklin", 700, 24.0, 0.0), ("Libre Franklin", 400, 17.0, 0.0), ("Libre Franklin", 400, 24.0, 1.05)];
        rp.drop_measurements();
        let base_v = lh_normal(&mut rp, base.0, base.1, base.2, base.3);
        for (family, weight, px, ls) in variants {
            let want = uncached(&mut rp, family, weight, px, ls);
            assert_eq!(lh_normal(&mut rp, family, weight, px, ls), want, "{family} {weight} {px} ls {ls} answered from another style's shape");
        }
        // The four variants differ from the base style in at least one axis and at least two of them
        // measure differently from it — so "answer the base value" is a detectable bug, not a tie.
        let diff = variants.iter().filter(|(f, w, p, l)| lh_normal(&mut rp, f, *w, *p, *l) != base_v).count();
        assert!(diff >= 2, "only {diff}/4 axes change the box — the axis test would be near-vacuous");
        assert_eq!(rp.measure_cache_usage().2, 1 + variants.len(), "each axis combination is its own cache entry");
    }
}
