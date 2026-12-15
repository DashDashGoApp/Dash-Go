//! FX38c — the chalkboard's editing tools (1.5.26 `chalkboard.js`): Undo/Redo, the nearest-stroke
//! hit test, Fill (flood fill -> spans), and Edit (select, pin/extend/delete). Synthetic strokes only.
use dashgo_kiosk::kiosk::apps::chalk::{Chalk, Stroke};
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::chalk::build_themed;

const BOARD: [f64; 4] = [19.0, 91.0, 1882.0, 907.0];

fn board(lite: bool) -> Chalk {
    let mut c = Chalk::open(None, BOARD, lite, 1_000);
    c.board_rect = BOARD;
    c
}

fn line(c: &mut Chalk, pts: &[[f64; 2]], t: i64) {
    c.pointer_down(pts[0], false, t);
    for p in &pts[1..] { c.pointer_move(*p, t); }
    assert!(c.pointer_up(), "the stroke commits");
}

#[test]
fn undo_and_redo_restore_each_side_and_report_like_1_5_26() {
    let mut c = board(false);
    line(&mut c, &[[100.0, 100.0], [200.0, 120.0]], 10);
    line(&mut c, &[[100.0, 300.0], [200.0, 320.0]], 20);
    assert_eq!(c.status, "Stroke added");
    assert!(c.undo());
    assert_eq!((c.strokes.len(), c.status.as_str()), (1, "Undone"));
    assert!(c.redo());
    assert_eq!((c.strokes.len(), c.status.as_str()), (2, "Redone"));
    assert!(!c.redo());
    assert_eq!(c.status, "Nothing to redo");
    assert!(c.undo() && c.undo());
    assert!(!c.undo());
    assert_eq!((c.strokes.len(), c.status.as_str()), (0, "Nothing to undo"));
    // a new edit clears the redo stack (`pushSnapshot`)
    line(&mut c, &[[400.0, 100.0], [500.0, 120.0]], 30);
    assert!(c.redo.is_empty() && !c.redo());
}

#[test]
fn the_undo_stack_is_capped_at_3_on_lite_and_6_on_base() {
    for (lite, cap) in [(true, 3usize), (false, 6)] {
        let mut c = board(lite);
        for i in 0..9 { line(&mut c, &[[100.0, 50.0 + i as f64 * 40.0], [300.0, 60.0 + i as f64 * 40.0]], i); }
        assert_eq!(c.undo.len(), cap, "lite={lite}");
    }
}

#[test]
fn board_clear_and_erase_each_push_one_snapshot() {
    let mut c = board(false);
    line(&mut c, &[[100.0, 100.0], [300.0, 100.0]], 1);
    c.set_board("light");
    assert_eq!(c.status, "Light board");
    c.set_board("dark");
    assert_eq!(c.status, "Dark board");
    assert!(c.undo());
    assert_eq!(c.board, "light", "undo restores the board choice");
    // an eraser DRAG over two strokes is one snapshot ("Erased")
    let mut c = board(false);
    line(&mut c, &[[100.0, 100.0], [300.0, 100.0]], 1);
    line(&mut c, &[[100.0, 200.0], [300.0, 200.0]], 2);
    let n = c.undo.len();
    c.set_tool("eraser");
    c.pointer_down([150.0, 100.0], false, 3);
    // the session's move path (chalk_route) erases along the drag; the model's erase_at is it
    assert!(c.erase_at([150.0, 200.0]));
    assert!(c.pointer_up());
    assert_eq!(c.undo.len(), n + 1);
    assert_eq!(c.status, "Erased");
    assert!(c.strokes.is_empty());
    assert!(c.undo());
    assert_eq!(c.strokes.len(), 2, "undo brings both erased strokes back");
}

#[test]
fn the_hit_test_takes_the_nearest_stroke_not_the_first() {
    let mut c = board(false);
    line(&mut c, &[[100.0, 100.0], [400.0, 100.0]], 1);
    line(&mut c, &[[100.0, 120.0], [400.0, 120.0]], 2);
    // 6 px from the second, 14 px from the first: 1.5.26's `hit` keeps the closest
    assert_eq!(c.nearest([250.0, 114.0], 26.0), Some(1));
    c.set_tool("eraser");
    c.pointer_down([250.0, 114.0], false, 3);
    c.pointer_up();
    assert_eq!(c.strokes.len(), 1);
    assert_eq!(c.strokes[0].pts[0][1], 100.0, "the NEAR stroke went, the far one stayed");
    // a short stroke is hit from inside the radius even outside its own box
    let mut d = board(false);
    line(&mut d, &[[600.0, 600.0], [604.0, 600.0]], 1);
    assert!(d.nearest([602.0, 620.0], 26.0).is_some(), "bboxHit pads the box by the radius");
}

fn square(c: &mut Chalk, x0: f64, y0: f64, s: f64) {
    line(c, &[[x0, y0], [x0 + s, y0], [x0 + s, y0 + s], [x0, y0 + s], [x0, y0]], 1);
}

