#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F3c-2 — the rotating compliment fits the lane it rotates in (G14 half 2, the dev device: "two-line
//! messages cut half off"). The lane's `#comptext` line slots were laid out at the line-height of
//! the FIXED slot count while the fit chose the size for the lines it actually measured, and a
//! size the 1.5.26 search REJECTED (`largest_for_lines` → 0) was painted anyway, so a two-line
//! message's second line ran past the lane's bottom edge.
//!
//! Both viewports, for the fixture's own message and for synthetic 1- and 2-line messages:
//!  (a) every painted `#comptext` line box lies inside the lane's fitted text box, and
//!      `painted_lines * lh <= usable_height` for the size the fit picked;
//!  (b) rasterised: the band below the text box (down to the lane's bottom edge) has NO glyph ink
//!      while the last fitted line's own rows DO — a clipped second line puts ink in that band;
//!  (c) a short message still gets one line at a larger size than a long one (no tiny-text fit).
//!
//! The rule being matched: `app/ui/js/messages-fit.js` `fitsIn` (lines*ratio ≤ box.height −
//! `complimentVerticalFitReserve`) and `findLargest`, plus `complimentFitLineHeight` (1.06 for one
//! line, 1.13 for two); see `scene_build::msgtext` for the port and the measured numbers.
#![allow(clippy::needless_range_loop)]
#[path = "geom_prefs_shared/mod.rs"]
mod shared;
use shared::Ctx;

use dashgo_kiosk::data::model::Messages;
use dashgo_kiosk::kiosk::msglane::Lane;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::msgtext;
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed_calendar::sb_fit;
use serde_json::json;

/// Long enough to need two lane lines at both viewports; short enough that the planner still
/// calls it readable at the 2-line floor (the device message needed the hard-floor fallback).
const LONG: &str = "A synthetic compliment long enough to wrap across two lane lines on both viewports for sure";
/// Under the readable two-line floor at 1024x600: the planner rejects it, so this is the case
/// that used to paint a size the search had rejected (the bounded clip of messages-fit.js:226).
const XLONG: &str = "A synthetic compliment long enough to need a size under the readable two-line floor so the planner calls it unreadable, which is what the device message did";
const SHORT: &str = "Nicely done";

/// Build the dashboard with the fixture's message replaced by `text` (`None` = the fixture's own);
/// returns the scene and the message the lane was built with (`dash.rs:137` picks the first).
fn build(c: &Ctx, text: Option<&str>) -> (Scene, String) {
    let z = Zone::load_named("America/Chicago");
    let mut data = data_from_payload(&c.payload);
    if let Some(t) = text {
        data.messages = Messages::compliments_from_value(&json!({ "total": 1, "messages": [{ "text": t, "origin": "custom" }] }));
    }
    let first = data.messages.compliment_texts.first().cloned().unwrap_or_default();
    let seam = DashScene::from_payload(&c.payload);
    let clock = seam.clock(true);
    let mut rp = Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").expect("fonts")));
    (build_dashboard(&data, &seam, c.vp, &c.profile, &clock, &z, &c.chrome, &c.table, &mut rp).scene, first)
}

/// The lane rect and the `#comptext` box inside it: `(lane, box)`, `box = [x, y, w, h]` with `h`
/// the usable height.
///
/// FX1-A: the box's x/width come from the BUILT scene (the lane's detected `#comptext` slots) —
/// `#comptext` is the 1.5.26 flex row's item, so it starts after `#sun`'s full width (moon slot +
/// gap + `.suntimes`) and is capped by `max-width`, which the lane rect alone cannot say. `y`/`h`
/// stay the lane's own padding arithmetic (`msgtext::build`).
fn lane_boxes(c: &Ctx) -> ([f64; 4], [f64; 4]) {
    let vh = c.vp.1;
    let lane = [c.chrome.wrap[0], c.chrome.wrap[1] + c.chrome.wrap[3] + 3.0, c.chrome.wrap[2], (vh - (c.chrome.wrap[1] + c.chrome.wrap[3] + 3.0)).max(0.0)];
    let (_, st) = c.table.elements.iter().find(|(k, _)| k.ends_with("#compliment[1]>div#comptext[1]")).expect("comptext style");
    let pad = [st.padding[0], st.padding[3], st.padding[1]];
    let tier = sb_fit(c.vp.0, c.vp.1);
    let (fixture, _) = build(c, None);
    let built = Lane::detect_scene(&fixture, &tier).expect("the builder produces the compliment lane");
    let x = built.rect[0] as f64;
    let w = (built.rect[2] - built.rect[0]) as f64;
    (lane, [x, lane[1] + pad[0], w.max(1.0), (lane[3] - pad[0] * 2.0).max(1.0)])
}

