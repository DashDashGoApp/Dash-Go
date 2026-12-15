//! Scene display-list inspection helpers for tests and debug tooling — moved out of `mod.rs` for
//! the 400-line guard. Re-exported by `scene_build`, so callers keep using `scene_build::<helper>`.
use crate::render::scene::{Kind, Scene};
use crate::render::Grad;

/// Debug/inspection helper: every text item as `(owner, first glyphs (char, x, y), [px, r, g])`.
pub fn text_items(sc: &Scene) -> Vec<(String, Vec<(char, f32, f32)>, [f32; 3])> {
    sc.items.iter().filter_map(|it| match &it.kind {
        Kind::Text(t) => Some((it.owner.clone().unwrap_or_default(), t.glyphs.iter().take(3).map(|g| (g.0, g.1, g.2)).collect(), [t.px, t.c[0], t.c[1]])),
        _ => None,
    }).collect()
}

/// Debug/inspection helper: every text run as `(owner, text, [pen x, line top, run width, line box])`
/// — the run rect the painter actually lays glyphs into, which `text_runs` omits the width of.
pub fn text_run_boxes(sc: &Scene) -> Vec<(String, String, [f32; 4])> {
    sc.items.iter().filter_map(|it| match &it.kind {
        Kind::Text(t) => {
            let (first, last) = (t.glyphs.first()?, t.glyphs.last()?);
            let w = (last.1 + last.3) - first.1;
            Some((it.owner.clone().unwrap_or_default(), t.glyphs.iter().map(|g| g.0).collect(), [first.1, first.2, w, first.4]))
        }
        _ => None,
    }).collect()
}

/// Debug/inspection helper: every inline-SVG item as `(owner, rect)`.
pub fn svg_items(sc: &Scene) -> Vec<(String, [f32; 4])> {
    sc.items.iter().filter_map(|it| match &it.kind {
        Kind::Svg(s) => Some((it.owner.clone().unwrap_or_default(), s.r)),
        _ => None,
    }).collect()
}

/// Debug/inspection helper: every decoded bitmap as `(owner, rect)` — the F4 map gate joins these
/// against the captured `<img>` element box and its `object-fit:contain` blit.
pub fn img_items(sc: &Scene) -> Vec<(String, [f32; 4])> {
    sc.items.iter().filter_map(|it| match &it.kind {
        Kind::Img(im) => Some((it.owner.clone().unwrap_or_default(), im.r)),
        _ => None,
    }).collect()
}

/// Debug/inspection helper: every inline-SVG item as `(owner, rect, item opacity, markup)` — the
/// F3g decor gate reads the decal box, its `.46`/`.30` group opacity and the resolved art.
pub fn svg_full(sc: &Scene) -> Vec<(String, [f32; 4], f32, String)> {
    sc.items.iter().filter_map(|it| match &it.kind {
        Kind::Svg(s) => Some((it.owner.clone().unwrap_or_default(), s.r, it.op, s.svg.clone())),
        _ => None,
    }).collect()
}

/// Debug/inspection helper: every item's paint identity `(hash, bbox, owner)` in paint order — the
/// F3g gate compares two builds item-for-item (equal runs = byte-identical display list).
pub fn item_shape(sc: &Scene) -> Vec<(u64, [f32; 4], Option<String>)> {
    sc.items.iter().map(|it| (it.hash, it.bbox, it.owner.clone())).collect()
}

/// Debug/inspection helper: every box item as `(owner, rect)`.
pub fn box_items(sc: &Scene) -> Vec<(String, [f32; 4])> {
    sc.items.iter().filter_map(|it| match &it.kind {
        Kind::Box(b) => Some((it.owner.clone().unwrap_or_default(), b.r)),
        _ => None,
    }).collect()
}

/// Debug/inspection helper: every box's `border-left` colour plus its (inset, total) shadow count.
pub fn box_edges(sc: &Scene) -> Vec<(String, [f32; 4], usize, usize)> {
    sc.items.iter().filter_map(|it| match &it.kind {
        Kind::Box(b) => Some((it.owner.clone().unwrap_or_default(), b.bc[3], b.shadows.iter().filter(|s| s.inset).count(), b.shadows.len())),
        _ => None,
    }).collect()
}

