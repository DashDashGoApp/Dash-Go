//! FX26t — the console PAGE's clip in its two forms.
//!
//! `Builder::push_clip` intersects the clip stack, so a page item's clip is the whole chain:
//! viewport ∩ panel ∩ page PORT ∩ the card's own `overflow:hidden` box. The painted truth is that
//! intersection, and the painter needs nothing else. A SHIFT cannot use it: an edge that sits on
//! the port is indistinguishable from an edge the port CLAMPED, so `control_scroll::shift` had to
//! pin any edge level with the port — and an item banked BELOW the port (its bottom edge clamped to
//! the port's bottom) then kept that clip when a scroll swept it into view, over-painting the
//! card's own bottom (measured 41 740 px at 1024x600).
//!
//! So the port push also starts a SECOND rect: the CONTENT clip — the card boxes alone, with no
//! port and no enclosing panel. Every edge of it belongs to the page's content, so all of them move
//! with the page, and re-intersecting the moved rect with the (stationary) port is exactly the clip
//! a rebuild at the new offset produces.
//!
//! It is kept in f64, straight off the layout (`Rect` is f64): the shift re-derives
//! `content - scrollTop` and rounds ONCE, which is what a rebuild does. A rect already rounded to
//! f32 and then translated drifts a ulp per notch, and a ulp is enough to flip the pixel row a
//! card's top edge anti-aliases against.
#[derive(Clone)]
pub(crate) struct PageClip {
    /// The painted clip (f32, exactly as before FX26t): everything pushed, port included.
    pub(crate) paint: [f32; 4],
    /// The CONTENT clip in SCREEN space (f64) — the boxes pushed INSIDE the port. `None` outside a
    /// page. The item's own `cy`/`clip_c` move it into content space.
    pub(crate) content: Option<[f64; 4]>,
    /// The page's `scrollTop` at build time: it turns the screen-space content clip and an item's
    /// rect top into the CONTENT-space anchors `Item::clip_c` / `Item::cy` carry.
    scroll: f64,
    stack: Vec<([f32; 4], Option<[f64; 4]>)>,
}

impl PageClip {
    pub(crate) fn new(vp: [f32; 4]) -> PageClip { PageClip { paint: vp, content: None, scroll: 0.0, stack: Vec::new() } }

    /// The page's `scrollTop`, in force for the items pushed after it.
    pub(crate) fn set_scroll(&mut self, s: f64) { self.scroll = s; }

    /// The item's CONTENT-space clip (`None` outside a page — the shift lane never runs there).
    pub(crate) fn clip_c(&self) -> Option<[f64; 4]> {
        self.content.map(|c| [c[0], c[1] + self.scroll, c[2], c[3] + self.scroll])
    }

    /// An item's CONTENT-space y, from the rect top the layout handed the painter (f64).
    pub(crate) fn cy(&self, y: f64) -> Option<f64> { self.content.map(|_| y + self.scroll) }

    /// A clipping container: tightens the painted clip AND, inside a page, the content clip.
    pub(crate) fn push(&mut self, r: super::Rect) {
        self.stack.push((self.paint, self.content));
        let (x0, y0) = (r[0] as f32, r[1] as f32);
        self.paint = [self.paint[0].max(x0), self.paint[1].max(y0), self.paint[2].min(x0 + r[2] as f32), self.paint[3].min(y0 + r[3] as f32)];
        if let Some(c) = self.content { self.content = Some(isect(c, r)); }
    }

    /// The page's scroll PORT: it tightens the painted clip only. Everything implicitly enclosed
    /// (panel, viewport) is a SUPERSET of the port, so the content clip needs none of it — it starts
    /// at "everything", and the port is reapplied by whoever moves the content.
    pub(crate) fn push_port(&mut self, r: super::Rect) {
        self.stack.push((self.paint, self.content));
        let (x0, y0) = (r[0] as f32, r[1] as f32);
        self.paint = [self.paint[0].max(x0), self.paint[1].max(y0), self.paint[2].min(x0 + r[2] as f32), self.paint[3].min(y0 + r[3] as f32)];
        self.content = Some([f64::NEG_INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::INFINITY]);
    }

    pub(crate) fn pop(&mut self) {
        if let Some((p, c)) = self.stack.pop() { self.paint = p; self.content = c; }
    }
}

/// The intersection of a content clip with a layout rect, in f64 (the layout's own precision).
fn isect(c: [f64; 4], r: super::Rect) -> [f64; 4] {
    [(c[0].max(r[0])), c[1].max(r[1]), c[2].min(r[0] + r[2]), c[3].min(r[1] + r[3])]
}
