//! FX26n — the Control page's hit bank, kept WHOLE.
//!
//! `scene_build::control_painter::Painter::hit` used to intersect every page hit rect with the
//! scroll port and DROP the ones the intersection emptied, so a page banked while scrolled to X
//! carried rects only for what was visible at X — and both interactions that must not rebuild the
//! console (a card toggle's `focusCtrlSection` scroll, a wheel notch) could not recompute the hit
//! boxes of what had never been stored.
//!
//! The painter now banks the page's boxes UNCLIPPED here, in paint order, for the whole page extent
//! (bounded by the page's item count), and pushes the CLIPPED view into `ControlBuild::hits` — the
//! table the press router reads, where a box scrolled out of the port stays unreachable. The
//! visible set is therefore decided at QUERY time: `kiosk::control_scroll::repage` moves this bank
//! with the page and re-derives `hits` from it, one build replaced by one coordinate shift.
use crate::scene_build::hit::Hit;

/// `at` — where the page's own hits sit inside `ControlBuild::hits`. The body paints between the
/// shell (panel, rail, head) and the popups, so the page's hits are contiguous; an empty range means
/// the page painted no tappable box. `full` — every page box, unclipped, in paint order.
#[derive(Default)]
pub struct PageHits {
    pub at: std::ops::Range<usize>,
    pub full: Vec<Hit>,
}
