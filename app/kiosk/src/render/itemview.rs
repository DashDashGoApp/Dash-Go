//! Read-only views of a painted [`Item`](super::scene::Item) that tests need but the renderer
//! never does. Kept OUT of `scene.rs` (which sits at the 400-line cap): an `impl` block may live
//! in any module of the crate, and `Kind`/`TextItem`/`BoxItem` are `pub(crate)`.

use super::scene::{Item, Kind};

impl Item {
    /// The text run's glyph boxes `(char, x, y, w, h)` — `y` is the run's LINE-BOX top, `h` the
    /// rect the painter centres the glyphs in. `None` for every non-text item.
    pub fn glyphs(&self) -> Option<&[(char, f32, f32, f32, f32)]> {
        match &self.kind {
            Kind::Text(t) => Some(&t.glyphs),
            _ => None,
        }
    }

    /// A box item's fill and its four border colours `(bg, [top, right, bottom, left])` — the F3
    /// `.ev.birthday` chip gate reads the class background + `border-left` off this.
    pub fn box_paint(&self) -> Option<([f32; 4], [[f32; 4]; 4])> {
        match &self.kind {
            Kind::Box(b) => Some((b.bg, b.bc)),
            _ => None,
        }
    }
}
