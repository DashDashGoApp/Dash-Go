//! F23-1 lib unit: `VIEWPORTS` must pin the five 1.5.26 tiers and resolve a screen to the
//! nearest one (first wins a tie). Kept out of `scene.rs` so that file stays lean.
use super::{VIEWPORTS, nearest_viewport};

#[test]
fn viewports_pin_the_five_tiers_and_resolve_nearest() {
    // Every entry's label IS the ladder's answer for its own size — one ladder, two readers.
    for (t, w, h) in VIEWPORTS {
        let want = crate::layout::tier::fit_tier(&serde_json::json!(w), &serde_json::json!(h));
        assert_eq!(want, t, "VIEWPORTS entry {w}x{h} is labelled {t}");
        assert_eq!(nearest_viewport((w, h)), (t, (w, h)), "exact hit {w}x{h}");
    }
    // Above the top entry / below the bottom entry: the extremes clamp to the nearest tier.
    assert_eq!(nearest_viewport((3840, 2160)).0, "xl");
    assert_eq!(nearest_viewport((640, 360)).0, "min");
    // A tie keeps the array order (xl precedes base, and both are 500 px away from 2240x1260).
    assert_eq!(nearest_viewport((2240, 1260)), ("xl", (2560, 1440)));
    // Ordinary screens land on the tier they are in.
    assert_eq!(nearest_viewport((1025, 601)).0, "compact");
    assert_eq!(nearest_viewport((1200, 700)).0, "compact");
    assert_eq!(nearest_viewport((1000, 540)).0, "dense");
    assert_eq!(nearest_viewport((801, 481)).0, "min");
}
