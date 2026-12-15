//! FX53 item 1 — the salt equivalence proof.
//!
//! `content_salt` now formats a box's `{:?}` into one reused thread-local `String` instead of
//! allocating a fresh one per box per build. Same bytes, therefore the same hash, therefore the
//! same item hashes, damage keys, group keys and pop-scroll memo keys — no pixel can move.
//! `content_salt_reference` is the pre-FX53 body verbatim; these tests are the old-vs-new pair.
use super::{content_salt, content_salt_reference};
use crate::render::scene::{BoxItem, Kind, SvgItem, TextItem};
use crate::render::{Axis, Grad};

fn agree(kind: &Kind, bbox: [f32; 4], clip: [f32; 4], op: f32, what: &str) {
    let new = content_salt(kind, bbox, clip, op);
    let old = content_salt_reference(kind, bbox, clip, op);
    assert_eq!(new, old, "{what}: salt {new:#x} vs reference {old:#x}");
}

fn shadow(inset: bool, c: [f32; 4], g: [f32; 4]) -> crate::render::scene::Shadow {
    crate::render::scene::Shadow { inset, c, g }
}

/// A box with every field at a plain value; each case below moves one axis at a time.
fn plain_box() -> BoxItem {
    BoxItem {
        r: [10.0, 20.0, 100.0, 40.0],
        rad: [0.0; 4],
        shadows: Vec::new(),
        bg: [0.2, 0.3, 0.4, 1.0],
        bgi: Vec::new(),
        bw: [0.0; 4],
        bs_on: [false; 4],
        bc: [[0.0; 4]; 4],
    }
}

const BBOX: [f32; 4] = [0.0, 0.0, 1024.0, 600.0];
const CLIP: [f32; 4] = [0.0, 0.0, 1024.0, 600.0];

/// Every shape a BoxItem's Debug can take: no layers, one and three gradient layers, an unhandled
/// (`None`) layer in the middle, negative/NaN/infinite/subnormal floats (Debug prints `-0.0`,
/// `NaN`, `inf`, `1e-45`), rounded corners, asymmetric borders and both shadow kinds.
#[test]
fn adversarial_boxes_hash_identically() {
    let mut cases: Vec<(BoxItem, &str)> = Vec::new();
    cases.push((plain_box(), "plain"));
    let mut rounded = plain_box();
    rounded.rad = [1.0, 2.5, 0.0, 99.0];
    rounded.bw = [1.0, 0.0, 2.5, 0.0];
    rounded.bs_on = [true, false, true, false];
    rounded.bc = [[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 0.5], [0.0, 0.0, 1.0, 1.0], [1.0, 1.0, 1.0, 0.0]];
    cases.push((rounded, "rounded + asymmetric borders"));
    let mut shaded = plain_box();
    shaded.shadows = vec![
        shadow(false, [0.0, 0.0, 0.0, 0.25], [0.0, 6.0, 12.0, 0.0]),
        shadow(true, [1.0, 1.0, 1.0, 0.12], [0.0, -1.0, 0.0, 2.0]),
        shadow(false, [0.5, 0.5, 0.5, 1.0], [-1.5, -2.5, 0.0, 0.0]),
    ];
    cases.push((shaded, "three shadows, one inset, one negative spread"));
    let mut down = plain_box();
    down.bgi = vec![Some(Grad::down(vec![[0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0, 0.0]]))];
    cases.push((down, "one vertical gradient"));
    let mut right = plain_box();
    right.bgi = vec![
        Some(Grad::new(vec![[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 0.5], [0.0, 0.0, 1.0, 0.25]], Axis::Right)),
        None,
        Some(Grad::down(vec![[0.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0]])),
    ];
    cases.push((right, "horizontal + unhandled + empty gradient layers"));
    let mut odd = plain_box();
    odd.r = [-0.0, 1e-45, 3.402_823_5e38, f32::MIN];
    odd.bg = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.1 + 0.2];
    odd.rad = [-0.0, 1.0 / 3.0, 1e-7, 123_456.79];
    cases.push((odd, "negative zero, subnormal, NaN, infinities"));
    let mut zero_area = plain_box();
    zero_area.r = [0.0; 4];
    zero_area.bg = [0.0; 4];
    cases.push((zero_area, "empty rect, fully transparent"));

    for (b, what) in &cases {
        agree(&Kind::Box(b.clone()), BBOX, CLIP, 1.0, what);
        // the same box under a clipped, translucent item
        agree(&Kind::Box(b.clone()), [5.5, 6.25, 900.0, 400.0], [0.0, 0.0, 640.0, 480.0], 0.375, what);
    }
    // a repeated call reuses the buffer: the SECOND and later boxes must not see the previous one's
    // bytes (`clear()` + `write!`), and nested-shaped input cannot leak either
    for _ in 0..3 {
        for (b, what) in &cases {
            agree(&Kind::Box(b.clone()), BBOX, CLIP, 1.0, what);
        }
    }
}

