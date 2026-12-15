//! F9-textfield-paint — one [`TextField`] as paint items: the field's box, its value (or its
//! placeholder), the SELECTION wash and the CARET bar.
//!
//! ## The field's CSS (a real capture: `app/ui/css/control/consistency.css:48-60,68-77` at tag
//! v1.5.26 — "one durable text-entry surface for every Control OSK field")
//! `min-height:52px; border:1px solid var(--line); border-radius:var(--ctrl-radius-sm)` (10px);
//! `background:var(--panel)`; `color:var(--fg)`; `font:700 17px/1.2 var(--sans)`;
//! `padding:0 14px`; `box-shadow:inset 0 1px 0 rgba(255,255,255,.035)`; `::placeholder`
//! `var(--dimmer)`; and the FOCUS state `.oskfocus` — `border-color:var(--accent)` plus a 2px
//! `outline` at 3px offset. The renderer paints no `outline` (it is in `Builder::unsupported`), so
//! the focus ring is carried by the border alone and the missing outline is recorded here rather
//! than silently drawn as something else.
//!
//! ## What 1.5.26 never painted
//! A caret (K0 §1 A12: the engine appended and never placed a caret) and a selection. Both are
//! native, from T2c's caret model: the caret is `caret-color:var(--fg)` at 2px wide — 2px because
//! this is a thumb-driven panel at arm's length, not a mouse cursor — drawn from the SAME shaped
//! line the glyphs come from, so the two cannot drift. The selection wash is the accent at 28 %,
//! which reads as selection over `--panel` without matching any 1.5.26 colour (there was none).
use crate::render::Replay;
use crate::scene_build::{Builder, Rect};
use crate::visual::theme_ink::FieldInk;

use super::textfield::{caret_x, TextField, Mode};

/// The resolved field metrics: `font:700 17px/1.2` (`consistency.css:58`), whose line box FLOORS to
/// whole px (`17*1.2 -> 20`), the 14px inline padding (`:60`) and the 1px border.
#[derive(Clone, Debug)]
pub struct FieldLook {
    pub family: String,
    pub px: f64,
    pub weight: u32,
    pub line_h: f64,
    pub pad_x: f64,
}

impl FieldLook {
    /// `family` is the app's UI stack (`--sans`, `dashboard/base.css:45`).
    pub fn new(family: &str) -> FieldLook {
        let px = 17.0;
        FieldLook { family: family.to_string(), px, weight: 700, line_h: (px * 1.2).floor(), pad_x: 14.0 }
    }
}

/// What the paint produced, in screen px — the caller keeps these to hit-test a tap (caret
/// placement) and to prove the field is visible above the keyboard.
#[derive(Clone, Debug, Default)]
pub struct FieldPaint {
    /// The border box it painted (the same rect it was handed).
    pub rect: Rect,
    /// One run rect per painted line, top to bottom.
    pub lines: Vec<Rect>,
    /// The caret bar, when the field is focused.
    pub caret: Option<Rect>,
    /// The selection wash, one rect per covered line segment.
    pub selection: Vec<Rect>,
    /// The text the caret line holds (the run a tap is measured against).
    pub caret_line: String,
}

impl FieldPaint {
    /// The caret's x in screen px (None when not focused).
    pub fn caret_x(&self) -> Option<f64> { self.caret.map(|c| c[0]) }
}

/// F25-5: the field's colours are the ACTIVE THEME's (`visual::theme_ink::FieldInk`): `--line`,
/// `--fg`, `--dimmer`, `--accent`, `--panel` (`control/consistency.css:48-60,68-77`). The `basic`
/// ink is what the committed Control field captures record.
const CARET_W: f64 = 2.0;

/// The selection wash: the theme's accent at 28 % — a native invention (1.5.26 painted no
/// selection), so it FOLLOWS the accent instead of freezing the `basic` one.
fn selection_ink(ink: &FieldInk) -> String {
    let a = crate::visual::varcolor::parse(&ink.accent).map(|c| c.quantised()).unwrap_or([143, 196, 166, 255]);
    format!("rgba({}, {}, {}, 0.28)", a[0], a[1], a[2])
}

fn style(f: &TextField, look: &FieldLook, ink: &FieldInk, color: &str, bg: &str) -> crate::visual::styles::PaintStyle {
    use crate::visual::styles::{FontStyle, Outline, PaintStyle};
    let mut s = PaintStyle {
        sig: String::new(),
        tag: "input".into(),
        classes: vec!["oskfield".into()],
        background_color: bg.into(),
        background_image: String::new(),
        color: color.into(),
        opacity: 1.0,
        border_width: [1.0; 4],
        border_style: std::array::from_fn(|_| "solid".into()),
        // `.oskfocus{border-color:var(--accent)}` / `border:1px solid var(--line)` (`:48,77`).
        border_color: [(); 4].map(|_| if f.focused { ink.accent.clone() } else { ink.line.clone() }),
        border_radius: [10.0; 4], // --ctrl-radius-sm
        box_shadow: "rgba(255, 255, 255, 0.035) 0px 1px 0px 0px inset".into(),
        outline: Outline { width: 0.0, style: "none".into(), color: String::new(), offset: 0.0 },
        font: FontStyle {
            family: look.family.clone(),
            size: look.px,
            weight: look.weight.to_string(),
            style: "normal".into(),
            letter_spacing: 0.0,
            line_height: "normal".into(),
            text_transform: "none".into(),
            text_align: "start".into(),
            white_space: "pre".into(),
            text_overflow: "clip".into(),
        },
        padding: [0.0, look.pad_x, 0.0, look.pad_x],
        visibility: "visible".into(),
        display: "block".into(),
    };
    if f.multiline {
        s.tag = "textarea".into();
    }
    s
}

