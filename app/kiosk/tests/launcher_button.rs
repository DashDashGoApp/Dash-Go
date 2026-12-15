#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F3c-1 (G14): the bottom-left app-launcher button (`#compliment > button.cb-launch#cblaunch`)
//! showed a **white rectangle outline** on the device. Two questions, one symptom:
//!
//! * the three launcher dots: the probe that reported "32x20 at x=12" was reading `Item.bbox`,
//!   the conservative DAMAGE bounds (1 px snap pad + the 5 px reach of the captured
//!   `rgba(255,255,255,.16) 0 0 0 1px` spread ring); the painted rect is `box_geom().0` and was
//!   always the 8x8 disc the CSS describes (`rad=[999;4]` clamps against 8 px in `rrect`). The
//!   item test below pins BOTH views so the confusion cannot recur.
//! * the button itself: `bw=[1,1,1,0]` with `rad=[0,18,18,0]` fell into the per-side SQUARE-rect
//!   border path in `render/boxes.rs`, so the top/right/bottom sides painted past the 18 px
//!   corner arcs — the white rectangle. The pixel test below is the gate the item test cannot be.
//!
//! Fixture-driven (`fixtures/visual`), both captured viewports, same harness as `geom_prefs.rs`.
#[path = "geom_prefs_shared/mod.rs"]
mod shared;
use shared::*;

const BTN: &str = "button.cb-launch#cblaunch[0]";

fn near(a: u8, b: u8) -> bool {
    a.abs_diff(b) <= 2
}

