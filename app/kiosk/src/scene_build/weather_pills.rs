//! FX8b — the `#wxnow` UV/AQI `.pill` paint style.
//!
//! `renderWeather` builds `span.pill <cls>` with `cls` from `uvCategory`/`aqiCategory`
//! (`app/ui/js/weather-now.js:50-53`, bands at `:1-17`): five UV classes and six AQI classes.
//! Those classes style ONLY `border-left-color` (`app/ui/css/dashboard/weather-alerts.css:64-69`)
//! on the `.pill` base at `:59-63` — the font, padding, radius, `--line` border and the
//! `rgba(255,255,255,0.04)` fill are shared. The S2 style table is a CAPTURE, so it can only
//! hold the classes the capture's payload produced (`span.pill.uv-high`, `span.aqi-mod.pill`): a
//! value-dependent signature a single capture cannot cover. Resolution order:
//!   1. the exact owner key / class signature — the captured cases, byte-identical (they win);
//!   2. the captured BASE `.pill` style of the pill's own family with `border-left-color`
//!      replaced by the category literal from [`CAT_COLOR`] (CSS `:64-69`, cited per entry).
//!
//! The fill follows the light readability themes
//! (`app/ui/css/dashboard/sidebar-weather-messages.css:182-184`:
//! `html[data-theme="paper"|"softmorning"|"daylight"] .pill{background:rgba(20,28,34,0.045)}`).
//! Themed tables cannot carry that rule: the pill's `bg` is a `literal` slot in
//! `fixtures/themes/slots_*.json`, so `themepaint` never rewrites it — the same theme path
//! `scene_build::weeknum` takes for its badge. Both resolution paths apply it, so a captured
//! category and a fallback category paint alike.
use crate::visual::styles::{PaintStyle, StyleTable};

use super::keys::style;

/// `weather-alerts.css:64-69` verbatim — `.pill.<class>{border-left-color:#…}`. Plain hex (no
/// `var(--…)`), so the left edge is the same in every theme.
const CAT_COLOR: [(&str, &str); 11] = [
    // :64  .pill.uv-low{border-left-color:#6fbf6f}  .pill.uv-mod{#e0c84f}
    ("uv-low", "rgb(111, 191, 111)"),
    ("uv-mod", "rgb(224, 200, 79)"),
    // :65  .pill.uv-high{#e0883f}  .pill.uv-vhigh{#d8503f}
    ("uv-high", "rgb(224, 136, 63)"),
    ("uv-vhigh", "rgb(216, 80, 63)"),
    // :66  .pill.uv-ext{#b06fd8}
    ("uv-ext", "rgb(176, 111, 216)"),
    // :67  .pill.aqi-good{#6fbf6f}  .pill.aqi-mod{#e0c84f}
    ("aqi-good", "rgb(111, 191, 111)"),
    ("aqi-mod", "rgb(224, 200, 79)"),
    // :68  .pill.aqi-usg{#e0883f}  .pill.aqi-unh{#d8503f}
    ("aqi-usg", "rgb(224, 136, 63)"),
    ("aqi-unh", "rgb(216, 80, 63)"),
    // :69  .pill.aqi-vunh{#a05fc8}  .pill.aqi-haz{#8f3f4f}
    ("aqi-vunh", "rgb(160, 95, 200)"),
    ("aqi-haz", "rgb(143, 63, 79)"),
];

/// The light-theme fill: `rgba(20,28,34,0.045)` (`sidebar-weather-messages.css:182-184`) as
/// WebKit computes it — the alpha quantises to the `0.043` byte (`themepaint::fmt_alpha`,
/// pinned on dg-webkit 2.52.6).
const BG_LIGHT: &str = "rgba(20, 28, 34, 0.043)";

fn light(table: &StyleTable) -> bool {
    matches!(table.theme.as_str(), "paper" | "softmorning" | "daylight")
}

/// The captured BASE pill of the pill's own family (`uv-*` / `aqi-*`), else the first captured
/// `span…pill` signature in stable key order. `None` = the table carries no pill at all, so
/// there is nothing honest to paint from.
fn base(table: &StyleTable, classes: &[&str]) -> Option<PaintStyle> {
    let family = classes.iter().find_map(|c| c.split_once('-').map(|(f, _)| f))?;
    let mut hits: Vec<&PaintStyle> = table
        .signatures
        .values()
        .filter(|s| s.tag == "span" && s.classes.iter().any(|c| c == "pill"))
        .collect();
    hits.sort_by(|a, b| a.sig.cmp(&b.sig));
    let own = hits.iter().find(|s| s.classes.iter().any(|c| c.starts_with(family) && c.contains('-')));
    let pick = own.or_else(|| hits.first())?;
    Some((*pick).clone())
}

/// The paint style of one pill element: the exact capture first (it wins), then the captured base
/// `.pill` with this category's left edge. `missing` gets the owner only when neither resolves.
pub(super) fn pill_style(table: &StyleTable, key: &str, tag: &str, classes: &[&str], missing: &mut Vec<String>) -> Option<PaintStyle> {
    let mut scratch: Vec<String> = Vec::new();
    if let Some(mut s) = style(table, key, tag, classes, &mut scratch).cloned() {
        if light(table) {
            s.background_color = BG_LIGHT.to_string();
        }
        return Some(s);
    }
    let cat = classes.iter().find_map(|c| CAT_COLOR.iter().find(|(n, _)| n == c).map(|(_, v)| *v));
    let (Some(col), Some(mut s)) = (cat, base(table, classes)) else {
        if !missing.iter().any(|m| m == key) {
            missing.push(key.to_string());
        }
        return None;
    };
    s.classes = classes.iter().filter(|c| !c.is_empty()).map(|c| (*c).to_string()).collect();
    s.sig = String::new();
    s.border_color[3] = col.to_string();
    if light(table) {
        s.background_color = BG_LIGHT.to_string();
    }
    Some(s)
}
