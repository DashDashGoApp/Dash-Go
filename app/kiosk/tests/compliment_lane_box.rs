//! FX1-A — the rotating message lane sits BETWEEN the sunrise/sunset times and the "Check soon"
//! warning pill, and its lines are CENTRE-aligned, exactly as 1.5.26's `#compliment` flex row does
//! (`app/ui/css/dashboard/sidebar-weather-messages.css:78-176`, at v1.5.26):
//!
//! * `#compliment{display:flex;align-items:center;padding:12px 36px}` holds, in flow order, the
//!   ABSOLUTELY-positioned launcher (no flex space), `#sun{display:flex;gap:14px}` (`.moon`
//!   84 px + `.suntimes`), `#comptext{flex:1 1 0;min-width:0;margin:0 auto;
//!   max-width:min(82%,calc(100vw - 360px));text-align:center;padding:13px 34px}`, then
//!   `#stale{margin-left:auto;max-width:min(38ch,32vw);text-align:right}` (only with `.show`).
//! * So the message column starts AFTER `.suntimes` (not after `.moon`) and ends BEFORE the pill;
//!   leftover free space is split equally between the row's `auto` margins (2 without the pill =
//!   `margin:0 auto`, a third for the pill's own `margin-left:auto`).
//!
//! The tests are pixel-level on purpose: the owner saw text on top of the sun times and under the
//! warning pill, and a run box that LOOKS right can still paint its glyphs from its left edge.
//! All data is synthetic.
use std::path::Path;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::Messages;
use dashgo_kiosk::kiosk::{LiveScene, SceneSource, msglane::Lane};
use dashgo_kiosk::render::{Replay, Scene, load_faces};
use dashgo_kiosk::visual::feed_calendar::sb_fit;
use serde_json::{Value, json};

/// 2026-11-25T12:00:00-06:00 — local noon, inside the shipped night window's daytime half.
const NOW: i64 = 1_795_629_600_000;
/// One synthetic message long enough to need the lane's second line.
const LONG: &str = "A synthetic compliment long enough to wrap onto the second line of the lane";
/// One that fits a single run at the lane's largest size.
const SHORT: &str = "Nicely done";

fn fonts() -> Option<String> {
    match std::env::var("DASHGO_KIOSK_FONTS") {
        Ok(f) => Some(f),
        Err(_) => {
            eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
            None
        }
    }
}

/// Synthetic dashboard data: real (synthetic) sun times and, optionally, one unreadable calendar
/// so `#stale.show` renders its "Check soon" pill.
fn data(msg: &str, stale: bool) -> DashboardData {
    let mut d = DashboardData::default();
    d.weather.raw = json!({
        "current": { "temperature_2m": 60.0 },
        "daily": { "time": ["2026-11-25"], "sunrise": ["2026-11-25T07:12"], "sunset": ["2026-11-25T16:41"] }
    });
    if stale {
        d.events.raw = json!({ "sources": [{ "name": "Synthetic feed", "exists": false }] });
    }
    d.settings.raw = json!({ "staleCalHours": 48, "clock24": false });
    d.messages = Messages::compliments_from_value(&json!({
        "total": 1, "messages": [{ "text": msg, "origin": "custom" }]
    }));
    d
}

fn build(msg: &str, stale: bool) -> Option<(Scene, String)> {
    let fdir = fonts()?;
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual");
    let mut src = LiveScene::load((1920, 1080), &fixtures).expect("live scene source");
    let (sc, _) = src.build(&data(msg, stale), NOW);
    Some((sc, fdir))
}

/// A painted frame of `sc`.
fn paint(sc: &Scene, fdir: &str) -> Replay {
    let mut rp = Replay::new(load_faces(fdir));
    rp.paint(sc);
    rp
}

fn ink(rp: &Replay, x: i32, y: i32) -> u32 {
    let (w, h) = (rp.pm.width() as i32, rp.pm.height() as i32);
    if x < 0 || y < 0 || x >= w || y >= h {
        return 0;
    }
    let p = &rp.pm.data()[((y as usize * w as usize + x as usize) * 4)..][..4];
    p[0] as u32 + p[1] as u32 + p[2] as u32
}