#[test]
fn launcher_items_and_pixels() {
    assert!(gated());
    for (wh, ycss) in [("1920x1080", 968.5f32), ("1024x600", 494.5)] {
        let c = ctx(wh);
        let sc = build(&c, |_| {});
        // ---- (a) item level: exactly one button + exactly three dots, with the captured styles
        let btns: Vec<&_> = sc.items.iter().filter(|it| it.owner.as_deref().is_some_and(|o| o.ends_with(BTN))).collect();
        assert_eq!(btns.len(), 1, "{wh}: exactly one launcher button box");
        let (br, rad, bw, bc) = btns[0].box_geom().expect("launcher button is a box");
        assert_eq!(br, [0.0, ycss, 46.0, 100.0], "{wh}: button border box (chrome.rs LAUNCH_W/H)");
        assert_eq!(rad, [0.0, 18.0, 18.0, 0.0], "{wh}: right-side pill radius");
        assert_eq!(bw, [1.0, 1.0, 1.0, 0.0], "{wh}: 1 px border, no left side");
        for i in 0..3 {
            assert_eq!(bc[i][..3], [255.0, 255.0, 255.0], "{wh}: border rgb");
            assert!((bc[i][3] - 0.42).abs() < 1e-6, "{wh}: border alpha .42");
        }
        assert_eq!(bc[3][..3], [255.0, 255.0, 255.0]);
        assert!((bc[3][3] - 1.0).abs() < 1e-6, "{wh}: captured bc bottom side is solid");
        // leaf() reports Item.bbox: the 46x100 rect + the 1 px snap pad, grown by the button's own
        // drop shadow (`0 0 0 0 ... 2px 2px 10px` -> `items::push_box`'s reach = spread + 1.5*blur +
        // 4 = 19 px). D52: the halo is on BOTH tiers now (`lite-dashboard.css:78-81` dropped it on
        // Lite), so the 1920x1080 key moved from the bare 47x102 to the shadow-reached box.
        let lb = boxes_under(&sc, "cblaunch", "button");
        assert_eq!(lb.len(), 1);
        if wh == "1920x1080" {
            assert_eq!(lb[0], [0.0, 950.5, 68.0, 129.5], "{wh}: launcher button damage bbox (shadow reach)");
        } else {
            assert_eq!(lb[0], [0.0, 476.5, 68.0, 123.5], "{wh}: launcher button damage bbox (shadow reach)");
        }
        let dots: Vec<&_> = sc.items.iter().filter(|it| it.owner.as_deref().is_some_and(|o| o.contains("cb-launch") && o.ends_with("]")) && it.box_geom().is_some_and(|(_, _, dbw, _)| dbw == [0.0; 4]) && it.owner.as_deref().unwrap().rsplit('>').next().unwrap_or("").starts_with("span")).collect();
        assert_eq!(dots.len(), 3, "{wh}: exactly three dot boxes under the launcher");
        for (i, d) in dots.iter().enumerate() {
            let (r, drad, dbw, dbc) = d.box_geom().unwrap();
            assert_eq!(r, [18.0, ycss + 30.0 + 16.0 * i as f32, 8.0, 8.0], "{wh}: dot {i} PLACED rect (DOT_X/Y0/STEP)");
            assert_eq!(drad, [999.0; 4], "{wh}: dot radius clamps against the 8 px box in rrect");
            assert_eq!(dbw, [0.0; 4]);
            assert_eq!(dbc[0][..3], [255.0, 255.0, 255.0], "{wh}: dot currentColor white");
            // the "inflated 32x20 at x=12" reading: bbox = rect + 1 px snap pad + 5 px ring reach
            let lb = boxes_under(&sc, "cb-launch", "span");
            assert_eq!(lb[i], [12.0, r[1] - 6.0, 20.0, 20.0], "{wh}: dot damage bbox is the PADDED bounds, not the paint");
        }
        // ---- (b) pixel level: the raster the owner sees
        let fonts = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
        let mut rp = Replay::new(load_faces(&fonts));
        rp.paint(&sc);
        let w = rp.pm.width() as usize;
        let px = |x: i32, y: i32| {
            let p = rp.pm.pixels()[y as usize * w + x as usize];
            [p.red(), p.green(), p.blue(), p.alpha()]
        };
        let (bx, by) = (0i32, br[1].round() as i32); // snapped border box [bx..bx+46) x [by..by+100)
        // (i) border mid-points are the border colour rgba(255,255,255,.42) over the .96 panel
        for (tag, x, y) in [("top-mid", bx + 23, by), ("right-mid", bx + 45, by + 50), ("bot-mid", bx + 23, by + 99)] {
            let p = px(x, y);
            assert!(near(p[0], 137) && near(p[1], 140) && near(p[2], 143) && p[3] == 255, "{wh} {tag} ({x},{y}) = {p:?}, want border .42-over-panel [137,140,143]");
        }
        // (ii) just OUTSIDE the 18 px arcs at the top-right / bottom-right corners: on the base
        // build these carried a border blend (>= [113,113,115] over anything in this stack) —
        // the white rectangle. They must now be the bare dark base under the button (< 90).
        for (tag, x, y) in [("TR-toprow", bx + 44, by), ("TR-rightcol", bx + 45, by + 1), ("BR", bx + 45, by + 98)] {
            let p = px(x, y);
            assert!(p[0] < 90 && p[1] < 90 && p[2] < 90, "{wh} {tag} ({x},{y}) = {p:?}: outside the radius must not be border-coloured");
            assert!(!(near(p[0], 137) && near(p[1], 140) && near(p[2], 143)), "{wh} {tag} must not be the border colour");
        }
        // (iii) the dots: 8 px white disc centred at (bx+22, by+34) for dot 0, with the 1 px
        // rgba(255,255,255,.16) spread ring at column bx+17; nothing white 5 px outside.
        for i in 0..3u32 {
            let cy = by + 34 + 16 * i as i32;
            let p = px(bx + 22, cy);
            assert_eq!(p, [255, 255, 255, 255], "{wh}: dot {i} centre ({},{}) = {p:?}", bx + 22, cy);
            let r = px(bx + 17, cy);
            assert!(near(r[0], 84) && near(r[1], 89) && near(r[2], 93), "{wh}: dot {i} ring = .16-over-panel, got {r:?}");
            let o = px(bx + 31, cy);
            assert!(o[0] < 120 && o[1] < 120 && o[2] < 120, "{wh}: 5 px right of dot {i} must not be white, got {o:?}");
        }
    }
}