/// The painted `#comptext` line boxes, in paint order.
fn line_boxes(sc: &Scene) -> Vec<[f32; 4]> {
    sc.items.iter().filter(|it| it.owner.as_deref().unwrap_or("").contains("#comptext[1]>span[")).map(|it| it.bbox).collect()
}

/// The line strings the lane painted (empty placeholders included), with the size and pitch.
fn painted(c: &Ctx, sc: &Scene, box_: &[f64; 4], text: &str) -> (Vec<String>, f64, f64) {
    let tier = sb_fit(c.vp.0, c.vp.1);
    let face = Lane::detect_scene(sc, &tier).expect("the lane is in the built scene").face;
    let mut rp = Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").unwrap()));
    let (lines, size) = msgtext::fit(&mut rp, text, &face, box_[2], box_[3]);
    let lh = msgtext::line_pitch(size, lines.len());
    (lines, size, lh)
}

/// Bright (text) pixels in `[x0, x1)` of row `ry`.
fn ink(rp: &Replay, ry: i32, x0: i32, x1: i32) -> usize {
    let (pw, ph) = (rp.pm.width() as i32, rp.pm.height() as i32);
    assert!(ry >= 0 && ry < ph, "row {ry} is off the {pw}x{ph} frame");
    let mut n = 0;
    for px in x0.max(0)..x1.min(pw) {
        let p = &rp.pm.data()[((ry as usize * pw as usize + px as usize) * 4)..][..4];
        if p[0] as u16 + p[1] as u16 + p[2] as u16 > 300 { n += 1; }
    }
    n
}

/// (a) Every painted line box is inside the lane's fitted text box, and the fitted lines at the
/// pitch they were painted with fit the usable height.
#[test]
fn painted_line_boxes_fit_the_lane() {
    if !shared::gated() { return; }
    for wh in ["1920x1080", "1024x600"] {
        let c = &shared::ctx(wh);
        let (lane, bx) = lane_boxes(c);
        let lane_bottom = lane[1] + lane[3];
        for (label, text) in [("fixture", None), ("short", Some(SHORT)), ("long", Some(LONG)), ("xlong", Some(XLONG))] {
            let (sc, msg) = build(c, text);
            let boxes = line_boxes(&sc);
            assert_eq!(boxes.len(), msgtext::MAX_LINES, "{wh}/{label}: the lane emits its fixed slot pair");
            let (lines, size, lh) = painted(c, &sc, &bx, &msg);
            let shown = lines.iter().filter(|l| !l.trim().is_empty()).count();
            // An empty message (the fixture's) paints the nbsp placeholder, not a real line.
            assert!(shown >= 1 || msg.trim().is_empty(), "{wh}/{label}: the lane painted no line for a non-empty message");
            assert!((shown as f64) * lh <= bx[3] + 0.5, "{wh}/{label}: {shown} lines at pitch {lh} overflow the {}px usable lane height (size {size})", bx[3]);
            let (bt, bb, bl, br) = (bx[1] as f32, (bx[1] + bx[3]) as f32, bx[0] as f32, (bx[0] + bx[2]) as f32);
            for (i, b) in boxes.iter().enumerate() {
                let why = format!("{wh}/{label}: slot {i} box {b:?} size {size} lh {lh} usable [{bt:.0},{bb:.0}] lane bottom {lane_bottom:.0}");
                assert!(b[1] >= bt - 1.5, "{why}: above the box top");
                assert!(b[3] <= bb + 1.5, "{why}: BELOW THE LANE'S BOTTOM EDGE (the F3c-2 clip)");
                assert!(b[3] <= lane_bottom as f32 + 0.5, "{why}: below the lane's bottom edge");
                assert!(b[0] >= bl - 1.5 && b[2] <= br + 1.5, "{why}: outside the box's x range");
                assert!((b[3] - b[1] - lh as f32).abs() <= 2.5, "{why}: the slot is not one pitch tall");  // +1px raster expansion per edge
            }
        }
    }
}