/// Where line `i`'s run starts vertically. A single-line field centres its one line box in the
/// 52px control (an `<input>`'s own vertical centring); a multi-line one stacks from the top with
/// the same 14px inset (`textarea` content flows from its padding box).
pub fn line_top(rect: Rect, look: &FieldLook, multiline: bool, i: usize) -> f64 {
    let inner = rect[3] - 2.0; // minus the 1px border
    let top = rect[1] + 1.0;
    if multiline {
        let pad_y = (look.line_h / 2.0).floor();
        top + pad_y + i as f64 * look.line_h
    } else {
        top + ((inner - look.line_h) / 2.0).max(0.0)
    }
}

/// The x a run's first glyph starts at: the border, then the 14px padding.
pub fn text_x(rect: Rect, look: &FieldLook) -> f64 { rect[0] + 1.0 + look.pad_x }

/// Paint one field. `owner` is the field element's own owner key (its value runs hang off it as
/// `~t<line>`, the selection as `~sel<line>`, the caret as `~caret`).
pub fn paint(b: &mut Builder, rect: Rect, f: &TextField, look: &FieldLook, owner: &str, rp: &mut Replay) -> FieldPaint {
    paint_themed(b, rect, f, look, &FieldInk::basic(), owner, rp)
}

/// Paint one field under an explicit theme ink (F25-5). `Ink::of(theme).field()` is the caller's
/// one resolution; `paint` is this with the `basic` ink.
pub fn paint_themed(b: &mut Builder, rect: Rect, f: &TextField, look: &FieldLook, ink: &FieldInk, owner: &str, rp: &mut Replay) -> FieldPaint {
    let (text, placeholder) = f.placeholder_or_value();
    // `background:var(--panel)`, `color:var(--fg)`, `::placeholder{color:var(--dimmer)}`.
    let st = style(f, look, ink, if placeholder { &ink.dimmer } else { &ink.fg }, &ink.panel);
    b.push_box(rect, &st, owner);
    let mut out = FieldPaint { rect, ..FieldPaint::default() };
    let x0 = text_x(rect, look);
    let run_w = (rect[2] - 2.0 * (1.0 + look.pad_x)).max(1.0);
    let m = rp.measure(text, &look.family, look.weight, look.px as f32, 0.0);
    let gh = (m.ascent + m.descent) as f64;
    let lines: Vec<&str> = if f.multiline { text.split('\n').collect() } else { vec![text] };
    for (i, line) in lines.iter().enumerate() {
        let top = line_top(rect, look, f.multiline, i);
        // The run box is the line box; `push_text` re-anchors on WebKit's baseline for it.
        let r = [x0, top, run_w, look.line_h];
        b.push_text(r, line, &st, rp, &format!("{owner}~t{i}"));
        out.lines.push(r);
    }
    // Selection wash + the caret, both measured on the caret's own line.
    if f.focused {
        let (li, _) = f.line_col();
        let line = lines.get(li).copied().unwrap_or("");
        let lm = rp.measure(line, &look.family, look.weight, look.px as f32, 0.0);
        let top = line_top(rect, look, f.multiline, li);
        let top_of_caret = top + (look.line_h - gh) / 2.0;
        if let Some((sa, sb)) = f.selection() {
            let (ls, le) = line_bounds(f, li);
            let (c0, c1) = (sa.clamp(ls, le) - ls, sb.clamp(ls, le) - ls);
            if c1 > c0 {
                let bx = super::textfield::line_caret_x(&lm, lm.boundary_at_char(c0));
                let bx1 = super::textfield::line_caret_x(&lm, lm.boundary_at_char(c1));
                let r = [x0 + bx as f64, top, (bx1 - bx) as f64, look.line_h];
                let mut sel = style(f, look, ink, &ink.fg, &selection_ink(ink));
                sel.border_width = [0.0; 4];
                sel.border_style = std::array::from_fn(|_| "none".into());
                sel.border_radius = [2.0; 4];
                b.push_box(r, &sel, &format!("{owner}~sel{li}"));
                out.selection.push(r);
            }
        }
        let cx = caret_x(f, rp, &look.family, look.weight, look.px as f32, 0.0) as f64;
        let caret = [x0 + cx, top_of_caret, CARET_W, gh.max(look.line_h * 0.6)];
        // The caret is `caret-color:var(--fg)` (T2c's native model; 1.5.26 painted none).
        let mut cs = style(f, look, ink, &ink.fg, &ink.fg);
        cs.border_width = [0.0; 4];
        cs.border_style = std::array::from_fn(|_| "none".into());
        cs.border_radius = [0.0; 4];
        b.push_box(caret, &cs, &format!("{owner}~caret"));
        out.caret = Some(caret);
        out.caret_line = line.to_string();
    }
    out
}

/// The `(first, one_past_last)` character index of line `li` in the field's value.
fn line_bounds(f: &TextField, li: usize) -> (usize, usize) {
    let mut start = 0;
    for (i, l) in f.value().split('\n').enumerate() {
        let n = l.chars().count();
        if i == li {
            return (start, start + n);
        }
        start += n + 1;
    }
    (start, start)
}

/// The field a numeric mode paints its digits into (a keypad field has no multiline form).
pub fn is_numeric(f: &TextField) -> bool { matches!(f.mode, Mode::Date | Mode::Mmdd | Mode::Time | Mode::Numbers) }
