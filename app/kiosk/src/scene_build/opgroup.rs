//! FX26s — GROUP OPACITY composition for the display list.
//!
//! CSS `opacity` is not inherited: it multiplies down the rendered tree, because every element with
//! `opacity < 1` composites its whole subtree into a layer and blits that layer at the alpha. The
//! capture records exactly that product per item (`tools/capture/scene_dump.js:38`, `effOpacity`:
//! `o *= getComputedStyle(n).opacity` up the ancestor chain), which is why the
//! `.people-state.archived` run inside `.people-archived-group` reads `.6192` and not `.72`.
//!
//! So the READ MODEL composes rather than restates: a builder enters the group it is about to paint
//! ([`Builder::op_push`]) and every box/text/SVG/bitmap pushed until [`Builder::op_restore`] carries
//! `own_opacity × product` as its `Item.op`. `op_push` returns the previous product for `op_restore`,
//! so nesting is a plain multiplication of two independent CSS rules and a port that later reads
//! `.6192` off a capture cannot pass — nothing here is a hand-written constant.
//!
//! At `gop == 1.0` every push is `x * 1.0`, i.e. bit-identical to the pre-FX26s display list, so a
//! scene that opts in nowhere is unchanged.
use super::control::Painter;
use super::Builder;

impl Builder {
    /// Enter a CSS group opacity: multiply the in-force product by `op` and hand back the previous
    /// one for [`op_restore`](Self::op_restore). Painter-level entry point: `control_painter::Painter`.
    pub fn op_push(&mut self, op: f64) -> f32 {
        let prev = self.gop;
        self.gop = prev * op as f32;
        prev
    }

    /// Leave the group entered by [`op_push`](Self::op_push), restoring the enclosing product.
    pub fn op_restore(&mut self, prev: f32) { self.gop = prev; }

    /// The composed group opacity in force (1.0 outside every group) — the gate's non-vacuity read.
    pub fn group_op(&self) -> f32 { self.gop }
}

impl<'a> Painter<'a> {
    /// FX26s — enter a CSS GROUP opacity (`.78`, `.86` …) for everything pushed until
    /// [`op_restore`](Self::op_restore): the builder multiplies each item's own opacity by the
    /// in-force product, so a nested group composes (`.72` inside `.86` = .6192, never a constant)
    /// exactly as `effOpacity` does in the capture (`tools/capture/scene_dump.js:38`).
    pub(crate) fn op_enter(&mut self, op: f64) -> f32 { self.b.op_push(op) }

    /// Leave the group entered by [`op_enter`](Self::op_enter).
    pub(crate) fn op_restore(&mut self, prev: f32) { self.b.op_restore(prev); }
}
