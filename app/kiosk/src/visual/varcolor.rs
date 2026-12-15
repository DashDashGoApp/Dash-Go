//! One CSS custom property of a dashboard theme as an `rgb(...)` string the painter's colour
//! parser understands (`render::util::color`). Same conversion as the sentinel palette
//! (`visual/themepaint.rs:47-62`) so a var-resolved colour is byte-identical to a table colour.
//!
//! Values come from `visual/themes_gen.rs` (the frozen `:root` block of each 1.5.26 theme).
//!
//! F25-1 adds the colour model the derived Control vocabulary needs:
//!
//! * [`Rgba`] — gamma-encoded sRGB channels with the two serialisation forms WebKit keeps
//!   (`rgba(255,255,255,0.025)` literals stay 8-bit `SRGBA<uint8_t>`, `color-mix()` results are
//!   float `SRGBA<float>` and serialise as `color(srgb …)`).
//! * [`mix`] — CSS Color 5 `color-mix(in srgb, A p%, B)` with the arithmetic WebKitGTK 2.52.6
//!   actually performs (see the note on the function).
//! * [`ctrl_tokens`] — every colour token of `app/ui/css/control/tokens.css:22-46` as one
//!   [`CtrlTokens`], gated channel-for-channel against WebKit in `tests/palette_ctrl_tokens.rs`.

/// `var(--name)` for `theme`, normalised to `rgb(r, g, b)` / `rgba(r, g, b, a)`.
/// An unknown theme falls back to `basic` (`:root`), an unknown var to `None`.
pub fn var_rgb(theme: &str, name: &str) -> Option<String> {
    let table = super::themes_gen::theme(theme).or_else(|| super::themes_gen::theme("basic"))?;
    let raw = table.iter().find(|(k, _)| *k == name).map(|(_, v)| *v)?;
    Some(normalise(raw))
}

fn normalise(s: &str) -> String {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        let (r, g, b) = match hex.len() {
            6 => (
                u32::from_str_radix(&hex[0..2], 16).unwrap_or(0),
                u32::from_str_radix(&hex[2..4], 16).unwrap_or(0),
                u32::from_str_radix(&hex[4..6], 16).unwrap_or(0),
            ),
            3 => (
                u32::from_str_radix(&hex[0..1], 16).unwrap_or(0) * 17,
                u32::from_str_radix(&hex[1..2], 16).unwrap_or(0) * 17,
                u32::from_str_radix(&hex[2..3], 16).unwrap_or(0) * 17,
            ),
            _ => (0, 0, 0),
        };
        return format!("rgb({r}, {g}, {b})");
    }
    s.to_string()
}

/// How WebKit stores — and therefore how it serialises — a resolved colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// `SRGBA<uint8_t>`: hex and `rgb()`/`rgba()` literals, including every theme variable.
    /// Serialises as `rgb(r, g, b)` / `rgba(r, g, b, a)` from 8-bit channels.
    Legacy8,
    /// `SRGBA<float>`: a `color-mix()` result. Serialises as `color(srgb r g b / a)` from the
    /// float channels, 6 decimal places with trailing zeros trimmed.
    Srgb,
}

/// A gamma-encoded sRGB colour, channels and alpha in `0..=1`.
#[derive(Clone, Copy, Debug)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
    pub form: Form,
}

impl Rgba {
    /// A float sRGB colour (the form a `color-mix()` result has).
    pub const fn srgb(r: f32, g: f32, b: f32, a: f32) -> Self {
        Rgba { r, g, b, a, form: Form::Srgb }
    }

    /// An 8-bit-storage sRGB colour (the form a theme variable has).
    pub const fn legacy(r: f32, g: f32, b: f32, a: f32) -> Self {
        Rgba { r, g, b, a, form: Form::Legacy8 }
    }

    /// The 8-bit channels WebKit's `SRGBA<uint8_t>` conversion produces
    /// (`convertColor`: `round(component * 255)`).
    pub fn quantised(&self) -> [u8; 4] {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        [q(self.r), q(self.g), q(self.b), q(self.a)]
    }

