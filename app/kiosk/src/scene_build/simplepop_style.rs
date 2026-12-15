//! F6 — the shared simple-popup STYLE/MEASURE helpers: theme tokens, paint styles, hinted
//! advances. Split out of `simplepop` for the crate's 400-line guard.
use std::sync::Arc;

use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::render::scene::{Item, Kind};
use crate::render::Replay;
use crate::visual::styles::{FontStyle, Outline, PaintStyle, StyleTable};

use super::Builder;

pub(crate) fn run(b: &mut Builder, key: &str, color: &str, family: &str, size: f64, weight: u32, line_h: f64, x: f64, line_top: f64, text: &str, rp: &mut Replay) {
    let st = mk_style(color, [0.0; 4], four(""), [0.0; 4], "", font(family, size, &weight.to_string(), line_h));
    let m = rp.measure_cached(text, family, weight, size as f32, 0.0);
    let gh = (m.ascent + m.descent) as f64;
    let y = line_top + (line_h - gh) / 2.0;
    b.push_text([x, y, (m.width as f64).max(1.0), gh.max(1.0)], text, &st, rp, key);
}

pub(crate) fn measure(rp: &mut Replay, text: &str, family: &str, weight: u32, px: f64) -> f64 {
    rp.measure_cached(text, family, weight, px as f32, 0.0).width as f64
}

pub(crate) fn mono_metrics(rp: &mut Replay, px: f64) -> (f32, f32, f32) {
    let m = rp.measure_cached("0", MONO_VAR_STACK, 400, px as f32, 0.0);
    (m.ascent, m.descent, m.line_gap)
}

pub(crate) fn normal_box(m: (f32, f32, f32)) -> f64 {
    m.0.round() as f64 + m.1.round() as f64 + m.2.round() as f64
}

/// Theme custom properties with the basic-palette literals as the fallback.
pub(crate) struct Tokens {
    pub panel: String,
    pub panel2: String,
    pub card: String,
    pub fg: String,
    pub dim: String,
    pub dimmer: String,
    pub muted: String,
    pub line: String,
    pub line_soft: String,
    pub accent: String,
    /// `var(--danger, var(--sun))` — the writeback error/delete colour (F18).
    pub danger: String,
    /// `var(--today)` — the "calendar unavailable" border (F18).
    pub today: String,
    /// F25-6: the light-theme popup block (`popups-alerts-maps.css:7-9,21,31,191`).
    pub lt: super::popup_light::Light,
}

impl Tokens {
    pub(crate) fn of(t: &StyleTable) -> Tokens {
        let g = |k: &str, d: &str| t.vars.get(k).cloned().unwrap_or_else(|| d.to_string());
        Tokens {
            // `#pop`/`#pophead` (`popups-alerts-maps.css:11-13,26-29`) paint
            // `linear-gradient(var(--panel),var(--panel)),var(--bg)` — OPAQUE by construction. The
            // table's `--panel` is the raw wash, so the stack is flattened over `--bg` once here
            // (`popup_tint::flat_panel`). The inset controls below (`panel2`, `card`, the option
            // rows) are painted ON this ground, so flattening `panel` leaves them unchanged.
            panel: super::popup_tint::flat_panel(&g("--bg", "rgb(10, 10, 13)"), &g("--panel", "rgb(10, 10, 13)")),
            panel2: g("--panel2", "rgb(18, 19, 24)"),
            card: g("--card", "rgb(22, 23, 29)"),
            fg: g("--fg", "rgb(232, 232, 234)"),
            dim: g("--dim", "rgb(138, 138, 147)"),
            dimmer: g("--dimmer", "rgb(104, 105, 114)"),
            muted: g("--muted", "rgb(138, 138, 147)"),
            line: g("--line", "rgb(67, 69, 79)"),
            line_soft: g("--line-soft", "rgb(48, 50, 57)"),
            accent: g("--accent", "rgb(127, 214, 168)"),
            danger: g("--danger", "rgb(217, 154, 154)"),
            today: g("--today", "rgb(240, 211, 90)"),
            lt: super::popup_light::Light::of(t),
        }
    }
}

pub(crate) fn four(s: &str) -> [String; 4] {
    std::array::from_fn(|_| s.to_string())
}
pub(crate) fn quad(a: &str, b: &str, c: &str, d: &str) -> [String; 4] {
    [a.into(), b.into(), c.into(), d.into()]
}

pub(crate) fn box_rect(items: &[Arc<Item>], suffix: &str) -> Option<[f64; 4]> {
    let want = format!(">{suffix}");
    items.iter().find_map(|it| {
        let o = it.owner.as_deref()?;
        if !o.ends_with(&want) {
            return None;
        }
        if let Kind::Box(bx) = &it.kind {
            let r = [bx.r[0] as f64, bx.r[1] as f64, bx.r[2] as f64, bx.r[3] as f64];
            return (r[2] > 0.0 && r[3] > 0.0).then_some(r);
        }
        None
    })
}

pub(crate) fn font(family: &str, size: f64, weight: &str, line_h: f64) -> FontStyle {
    FontStyle {
        family: family.into(), size, weight: weight.into(), style: "normal".into(), letter_spacing: 0.0,
        line_height: format!("{line_h}").into(), text_transform: "none".into(), text_align: "start".into(),
        white_space: "nowrap".into(), text_overflow: "clip".into(),
    }
}

pub(crate) fn mk_style(bg: &str, bw: [f64; 4], bc: [String; 4], rad: [f64; 4], shadow: &str, f: FontStyle) -> PaintStyle {
    PaintStyle {
        sig: String::new(), tag: String::new(), classes: Vec::new(),
        background_color: bg.into(), background_image: String::new(), color: bg.into(), opacity: 1.0,
        border_width: bw, border_color: bc, border_radius: rad, box_shadow: shadow.into(),
        border_style: bw.map(|w| if w > 0.0 { "solid".into() } else { "none".into() }),
        outline: Outline { width: 0.0, style: "none".into(), color: "rgb(0, 0, 0)".into(), offset: 0.0 },
        font: f, padding: [0.0; 4], visibility: "visible".into(), display: "block".into(),
    }
}
