//! The weather day popup's shared box-model helpers and theme tokens — split out of
//! `popup_weather.rs` for the kiosk source-size guard, exactly as `popup_weather_body.rs` was.
//! Every citation for the numbers is `popup_weather.rs`'s module doc; nothing here paints.
use std::sync::Arc;

use crate::render::scene::{Item, Kind};
use crate::render::Replay;
use crate::visual::styles::StyleTable;

use super::WeatherDayFacts;

/// `#poptitle` text; the JS always has a label, so an empty one falls back to an em dash rather
/// than painting nothing.
pub(crate) fn label(f: &WeatherDayFacts) -> String {
    if f.day_label.trim().is_empty() { "\u{2014}".into() } else { f.day_label.clone() }
}

pub(crate) fn cond(f: &WeatherDayFacts) -> String {
    if f.condition.trim().is_empty() { "\u{2014}".into() } else { f.condition.clone() }
}

pub(crate) fn measure(rp: &mut Replay, text: &str, family: &str, weight: u32, px: f64) -> f64 {
    rp.measure_cached(text, family, weight, px as f32, 0.0).width as f64
}

pub(crate) fn glyph_h(rp: &mut Replay, text: &str, family: &str, weight: u32, px: f64) -> f64 {
    let m = rp.measure_cached(text, family, weight, px as f32, 0.0);
    (m.ascent + m.descent) as f64
}

pub(crate) fn ascent(rp: &mut Replay, text: &str, family: &str, weight: u32, px: f64) -> f64 {
    rp.measure_cached(text, family, weight, px as f32, 0.0).ascent as f64
}

/// LayoutUnit snap (1/64 px) — the grid the popup box model quantizes to.
pub(crate) fn lu(v: f64) -> f64 { (v * 64.0).round() / 64.0 }

/// The painted box of the first item whose owner ends with `suffix`, `[x, y, w, h]` — the same
/// read-back shape `daypop::box_rect`/`surfaces::box_rect` use. The item's own box geometry is
/// preferred over `Item::bbox`, which is damage bounds and inflates by the panel's 60 px shadow.
pub(crate) fn box_rect(items: &[Arc<Item>], suffix: &str) -> Option<[f64; 4]> {
    let want = format!(">{suffix}");
    items.iter().find_map(|it| {
        let o = it.owner.as_deref()?;
        if !o.ends_with(&want) { return None }
        if let Kind::Box(bx) = &it.kind {
            let r = [bx.r[0] as f64, bx.r[1] as f64, bx.r[2] as f64, bx.r[3] as f64];
            return (r[2] > 0.0 && r[3] > 0.0).then_some(r);
        }
        let [x0, y0, x1, y1] = it.bbox;
        let r = [x0 as f64, y0 as f64, (x1 - x0) as f64, (y1 - y0) as f64];
        (r[2] > 0.0 && r[3] > 0.0).then_some(r)
    })
}

/// Theme custom properties (`StyleTable::vars`) with the basic-palette literals as fallback —
/// the same seam `popup_event`/`weeknum` use.
pub(crate) struct Tokens {
    pub(crate) panel: String, pub(crate) fg: String, pub(crate) dim: String,
    pub(crate) dimmer: String, pub(crate) line: String, pub(crate) line_soft: String,
    /// F25-6: the light-theme literal blocks (`popups-alerts-maps.css:184-191,219-221`).
    pub(crate) lt: crate::scene_build::popup_light::Light,
}

impl Tokens {
    pub(crate) fn of(t: &StyleTable) -> Tokens {
        let g = |k: &str, d: &str| t.vars.get(k).cloned().unwrap_or_else(|| d.to_string());
        Tokens {
            // `#pop`/`#pophead` paint `linear-gradient(var(--panel),var(--panel)),var(--bg)`
            // (`popups-alerts-maps.css:11-13,26-29`) — OPAQUE by construction. The theme table's
            // `--panel` is a raw wash (2.5-4.5 % white), so the stack is flattened to one colour
            // here, exactly as the day/event popups already do (`popup_tint::flat_panel`).
            panel: super::super::popup_tint::flat_panel(&g("--bg", "rgb(10, 10, 13)"), &g("--panel", "rgb(10, 10, 13)")),
            fg: g("--fg", "rgb(232, 232, 234)"),
            dim: g("--dim", "rgb(138, 138, 147)"),
            dimmer: g("--dimmer", "rgb(108, 108, 118)"),
            line: g("--line", "rgb(67, 69, 79)"),
            line_soft: g("--line-soft", "rgb(48, 50, 57)"),
            lt: crate::scene_build::popup_light::Light::of(t),
        }
    }
}
