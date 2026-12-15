//! `chalk_layout` unit tests (split out for the 400-line guard).
use super::*;
use crate::render::{load_faces, Replay};

fn rp() -> Replay {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else { panic!("DASHGO_KIOSK_FONTS required") };
    Replay::new(load_faces(&dir))
}

#[test]
fn the_wide_head_is_one_row_and_the_foot_holds_the_picker() {
    let mut rp = rp();
    let g = geom(1920.0, 1080.0, false, &mut rp);
    assert_eq!(g.tier, Tier::Wide);
    assert_eq!(g.panel, [18.0, 18.0, 1884.0, 1044.0]);
    assert_eq!(g.head, [19.0, 19.0, 1882.0, 72.0]);
    assert_eq!(g.board[1], 91.0);
    assert_eq!(g.foot[3], 63.0);
    assert_eq!(g.foot[1] + g.foot[3], 1061.0);
    // right-aligned run of chrome: the close button ends at the head's content edge
    assert!((g.close[0] + g.close[2] - 1887.0).abs() < 0.5, "{:?}", g.close);
    // the tools strip is 463.84 wide and starts at 879.58 in the capture
    assert!((g.tools[0] - 879.578125).abs() < 1.0, "{:?}", g.tools);
    assert!((g.tools[2] - 463.84375).abs() < 1.0, "{:?}", g.tools);
    assert_eq!(g.colors[2], 304.0);
}

#[test]
fn the_medium_head_wraps_to_three_rows_with_fr_tool_tracks() {
    let mut rp = rp();
    let g = geom(1024.0, 600.0, false, &mut rp);
    assert_eq!(g.tier, Tier::Medium);
    assert_eq!(g.head[3], 163.0);
    assert_eq!(g.tool[0][0], 21.0);
    assert!((g.tool[2][2] - 157.84375).abs() < 1e-9, "{:?}", g.tool[2]);
    assert!((g.tool[1][2] - 157.828125).abs() < 1e-9, "{:?}", g.tool[1]);
    assert!((g.swatch[0][0] - 375.5).abs() < 0.5, "{:?}", g.swatch[0]);
    assert!((g.pick[0] - 75.734375).abs() < 0.5, "{:?}", g.pick);
    assert_eq!(g.foot[1], 527.0);
}

#[test]
fn fr_tracks_carry_the_leftover_like_webkit() {
    let t = fr_tracks(947.0, 6);
    assert_eq!(t, vec![157.828125, 157.828125, 157.84375, 157.828125, 157.828125, 157.84375]);
}