    /// The computed-value serialisation WebKitGTK 2.52.6 reports for this colour. This is the
    /// gate string: `tests/palette_ctrl_tokens.rs` compares it to `getComputedStyle` output.
    pub fn css(&self) -> String {
        match self.form {
            Form::Legacy8 => {
                let [r, g, b, a] = self.quantised();
                if a == 255 {
                    format!("rgb({r}, {g}, {b})")
                } else {
                    format!("rgba({r}, {g}, {b}, {})", super::themepaint::fmt_alpha(a as f64 / 255.0))
                }
            }
            Form::Srgb => {
                let a = self.a.clamp(0.0, 1.0);
                let (r, g, b) = (num6(self.r as f64), num6(self.g as f64), num6(self.b as f64));
                if a >= 1.0 {
                    format!("color(srgb {r} {g} {b})")
                } else {
                    format!("color(srgb {r} {g} {b} / {})", num6(a as f64))
                }
            }
        }
    }
}

/// WebKit's number serialisation for `color()` components: six decimal places, trailing zeros
/// (and a trailing point) trimmed, `1` rather than `1.000000`.
fn num6(v: f64) -> String {
    let s = format!("{v:.6}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// Parse the colour forms a 1.5.26 theme variable or a resolved `StyleTable::vars` entry holds:
/// `#rgb`, `#rrggbb`, `rgb(r, g, b)`, `rgba(r, g, b, a)`, with integer or float components.
/// Anything else is `None` (no palette var uses another form).
pub fn parse(s: &str) -> Option<Rgba> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok().map(|v| v as f32 / 255.0);
        return match hex.len() {
            6 => Some(Rgba::legacy(byte(0)?, byte(2)?, byte(4)?, 1.0)),
            3 => {
                let digit = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).ok().map(|v| (v * 17) as f32 / 255.0);
                Some(Rgba::legacy(digit(0)?, digit(1)?, digit(2)?, 1.0))
            }
            _ => None,
        };
    }
    let lower = s.to_ascii_lowercase();
    // `color(srgb r g b / a)` — the computed form a `color-mix()` resolves to (and the form this
    // module's own `Rgba::css` prints for one). Channels are 0..1; the alpha is optional.
    if let Some(inner) = lower.strip_prefix("color(srgb ").and_then(|x| x.strip_suffix(')')) {
        let (rgb, a) = match inner.split_once('/') {
            Some((chars, a)) => (chars, a.trim().parse::<f32>().ok()?),
            None => (inner, 1.0),
        };
        let v: Vec<f32> = rgb.split_whitespace().map(|x| x.parse::<f32>()).collect::<Result<_, _>>().ok()?;
        if v.len() != 3 {
            return None;
        }
        return Some(Rgba::srgb(v[0], v[1], v[2], a));
    }
    let inner = lower.strip_prefix("rgba(").or_else(|| lower.strip_prefix("rgb("))?.strip_suffix(')')?;
    let parts: Vec<&str> = inner.split(['/', ',']).map(str::trim).filter(|p| !p.is_empty()).collect();
    if parts.len() < 3 {
        return None;
    }
    let channel = |p: &str| -> Option<f32> {
        if let Some(pct) = p.strip_suffix('%') { Some(pct.trim().parse::<f32>().ok()? / 100.0) } else { Some(p.parse::<f32>().ok()? / 255.0) }
    };
    let alpha = match parts.get(3) {
        Some(p) if p.ends_with('%') => p.trim_end_matches('%').trim().parse::<f32>().ok()? / 100.0,
        Some(p) => p.parse::<f32>().ok()?,
        None => 1.0,
    };
    Some(Rgba::legacy(channel(parts[0])?, channel(parts[1])?, channel(parts[2])?, alpha))
}

/// CSS Color 5 `color-mix(in srgb, a pct%, b)` — `pct` is `a`'s percentage (`0..=100`), `b`
/// takes the remainder, matching `tokens.css`'s one-percentage form.
///
/// The arithmetic is WebKitGTK 2.52.6's, not a re-derivation:
/// `interpolateComponentUsingPremultipliedAlpha` (`platform/graphics/ColorInterpolation.h`)
/// premultiplies each component in `float` (`component * alpha`), multiplies by the **double**
/// CSS multiplier, narrows the sum back to `float`, and divides by the float result alpha
/// (`interpolateAlphaPremulitplied`: alpha itself is `float(clamp(double sum))`). sRGB is
/// interpolated on the gamma-encoded components — no linearisation (CSS Color 5 §12.3 makes
/// sRGB the gamma-encoded space; linear-light is a different space and a different result).
pub fn mix(a: Rgba, pct: f64, b: Rgba) -> Rgba {
    let m1 = (pct / 100.0).clamp(0.0, 1.0);
    let m2 = 1.0 - m1;
    let alpha = ((a.a as f64 * m1) + (b.a as f64 * m2)).clamp(0.0, 1.0) as f32;
    let ch = |x: f32, y: f32| -> f32 {
        let premul = ((x * a.a) as f64 * m1) + ((y * b.a) as f64 * m2);
        let premul = premul as f32;
        if alpha == 0.0 { premul } else { premul / alpha }
    };
    Rgba::srgb(ch(a.r, b.r), ch(a.g, b.g), ch(a.b, b.b), alpha)
}

