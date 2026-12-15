//! F23-5 gate — the Lists dock's SMALL-SCREEN branches (`lists-dock.css:147-162`): `<=900px`
//! (`--listsdock-compact-h:58px`, head/action/ticker/typography shrink) and `<=640px`
//! (summary gap, title/count sizes, one-column toolbar).
//!
//! The committed captures only exist at 1920x1080 and 1024x600, i.e. on the WIDE branch, so this
//! gate is numeric: it builds the dock's geometry through the same `geom` the painter calls and
//! asserts the branch edges (just above / at / below each `max-width`, which is INCLUSIVE).
//!
//! Mutations run by hand (each must fail this file):
//! * `listsdock_bp::BREAK_MID` 900 -> 899 (or `of`'s `<=` -> `<`): every 900 px assertion fails.
//! * `mid().compact_h` 58 -> 64: the head/section heights at 900 and 800 fail.
//! * `small()`'s `stack_toolbar` -> false: the 640 px toolbar-row assertion fails.
use std::cell::RefCell;

use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::listsdock::{geom, row_h_at};
use dashgo_kiosk::scene_build::listsdock_bp::{self, BREAK_MID, BREAK_SMALL};
use serde_json::json;

fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as geom_prefs)");
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}

/// A synthetic two-slot dock summary (synthetic titles only).
fn summary(expanded: bool) -> serde_json::Value {
    json!({
        "totalOpenCount": 3,
        "activeSlot": "todo",
        "expanded": expanded,
        "slots": [
            {"slot": "todo", "listId": "l1", "title": "House", "openCount": 2, "items": [
                {"id": "t1", "title": "Wipe counters", "status": "open", "assignee": "A"},
                {"id": "t2", "title": "Water plants", "status": "open"}
            ]},
            {"slot": "grocery", "listId": "l2", "title": "Shop", "openCount": 1, "items": [
                {"id": "g1", "title": "Oat milk", "status": "open"}
            ]}
        ]
    })
}

#[test]
fn compact_row_height_edges() {
    let s = summary(false);
    // `max-width:900px` is inclusive: 900 takes the compact 58 px row, 901 does not.
    assert_eq!(row_h_at(&s, 1920.0, 1080.0), 64.0);
    assert_eq!(row_h_at(&s, 901.0, 600.0), 64.0);
    assert_eq!(row_h_at(&s, 900.0, 600.0), 58.0);
    assert_eq!(row_h_at(&s, 800.0, 480.0), 58.0);
    assert_eq!(row_h_at(&s, 641.0, 480.0), 58.0);
    assert_eq!(row_h_at(&s, 640.0, 480.0), 58.0, "the 640 branch keeps the 900 row height");
}

#[test]
fn expanded_row_height_edges() {
    let e = summary(true);
    // `--listsdock-expanded-h:clamp(142px,28vh,238px)` / `clamp(128px,27vh,174px)`.
    assert_eq!(row_h_at(&e, 1920.0, 1080.0), 238.0);
    assert_eq!(row_h_at(&e, 1024.0, 600.0), 168.0, "28vh of 600");
    assert_eq!(row_h_at(&e, 899.0, 600.0), 162.0, "27vh of 600");
    assert_eq!(row_h_at(&e, 900.0, 600.0), 162.0);
    assert_eq!(row_h_at(&e, 800.0, 480.0), 129.59375, "27vh of 480 (129.6), floored to 1/64 px");
    assert_eq!(row_h_at(&e, 800.0, 400.0), 128.0, "27vh of 400 hits the clamp");
}

