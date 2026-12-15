//! D53 — the rotating MESSAGE lane's `#comptext` typography, pinned to the LITE profile.
//!
//! The lane is the one surface that keeps its Lite behaviour on every device (owner ruling D53):
//! the lite fit/size, the lite fade (including the `liteMessageFade` colour modes) and the clock-safe
//! rotation delay. Phase B made the kiosk paint the Balanced tier everywhere, which moved the
//! dashboard's `#comptext` row in the shipped style table from the lite capture (61 px / -1.525 at
//! 1920) to the Balanced one (32 px / -0.8) — the size 1.5.26's own `computeComplimentFit` happened
//! to write into `--message-size` when the Balanced frame was captured, not a CSS constant.
//!
//! Two of those numbers reach the native fit:
//! * `Face.px` is the fallback cap of the legacy greedy tail (`msgtext::fit_tail`, the path taken when
//!   the planner rejects the message), and
//! * `Face.ls` is the `letter-spacing` the planner measures every candidate width with
//!   (`messages-fit.js:141,169`: `lines<=1 ? "-0.025em" : "-0.014em"` — so it is exactly
//!   `-0.025 × the fitted size` on a one-line fit and `-0.014 ×` on a two-line one).
//!
//! Feeding the Balanced row in would shrink the lane from 61 px to 32 px and re-measure every
//! candidate at -0.8 px — a visible regression on the device and a D53 violation. So the lane takes
//! its two numbers from THIS table instead: the values the lane paints today, captured per viewport
//! (`fixtures/visual/styles_1920x1080_lite.json`, the retained lite table, and
//! `fixtures/visual/styles_1024x600.json`, which was always balanced). `tests/lane_type_pin.rs`
//! asserts the two rows against those files so this table cannot drift away from its origin.
//!
//! Everything else about the face (family, weight, colour, padding) still comes from the style table:
//! per `ot0_base_vs_lite.md` §1 those are identical between the tiers, and the family/weight follow
//! the resolved `MsgType` anyway (`settings-runtime.js:154-157`).

/// The `#comptext` row of the LITE 1920x1080 capture: `font-size` / `letter-spacing`.
pub const LANE_1920: (f64, f64) = (61.0, -1.525);
/// The `#comptext` row of the 1024x600 (Balanced) capture — the lane's numbers on the compact tier.
pub const LANE_1024: (f64, f64) = (22.0, -0.55);

/// The lane's `(font-size px, letter-spacing px)` for a viewport, by the same nearest-table rule the
/// runtime uses ([`crate::kiosk::scene::nearest_styles`]): 1440 px and up is the 1920 row, below it
/// the compact row.
pub fn lane_type(vw: f64) -> (f64, f64) {
    if vw >= 1440.0 { LANE_1920 } else { LANE_1024 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visual::styles::StyleTable;
    use std::path::PathBuf;

    fn fix(rel: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
    }

    /// The `#comptext` row of one table as `(size, letter_spacing)`.
    fn row(table: &str) -> (f64, f64) {
        let t = StyleTable::load(&fix(table)).expect("table");
        let st = t.elements.iter().find(|(k, _)| k.contains("#comptext[")).map(|(_, s)| s).expect("#comptext row");
        (st.font.size, st.font.letter_spacing)
    }

    /// The pinned numbers ARE the rows the lane painted before the flip — one for each shipped tier.
    #[test]
    fn the_pinned_rows_are_the_captured_lane_rows() {
        assert_eq!(row("styles_1920x1080_lite.json"), LANE_1920, "the 1920 lane row is the lite capture's");
        assert_eq!(row("styles_1024x600.json"), LANE_1024, "the compact lane row is the 1024 capture's");
    }

    /// And they are NOT what the Balanced 1920 table carries — that is the whole reason to pin them
    /// (the shrink this module prevents).
    #[test]
    fn the_balanced_1920_row_is_smaller_so_the_pin_matters() {
        let (px, ls) = row("styles_1920x1080.json");
        assert!(px < LANE_1920.0, "balanced row is {px} px, the lane keeps {}", LANE_1920.0);
        assert!((ls - LANE_1920.1).abs() > 0.1, "balanced row's letter-spacing {ls} must differ");
        assert_eq!(lane_type(1920.0), LANE_1920);
        assert_eq!(lane_type(1024.0), LANE_1024);
        assert_eq!(lane_type(2560.0), LANE_1920, "the xl tier paints from the 1920 table too");
    }
}