/// The colour tokens of `app/ui/css/control/tokens.css:22-46` (the 25 that resolve to a
/// colour — the rest of the file is px geometry).
macro_rules! ctrl_table {
    ($p:ident; $( $field:ident = $token:literal => $expr:expr ),* $(,)?) => {
        /// Every colour custom property Control derives from the palette.
        #[derive(Clone, Debug)]
        pub struct CtrlTokens {
            $( pub $field: Rgba, )*
        }

        impl CtrlTokens {
            /// Look up a token by its CSS name.
            pub fn get(&self, token: &str) -> Option<Rgba> {
                match token {
                    $( $token => Some(self.$field), )*
                    _ => None,
                }
            }

            /// Every token in `tokens.css` order.
            pub fn all(&self) -> Vec<(&'static str, Rgba)> {
                vec![ $( ($token, self.$field), )* ]
            }
        }

        /// Derive the Control token set from a palette.
        pub fn ctrl_tokens($p: &Palette) -> CtrlTokens {
            CtrlTokens { $( $field: $expr, )* }
        }
    };
}

use super::palette::Palette;

ctrl_table! { p;
    line = "--ctrl-line" => p.line(),
    line_soft = "--ctrl-line-soft" => p.line_soft(),
    fill = "--ctrl-fill" => p.panel(),
    fill_quiet = "--ctrl-fill-quiet" => mix(p.panel(), 88.0, p.bg()),
    accent_bg = "--ctrl-accent-bg" => mix(p.accent(), 18.0, p.panel()),
    accent_bg_strong = "--ctrl-accent-bg-strong" => mix(p.accent(), 30.0, p.panel()),
    accent_border = "--ctrl-accent-border" => mix(p.accent(), 68.0, p.line()),
    danger_fg = "--ctrl-danger-fg" => p.sun(),
    danger_bg = "--ctrl-danger-bg" => mix(p.sun(), 12.0, p.panel()),
    danger_border = "--ctrl-danger-border" => mix(p.sun(), 48.0, p.line()),
    danger_armed_bg = "--ctrl-danger-armed-bg" => mix(p.sun(), 34.0, p.bg()),
    danger_armed_fg = "--ctrl-danger-armed-fg" => p.fg(),
    safe_repair_bg = "--ctrl-safe-repair-bg" => mix(p.today(), 10.0, p.panel()),
    safe_repair_border = "--ctrl-safe-repair-border" => mix(p.today(), 48.0, p.line()),
    safe_repair_armed_bg = "--ctrl-safe-repair-armed-bg" => mix(p.today(), 24.0, p.bg()),
    safe_repair_armed_border = "--ctrl-safe-repair-armed-border" => mix(p.today(), 72.0, p.line()),
    warn_fg = "--ctrl-warn-fg" => p.today(),
    warn_bg = "--ctrl-warn-bg" => mix(p.today(), 16.0, p.panel()),
    warn_border = "--ctrl-warn-border" => mix(p.today(), 48.0, p.line()),
    state_ok_border = "--ctrl-state-ok-border" => mix(p.accent(), 42.0, p.line()),
    state_ok_bg = "--ctrl-state-ok-bg" => mix(p.accent(), 10.0, p.panel()),
    state_warn_border = "--ctrl-state-warn-border" => mix(p.today(), 48.0, p.line()),
    state_warn_bg = "--ctrl-state-warn-bg" => mix(p.today(), 11.0, p.panel()),
    state_bad_border = "--ctrl-state-bad-border" => mix(p.sun(), 48.0, p.line()),
    state_bad_bg = "--ctrl-state-bad-bg" => mix(p.sun(), 11.0, p.panel()),
}