/// The owner-keyed item rects inside the `#compliment` lane, as `(owner chain, [x0, y0, x1, y1])`
/// — `Item::bbox` (the paint bounds, so 1 px of raster pad and any glyph pad included).
fn lane_items(sc: &Scene) -> Vec<(String, [f64; 4])> {
    sc.items
        .iter()
        .filter_map(|it| {
            let o = it.owner.clone()?;
            let in_lane = o.contains("#compliment[1]") || o.contains("comptext") || o.contains("suntimes") || o.contains("#stale[2]");
            in_lane.then(|| (o.clone(), [it.bbox[0] as f64, it.bbox[1] as f64, it.bbox[2] as f64, it.bbox[3] as f64]))
        })
        .collect()
}

/// The two `.suntimes` runs' TRUE boxes (`bbox` is padded by the run's own font size each side,
/// `render::scene::compute_bbox`), keyed by leaf.
fn sun_runs(sc: &Scene, px: f64) -> Vec<(String, [f64; 4])> {
    lane_items(sc)
        .into_iter()
        .filter(|(l, _)| l.contains("#sunrise[0]") || l.contains("#sunset[1]"))
        .map(|(l, b)| (l, [b[0] + px, b[1] + px, b[2] - px, b[3] - px]))
        .collect()
}

/// `#stale.show`'s border box (1 px raster pad on every side in `bbox`).
fn pill_box(sc: &Scene) -> Option<[f64; 4]> {
    lane_items(sc)
        .into_iter()
        .find(|(l, _)| l.contains("button.show#stale[2]"))
        .map(|(_, b)| [b[0] + 1.0, b[1] + 1.0, b[2] - 1.0, b[3] - 1.0])
}

/// The lane's message line rects (`#comptext` value slots), in paint order.
fn msg_items(sc: &Scene) -> Vec<[f64; 4]> {
    lane_items(sc)
        .into_iter()
        .filter(|(l, _)| l.contains("comptext[1]"))
        .map(|(_, b)| [b[0] + 1.0, b[1] + 1.0, b[2] - 1.0, b[3] - 1.0])
        .collect()
}

/// Ink columns of row `y` inside `[x0, x1)`: the first and last lit pixel.
fn ink_span(rp: &Replay, y: i32, x0: i32, x1: i32) -> Option<(i32, i32)> {
    let lit: Vec<i32> = (x0..x1).filter(|x| ink(rp, *x, y) > 300).collect();
    match (lit.first(), lit.last()) {
        (Some(a), Some(b)) => Some((*a, *b)),
        _ => None,
    }
}

/// The union of every row's ink span inside a line box — the run's visible left/right ends (one
/// row alone misses a word whose ascenders or descenders sit on other rows).
fn box_ink(rp: &Replay, bx: [f64; 4]) -> Option<(i32, i32)> {
    let mut lo = i32::MAX;
    let mut hi = i32::MIN;
    for y in (bx[1].ceil() as i32)..(bx[3].floor() as i32) {
        if let Some((a, b)) = ink_span(rp, y, bx[0].ceil() as i32, bx[2].floor() as i32) {
            lo = lo.min(a);
            hi = hi.max(b);
        }
    }
    (hi >= lo).then_some((lo, hi))
}

