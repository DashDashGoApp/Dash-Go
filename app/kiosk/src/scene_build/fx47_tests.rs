//! FX47 (P12) — a text run is measured ONCE per build, not three times.
//!
//! `Painter::centred` measures the very run it is about to paint (it needs the width to place it),
//! `Painter::run` measured it again, and `Builder::push_text` measured it a third time: three
//! `measure_cached` calls per centred run per build, each hashing the text AND the whole font stack
//! and probing the cache. The metrics now travel down (`run_measured` -> `push_text_measured`), so
//! the count is one. The counter is `render::measure::measure_call_count` (per-thread; `Replay`'s
//! `PaintCounts` must stay untouched by measure/prewarm — `tests/prewarm.rs`, `tests/measure.rs`).
use std::sync::Arc;

use crate::render::measure::{clear_measure_call_count, measure_call_count};
use crate::render::{load_faces, Replay};
use crate::visual::styles::PaintStyle;

use super::control_hits::PageHits;
use super::control_painter::Painter;
use super::{control_style, Builder};

fn replay() -> Replay {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    Replay::new(load_faces(&dir))
}

/// A Control page style (`.cbtn` label geometry).
fn style() -> PaintStyle {
    control_style::style("rgba(255, 255, 255, 0.025)", "", 1.0, "rgb(67, 69, 79)", 8.0, "", "rgb(232, 232, 234)", control_style::font("Libre Franklin", 16.0, "400", 0.0))
}

fn painter<'a>(rp: &'a mut Replay) -> Painter<'a> {
    let pal = crate::visual::palette::Palette::from_theme("basic");
    Painter {
        t: Arc::new(super::control_shell_tokens::shell_tokens(&pal, "basic")),
        scratch: None,
        b: Builder::new(1024.0, 600.0),
        rp,
        keys: Vec::new(),
        hits: Vec::new(),
        cards: Vec::new(),
        runs: Vec::new(),
        inert: false,
        clip: None,
        page_hits: PageHits::default(),
        dry: false,
        wrap_memo: Default::default(),
    }
}

/// Shape the run once so the counted build is a warm steady state (a cache MISS would shape once
/// more, which is a cost, never a different answer).
fn warm(rp: &mut Replay, text: &str) {
    let st = style();
    let mut p = painter(rp);
    p.centred(0.0, 400.0, 0.0, text, &st, "div.warm[0]~t0", 20.0);
}

/// FX47 (item 4): the keyword-valued style strings are BORROWED `'static` literals, not freshly
/// allocated `String`s — the mechanism behind `style()`'s allocation drop (a Control page builds
/// one of these per box and per run, and `border_style` is four entries).
#[test]
fn a_control_style_borrows_its_keyword_strings() {
    use std::borrow::Cow;
    let st = style();
    for side in &st.border_style {
        assert!(matches!(side, Cow::Borrowed(_)), "border-style side is an owned String: {side:?}");
    }
    assert_eq!(st.border_style[0], "solid");
    assert!(matches!(st.font.style, Cow::Borrowed(_)), "font-style is owned");
    assert!(matches!(st.font.line_height, Cow::Borrowed(_)), "line-height is owned");
    assert!(matches!(st.font.text_transform, Cow::Borrowed(_)), "text-transform is owned");
    assert!(matches!(st.font.text_align, Cow::Borrowed(_)), "text-align is owned");
    assert!(matches!(st.font.white_space, Cow::Borrowed(_)), "white-space is owned");
    assert!(matches!(st.font.text_overflow, Cow::Borrowed(_)), "text-overflow is owned");
    // A zero-width box gets `none` on every side — still borrowed.
    let none = control_style::style("transparent", "", 0.0, "rgb(0, 0, 0)", 0.0, "", "rgb(232, 232, 234)", control_style::font("Libre Franklin", 16.0, "400", 0.0));
    assert!(none.border_style.iter().all(|s| matches!(s, Cow::Borrowed(_)) && s == "none"));
}

/// The headline: a centred run costs ONE measure for the whole centred -> run -> push_text chain.
#[test]
fn a_centred_run_is_measured_once_per_build() {
    let mut rp = replay();
    let st = style();
    warm(&mut rp, "Manage calendars");
    clear_measure_call_count();
    let mut p = painter(&mut rp);
    p.centred(24.0, 300.0, 100.0, "Manage calendars", &st, "div.heading[0]~t0", 21.0);
    assert_eq!(measure_call_count(), 1, "a centred run measured {} times per build", measure_call_count());
    assert_eq!(p.b.len(), 1, "the centred run must paint exactly one item");
    assert_eq!(p.runs.len(), 1);
}

/// The plain path (`run`, no centring) is one measure too.
#[test]
fn a_plain_run_is_measured_once_per_build() {
    let mut rp = replay();
    let st = style();
    warm(&mut rp, "Quick visibility");
    clear_measure_call_count();
    let mut p = painter(&mut rp);
    p.run([24.0, 100.0, 300.0, 20.0], "Quick visibility", &st, "button.cbtn[0]~t0");
    assert_eq!(measure_call_count(), 1, "a plain run measured {} times per build", measure_call_count());
    assert_eq!(p.b.len(), 1);
}

/// Handing the metrics down does not measure at all — and paints the SAME item the measuring path
/// paints (same hash, same bbox: the metrics are the ones the cache returns).
#[test]
fn run_measured_measures_nothing_and_paints_the_same_item() {
    let mut rp = replay();
    let st = style();
    warm(&mut rp, "Repair calendar index");
    let m = rp.measure_cached("Repair calendar index", &st.font.family, st.font.weight_num(), st.font.size as f32, st.font.letter_spacing as f32);
    let rect = [24.0, 140.0, 300.0, 20.0];
    clear_measure_call_count();
    let mut p = painter(&mut rp);
    p.run_measured(rect, "Repair calendar index", &st, "div.act[3]~t0", &m);
    assert_eq!(measure_call_count(), 0, "the measured entry point re-measured the run");
    let direct = p.b.into_items();
    clear_measure_call_count();
    let mut p2 = painter(&mut rp);
    p2.run(rect, "Repair calendar index", &st, "div.act[3]~t0");
    assert_eq!(measure_call_count(), 1, "`run` must measure exactly once");
    let measured = p2.b.into_items();
    assert_eq!(direct[0].hash, measured[0].hash, "run_measured painted a different item than run");
    assert_eq!(direct[0].bbox.map(f32::to_bits), measured[0].bbox.map(f32::to_bits));
    assert_eq!(direct.len(), measured.len());
}
