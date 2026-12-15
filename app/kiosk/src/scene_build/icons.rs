//! The five 1.5.26 weather icon style sets and the WMO->key map (`app/ui/js/weather-icons.js`).
//!
//! The per-style art tables live in `icons_<style>.rs` (sibling modules), GENERATED verbatim from
//! `WEATHER_ICON_SVG_SETS` by `tools/gen_weather_icons.mjs` — never hand-typed; `tests/icon_svg.rs`
//! diffs every style x key against node's own output from the JS (`tests/fixtures/weather_icons_js.json`).
//! The WMO map and `moonPhaseAt` below are hand-kept, and the test pins them against the fixture
//! (the fixture's `_wmo` is extracted from the JS at generation time):
//!
//! * `icon_key`: `WMO[code] ? WMO[code][1] : "cloud"` (`:79`, `set[key]||set.cloud`) and the same
//!   table as `WMO` (`:48-54`): the fixture pins EVERY JS row (`:82-87`, incl. 61 = Light rain
//!   -> `drizzle`), and no code the JS table does not name may appear here.
//! * style selection: `settings.weatherIconStyle || CONFIG.weatherIconStyle || "soft"`, validated
//!   against the five known styles with unknown -> `soft` (`weather-icons.js:74`,
//!   `settings-runtime.js:13,44-48`, `config-defaults.js:106`, `control-visual-style.js:13-18`).
//! * `page`: the wrapper `weather-icons.js:7` puts around the art, but the kiosk pushes these as
//!   `SvgItem`s with an explicit painted `width`/`height` (the CSS `1em` is resolved by WebKit at
//!   layout time), so `page` takes the size in px. Sizes arrive as WebKit laid them out
//!   (fractional `f32` values), and that string is part of what the test pins.
//! * `num`: JS `String(n)` for the wrapper's px size (integral values print without a decimal
//!   point), shared with the moon glyph's `width`/`height`.
use super::{icons_bold, icons_contrast, icons_outline, icons_playful, icons_soft};

/// The icon keys in the JS insertion order of `WEATHER_ICON_SVG_SETS` (the `ART` order in every
/// `icons_<style>.rs`).
pub const KEYS: [&str; 9] = ["sun", "partly", "cloud", "overcast", "fog", "drizzle", "rain", "snow", "storm"];

/// One of the five 1.5.26 `weatherIconStyle` values (`control-visual-style.js:13-18`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Soft,
    Bold,
    Outline,
    Contrast,
    Playful,
}

pub const STYLES: [Style; 5] = [Style::Soft, Style::Bold, Style::Outline, Style::Contrast, Style::Playful];

impl Style {
    /// The `weatherIconStyle` string (`:13-18`); also the `wxsvg-<style>` class suffix.
    pub fn key(self) -> &'static str {
        match self {
            Style::Soft => "soft",
            Style::Bold => "bold",
            Style::Outline => "outline",
            Style::Contrast => "contrast",
            Style::Playful => "playful",
        }
    }
    /// `iconSetForStyle` (`settings-runtime.js:44-48`): a value outside the five names (or empty,
    /// i.e. falsy at `weather-icons.js:74`) selects `soft`.
    pub fn parse(s: &str) -> Style {
        match s {
            "bold" => Style::Bold,
            "outline" => Style::Outline,
            "contrast" => Style::Contrast,
            "playful" => Style::Playful,
            _ => Style::Soft,
        }
    }
    fn art(self, i: usize) -> &'static str {
        match self {
            Style::Soft => icons_soft::ART[i],
            Style::Bold => icons_bold::ART[i],
            Style::Outline => icons_outline::ART[i],
            Style::Contrast => icons_contrast::ART[i],
            Style::Playful => icons_playful::ART[i],
        }
    }
}

/// The icon art for a key — `set[key]||set.cloud` (`weather-icons.js:79`); an unknown key draws the
/// cloud of the same style.
pub fn inner(style: Style, key: &str) -> &'static str {
    let i = KEYS.iter().position(|k| *k == key).unwrap_or(2);
    style.art(i)
}

/// The WHOLE `weatherIconFor(key)` string of 1.5.26 (`weather-icons.js:77-80`) for one style,
/// byte-for-byte — what the node fixture comparison pins; `tests/icon_svg.rs` proves this
/// re-assembly equals the JS source string for every style x key.
pub fn js_markup(style: Style, key: &str) -> String {
    format!(
        "<svg aria-hidden=\"true\" class=\"wxsvg wxsvg-{}\" focusable=\"false\" height=\"1em\" \
         style=\"display:block;overflow:visible\" viewBox=\"0 0 24 24\" width=\"1em\">{}</svg>",
        style.key(),
        inner(style, key)
    )
}

/// The wrapper page 1.5.26 puts around the art, sized in px for the painter (`page`).
pub fn svg_style(code: u16, size_px: f32, style: Style) -> String {
    page(style, icon_key(code), size_px)
}

fn page(style: Style, key: &str, size_px: f32) -> String {
    let s = num(size_px);
    format!(
        "<svg aria-hidden=\"true\" focusable=\"false\" width=\"{s}\" height=\"{s}\" \
         style=\"display:block;overflow:visible\" viewBox=\"0 0 24 24\" \
         xmlns=\"http://www.w3.org/2000/svg\">{}</svg>",
        inner(style, key)
    )
}

/// `WMO[code] ? WMO[code][1] : "cloud"` (weather-icons.js:79 `set[key]||set.cloud` and :48-54, one
/// table). Every JS row (`:82-87`, incl. 61 = Light rain -> `drizzle`) is pinned against the
/// fixture by `tests/icon_svg.rs` and the map names nothing else: 56/57/59 take the cloud
/// fallback exactly as `wmo(c)` does. Unknown and -1 codes likewise.
pub fn icon_key(code: u16) -> &'static str {
    match code {
        0 => "sun",
        1 | 2 => "partly",
        3 => "overcast",
        45 | 48 => "fog",
        51 | 53 | 61 | 80 => "drizzle",
        55 | 63 | 65 | 66 | 67 | 81 => "rain",
        71 | 73 | 75 | 77 | 85 | 86 => "snow",
        82 | 95 | 96 | 99 => "storm",
        _ => "cloud",
    }
}

/// JS `String(n)` for a finite number: integral values print without a decimal point (84 -> "84",
/// 40.109375 -> "40.109375"), exponent reprs fall back to a fixed 3-dp form.
pub fn num(v: f32) -> String {
    let s = format!("{v}");
    if s.contains('e') || s.contains('E') { format!("{v:.3}") } else { s }
}