/// Debug/inspection helper: every text run's owner and its FULL glyph count (the 3-glyph cap in
/// `text_items` is display-only; geometry checks need the real run length).
pub fn text_glyph_n(sc: &Scene) -> Vec<(String, usize)> {
    sc.items.iter().filter_map(|it| match &it.kind {
        Kind::Text(t) => Some((it.owner.clone().unwrap_or_default(), t.glyphs.len())),
        _ => None,
    }).collect()
}

/// Debug/inspection helper: every box's `(owner, background, border colours, border widths)` — the
/// F6c card-tint gate reads the calendar-colour declarations `dtApplyCardColor` writes inline.
pub fn box_paints(sc: &Scene) -> Vec<(String, [f32; 4], [[f32; 4]; 4], [f32; 4])> {
    sc.items.iter().filter_map(|it| match &it.kind {
        Kind::Box(b) => Some((it.owner.clone().unwrap_or_default(), b.bg, b.bc, b.bw)),
        _ => None,
    }).collect()
}

/// Debug/inspection helper: every text run's FULL string plus its origin `(first glyph x, y)` —
/// the F3f text gate's half of the display-list join (string + position, owner-keyed).
pub fn text_runs(sc: &Scene) -> Vec<(String, String, f32, f32)> {
    sc.items.iter().filter_map(|it| match &it.kind {
        Kind::Text(t) => {
            let s: String = t.glyphs.iter().map(|g| g.0).collect();
            let (x, y) = t.glyphs.first().map(|g| (g.1, g.2)).unwrap_or((0.0, 0.0));
            Some((it.owner.clone().unwrap_or_default(), s, x, y))
        }
        _ => None,
    }).collect()
}

/// Debug/inspection helper: every text run's owner and whether it is ELLIPSISED (clipped) — the
/// status-page gate proves a wrapped reason is not truncated at its run edge.
pub fn text_clipped(sc: &Scene) -> Vec<(String, bool)> {
    sc.items.iter().filter_map(|it| match &it.kind {
        Kind::Text(t) => Some((it.owner.clone().unwrap_or_default(), t.ell.is_some())),
        _ => None,
    }).collect()
}

/// Debug/inspection helper: every box item as `(owner, background rgba)` (weeknum-badge test).
pub fn box_bgs(sc: &Scene) -> Vec<(String, [f32; 4])> {
    sc.items.iter().filter_map(|it| match &it.kind {
        Kind::Box(b) => Some((it.owner.clone().unwrap_or_default(), b.bg)),
        _ => None,
    }).collect()
}

/// Debug/inspection helper: every box's `(owner, border radii, shadows (inset?, colour))` — the
/// FX8d day-state gate reads the today cell's `inset 0 0 0 2px var(--today)` ring (`calendar.css:79`).
pub fn box_rings(sc: &Scene) -> Vec<(String, [f32; 4], Vec<(bool, [f32; 4])>)> {
    sc.items.iter().filter_map(|it| match &it.kind {
        Kind::Box(b) => Some((it.owner.clone().unwrap_or_default(), b.rad, b.shadows.iter().map(|s| (s.inset, s.c)).collect())),
        _ => None,
    }).collect()
}

/// A box's FULL paint identity, as parsed off the display list — every attribute
/// `tools/capture/scene_dump.js::boxStyle` records. FX26h's capture gate compares fills,
/// background images, shadows, borders and radii through this; `box_paints`/`box_rings`/`box_bgs`
/// predate it and stay for their own callers.
pub struct BoxPaint {
    /// `backgroundColor` — a flat fill, alpha included.
    pub bg: [f32; 4],
    /// `backgroundImage` layers in paint order (top first); `None` = a layer the parser cannot
    /// paint. EMPTY means the capture's `bgi` was absent, i.e. `background-image: none`.
    /// FX26o: every painted layer also carries its AXIS (`Axis::Down` / `Axis::Right`), so the
    /// gate can prove the DIRECTION of the ramp, not just its stop colours.
    pub bgi: Vec<Option<Grad>>,
    /// `box-shadow` in CSS paint order: `(inset, colour, [x, y, blur, spread])`.
    pub shadows: Vec<(bool, [f32; 4], [f32; 4])>,
    pub bw: [f32; 4],
    /// `border style` is neither `none` nor `hidden` (the capture's `bs`).
    pub bs_on: [bool; 4],
    pub bc: [[f32; 4]; 4],
    pub rad: [f32; 4],
    /// The ITEM's `opacity` (`Item.op`, the capture's per-element `op`). FX26q: the capture records
    /// it for every element and 1.5.26 really uses it inside `#ctrl` (`.themepreview .tpbar` .95,
    /// `.updategrid .stat.unknown` .78), so the paint gate compares it instead of letting a builder
    /// that hardcodes `opacity:1.0` pass.
    pub op: f32,
}