/// (b) The pixel gate: nothing is painted below the lane's text box down to the lane's bottom
/// edge, and the last fitted line still has its ink above it. A half-cut line 2 paints ink in
/// that band, which is exactly the reported symptom.
#[test]
fn no_text_ink_below_the_lane_text_box() {
    if !shared::gated() { return; }
    for wh in ["1920x1080", "1024x600"] {
        let c = &shared::ctx(wh);
        let (lane, bx) = lane_boxes(c);
        let (x0, x1) = (bx[0] as i32, (bx[0] + bx[2]) as i32);
        for (label, text) in [("fixture", None), ("long", Some(LONG)), ("xlong", Some(XLONG))] {
            let (sc, msg) = build(c, text);
            let (lines, size, lh) = painted(c, &sc, &bx, &msg);
            let shown = lines.iter().filter(|l| !l.trim().is_empty()).count();
            let mut rp = Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").unwrap()));
            rp.paint(&sc);
            let band: Vec<i32> = ((usable(bx[1] + bx[3]) + 1)..(lane[1] + lane[3]) as i32).collect();
            let bad: Vec<(i32, usize)> = band.iter().map(|r| (*r, ink(&rp, *r, x0, x1))).filter(|(_, n)| *n > 0).collect();
            assert!(bad.is_empty(), "{wh}/{label}: glyph ink below the text box (size {size}, {shown} lines at {lh}): {bad:?}");
            if label != "fixture" {
                let top = bx[1] + (shown - 1) as f64 * lh;
                // FX1-A: the sampling window starts at 0.25 of the slot, not 0.2. The lane's box is
                // 39 px narrower at 1024x600 (the 1.5.26 flex row starts `#comptext` after
                // `.suntimes`, not after `.moon`), so the same message fits at 17 px / pitch 19
                // instead of 19 px / 21, and at 17 px the cap tops land 4 px (0.21·lh) into the
                // slot: the old 0.2 bound sampled one blank row above the line's first ink. The
                // gate's meaning — the last fitted line HAS ink inside its own rows, and NO ink
                // below the box (the assertion above, untouched) — is unchanged.
                let rows: Vec<(i32, usize)> = ((top + lh * 0.25) as i32..(top + lh * 0.85) as i32).map(|r| (r, ink(&rp, r, x0, x1))).collect();
                assert!(rows.iter().all(|(_, n)| *n > 0), "{wh}/{label}: the last fitted line has no ink: {rows:?}");
                assert!(rows.iter().map(|(_, n)| n).sum::<usize>() > 200, "{wh}/{label}: the last line's ink is too thin to be the text: {rows:?}");
            }
        }
    }
}

fn usable(bottom: f64) -> i32 {
    bottom.floor() as i32
}

/// (c) A short message is not pushed down to the long message's size: one line, and bigger.
#[test]
fn short_message_keeps_one_large_line() {
    if !shared::gated() { return; }
    for wh in ["1920x1080", "1024x600"] {
        let c = &shared::ctx(wh);
        let (_, bx) = lane_boxes(c);
        let tier = sb_fit(c.vp.0, c.vp.1);
        let (fixture, _) = build(c, None);
        let face = Lane::detect_scene(&fixture, &tier).expect("lane").face;
        let mut rp = Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").unwrap()));
        let (sl, ss) = msgtext::fit(&mut rp, SHORT, &face, bx[2], bx[3]);
        let (ll, ls) = msgtext::fit(&mut rp, LONG, &face, bx[2], bx[3]);
        assert_eq!(sl.len(), 1, "{wh}: the short message is one line");
        assert_eq!(ll.len(), 2, "{wh}: the long message needs the lane's two lines");
        assert!(ss > ls * 1.5, "{wh}: the short line ({ss}px) must stay far larger than the two-line fit ({ls}px)");
        assert!(ss >= 42.0, "{wh}: {ss}px is a tiny single line (minVisualSize is 42, COMP_FIT)");
        let (sc, _) = build(c, Some(SHORT));
        assert_eq!(line_boxes(&sc).len(), msgtext::MAX_LINES, "{wh}: the slot pair is still emitted");
    }
}

/// (d) the LIVE lane box is the union of the slots it painted — the box `msglane` re-fits every
/// rotation against (`Lane::detect_scene`). The old `y1 = v.r[1] + v.r[3] * MAX_LINES` inflated it
/// to three slot heights (195 px at 1920 where the lane's text box is 98), so every rotation after
/// the first was fitted for a box twice the lane's and its second line ran off the bottom edge —
/// the device's "two-line messages cut half off", which scene-level tests cannot see.
#[test]
fn live_lane_box_is_the_painted_slots() {
    for wh in ["1920x1080", "1024x600"] {
        let c = shared::ctx(wh);
        let tier = sb_fit(c.vp.0, c.vp.1);
        let (_, box_) = lane_boxes(&c);
        for text in [LONG, SHORT] {
            let (sc, txt) = build(&c, Some(text));
            let lane = Lane::detect_scene(&sc, &tier).expect("the lane's #comptext slots");
            let (lines, _size, lh) = painted(&c, &sc, &box_, &txt);
            let h = lane.rect[3] - lane.rect[1];
            let shown = lines.iter().filter(|l| !l.trim().is_empty()).count().max(1);
            assert!(
                h <= box_[3] as f32 + 1.0,
                "{wh}: the live lane box is {h} px but the lane's text box is {} px - the live lane must be the union of its painted slots, not slot_count x pitch",
                box_[3]
            );
            assert!(
                h + 1.0 >= shown as f32 * lh as f32,
                "{wh}: the live lane box {h} px must cover the {shown} painted line(s) at pitch {lh}"
            );
        }
    }
}