/// (i) The reported overlap: with sun times AND the pill showing, nothing the message paints may
/// land on the sun runs or inside the pill. Proven by painting the same dashboard twice — once
/// with the message, once with an empty one — and requiring the two frames to be IDENTICAL inside
/// the sun runs' and the pill's boxes.
#[test]
fn message_ink_never_lands_on_the_sun_times_or_the_warning_pill() {
    let Some((with_msg, fdir)) = build(LONG, true) else { return };
    let (without, _) = build("", true).expect("fonts");
    let (a, b) = (paint(&with_msg, &fdir), paint(&without, &fdir));

    let sun = sun_runs(&without, 22.0);
    assert_eq!(sun.len(), 2, "both sunrise and sunset runs are painted: {sun:?}");
    let pill = pill_box(&without).expect("the stale pill is painted (synthetic unreadable calendar)");
    let box_ = msg_items(&without);
    let (top, bottom) = (box_[0][1] as i32, box_[1][3] as i32);

    let mut bad: Vec<String> = Vec::new();
    for (name, r) in &sun {
        for y in (r[1].max(top as f64) as i32)..(r[3].min(bottom as f64) as i32) {
            for x in (r[0] as i32)..(r[2] as i32) {
                if ink(&a, x, y) != ink(&b, x, y) {
                    bad.push(format!("{name} at ({x},{y}): {} vs {}", ink(&a, x, y), ink(&b, x, y)));
                    break;
                }
            }
            if bad.len() > 4 {
                break;
            }
        }
    }
    for y in (pill[1] as i32)..(pill[3] as i32) {
        for x in (pill[0] as i32)..(pill[2] as i32) {
            if ink(&a, x, y) != ink(&b, x, y) {
                bad.push(format!("stale pill at ({x},{y})"));
                break;
            }
        }
        if bad.len() > 4 {
            break;
        }
    }
    assert!(bad.is_empty(), "the rotating message painted inside the lane's flanking runs: {bad:?} (msg box {box_:?}, sun {sun:?}, pill {pill:?})");
}

/// (ii) `#comptext{text-align:center}`: a one-line message's run is centred in the lane's message
/// box. The advance box is centred exactly (`ta:"center"` splits `w - total` in half); the GLYPH
/// INK the test can see sits inside it by its side bearings, which at the 61 px cap are worth up
/// to ~2.5 px, so the ink centre is gated at 3 px. (Before the fix the ink centre was 448 px left
/// of the box centre — a left-aligned run.)
#[test]
fn a_one_line_message_is_centred_in_the_lane_box() {
    for stale in [false, true] {
        let Some((sc, fdir)) = build(SHORT, stale) else { return };
        let boxes = msg_items(&sc);
        let b = boxes[0];
        assert_eq!(boxes.len(), 2, "the lane always emits its slot pair (stale={stale})");
        let rp = paint(&sc, &fdir);
        // The first slot holds the single fitted line: its centre row, its whole box's x range.
        let (x0, x1) = box_ink(&rp, b).unwrap_or_else(|| panic!("no message ink in {b:?} (stale={stale})"));
        let (ink_c, box_c) = ((x0 + x1 + 1) as f64 / 2.0, (b[0] + b[2]) / 2.0);
        assert!((ink_c - box_c).abs() <= 3.0, "stale={stale}: the message ink centre {ink_c} is not the box centre {box_c} (box {b:?}, ink {x0}..{x1}) — 1.5.26's #comptext is text-align:center");
    }
}

