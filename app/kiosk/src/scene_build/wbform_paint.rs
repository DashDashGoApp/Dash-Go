//! F18 — the SHARED paint primitives of the two calendar-writeback popups (`wbform` +
//! `wbform_confirm`): the normal line box, a centred run, the input/button chrome and the labelled
//! field. Split out of `wbform.rs` for the 400-line size guard; every number here is the CSS in
//! `app/ui/css/dashboard/calendar-writeback.css` (see `wbform`'s module docs for the derivation).
//!
//! Sizing rules proven by the captures (`calform`/`caledit`, WebKitGTK 2.52.6):
//! * `min-height` is a FLOOR, never the used height: an `input`'s content line box is the
//!   UNFLOORED `18 x 1.55 = 27.890625` (used 47.890625), a `button`'s floors to 27 (used 47), the
//!   calendar copy block is 39 (used 61) and a chip's content (37) is shorter than its floor 46.
//! * `font-size:14px` inherits `#popbody`'s unitless `line-height:1.55` -> an explicit 21.7 px
//!   line box, FLOORED to 21 (the C1 rule `day_boxes` applies to `.dt-hour`).
//! * proportional widths use `cal_wrap::quantized_width` (per-glyph hinted advances).
use crate::layout::calendar::cal_wrap::quantized_width;
use crate::render::Replay;

use super::keys::seg;
use super::popup_event::SANS;
use super::simplepop_style::{font, four, mk_style, Tokens};
use super::Builder;

pub(super) const TITLE_FS: f64 = 26.0;
pub(super) const TITLE_LH: f64 = 32.0; // 26 * 1.25 = 32.5 FLOORED
pub(super) const CLOSE_SIDE: f64 = 46.0;
pub(super) const LABEL_FS: f64 = 14.0;
/// `#popbody`'s unitless `line-height:1.55` applied to the 14 px label: floor(21.7) = 21.
pub(super) const LABEL_LH: f64 = 21.0;
pub(super) const LABEL_GAP: f64 = 6.0;
/// `.calendar-writeback-help{font-size:12px;line-height:1.3}` -> floor(15.6) = 15.
pub(super) const HELP_FS: f64 = 12.0;
pub(super) const HELP_LH: f64 = 15.0;
/// `.calendar-writeback-form-note{font-size:13px;line-height:1.35}` -> floor(17.55) = 17.
pub(super) const NOTE_LH: f64 = 17.0;
/// `input` content line box: 18 x 1.55 = 27.890625, NOT floored (an input keeps the LU value).
pub(super) const INPUT_LH: f64 = 27.890625;
pub(super) const INPUT_H: f64 = 47.890625; // 2 border + 9+9 padding + 27.890625
pub(super) const BTN_H: f64 = 47.0; // 2 + 9+9 + floor(27.9)
pub(super) const CHIP_H: f64 = 46.0; // min-height wins: content is 2 + 8+8 + 27 = 45
/// `.calendar-writeback-calendar-{trigger,fixed}`: 2 + 10+10 padding + copy (21 + 3 + 15) = 61.
pub(super) const PICK_H: f64 = 61.0;
pub(super) const NAME_LH: f64 = 21.0; // 18 x 1.18 = 21.24 FLOORED
pub(super) const META_LH: f64 = 15.0; // 12 x 1.25
pub(super) const COPY_GAP: f64 = 3.0;
pub(super) const QUICK_LABEL_LH: f64 = 15.0; // 13 x 1.2 = 15.6 FLOORED
pub(super) const QUICK_PAD_TOP: f64 = 13.0;
pub(super) const FORM_GAP: f64 = 12.0;
pub(super) const BTN_PAD_X: f64 = 13.0;

pub(super) fn normal(rp: &mut Replay, family: &str, weight: u32, px: f64) -> f64 {
    let m = rp.measure_cached("Hg", family, weight, px as f32, 0.0);
    m.ascent.round() as f64 + m.descent.round() as f64 + m.line_gap.round() as f64
}

