//! FX26o — the gradient AXIS. A `background-image` linear gradient is a stop list PLUS the
//! direction the ramp runs in; before this module the engine could only raster the vertical one
//! (`render/util.rs::gradient_stops` returned `None` for every angle, and `render/boxes.rs` built
//! its shader from `(x0, y0) -> (x0, y1)` unconditionally), so `linear-gradient(90deg, A, B)` — the
//! theme-preview `span.tpbar` / `span.tpchip` art (`dashboard/control-theme-actions-lite.css:23,27`)
//! — was recorded as unhandled and the port painted a flat fill instead.
//!
//! Only the two raster directions exist. `linear-gradient(0deg, …)` / `to top` and `270deg` /
//! `to left` run the other way, which is expressed by REVERSING the stop list at parse time
//! (`to top, A, B` puts A on the BOTTOM edge = `to bottom, B, A`), so the painter's two endpoints
//! cover all four axis-aligned CSS directions and nothing else has to be special-cased downstream.
//! Every angle that is not axis-aligned (`45deg`, `135deg`, `to top right`) still parses to `None`
//! and keeps the old "unhandled layer" behaviour: the controls' `<select>` chevrons are 45/135deg
//! (`chore_*.json`) and are out of scope here.

/// The direction a gradient's stop list runs in, in the box's own coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Axis {
    /// `linear-gradient(180deg, A, B)` / `to bottom` — A on the TOP edge. The DEFAULT: every
    /// gradient the engine painted before the axis existed is this one, byte for byte.
    #[default]
    Down,
    /// `linear-gradient(90deg, A, B)` / `to right` — A on the LEFT edge.
    Right,
}

/// One painted `background-image` layer: the stop colours in AXIS order (the first stop sits on the
/// axis' START edge) and the axis. Derefs to its stops, so the existing `len()` / `iter()` callers
/// (`scene_build/mod.rs::push_box`, `kiosk/popscroll.rs`) keep working unchanged.
#[derive(Clone, Debug, PartialEq)]
pub struct Grad {
    pub stops: Vec<[f32; 4]>,
    pub axis: Axis,
}

impl Grad {
    pub fn new(stops: Vec<[f32; 4]>, axis: Axis) -> Self { Grad { stops, axis } }
    /// A top→bottom ramp — the only shape the engine painted before the axis existed.
    pub fn down(stops: Vec<[f32; 4]>) -> Self { Grad { stops, axis: Axis::Down } }
    /// The same layer with its stops reversed (`to top` / `to left` / `0deg` / `270deg`).
    pub fn flipped(mut self) -> Self { self.stops.reverse(); self }
}

impl std::ops::Deref for Grad {
    type Target = [[f32; 4]];
    fn deref(&self) -> &Self::Target { &self.stops }
}

/// A `linear-gradient(...)`'s LEADING direction token -> `(axis, stops run backwards)`.
/// `None` for anything that is not one of the four axis-aligned directions the engine rasters.
pub(crate) fn direction(tok: &str) -> Option<(Axis, bool)> {
    match tok.trim() {
        "to right" => return Some((Axis::Right, false)),
        "to left" => return Some((Axis::Right, true)),
        "to bottom" => return Some((Axis::Down, false)),
        "to top" => return Some((Axis::Down, true)),
        _ => {}
    }
    let deg: f32 = tok.trim().strip_suffix("deg")?.trim().parse().ok()?;
    if (deg - deg.round()).abs() > 1e-3 { return None; } // 90.5deg is not axis-aligned
    match deg.round() as i32 {
        0 => Some((Axis::Down, true)),   // 0deg points UP: the first stop sits on the BOTTOM edge
        90 => Some((Axis::Right, false)),
        180 => Some((Axis::Down, false)),
        270 => Some((Axis::Right, true)),
        _ => None,
    }
}

/// Is `tok` a DIRECTION (whether or not the engine can raster it)? Both gradient parsers use this
/// to tell a direction from a stop, so an unsupported angle can never be read as a stop colour.
pub(crate) fn is_direction(tok: &str) -> bool {
    let t = tok.trim();
    t.starts_with("to ") || t.ends_with("deg")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The four axis-aligned CSS directions and the two orders stop lists stand in for them.
    #[test]
    fn axis_directions_map_to_two_rasters() {
        assert_eq!(direction("180deg"), Some((Axis::Down, false)));
        assert_eq!(direction("to bottom"), Some((Axis::Down, false)));
        assert_eq!(direction("0deg"), Some((Axis::Down, true)));
        assert_eq!(direction("to top"), Some((Axis::Down, true)));
        assert_eq!(direction("90deg"), Some((Axis::Right, false)));
        assert_eq!(direction("to right"), Some((Axis::Right, false)));
        assert_eq!(direction("270deg"), Some((Axis::Right, true)));
        assert_eq!(direction("to left"), Some((Axis::Right, true)));
    }

    /// Everything else stays unhandled — the engine has no diagonal raster, and guessing one would
    /// silently move pixels (`chore_*.json`'s 45/135deg `<select>` chevrons).
    #[test]
    fn unsupported_directions_stay_unhandled() {
        for t in ["45deg", "135deg", "-90deg", "90.5deg", "to top right", "at center", "red"] {
            assert_eq!(direction(t), None, "{t} must not map to an axis");
        }
        assert!(is_direction("45deg") && is_direction("to top right"));
        assert!(!is_direction("rgb(1, 2, 3)"));
    }

    /// `flipped` is the `to top` / `to left` stand-in: same pixels, stop list reversed.
    #[test]
    fn flipped_reverses_the_stops() {
        let g = Grad::new(vec![[1.0, 2.0, 3.0, 1.0], [4.0, 5.0, 6.0, 1.0]], Axis::Right);
        let f = g.flipped();
        assert_eq!(f.axis, Axis::Right);
        assert_eq!(f.stops, vec![[4.0, 5.0, 6.0, 1.0], [1.0, 2.0, 3.0, 1.0]]);
        assert_eq!(f.len(), 2); // the Deref keeps the old stop-list call sites working
    }
}
