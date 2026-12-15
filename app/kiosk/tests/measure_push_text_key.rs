//! FX26m — the measurement-cache KEY, as `Builder::push_text` uses it.
//!
//! `push_text` hands `Replay::measure_cached` exactly `(text, font stack, weight, px,
//! letter-spacing)`. The cache is a cost and never a look, so an incomplete key is invisible in a
//! fresh process (nothing to collide with) and only bites when the SAME text is painted at a
//! different px / letter-spacing in the same warm process — which is every page of the kiosk
//! (a 13 px and a 16 px `.cbtn`, a 0 ls and a `.075em` title).
//!
//! This gate paints one run through the real builder — not through `measure` — at four settings
//! that differ on ONE axis at a time, and asserts the run's painted box MOVES. Under a key missing
//! `ls` (or `px`, or the weight/family word) the second build would return the first build's
//! metrics and the box would stay put: the run is a false witness.
//!
//! It is the mutation arm of the chunk: `render/measure.rs`'s key was temporarily reduced to
//! `[text, stack, weight|px, 0]` and this test failed on the `ls` arm (the pixel suite stays green
//! under that mutation, because a pixel gate loads a fresh `Replay` per unit and never asks for the
//! same string at two letter-spacings).
use std::path::PathBuf;

use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::Builder;
use dashgo_kiosk::visual::styles::{PaintStyle, StyleTable};

const TEXT: &str = "Synthetic run measure";

fn table() -> StyleTable {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/styles_1920x1080.json");
    StyleTable::load(&p).expect("S2 style table")
}

fn replay() -> Replay {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    Replay::new(load_faces(&dir))
}

/// The painted box of one `push_text` run through the shared builder.
fn paint(st: &PaintStyle, rp: &mut Replay) -> [f32; 4] {
    let mut b = Builder::new(600.0, 200.0);
    b.push_text([10.0, 10.0, 560.0, 24.0], TEXT, st, rp, "fx26m:key");
    let items = b.into_items();
    assert_eq!(items.len(), 1, "one run must paint (non-vacuity)");
    items[0].bbox
}

#[test]
fn the_measurement_key_carries_every_axis_push_text_passes() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let t = table();
    let base = t.for_signature("div.alt.weekrow").expect("a 16 px Libre Franklin run").clone();
    let mut rp = replay();

    // A repeat of the very same run is a cache HIT and must paint the same box (the cache is a
    // cost, never a look).
    let a = paint(&base, &mut rp);
    let again = paint(&base, &mut rp);
    assert_eq!(a, again, "an identical run repainted from the cache moved: {a:?} vs {again:?}");

    // --- letter-spacing: 0 -> 2 px adds 2 px per character (CSS applies it after every char).
    let mut wide_ls = base.clone();
    wide_ls.font.letter_spacing = 2.0;
    let ls = paint(&wide_ls, &mut rp);
    println!("FX26M-KEY ls      {a:?} -> {ls:?} (width {} -> {})", a[2], ls[2]);
    assert!(ls[2] - a[2] > 8.0, "letter-spacing is not in the cache key: width {} vs {}", a[2], ls[2]);
    assert_eq!(ls[0], a[0], "letter-spacing must not move the run's origin");

    // --- font size: 16 -> 26 px is a different shape (and a different line box).
    let mut big = base.clone();
    big.font.size = 26.0;
    let px = paint(&big, &mut rp);
    println!("FX26M-KEY px      {a:?} -> {px:?} (width {} -> {}, height {} -> {})", a[2], px[2], a[3], px[3]);
    assert!(px[2] > a[2] + 20.0, "font size is not in the cache key: width {} vs {}", a[2], px[2]);
    assert!(px[3] > a[3] + 5.0, "font size is not in the cache key: height {} vs {}", a[3], px[3]);

    // --- weight: bold is wider on every face in the stack (printed, and a soft assertion so a
    //     face without a real bold cannot make the gate lie about the key).
    let mut bold = base.clone();
    bold.font.weight = "700".into();
    let w = paint(&bold, &mut rp);
    println!("FX26M-KEY weight  {a:?} -> {w:?} (width {} -> {})", a[2], w[2]);
    assert!(w != a, "weight is not in the cache key: the bold run painted the regular box");

    // --- family: a mono stack of the same size shapes differently.
    let mut mono = base.clone();
    mono.font.family = "\"DM Mono\", \"DM Mono Fallback\", \"DejaVu Sans Mono\", ui-monospace, monospace".into();
    let m = paint(&mono, &mut rp);
    println!("FX26M-KEY family  {a:?} -> {m:?} (width {} -> {})", a[2], m[2]);
    assert!(m[2] != a[2], "the family stack is not in the cache key: mono painted the sans box");

    // --- colour is NOT a measurement axis: the same run in another ink keeps its box (the key is
    //     deliberately colour-blind, so a theme switch is all hits).
    let mut ink = base.clone();
    ink.color = "rgb(255, 0, 0)".into();
    let c = paint(&ink, &mut rp);
    assert_eq!(c, a, "a colour change must not move the run: {a:?} vs {c:?}");
    println!("FX26M-KEY ok: text/stack/weight/px/ls each move the run; colour does not");
}
