//! V4 feed — the on-screen keyboard surface (crop `6b_osk_keyboard`) on the `osk_*` scenes.
//!
//! C9 gave the keyboard a real Rust layout (`layout::osk_geom`): the `#osk` panel border box,
//! every `.oskrow` and every `.oskkey` (including the grow-driven wide keys: shift / enter /
//! backspace / space), the per-tier row heights, and the `--osk-h = ceil(rect height || 300)`
//! anchor the app writes in `shared-osk.js:182-183` and the host padding it pushes. This feed
//! runs that layout on the scene payload and emits the V2 owner-key table for the surface.
//!
//! The join is (row index, key index) inside `#osk` — the same join `tests/layout_osk_geom.rs`
//! uses against the C9 box fixtures. Before anything is substituted the feed PROVES the scene and
//! the model agree on every painted key box (within one LayoutUnit = 1/64 px, the quantization
//! 2.52.6 paints at); a disagreement panics naming the row/key instead of substituting a rect the
//! pixels would contradict.
//!
//! Left out of the table: the `.oskrow` containers (they paint nothing — transparent flex rows;
//! the C9 structural gate checks every one of them, `tests/layout_osk_geom.rs`), keys fully
//! clipped past the left edge (the panel rides the capture frame's `translateX(-50%)`, so the
//! first keys of a row fall outside the viewport and WebKit never painted them), the `.oskhint`
//! text line (text run, no rect item), and the `#__oskprobe` / `.oskfield` synthetic capture
//! probe. `--osk-h` and the host `padding-bottom` it drives are not painted in this crop — they
//! are gated structurally against the captures instead.
use super::feed::*;
use crate::layout::calendar::cal_wx_geom::FaceAt;
use crate::layout::osk_geom::{font_lanes, OskFont, OskGeom};
use crate::layout::sidebar_geom::normal_box;
use crate::render::Replay;
use std::cell::RefCell;

/// 1 LayoutUnit in px — the 2.52.6 paint quantum. Everything the model emits is an integer LU.
const LU: f64 = 1.0 / 64.0;

/// The `line-height:normal` boxes for the app UI face at the three keyboard lanes, measured by the
/// T2 paint lane — identical recipe to the one `tests/layout_osk_geom.rs` gates with. The scene's
/// keyboard paints key glyphs at weight 700 (`.oskkey`) and the hint at 800 (theme-weather.css:56).
fn app_font(vw: f64, rp: &RefCell<Replay>, sans: &str) -> OskFont {
    let box_of = |adv: f32, ascent: f32, descent: f32, line_gap: f32| {
        normal_box(&FaceAt { adv, ascent, descent, line_gap })
    };
    let mut lane = |px: f64| -> f64 {
        let m = rp.borrow_mut().measure("Synthetic Field Text", sans, 700, px as f32, 0.0);
        box_of(m.width, m.ascent, m.descent, m.line_gap)
    };
    let mut f = font_lanes(vw, &mut lane);
    let m = rp.borrow_mut().measure("Numbers only.", sans, 800, 12.0, 0.0);
    f.hint_line = box_of(m.width, m.ascent, m.descent, m.line_gap);
    f
}

/// Index of this path's own segment (`…>button.oskkey[7]` -> 7); the DOM order WebKit painted in.
fn own_idx(p: &str) -> usize {
    parse_seg(p.split('>').next_back().unwrap_or(p)).idx
}

fn near(what: &str, got: [f64; 4], want: Rect, key: &str) {
    let d: Vec<f64> = got.iter().zip(want.iter()).map(|(a, b)| (a - b).abs()).collect();
    let worst = d.iter().cloned().fold(0.0f64, f64::max);
    assert!(worst <= LU, "OSK feed join: {key} {what} disagrees with the scene by {worst:.5}px {got:?} vs {want:?} — the model and this capture do not agree, refusing to substitute");
}

/// The keyboard surface for one `osk_*` scene, with the SHIPPED Q42 space-key cap.
pub fn feed_osk(scene: &Scene, rp: &RefCell<Replay>) -> SurfaceFeed {
    feed_osk_at(scene, rp, crate::layout::osk_geom::SPACE_MAX_W)
}

