//! F25-4 — the APP-OVERLAY palette: one resolved [`Colors`] per build, read from the ACTIVE theme.
//!
//! Every app overlay in 1.5.26 paints from the dashboard's CSS custom properties, never from a
//! literal: `app-launcher.css:1-8`, `chalkboard.css`, `family-board.css`, `routines.css`,
//! `maintenance.css`, `chore-wheel.css` and `control/people-pin-keypad.css` reference exactly
//! `--bg --panel --card --fg --dim --line --line-soft --accent --today`. This module turns the
//! theme slug into the strings those rules resolve to, in the form WebKitGTK reports
//! (`visual::varcolor::Rgba::css`), so a builder can paint the theme without parsing CSS.
//!
//! Two rules from `docs/Dash-Go_2.0.0_Theming.md`:
//!
//! 1. **The RAW palette** (`Palette::from_theme`) — not `StyleTable::vars` — so a declared alpha
//!    keeps its sub-byte precision before [`Rgba::css`] narrows it to the 8-bit value WebKit
//!    stores. `--panel:rgba(255,255,255,0.025)` therefore serialises as `rgba(255, 255, 255, 0.024)`
//!    (6/255), exactly the string the committed captures carry.
//! 2. **`--card` is not a theme variable.** It is declared once, in the `basic` `:root`
//!    (`app/ui/css/dashboard/base.css:30`), and none of the 102 themes overrides it, so its value
//!    is theme-invariant by construction; [`Colors::card`] carries it for every theme rather than
//!    inventing a token (theming note, rule 2).
use crate::visual::palette::Palette;
use crate::visual::varcolor::{parse, Rgba};

/// `--card` (`app/ui/css/dashboard/base.css:30`): the one app-surface tone no theme overrides.
pub const CARD: &str = "rgba(255, 255, 255, 0.045)";

/// The nine app-overlay colours a themed build needs, pre-serialised for the painter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Colors {
    pub bg: String,
    pub panel: String,
    pub card: String,
    pub fg: String,
    pub dim: String,
    pub line: String,
    pub line_soft: String,
    pub accent: String,
    pub today: String,
}

impl Colors {
    /// The colours for `theme` (a dashboard theme slug; an unknown slug is `basic`, exactly what
    /// `applyTheme` leaves on `documentElement`).
    pub fn of(theme: &str) -> Self {
        Self::from_palette(&Palette::from_theme(theme))
    }

    /// The colours for an already-resolved palette (the style table's own theme, when a caller has
    /// one: `ThemedStyles::palette`).
    pub fn from_palette(p: &Palette) -> Self {
        let css = |c: Rgba| c.css();
        Colors {
            bg: css(p.bg()),
            panel: css(p.panel()),
            // Theme-invariant: `base.css:30` only (see the module note).
            card: parse(CARD).map(|c| c.css()).unwrap_or_else(|| CARD.to_string()),
            fg: css(p.fg()),
            dim: css(p.dim()),
            line: css(p.line()),
            line_soft: css(p.line_soft()),
            accent: css(p.accent()),
            today: css(p.today()),
        }
    }

    /// The `basic` theme's colours (the pre-F25 paint of every overlay here).
    pub fn basic() -> Self {
        Self::of("basic")
    }

    /// `background:linear-gradient(var(--panel),var(--panel)),var(--bg)` — the panel ground the
    /// household apps and `appshell.rs` paint (`family-board.css:11`, `maintenance.css`,
    /// `chore-wheel.css`, `routines.css`).
    pub fn panel_over_bg(&self) -> String {
        format!("linear-gradient({0}, {0}), {1}", self.panel, self.bg)
    }
}

/// A borrowed view of [`Colors`]: the same nine tones as `&str`, ready for `style(...)`.
///
/// Builder code destructures nothing and shadows nothing — it reads `C.fg`, `C.panel`, … — so a
/// module's own `panel`/`line` locals (owner keys, labels) can never collide with the palette.
pub struct Strs<'a> {
    pub bg: &'a str,
    pub panel: &'a str,
    pub card: &'a str,
    pub fg: &'a str,
    pub dim: &'a str,
    pub line: &'a str,
    pub line_soft: &'a str,
    pub accent: &'a str,
    pub today: &'a str,
}

impl Colors {
    /// The borrowed form (`&str` fields) builders paint from.
    pub fn strs(&self) -> Strs<'_> {
        Strs {
            bg: &self.bg,
            panel: &self.panel,
            card: &self.card,
            fg: &self.fg,
            dim: &self.dim,
            line: &self.line,
            line_soft: &self.line_soft,
            accent: &self.accent,
            today: &self.today,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `basic` serialisations are the ones the committed captures carry, i.e. the literals the
    /// pre-F25 builders hard-coded — except `--line-soft` and `--today`, which those literals had
    /// WRONG (`rgb(43, 45, 53)` for `#303239`, `rgb(232, 138, 132)` for `#d9c074`); no committed
    /// unit paints either, so the correction is invisible to every existing gate.
    #[test]
    fn basic_is_the_captured_basic_palette() {
        let c = Colors::basic();
        assert_eq!(c.bg, "rgb(10, 10, 13)");
        assert_eq!(c.panel, "rgba(255, 255, 255, 0.024)");
        assert_eq!(c.card, "rgba(255, 255, 255, 0.043)");
        assert_eq!(c.fg, "rgb(232, 232, 234)");
        assert_eq!(c.dim, "rgb(138, 138, 147)");
        assert_eq!(c.line, "rgb(67, 69, 79)");
        assert_eq!(c.accent, "rgb(143, 196, 166)");
        assert_eq!(c.line_soft, "rgb(48, 50, 57)");
        assert_eq!(c.today, "rgb(217, 192, 116)");
    }

    /// A themed build really moves: the three gate themes must paint three grounds, and `paper`
    /// must be the light one (`--bg:#f4efe4`).
    #[test]
    fn themes_move_the_ground() {
        let (b, p, t) = (Colors::basic(), Colors::of("paper"), Colors::of("thanksgiving"));
        assert_ne!(b.bg, p.bg);
        assert_ne!(p.bg, t.bg);
        assert_ne!(b.fg, p.fg);
        assert_eq!(p.bg, "rgb(244, 239, 228)");
        // card never moves: no theme declares it.
        assert_eq!(p.card, b.card);
        assert_eq!(t.card, b.card);
    }

    /// An unknown slug is `basic` — `applyTheme` leaves the base cascade alone for a name the
    /// registry does not know.
    #[test]
    fn unknown_theme_is_basic() {
        assert_eq!(Colors::of("no-such-theme"), Colors::basic());
    }
}