/// Paint one run centred on the full normal box inside `line_h` (the `scene_dump` glyph rule).
#[allow(clippy::too_many_arguments)]
pub(super) fn text(b: &mut Builder, key: &str, color: &str, family: &str, px: f64, weight: u32, line_h: f64, x: f64, top: f64, s: &str, rp: &mut Replay) {
    let m = rp.measure_cached(s, family, weight, px as f32, 0.0);
    let box_h = m.ascent.round() as f64 + m.descent.round() as f64 + m.line_gap.round() as f64;
    let gh = (m.ascent + m.descent) as f64;
    let y = top + (line_h - box_h) / 2.0 + (box_h - gh) / 2.0;
    let st = mk_style(color, [0.0; 4], four(""), [0.0; 4], "", font(family, px, &weight.to_string(), line_h));
    b.push_text([x, y, (m.width as f64).max(1.0), gh.max(1.0)], s, &st, rp, key);
}

/// WebKit's hinted run width for the proportional face (`cal_wrap::quantized_width`).
pub(super) fn prop_w(rp: &mut Replay, s: &str, weight: u32, px: f64) -> f64 {
    let mut m = |t: &str, st: &str, w: u32, p: f32, ls: f32| rp.measure_cached(t, st, w, p, ls).width as f64;
    quantized_width(s, SANS, weight, px as f32, 0.0, &mut m)
}

/// `.calendar-writeback-btn`'s border box around `label`: 1+1 border, 13+13 padding, 18 px 760.
pub(super) fn btn_w(rp: &mut Replay, label: &str) -> f64 {
    2.0 + 2.0 * BTN_PAD_X + prop_w(rp, label, 760, 18.0)
}

/// `.calendar-writeback-quick-chip`'s border box: 1+1 border, 12+12 padding, 14 px 760.
pub(super) fn chip_w(rp: &mut Replay, label: &str) -> f64 {
    2.0 + 24.0 + prop_w(rp, label, 760, 14.0)
}

/// The input's own box: `.calendar-writeback-input` (border-box, `--line-soft`, 10 radius, `--card`).
pub(super) fn input_box(b: &mut Builder, tk: &Tokens, key: &str, r: [f64; 4]) {
    b.push_box(r, &mk_style(&tk.card, [1.0; 4], four(&tk.line_soft), [10.0; 4], "", font(SANS, 18.0, "400", INPUT_LH)), key);
}

/// One labelled field's inner paint (label run + 6 gap + the input box + its value run).
#[allow(clippy::too_many_arguments)]
fn field_in(b: &mut Builder, tk: &Tokens, key: &str, id: u16, label: &str, value: &str, ph: &str, x: f64, y: f64, w: f64, rp: &mut Replay, fields: &mut Vec<(u16, [f64; 4])>) -> f64 {
    text(b, &format!("{key}>{}~t0", seg("span", &["calendar-writeback-label"], None, 0)), &tk.fg, SANS, LABEL_FS, 760, LABEL_LH, x, y, label, rp);
    let iy = y + LABEL_LH + LABEL_GAP;
    let r = [x, iy, w, INPUT_H];
    let ikey = format!("{key}>{}", seg("input", &["oskfield", "calendar-writeback-input"], None, 0));
    input_box(b, tk, &ikey, r);
    let shown = if value.is_empty() { ph } else { value };
    let color = if value.is_empty() { &tk.dimmer } else { &tk.fg };
    text(b, &format!("{ikey}~t0"), color, SANS, 18.0, 400, INPUT_LH, x + 12.0, iy + 1.0 + 9.0, shown, rp);
    fields.push((id, r));
    LABEL_LH + LABEL_GAP + INPUT_H
}

/// A labelled input field whose owner is `body`'s next `label`: label row, 6 px gap, the box.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_field(b: &mut Builder, tk: &Tokens, body: &str, idx: usize, id: u16, label: &str, value: &str, placeholder: &str, x: f64, y: f64, w: f64, rp: &mut Replay, fields: &mut Vec<(u16, [f64; 4])>) -> f64 {
    let key = format!("{body}>{}", seg("label", &["calendar-writeback-field"], None, idx));
    field_in(b, tk, &key, id, label, value, placeholder, x, y, w, rp, fields)
}

/// The same field at a caller-supplied owner key (the time grid's `label` rows, the details body).
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_field_in(b: &mut Builder, tk: &Tokens, key: &str, id: u16, label: &str, value: &str, ph: &str, x: f64, y: f64, w: f64, rp: &mut Replay, fields: &mut Vec<(u16, [f64; 4])>) -> f64 {
    field_in(b, tk, key, id, label, value, ph, x, y, w, rp, fields)
}

pub(super) fn opts_id() -> String {
    seg("div", &["calendar-writeback-calendar-options"], None, 1)
}