/// [`feed_osk`] with the `.oskkey.space` cap supplied. `f64::INFINITY` replays 1.5.26, where the
/// later `max-width:none` (`control/message-scroll-feed.css:65`) shadowed both author caps (Q42);
/// the pixel gate uses that arm so its R1 keyboard is laid out exactly like the capture's.
pub fn feed_osk_at(scene: &Scene, rp: &RefCell<Replay>, space_max: f64) -> SurfaceFeed {
    let (w, h) = scene.viewport();
    let (sans, _) = crate::render::fontpresets::preset_stacks("default");
    let font = app_font(w, rp, sans);
    // The scenes open the keyboard on a synthetic TEXT field: letters layer, no shift/caps latch,
    // the default submit label. Geometry is layer-invariant for the letters family (shift changes
    // labels only), which the C9 capture matrix confirms for all 7 modes x 4 layers.
    let tree = crate::layout::osk_rows::osk_tree("text", "letters", false, false, "Enter");
    let g: OskGeom = crate::layout::osk_geom::layout_osk_capped(&tree, w, h, &font, space_max);
    let body = scene.body();
    let osk_p = scene.kid(&body, "div", &["show"], Some("osk")).expect("#osk.show in the osk scene");
    let px = |r: crate::layout::launcher::RectL| -> Rect {
        [r.x as f64 * LU, r.y as f64 * LU, r.w as f64 * LU, r.h as f64 * LU]
    };
    let mut boxes: Vec<FeedBox> = Vec::new();

    // panel: paints (background + 1px top border + rounded top) -> bare entry, old = scene anchor
    let panel = px(g.panel);
    if let Some(r) = scene.rect_at(&osk_p) {
        near("panel", panel, r, &osk_p);
        boxes.push(FeedBox { owner: osk_p.clone(), class: "osk-panel", old: None, new: panel });
    }

    // keys: joined by (row idx, key idx); only WebKit-painted (unclipped) keys exist in the scene.
    let mut joined = 0usize;
    let mut q42_rows = 0usize;
    for rp_ in scene.kids_by(&osk_p, "div", &["oskrow"], None) {
        let ri = own_idx(&rp_);
        let Some(mrow) = g.rows.get(ri) else {
            panic!("OSK feed: the scene has row {ri} but the model made {} rows", g.rows.len());
        };
        // Collect the keys WebKit painted in this row, in DOM order.
        let joined_row: Vec<(String, usize, Rect)> = scene
            .kids_by(&rp_, "button", &["oskkey"], None)
            .into_iter()
            .filter_map(|kp| {
                let ki = own_idx(&kp);
                let r = scene.rect_at(&kp)?;
                Some((kp, ki, r))
            })
            .collect();
        // The Q42 footprint only applies to the SHIPPED cap; the `f64::INFINITY` arm replays
        // 1.5.26 and must keep plain 1-LU parity.
        let space = mrow
            .keys
            .iter()
            .position(|k| k.cls.split_whitespace().any(|c| c == "space"))
            .filter(|_| space_max.is_finite());
        match space {
            // Q42 (owner D52): a row carrying the space key joins with a DECLARED footprint instead
            // of the 1-LU parity every other key keeps — see `osk_geom::q42_row_delta`.
            Some(si) => {
                // Only the keys WebKit PAINTED are compared (the panel rides the capture frame's
                // translateX(-50%), so the row's left keys never painted); the fewer-than-full-row
                // footprint check is `q42_row_delta`, the whole-row conservation is the C9 gate's.
                let idx: Vec<usize> = joined_row.iter().map(|(_, ki, _)| *ki).collect();
                let model_w: Vec<f64> = idx.iter().map(|ki| px(mrow.keys[*ki].rect)[2]).collect();
                let scene_w: Vec<f64> = joined_row.iter().map(|(_, _, r)| r[2]).collect();
                let painted_space = idx.iter().position(|ki| *ki == si).expect("the space key itself paints");
                crate::layout::osk_geom::q42_row_delta(&model_w, &scene_w, painted_space)
                    .unwrap_or_else(|e| panic!("OSK feed join: key[{ri}] Q42 row disagrees with the capture: {e}"));
                // The row may not grow or shrink: its last painted key's right edge is the row's
                // own right edge and must not move (the split inside it is the delta).
                let (_, lr) = joined_row.last().map(|(o, ki, r)| (o, (*ki, *r))).expect("non-empty row");
                let mg = px(mrow.keys[lr.0].rect);
                assert!(((mg[0] + mg[2]) - (lr.1[0] + lr.1[2])).abs() <= LU * mrow.keys.len() as f64, "key[{ri}] Q42 row: the last key's right edge moved ({:?} vs {:?})", mg, lr.1);
                q42_rows += 1;
                for (kp, ki, r) in &joined_row {
                    boxes.push(FeedBox { owner: kp.clone(), class: "osk-key", old: None, new: px(mrow.keys[*ki].rect) });
                    let _ = r;
                    joined += 1;
                }
            }
            None => {
                for (kp, ki, r) in &joined_row {
                    let got = px(mrow.keys[*ki].rect);
                    near(&format!("key[{ri}].[{ki}] {:?}", mrow.keys[*ki].label), got, *r, kp);
                    boxes.push(FeedBox { owner: kp.clone(), class: "osk-key", old: None, new: got });
                    joined += 1;
                }
            }
        }
    }
    assert_eq!(q42_rows, usize::from(space_max.is_finite()), "OSK feed: the space key's row (found {q42_rows})");
    assert!(joined >= 20, "OSK feed: only {joined} key boxes joined the scene — the keyboard table is too thin to gate");

    SurfaceFeed {
        surface: "osk",
        boxes,
        left_out: vec![
            (".oskrow", "paints nothing (transparent flex row): every .oskrow box is checked structurally by the C9 gate (tests/layout_osk_geom.rs) — no scene rect to substitute, left at its WebKit position"),
            (".oskkey clipped past the left edge", "the panel rides the capture frame's translateX(-50%), so a row's first keys fall outside the viewport and WebKit never painted a rect item for them; substituting a rect for an owner the scene never painted would fabricate pixels"),
            (".oskhint", "a text line (no rect item); its box and the seam it adds to --osk-h are gated by the C9 gate"),
            ("#__oskprobe / .oskfield", "synthetic capture probe element, not app layout"),
            ("--osk-h / host padding-bottom + scroll", "the measured-height anchor (shared-osk.js:182) and the host padding it pushes paint nothing in this crop; gated structurally against the C9 captures (osk_geom::OskHostPush)"),
        ],
    }
}