//! FX39 item 1 — `Builder::push_text` indexes the run's carets per CHARACTER.
//!
//! `Replay::measure` returns one caret per GRAPHEME boundary (`TextMetrics.caret`, `len ==
//! graphemes + 1`), but `push_text` walked `caret[i]` / `caret[i + 1]` over the run's CHARS. Any
//! run with a multi-character grapheme — a combining mark, a variation selector, a flag's regional
//! indicator pair, a ZWJ family — has more chars than carets, so the last characters read past the
//! end and panicked the frame loop (`index out of bounds`), i.e. a crash strike on the device.
//!
//! Two gates:
//! * `cluster_runs_do_not_panic` — one case per grapheme class, RED on the pre-fix tree;
//! * `single_char_graphemes_paint_byte_identically` — a corpus of ordinary UI runs must produce the
//!   SAME item hash + box as the pre-fix code (the numbers below were captured from the base build
//!   before the fix: a hash covers the whole glyph list, so an equal hash is an equal pen list).
use std::path::PathBuf;
use std::panic::AssertUnwindSafe;

use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::Builder;
use dashgo_kiosk::visual::styles::{PaintStyle, StyleTable};

/// One case per grapheme class `measure::grapheme_boundaries` joins.
const CLUSTERS: &[(&str, &str)] = &[
    ("combining", "Caf\u{65}\u{301}"),
    ("vs16", "I \u{2764}\u{fe0f} you"),
    ("flag", "\u{1F1EE}\u{1F1F9}"),
    ("zwj-family", "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"),
];

/// Ordinary runs: every char is its own grapheme (asserted), so the fix must not move a pen.
const CORPUS: &[&str] = &[
    "55:81",
    "Thu, Nov 29",
    "\u{2191} TODAY",
    "affairs official",
    "Home",
    "+3 more",
    "Feels like 41\u{b0}",
    "1,234 kcal",
    "Leaves at 8:12",
    "Grocery & To-do",
    "high 47\u{b0} low 31\u{b0}",
];

fn style() -> PaintStyle {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/styles_1920x1080.json");
    StyleTable::load(&p).expect("S2 style table").for_signature("div.alt.weekrow").expect("a 16 px Libre Franklin run").clone()
}

fn replay() -> Replay {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    Replay::new(load_faces(&dir))
}

/// Grapheme count as `push_text` measures the run (same stack/weight/px/ls).
fn graphemes(text: &str, rp: &mut Replay, st: &PaintStyle) -> usize {
    let weight = st.font.weight.parse::<u32>().unwrap_or(400);
    rp.measure(text, &st.font.family, weight, st.font.size as f32, st.font.letter_spacing as f32).graphemes()
}

/// One `push_text` run through the shared builder: (item box, item hash).
fn run(text: &str, rp: &mut Replay, st: &PaintStyle) -> ([f32; 4], u64) {
    let mut b = Builder::new(600.0, 200.0);
    b.push_text([10.0, 10.0, 560.0, 24.0], text, st, rp, "fx39:text");
    let items = b.into_items();
    assert_eq!(items.len(), 1, "{text:?}: one text run must paint");
    (items[0].bbox, items[0].hash)
}

#[test]
fn cluster_runs_do_not_panic() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let st = style();
    let mut rp = replay();
    let mut failed: Vec<String> = Vec::new();
    for (name, text) in CLUSTERS {
        let chars = text.chars().count();
        let graphemes = graphemes(text, &mut rp, &st);
        assert!(chars > graphemes, "{name}: the case must actually hold a multi-char grapheme ({chars} chars, {graphemes} graphemes)");
        match std::panic::catch_unwind(AssertUnwindSafe(|| run(text, &mut rp, &st))) {
            Ok((bbox, _)) => assert!(bbox[2] > bbox[0] && bbox[3] > bbox[1], "{name}: the run painted an empty box {bbox:?}"),
            Err(e) => {
                let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                failed.push(format!("{name} {text:?}: {msg}"));
            }
        }
    }
    assert!(failed.is_empty(), "push_text panicked on a multi-char grapheme:\n{}", failed.join("\n"));
}

#[test]
fn single_char_graphemes_paint_byte_identically() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let st = style();
    let mut rp = replay();
    let mut diff: Vec<String> = Vec::new();
    for text in CORPUS {
        let chars = text.chars().count();
        let g = graphemes(text, &mut rp, &st);
        assert_eq!(g, chars, "{text:?}: the corpus must be one grapheme per char");
        let got = run(text, &mut rp, &st);
        let want = expected(text);
        if got != want { diff.push(format!("{text:?}: hash/box {got:?} != base {want:?}")); }
    }
    assert!(diff.is_empty(), "the fix moved a run that has no cluster:\n{}", diff.join("\n"));
}

/// The PRE-FIX build's `(bbox, hash)` for each corpus run (captured by printing this table from the
/// base tree; re-derived by a revert run, see the FX39 report). An item hash covers the whole glyph
/// list — pens included — so an equal hash with an equal box is an equal pen list.
fn expected(text: &str) -> ([f32; 4], u64) {
    match text {
        "55:81" => ([0.0, 0.0, 68.4, 50.0], 9403171394548912543),
        "Thu, Nov 29" => ([0.0, 0.0, 115.36, 50.0], 3617471640875295433),
        "\u{2191} TODAY" => ([0.0, 0.0, 98.375, 50.0], 16690235596691570652),
        "affairs official" => ([0.0, 0.0, 127.69599, 50.0], 8223530308760752191),
        "Home" => ([0.0, 0.0, 71.136, 50.0], 16973172258143606559),
        "+3 more" => ([0.0, 0.0, 87.90401, 50.0], 7255400555539240413),
        "Feels like 41\u{b0}" => ([0.0, 0.0, 122.624016, 50.0], 3740734862424499637),
        "1,234 kcal" => ([0.0, 0.0, 100.336, 50.0], 15590846554039935215),
        "Leaves at 8:12" => ([0.0, 0.0, 131.58401, 50.0], 2919778831225626951),
        "Grocery & To-do" => ([0.0, 0.0, 148.608, 50.0], 3383382810917718742),
        "high 47\u{b0} low 31\u{b0}" => ([0.0, 0.0, 146.832, 50.0], 5286180355343809002),
        other => panic!("{other:?}: no base table row for this corpus run"),
    }
}
