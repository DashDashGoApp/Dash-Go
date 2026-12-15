//! F7 — the demo-mode inlet on the alert bar. `config-runtime.js:99-101` toggles the `demo-mode`
//! class on `documentElement`, and `weather-alerts.css:43-44` moves `#alertbar` to `top:44px` and
//! `#alerttab` to `top:36px` under it. The flag rides the data load ([`crate::data::DashboardData`]
//! `demo`), so the bar adopts it with the rest of the accepted payload. Split out of `alertbar.rs`
//! to keep that file under the 400-line guard.

use super::alertbar::AlertBar;

/// A banner box `[x, y, w, h]` as `[x0, y0, x1, y1]` (the damage-rect shape). Moved here with the
/// demo inlet to keep `alertbar.rs` inside its 400-line guard; used by the rotation's damage span.
pub(super) fn span(r: [f64; 4]) -> [f64; 4] { [r[0], r[1], r[0] + r[2], r[1] + r[3]] }

/// The bounding box of two banner spans (a rotation can change the bar's height).
pub(super) fn union(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

impl AlertBar {
    /// Adopt the data load's `demoMode`; a re-mount picks up the new top offset on the next build.
    pub fn set_demo(&mut self, demo: bool) { self.demo = demo; }
}
