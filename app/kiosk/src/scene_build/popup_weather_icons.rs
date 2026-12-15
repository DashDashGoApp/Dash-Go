//! The weather day popup's metric-card glyphs: `wxMetricIcon` (`weather-icons.js:308-310`) over
//! `WX_METRIC_ICON_SVGS` (`:296-307`).
//!
//! This is a SECOND art table, not one of the five `weatherIconStyle` sets: the same 24x24
//! viewBox, but keyed by the card's `key` (`precipTotal`, `wind`, `uv`, `sunrise`, `sunset`, …)
//! instead of a WMO code, wrapped in `<svg class="wxstaticon">` with no `height`/`width` of its
//! own, and drawn entirely in `currentColor` so the card's `color` decides the ink. The art is
//! GENERATED into [`wxstaticons`] by `tools/gen_weather_icons.mjs` from the JS table — never
//! hand-typed here; this module is only the wrapper and the `currentColor` resolution.
//!
//! `.wxstaticon` (`popups-alerts-maps.css:254`, `:288`): 22x22 with `color:var(--fg)` and
//! `opacity:.78` (24x24 on the wide tier) — the size is CSS's, so the painter passes the laid-out
//! px exactly as `icons::page` does for the weather icons.
use super::icons;
use super::wxstaticons::{ART, KEYS};

/// `.wxstaticon{opacity:.78}` (`:254`).
pub const OPACITY: f32 = 0.78;

/// `wxMetricIcon(kind)`: `WX_METRIC_ICON_SVGS[kind] || WX_METRIC_ICON_SVGS.other` (`:308-310`).
/// An unknown kind draws the plain ring (`other`), never an empty slot — the row the slot's
/// `wxstaticon` span stands for always gets art, exactly like the JS.
pub fn art(kind: &str) -> &'static str {
    let i = KEYS.iter().position(|k| *k == kind).unwrap_or(KEYS.len() - 1);
    ART[i]
}

/// The `img.innerHTML = wxMetricIcon(kind)` page at a CSS px size, with every `currentColor`
/// replaced by `color` — usvg has no cascade, the rule `decor::Decal::colour` follows for the
/// seasonal decals. `icons::num` prints the size the way JS `String(n)` would, so the markup is
/// the JS markup with the `em` the CSS resolved already substituted.
pub fn svg(kind: &str, color: &str, size_px: f32) -> String {
    let s = icons::num(size_px);
    format!(
        "<svg aria-hidden=\"true\" class=\"wxstaticon\" focusable=\"false\" width=\"{s}\" \
         height=\"{s}\" style=\"display:block;overflow:visible\" viewBox=\"0 0 24 24\" \
         xmlns=\"http://www.w3.org/2000/svg\">{}</svg>",
        art(kind).replace("currentColor", color)
    )
}