#[test]
fn fill_floods_an_enclosed_area_and_reports_the_1_5_26_misses() {
    let mut c = board(true);
    square(&mut c, 300.0, 200.0, 240.0);
    c.set_tool("fill");
    assert!(c.pointer_down([420.0, 320.0], true, 5), "a press inside the square fills");
    assert_eq!(c.status, "Area filled");
    let f = c.strokes.last().unwrap().clone();
    assert_eq!(f.tool, "fill");
    assert_eq!(f.opacity, Some(0.24), "auto colour fills at .24");
    let b = f.bounds();
    assert!(b[0] > 300.0 && b[2] < 540.0 && b[1] > 200.0 && b[3] < 440.0, "the fill stays inside the square: {b:?}");
    assert!(b[2] - b[0] > 180.0 && b[3] - b[1] > 180.0, "and covers it: {b:?}");
    assert!(f.spans.len() <= 520, "lite span cap");
    // JSON round trip keeps spans + opacity (`cloneStroke`)
    let back = Stroke::from_json(&f.to_json()).unwrap();
    assert_eq!(back.spans, f.spans);
    assert_eq!(back.opacity, f.opacity);
    // a press ON the line, and a press in the open, report 1.5.26's lines
    let n = c.strokes.len();
    assert!(!c.pointer_down([300.0, 320.0], true, 6));
    assert_eq!(c.status, "Tap inside an enclosed area, not on a line");
    assert!(!c.pointer_down([1500.0, 800.0], true, 7));
    assert_eq!(c.status, "Fill needs a more enclosed area");
    assert_eq!(c.strokes.len(), n);
    // the fill is undoable and hit by the eraser
    c.set_tool("eraser");
    c.pointer_down([420.0, 320.0], true, 8);
    c.pointer_up();
    assert!(c.strokes.iter().all(|s| s.tool != "fill"), "the eraser hits a fill inside its spans");
}

#[test]
fn edit_selects_and_pins_extends_deletes_like_show_actions() {
    let mut c = board(false);
    line(&mut c, &[[100.0, 100.0], [300.0, 100.0]], 1);
    c.set_tool("edit");
    c.pointer_down([600.0, 600.0], false, 2);
    assert_eq!((c.selected, c.status.as_str()), (None, "No stroke selected"));
    c.pointer_down([200.0, 110.0], false, 3);
    let id = c.strokes[0].id;
    assert_eq!(c.selected, Some(id));
    assert_eq!(c.status, "Temporary stroke");
    let (label, btns) = c.edit_actions().unwrap();
    assert_eq!(label, "Temporary");
    let names: Vec<&str> = btns.iter().map(|b| b.0.as_str()).collect();
    assert_eq!(names, ["Pin", "+1d", "+2d", "+3d", "Delete", "Done"]);
    assert!(c.edit_action("edit:pin", 50));
    assert!(c.strokes[0].persistent);
    assert_eq!(c.status, "Pinned");
    assert!(c.strokes[0].to_json()["expiresAt"].is_null(), "a pinned stroke saves expiresAt: null");
    assert_eq!(c.edit_actions().unwrap().1.iter().map(|b| b.0.as_str()).collect::<Vec<_>>(), ["Unpin", "Delete", "Done"]);
    assert!(c.edit_action("edit:unpin", 50));
    assert_eq!((c.strokes[0].persistent, c.strokes[0].expires_at), (false, 50 + 2 * 86_400_000));
    assert!(c.edit_action("edit:+3d", 60));
    assert_eq!(c.strokes[0].expires_at, 60 + 3 * 86_400_000);
    assert_eq!(c.status, "Extended +3d");
    assert!(c.edit_action("edit:delete", 70));
    assert!(c.strokes.is_empty() && c.selected.is_none());
    assert_eq!(c.status, "Deleted");
    assert!(c.undo());
    assert_eq!(c.strokes.len(), 1, "Delete is undoable");
}

#[test]
fn the_built_surface_paints_the_tools_state() {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else { panic!("DASHGO_KIOSK_FONTS required") };
    let mut rp = Replay::new(load_faces(&dir));
    let mut c = board(true);
    let tags = |c: &Chalk, rp: &mut Replay| build_themed(c, 1920.0, 1080.0, "lite", "basic", rp).hits.iter().map(|h| h.tag.clone()).collect::<Vec<_>>();
    let t0 = tags(&c, &mut rp);
    assert!(!t0.iter().any(|t| t == "undo:" || t == "redo:"), "disabled Undo/Redo take no press: {t0:?}");
    line(&mut c, &[[100.0, 100.0], [300.0, 100.0]], 1);
    let t1 = tags(&c, &mut rp);
    assert!(t1.iter().any(|t| t == "undo:") && !t1.iter().any(|t| t == "redo:"), "{t1:?}");
    c.set_tool("edit");
    c.pointer_down([200.0, 104.0], false, 2);
    c.settle_all_now();
    let b = build_themed(&c, 1920.0, 1080.0, "lite", "basic", &mut rp);
    let t2: Vec<String> = b.hits.iter().map(|h| h.tag.clone()).collect();
    for t in ["edit:pin", "edit:+1d", "edit:+2d", "edit:+3d", "edit:delete", "edit:done"] {
        assert!(t2.iter().any(|x| x == t), "the Edit row offers {t}: {t2:?}");
    }
    let svg = b.items.iter().find_map(|it| it.svg_src().filter(|v| v.contains("cbsvg")).map(str::to_string)).unwrap();
    assert!(svg.contains("stroke-dasharray=\"10 7\"") && svg.contains("feDropShadow"), "the selection paints dashed with the glow");
}