/// Debug/inspection helper: every box item's [`BoxPaint`], keyed by owner (FX26h paint gate).
pub fn box_paint_full(sc: &Scene) -> Vec<(String, BoxPaint)> {
    sc.items.iter().filter_map(|it| match &it.kind {
        Kind::Box(b) => Some((it.owner.clone().unwrap_or_default(), BoxPaint {
            op: it.op,
            bg: b.bg,
            bgi: b.bgi.clone(),
            shadows: b.shadows.iter().map(|s| (s.inset, s.c, s.g)).collect(),
            bw: b.bw,
            bs_on: b.bs_on,
            bc: b.bc,
            rad: b.rad,
        })),
        _ => None,
    }).collect()
}

/// Debug/inspection helper: every text run's font triple `(owner, stack, weight, px)`
/// (clock-typography test).
pub fn text_fonts(sc: &Scene) -> Vec<(String, String, u32, f32)> {
    sc.items.iter().filter_map(|it| match &it.kind {
        Kind::Text(t) => Some((it.owner.clone().unwrap_or_default(), t.stack.clone(), t.weight, t.px)),
        _ => None,
    }).collect()
}

/// Debug/inspection helper: every live VALUE item's font triple `(owner, stack, weight, px)` —
/// the shape the message lane's `#comptext` runs use (F3b-3).
pub fn value_fonts(sc: &Scene) -> Vec<(String, String, u32, f32)> {
    sc.items.iter().filter_map(|it| match &it.kind {
        Kind::Value(v) => Some((it.owner.clone().unwrap_or_default(), v.stack.clone(), v.weight, v.px)),
        _ => None,
    }).collect()
}

/// Debug/inspection helper: every text run's owner and its EFFECTIVE item opacity — the FX26s read
/// model's half of the run gate. CSS `opacity` multiplies down the tree, so a run inside
/// `.people-archived-group` `.86` × `.people-state.archived` `.72` is .6192: the builder composes
/// that product (`scene_build/opgroup.rs`) and this helper reads it back off the display list, which
/// is what `tests/control_surface.rs` compares against the capture's own `effOpacity`
/// (`tools/capture/scene_dump.js:38`).
pub fn text_ops(sc: &Scene) -> Vec<(String, f32)> {
    sc.items.iter().filter_map(|it| match &it.kind {
        Kind::Text(_) => Some((it.owner.clone().unwrap_or_default(), it.op)),
        _ => None,
    }).collect()
}

/// Every item's `(owner, painted clip, content clip)` in paint order — the FX26t gate's witness
/// that an in-place scroll re-clips exactly as a rebuild does (`Item::clip_c`, content space, f64).
pub fn item_clips(sc: &Scene) -> Vec<(String, [f32; 4], Option<[f64; 4]>)> {
    sc.items.iter().map(|it| (it.owner.clone().unwrap_or_default(), it.clip, it.clip_c)).collect()
}

/// The number of painted items per kind (boxes, text runs), for the gates' non-vacuity prints.
/// Lives with the display-list inspection helpers because every region's test counts the same way;
/// `scene_build::item_census` re-exports it.
pub fn item_census(scene: &Scene) -> (usize, usize) {
    scene.items.iter().fold((0, 0), |(b, t), it| match &it.kind {
        Kind::Box(_) => (b + 1, t),
        Kind::Text(_) => (b, t + 1),
        _ => (b, t),
    })
}