#[test]
fn head_and_chrome_shrink_at_900() {
    let s = summary(false);
    let rp = replay();
    let mut rp = rp.borrow_mut();

    let wide = geom(1024.0, 600.0, 64.0, &s, "Ticker", &mut rp);
    assert_eq!(wide.head[3], 64.0);
    assert_eq!(wide.title[0], 16.0, "`.listsdock-head` padding 8px 16px");
    assert_eq!(wide.toggle[3], 46.0, "`.listsdock-action` min-height 46px");
    assert_eq!(wide.ticker[3], 44.0);
    assert_eq!(wide.copy0[3], 42.0);

    let mid = geom(900.0, 600.0, 58.0, &s, "Ticker", &mut rp);
    assert_eq!(mid.head[3], 58.0, "`--listsdock-compact-h:58px` sizes the head's min-height");
    assert_eq!(mid.section[3], 58.0);
    assert_eq!(mid.section[1], 542.0, "the row sits on the viewport's bottom edge");
    assert_eq!(mid.title[0], 10.0, "`.listsdock-head` padding 6px 10px");
    assert_eq!(mid.toggle[3], 42.0, "42 px action below 900");
    assert_eq!(mid.ticker[3], 40.0);
    assert_eq!(mid.copy0[3], 38.0);
    assert!(mid.head[1] <= mid.title[1] && mid.title[1] < mid.head[1] + mid.head[3], "title stays in the head");

    // Just above the break the wide numbers hold, so the assertion pair brackets the threshold.
    let above = geom(900.5, 600.0, 64.0, &s, "Ticker", &mut rp);
    assert_eq!(above.head[3], 64.0);
    assert_eq!(above.title[0], 16.0);
    assert_eq!(above.toggle[3], 46.0);
}

#[test]
fn small_branch_typography_and_gap() {
    let s = summary(false);
    let rp = replay();
    let mut rp = rp.borrow_mut();

    let b900 = listsdock_bp::of(BREAK_MID);
    assert_eq!((b900.title_fs, b900.count_fs), (16.0, 13.0));
    let b640 = listsdock_bp::of(BREAK_SMALL);
    assert_eq!((b640.title_fs, b640.count_fs, b640.summary_gap), (14.0, 12.0, 5.0));
    // 641 still reports the 900 branch's typography.
    let b641 = listsdock_bp::of(BREAK_SMALL + 1.0);
    assert_eq!((b641.title_fs, b641.count_fs, b641.summary_gap), (16.0, 13.0, 8.0));

    let wide = geom(1024.0, 600.0, 64.0, &s, "Ticker", &mut rp);
    let small = geom(640.0, 480.0, 58.0, &s, "Ticker", &mut rp);
    // The summary's second item starts one gap after the first: the rects carry the branch's gap.
    let wide_gap = wide.count[0] - (wide.title[0] + wide.title[2]);
    let small_gap = small.count[0] - (small.title[0] + small.title[2]);
    assert!((wide_gap - 8.0).abs() < 0.01, "wide summary gap 8, got {wide_gap}");
    assert!((small_gap - 5.0).abs() < 0.01, "<=640 summary gap 5, got {small_gap}");
}

#[test]
fn toolbar_stacks_at_640() {
    let s = summary(true);
    let rp = replay();
    let mut rp = rp.borrow_mut();

    // 641: two grid columns — `Open full list` sits on the add button's row, at its right edge.
    let wide = geom(641.0, 600.0, 162.0, &s, "Ticker", &mut rp);
    let body = wide.body.as_ref().expect("expanded body");
    assert_eq!(body.add[0][1], body.open[0][1], "one toolbar row above 640");
    assert!(body.open[0][0] > body.add[0][0] + 1.0, "two columns: the open button starts right of add");

    // 640: `grid-template-columns:1fr` stacks them; both are full width.
    let small = geom(640.0, 480.0, 129.6, &s, "Ticker", &mut rp);
    let body = small.body.as_ref().expect("expanded body");
    assert!(body.open[0][1] >= body.add[0][1] + body.add[0][3], "stacked: open starts below add");
    assert!((body.open[0][2] - body.add[0][2]).abs() < 0.01, "both tracks are the 1fr width");
    assert!((body.add[0][0] - 10.0).abs() < 0.01, "`.listsdock-body` padding 0 10px below 900");
}
