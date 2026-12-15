//! F14 — the Chore Wheel body's paint KIT: the CSS-resolved colours, the paint-style constructors
//! and the two measurement rules the capture pinned (see `chorewheel.rs` for the geometry).
//!
//! Every helper here is the same one the dashboard builders use (`scene_build::paint`), plus the
//! two facts this surface adds: WebKit's box colours come from the base theme table, and every run
//! width is the sum of the HINTED (whole-px) glyph advances — `width()` documents the measurement.
use crate::render::Replay;
use crate::visual::styles::{FontStyle, Outline, PaintStyle};

use super::{Builder, Rect};

/// F25-4b: the wheel paints the ACTIVE theme (`chore-wheel.css` is all `var(--)`), so the kit's
/// helpers take the resolved [`Colors`] instead of `basic` literals.
pub use super::app_theme::{Colors, Strs};
/// The wheel's six wedge colours (`wheelBackground`, `chore-wheel.js:69`).
pub const WEDGES: [&str; 6] = ["#7fc4c4", "#d9c074", "#8bb4d4", "#d99a9a", "#9a8fb0", "#cda76a"];

pub(crate) fn font(family: &str, size: f64, weight: &str) -> FontStyle {
    FontStyle {
        family: family.into(), size, weight: weight.into(), style: "normal".into(), letter_spacing: 0.0,
        line_height: "normal".into(), text_transform: "none".into(), text_align: "start".into(),
        white_space: "normal".into(), text_overflow: "clip".into(),
    }
}
pub(crate) fn style(bg: &str, bw: f64, border: &str, rad: f64, color: &str, f: FontStyle) -> PaintStyle {
    PaintStyle {
        sig: String::new(), tag: String::new(), classes: Vec::new(),
        background_color: bg.into(), background_image: String::new(), color: color.into(), opacity: 1.0,
        border_width: [bw; 4], border_style: [(); 4].map(|_| if bw > 0.0 { "solid".into() } else { "none".into() }),
        border_color: [(); 4].map(|_| border.into()), border_radius: [rad; 4], box_shadow: String::new(),
        outline: Outline { width: 0.0, style: "none".into(), color: String::new(), offset: 0.0 },
        font: f, padding: [0.0; 4], visibility: "visible".into(), display: "block".into(),
    }
}
pub(crate) fn top_border(mut s: PaintStyle) -> PaintStyle {
    s.border_width = [1.0, 0.0, 0.0, 0.0];
    s.border_style = ["solid".into(), "none".into(), "none".into(), "none".into()];
    // Only the top side paints (`border_width:[1,0,0,0]`); its colour is the caller's
    // `style(…, C.line_soft, …)` — `.cw-assignment{border-top:1px solid var(--line-soft)}`.
    s
}
/// WebKit `LayoutUnit(double)` truncation.
pub(crate) fn lu(x: f64) -> f64 { (x * 64.0).trunc() / 64.0 }
/// `Math.round` is half-toward-+inf, not Rust's half-away-from-zero.
pub(crate) fn js_round(x: f64) -> f64 { (x + 0.5).floor() }
pub(crate) fn line_box(lh: f64) -> f64 { lh.floor() }

/// WebKit's run width at dashboard sizes: every glyph advance rounds to a whole CSS px (DejaVu and
/// Libre Franklin both do this at 13-14 px on the dev device) and the run is the sum of those hinted
/// advances. The capture pins it: the four legend names paint 52/87/74/65 px where the shaped run
/// is 53.564/88.732/74.088/64.582, and `History` paints 52.0 where the shaped run is 53.104.
pub(crate) fn width(rp: &mut Replay, text: &str, family: &str, weight: u32, px: f64) -> f64 {
    let m = rp.measure_cached(text, family, weight, px as f32, 0.0);
    (0..m.caret.len().saturating_sub(1)).map(|i| (m.caret[i + 1] - m.caret[i]).round() as f64).sum()
}
/// WebKit's HINTED run width: every glyph advance rounds to a whole CSS px (the `readable` preset's
/// DejaVu quantizes at dashboard sizes), and a button's intrinsic width is that hinted sum. The
/// capture agrees to <1 px on every label (`History` 52.0 exact; the residual is the final glyph's
/// sub-pixel advance, which never enters the box).
pub(crate) fn hinted_width(rp: &mut Replay, text: &str, family: &str, weight: u32, px: f64) -> f64 {
    width(rp, text, family, weight, px)
}
/// `line-height:normal` box at `px` (`round(ascent)+round(descent)+round(line_gap)`).
pub(crate) fn normal_lh(rp: &mut Replay, family: &str, weight: u32, px: f64) -> f64 {
    let m = rp.measure_cached("H", family, weight, px as f32, 0.0);
    js_round(m.ascent as f64) + js_round(m.descent as f64) + js_round(m.line_gap as f64)
}

/// Paint one run on its line box, optionally centred in `w`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run(b: &mut Builder, rp: &mut Replay, runs: &mut Vec<(String, f64, f64)>, key: &str, st: &PaintStyle, r: Rect, lh: f64, text: &str, center: bool) {
    let x = if center {
        let tw = width(rp, text, &st.font.family, st.font.weight.parse().unwrap_or(400), st.font.size);
        r[0] + (r[2] - tw) / 2.0
    } else { r[0] };
    super::paint::paint_run_style(b, st, key, [x, r[1], r[2], lh], lh, text, rp);
    runs.push((key.to_string(), x, r[1]));
}

pub(crate) fn wrap(rp: &mut Replay, text: &str, family: &str, weight: u32, px: f64, avail: f64) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split(' ') {
        let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if !cur.is_empty() && width(rp, &cand, family, weight, px) > avail {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        } else { cur = cand }
    }
    if !cur.is_empty() { lines.push(cur) }
    if lines.is_empty() { lines.push(String::new()) }
    lines
}

/// One button: box + centred label. Returns the box.
pub(crate) fn button(b: &mut Builder, c: &Strs, rp: &mut Replay, runs: &mut Vec<(String, f64, f64)>, key: &str, x: f64, y: f64, label: &str, accent: bool, full_w: Option<f64>, pad_x: f64) -> Rect {
    let C = c;
    let st_box = style(C.card, 1.0, if accent { C.accent } else { C.line }, 14.0, C.fg, font("DejaVu Sans", 13.0, "800"));
    let tw = hinted_width(rp, label, "DejaVu Sans", 800, 13.0);
    let w = full_w.unwrap_or(tw + 2.0 * pad_x + 2.0);
    let r = [x, y, w, 48.0];
    b.push_box(r, &st_box, key);
    let mut t = style("transparent", 0.0, C.line, 0.0, if accent { C.accent } else { C.fg }, font("DejaVu Sans", 13.0, "800"));
    t.background_color = "rgba(0, 0, 0, 0)".into();
    run(b, rp, runs, &format!("{key}~t0"), &t, r, 48.0, label, true);
    r
}
