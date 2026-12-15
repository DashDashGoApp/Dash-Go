//! FX83 — the Control console's `@media` GRID TIERS, in one place.
//!
//! 1.5.26 sizes every card body's grid from a `repeat(auto-fit,minmax(min(100%,220px),1fr))`
//! (`layout.css:216-226`) and then overrides it twice as the panel narrows. The console is reachable
//! on a compact panel (1024x600), so all three tiers matter:
//!
//! | tier     | viewport     | rule |
//! |----------|--------------|------|
//! | wide     | `>1100`      | `minmax(min(100%,220px),1fr)` (`layout.css:216-226`) |
//! | compact  | `760 < vw <= 1100` | `minmax(min(100%,190px),1fr)` for the generic action / setting / ctrl grids (`layout.css:264-267`) |
//! | narrow   | `<=760`      | ONE track for those grids, plus `profilegrid`/`weatherhealthgrid`/`mapmaintenance`/`calmanager-*` (`layout.css:268-281`, `information-architecture.css:57-62`) |
//!
//! MEASURED at 1024x600 (`page.getBoundingClientRect` / `getComputedStyle().gridTemplateColumns`
//! read out of pinned WebKit 2.52.6, grids 798 px wide, `--ctrl-gap` 12):
//! * an `actiongroup-grid` reports FOUR tracks — 190.5 px each with 4 items, `393 393 0 0` with 2 —
//!   which is `floor((798+12)/(190+12)) = 4`. The 220 minimum gives 3, and native laid 3-item cards
//!   out in 3 x 258 px tracks;
//! * `mapcacheprimarygrid` (the Event maps card's metric grid, 824 px) reports FOUR tracks of
//!   266.67 — the compact tier is what keeps its service grid from collapsing to 3, where native
//!   indexed past its own track vector (a panic, not a paint);
//! * `.ctrlgrid.updategrid` (824 px) reports FOUR tracks of 197 (`floor((824+10)/200)`), 3 at 220;
//! * `.settinggrid-calendar-profile` reports 4 tracks; `.profilegrid` — which is NOT in the generic
//!   list — stays on 220 and reports 3, so the tier helper must not touch it.

/// `layout.css:264` — the compact tier's ceiling.
pub const COMPACT_MAX: f64 = 1100.0;
/// `layout.css:268` — the narrow tier's ceiling.
pub const NARROW_MAX: f64 = 760.0;

/// The compact tier (`layout.css:264-267`).
pub fn compact(vw: f64) -> bool {
    vw <= COMPACT_MAX
}

/// The narrow tier (`layout.css:268-281`).
pub fn narrow(vw: f64) -> bool {
    vw <= NARROW_MAX
}

/// The TRACK MINIMUM of the generic action / setting / ctrl grids at `vw`.
///
/// `layout.css:266` swaps 220 for 190 at <=1100; at <=760 the same grids are `1fr`, which
/// [`auto_fit`] reaches by reporting one track once the minimum exceeds the width.
pub fn grid_min(vw: f64) -> f64 {
    if narrow(vw) {
        // One track, whatever the width: `grid-template-columns:1fr`.
        f64::INFINITY
    } else if compact(vw) {
        190.0
    } else {
        220.0
    }
}

/// CSS `repeat(auto-fit,minmax(min(100%,<min>),1fr))`: the track count `w` px holds with `gap`
/// between tracks, collapsed to `n` items the way auto-fit's empty tracks collapse.
pub fn auto_fit(w: f64, n: usize, min: f64, gap: f64) -> usize {
    let cols = ((w + gap) / (min + gap)).floor();
    let cols = if cols.is_finite() && cols >= 1.0 { cols as usize } else { 1 };
    cols.clamp(1, n.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 1024x600 witnesses above: 798 px grids hold four tracks at the compact minimum, three at
    /// the wide one — which is the whole reason this module exists.
    #[test]
    fn the_compact_tier_drops_the_track_minimum_to_190() {
        assert_eq!(auto_fit(798.0, 4, grid_min(1024.0), 12.0), 4);
        assert_eq!(auto_fit(798.0, 4, grid_min(1440.0), 12.0), 3);
        assert_eq!(grid_min(1100.0), 190.0);
        assert_eq!(grid_min(1101.0), 220.0);
    }

    /// The `ctrlgrid` witness: 824 px with `--ctrl-grid-gap` 10 — four tracks at 190, three at 220.
    #[test]
    fn the_ctrlgrid_witness_holds_too() {
        assert_eq!(auto_fit(824.0, 6, grid_min(1024.0), 10.0), 4);
        assert_eq!(auto_fit(824.0, 6, grid_min(1920.0), 10.0), 3);
    }

    /// At <=760 the same grids are `grid-template-columns:1fr` (`layout.css:268-278`), and auto-fit
    /// must never report more than the item count.
    #[test]
    fn the_narrow_tier_is_one_column() {
        assert_eq!(auto_fit(798.0, 5, grid_min(760.0), 12.0), 1);
        assert_eq!(auto_fit(1800.0, 5, grid_min(640.0), 12.0), 1);
        assert_eq!(auto_fit(798.0, 2, grid_min(1024.0), 12.0), 2);
    }
}