/// The non-box arms are byte-for-byte the same code in both bodies; assert them anyway so a future
/// edit to one arm cannot silently pass.
#[test]
fn text_svg_and_other_items_hash_identically() {
    let text = TextItem {
        stack: "\"DM Mono\", monospace".to_string(), weight: 800, px: 13.0, ls: 0.78,
        c: [1.0, 1.0, 1.0, 0.87],
        glyphs: vec![('8', 10.0, 20.0, 7.5, 13.0), ('0', 17.5, 20.0, 7.5, 13.0), ('\u{2191}', 25.0, 20.0, 9.0, 13.0)],
        idx: vec![0, 1, 2], has_idx: true, src: Some(vec!['8', '0', '\u{2191}']), ell: Some(120.0),
        lh: 17.0, asc: 12.0, desc: 3.0,
    };
    agree(&Kind::Text(text), BBOX, CLIP, 1.0, "text run");
    let mut empty = TextItem {
        stack: String::new(), weight: 400, px: 16.0, ls: 0.0, c: [0.0; 4], glyphs: Vec::new(),
        idx: Vec::new(), has_idx: false, src: None, ell: None, lh: 0.0, asc: 0.0, desc: 0.0,
    };
    agree(&Kind::Text(empty.clone()), BBOX, CLIP, 1.0, "empty text run");
    empty.src = Some(Vec::new());
    agree(&Kind::Text(empty), BBOX, CLIP, 1.0, "empty source");
    let svg = SvgItem { r: [1.5, 2.5, 24.0, 24.0], svg: "<svg/>".to_string(), svg_hash: 0xdead_beef };
    agree(&Kind::Svg(svg), BBOX, CLIP, 1.0, "svg");
    agree(&Kind::Other, BBOX, CLIP, 1.0, "other");
}

/// EVERY box of EVERY captured scene (the 174 WebKit display lists: dashboard, Control pages, day
/// /weather/message/alert popups, apps, themes) hashes identically under old and new. Nothing is
/// persisted, so this is a proof of "the optimisation is invisible", not a golden.
#[test]
#[cfg(dashgo_scenes)] // reads fixtures/visual/scenes (not published; see build.rs)
fn every_box_of_every_captured_scene_hashes_identically() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/scenes");
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    assert!(files.len() > 100, "only {} captured scenes found", files.len());
    let (mut boxes, mut items, mut scenes) = (0usize, 0usize, 0usize);
    for f in &files {
        let raw = std::fs::read(f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        let dl: serde_json::Value = serde_json::from_slice(&raw).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        let sc = crate::render::Scene::from_json(&dl);
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        for it in &sc.items {
            agree(&it.kind, it.bbox, it.clip, it.op, &format!("{name} item {:?}", it.owner));
            items += 1;
            if matches!(it.kind, Kind::Box(_)) { boxes += 1; }
        }
        scenes += 1;
    }
    println!("FX53 salt equivalence: {boxes} boxes of {items} items in {scenes} captured scenes");
    assert!(boxes > 5_000, "sweep covered only {boxes} boxes — it is not exercising the captures");
}