/// (iii) Every ROTATION keeps both properties: `msglane` refits the next message into the lane's
/// own box, and the swapped lines paint centred, clear of the sun runs and the pill.
#[test]
fn every_rotation_stays_between_the_sun_and_the_pill() {
    let Some((sc, fdir)) = build(SHORT, true) else { return };
    let (without, _) = build("", true).expect("fonts");
    let tier = sb_fit(1920.0, 1080.0);
    let lane = Lane::detect_scene(&sc, &tier).expect("the builder produces the compliment lane");
    let mut rp = Replay::new(load_faces(&fdir));
    let next = lane.items_plan(&mut rp, LONG, false, 1.0);
    assert_eq!(next.len(), 2, "a rotation replaces the fixed slot pair");

    // Splice the rotation's items in where the base slots were (the run loop's swap).
    let mut rotated = sc.clone();
    for (k, i) in lane.idxs.iter().enumerate() {
        rotated.items[*i] = next[k].clone();
    }
    let a = paint(&rotated, &fdir);
    let b = paint(&without, &fdir);
    let boxes: Vec<[f64; 4]> = next.iter().map(|it| [it.bbox[0] as f64 + 1.0, it.bbox[1] as f64 + 1.0, it.bbox[2] as f64 - 1.0, it.bbox[3] as f64 - 1.0]).collect();
    for bx in &boxes {
        assert!((bx[0] - lane.rect[0] as f64).abs() <= 1.5 && (bx[2] - lane.rect[2] as f64).abs() <= 1.5,
            "a rotated line left the lane's own box {:?}: {bx:?}", lane.rect);
        let (x0, x1) = box_ink(&a, *bx).unwrap_or((0, 0));
        if x1 > x0 {
            let (ic, bc) = ((x0 + x1 + 1) as f64 / 2.0, (bx[0] + bx[2]) / 2.0);
            assert!((ic - bc).abs() <= 3.0, "a rotated line is not centred: ink {ic} vs box {bc} ({bx:?})");
        }
    }
    for (name, r) in sun_runs(&without, 22.0) {
        for y in (r[1].max(lane.rect[1] as f64) as i32)..(r[3].min(lane.rect[3] as f64) as i32) {
            for x in (r[0] as i32)..(r[2] as i32) {
                assert!(ink(&a, x, y) == ink(&b, x, y), "a rotated message painted on {name} at ({x},{y})");
            }
        }
    }
    let pill = pill_box(&without).expect("pill");
    for y in (pill[1] as i32)..(pill[3] as i32) {
        for x in (pill[0] as i32)..(pill[2] as i32) {
            assert!(ink(&a, x, y) == ink(&b, x, y), "a rotated message painted inside the stale pill at ({x},{y})");
        }
    }
}

/// (iv) Without the pill the lane's right flank is free: the box moves right and is symmetric
/// between the sun column's right edge and the lane's right content edge (`margin:0 auto`), while
/// with the pill it stops exactly at the pill's left edge.
#[test]
fn the_box_flanks_the_sun_and_the_pill_the_way_the_flex_row_does() {
    let Some((no_pill, fdir)) = build(SHORT, false) else { return };
    let (with_pill, _) = build(SHORT, true).expect("fonts");
    let lane_of = |sc: &Scene| {
        let tier = sb_fit(1920.0, 1080.0);
        let r = Lane::detect_scene(sc, &tier).expect("lane").rect;
        [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64]
    };
    let (ln, lp) = (lane_of(&no_pill), lane_of(&with_pill));
    let _ = &fdir;
    // `#comptext{padding:13px 34px}` — the lane rect is the CONTENT box, the flex item is the
    // border box the pill and the sun column share the row with.
    let table = dashgo_kiosk::visual::styles::StyleTable::load(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/styles_1920x1080.json"),
    )
    .expect("style table");
    let (_, st) = table.elements.iter().find(|(k, _)| k.ends_with("#compliment[1]>div#comptext[1]")).expect("comptext style");
    let pad_r = st.padding[3];
    let border = |r: [f64; 4]| [r[0] - pad_r, r[1], r[2] + pad_r, r[3]];
    let sun = sun_runs(&no_pill, 22.0);
    let sun_right = sun.iter().map(|(_, r)| r[2]).fold(f64::MIN, f64::max);
    let content_right = 1538.0 - 36.0;
    let pill_left = pill_box(&with_pill).expect("pill")[0];

    // with the pill: the box's right edge is the pill's left edge (the pill owns the flank)
    assert!((border(lp)[2] - pill_left).abs() <= 1.5, "with the pill the message box must end at the pill's left edge: box right {} pill left {pill_left}", border(lp)[2]);
    // without: the box uses the space the pill had, and both margins are equal (margin:0 auto)
    assert!(ln[2] > lp[2] + 100.0, "without the pill the box must extend right: {} vs {}", ln[2], lp[2]);
    let b = border(ln);
    let (left_gap, right_gap) = (b[0] - sun_right, content_right - b[2]);
    assert!((left_gap - right_gap).abs() <= 1.5, "without the pill #comptext is margin:0 auto: left gap {left_gap} vs right gap {right_gap}");
    assert!(b[0] >= sun_right + 1.0, "the box starts right of the .suntimes column: {} vs {sun_right}", b[0]);
    let _: Value = json!({});
}
