//! FX19 — the TAP HIT SCENE: the composed scene as the PIXELS show it.
//!
//! `overlay::compose` stopped translating scroll regions when `kiosk::layers` took over the
//! scrolling (`layers::blit` row-copies a pre-rastered content layer over the port), so `cur`
//! carries every region item at its UNSCROLLED layout y. Two things followed from that:
//!
//! * a press resolved to whatever the unscrolled list held at that screen y — on the dev device, tapping
//!   a day cell after a scroll opened the popup of the cell a week or more away ("I can click one
//!   day and it'll open another day in the next week"), which is exactly an offset of whole week
//!   rows, i.e. a multiple of 7 days in `actions::date_for_cell`;
//! * `Item::bbox` is damage geometry CLIPPED to the item's clip rect, and every item of a scroll
//!   region is clipped to the port — so anything past the first viewport had an empty box and
//!   could not be hit at all.
//!
//! [`for_tap`] therefore rebuilds the list the loop should hit-test: each region-owned item keeps
//! its identity (owner key, hash, opacity, kind) but takes the box its KIND paints — never the
//! clipped damage bounds — moved by the region's live scroll top and clipped back to the port. An
//! item the port has scrolled out gets an empty box, so a press there falls through to what is
//! actually painted underneath.
//!
//! Cost is paid per PRESS, never per frame: a press is rare, and an unscrolled dashboard (or one
//! whose regions all sit at the top) returns `None` and the loop hit-tests `cur` unchanged.
use std::sync::Arc;

use super::regions::{self, Region};
use crate::render::scene::Kind;
use crate::render::{Item, Scene};

/// The box an item PAINTS, in layout (scene) coordinates — the opposite of [`Item::bbox`], which is
/// the clipped damage bound. `None` for a kind with no geometry of its own (falls back to `bbox`).
fn paint_bounds(it: &Item) -> Option<[f32; 4]> {
    let rect = |r: [f32; 4]| Some([r[0], r[1], r[0] + r[2], r[1] + r[3]]);
    match &it.kind {
        Kind::Box(b) => rect(b.r),
        // A run's own extent is its glyph boxes (what WebKit's `getBoundingClientRect` covers):
        // the run rect is the available WIDTH of the line box, not the text.
        Kind::Text(t) => {
            let mut u = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            for g in t.glyphs.iter() {
                u = [u[0].min(g.1), u[1].min(g.2), u[2].max(g.1 + g.3), u[3].max(g.2 + g.4)];
            }
            (u[0] <= u[2]).then_some(u)
        }
        Kind::Value(v) => rect(v.r),
        Kind::Svg(s) => rect(s.r),
        Kind::Img(i) => rect(i.r),
        Kind::Other => None,
    }
}

/// The scene to hit-test for a press: `None` when no region is scrolled (the caller's own `cur` is
/// already the painted truth, and nothing is allocated).
pub fn for_tap(base: &Scene, regs: &[Region]) -> Option<Scene> {
    if !regs.iter().any(|g| g.scroller.top() > 0.05) {
        return None;
    }
    let mut items = base.items.clone();
    for g in regs {
        let top = g.scroller.top();
        if top <= 0.05 {
            continue;
        }
        for (i, it) in base.items.iter().enumerate() {
            if !regions::owns(it, g.owner) {
                continue;
            }
            let b = paint_bounds(it).unwrap_or(it.bbox);
            let y0 = (b[1] as f64 - top).max(g.rect[1] as f64);
            let y1 = (b[3] as f64 - top).min(g.rect[3] as f64);
            let x0 = b[0].max(g.rect[0]) as f64;
            let x1 = b[2].min(g.rect[2]) as f64;
            let bbox = if y0 < y1 && x0 < x1 { [x0 as f32, y0 as f32, x1 as f32, y1 as f32] } else { [0.0; 4] };
            items[i] = Arc::new(Item {
                hash: it.hash,
                bbox,
                op: it.op,
                clip: it.clip,
                clip_c: it.clip_c,
                cy: it.cy,
                kind: it.kind.clone(),
                xf: it.xf,
                gop: it.gop,
                owner: it.owner.clone(),
            });
        }
    }
    Some(base.with_items(items))
}
