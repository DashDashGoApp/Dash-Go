//! F25-5 — the ACTIVE THEME's colour ink for the surfaces that paint outside the `StyleTable`.
//!
//! Three surfaces in this chunk have no style-table owner to read from: the dashboard Lists dock
//! paints inline (its style fixtures were captured with the dock hidden, `lists-dock.css:21`), the
//! on-screen keyboard paints from `layout::osk_geom` boxes plus its own cascade, and the shared
//! text-field painter is handed nothing but a `TextField`. 1.5.26 needs no such plumbing — every
//! rule reads `var(--x)` from the one `:root{}` node `applyTheme` writes
//! (`config-runtime.js:25-29`). [`Ink`] is the native equivalent: the palette resolved ONCE per
//! theme, serialised the way WebKit computes it (`Rgba::css`).
//!
//! **RAW, not normalised.** `Ink::of` builds the palette from the generated theme table
//! (`Palette::from_theme`) — the specified `#hex`/`rgba()` values — not from `StyleTable::vars`,
//! which carries them after `themepaint::normalize`. Rule 1 of the theming note: a declared alpha
//! with sub-byte precision must not move before a `color-mix()` sees it.
//!
//! **`--card` is not a theme variable.** It is declared once, in the `basic` `:root`
//! (`dashboard/base.css:30`) and no theme overrides it, so [`CARD`] is a constant for every theme
//! — exactly what the cascade gives 1.5.26. `--danger` is never declared at all (D-D).
//!
//! The light-theme block (`control/theme-weather.css:77-85`) remixes five `--ctrl-*` tokens for
//! `paper`/`softmorning`/`daylight`; [`Ink::of`] applies it, so the OSK panel gets the 84 % fill
//! rather than `--panel` under those three themes.
use std::collections::BTreeMap;

use super::palette::Palette;
use super::styles::StyleTable;
use super::varcolor::{ctrl_tokens, mix, CtrlTokens, Rgba};

/// `--card` (`dashboard/base.css:30`) — declared once, never themed (rule 2 of the theming note).
pub const CARD: &str = "rgba(255, 255, 255, 0.045)";
/// The same value as a colour, for a caller that mixes or compares instead of painting a string.
pub const CARD_RGBA: Rgba = Rgba::legacy(1.0, 1.0, 1.0, 0.045);
/// `.oskkey{background:rgba(255,255,255,.08)}` (`dashboard/control-overlay.css:80`) — a literal by
/// spec: no theme variable feeds the key cap.
pub const KEY_BG: &str = "rgba(255, 255, 255, 0.08)";
/// `#osk .oskrow.osk-actions .oskkey.wide` etc. keep their literal press wash (`:81`).
pub const PANEL_SHADOW: &str = "rgba(0, 0, 0, 0.24) 0px -10px 22px 0px";

/// `paper`, `softmorning`, `daylight` — the three readability themes with their own Control block
/// (`control/theme-weather.css:77-85`, `:101-111` for the subtitle).
pub fn light_theme(theme: &str) -> bool {
    matches!(theme, "paper" | "softmorning" | "daylight")
}

/// The theme's colour ink: one palette + its `--ctrl-*` derivation, serialised for the painter.
#[derive(Clone, Debug)]
pub struct Ink {
    pub theme: String,
    pal: Palette,
    ctrl: CtrlTokens,
}

impl Ink {
    /// The ink for a theme slug (raw values; an unknown slug is `basic`, the 1.5.26 fallback).
    pub fn of(theme: &str) -> Ink {
        let pal = Palette::from_theme(theme);
        let mut ctrl = ctrl_tokens(&pal);
        if light_theme(theme) {
            // `html[data-theme=paper|softmorning|daylight]` (`theme-weather.css:77-85`).
            ctrl.fill = mix(pal.panel(), 84.0, pal.bg());
            ctrl.fill_quiet = mix(pal.panel(), 72.0, pal.bg());
            ctrl.accent_bg = mix(pal.accent(), 14.0, pal.panel());
            ctrl.accent_bg_strong = mix(pal.accent(), 23.0, pal.panel());
            ctrl.accent_border = mix(pal.accent(), 72.0, pal.line());
        }
        Ink { theme: theme.to_string(), pal, ctrl }
    }

    /// The bare `basic` palette (`base.css:27-43`).
    pub fn basic() -> Ink { Ink::of("basic") }

    /// The ink of the table a build was handed (`StyleTable::theme` is the RESOLVED slug).
    pub fn from_table(table: &StyleTable) -> Ink { Ink::of(&table.theme) }

    pub fn is_basic(&self) -> bool { self.theme == "basic" }
    pub fn palette(&self) -> &Palette { &self.pal }
    pub fn ctrl(&self) -> &CtrlTokens { &self.ctrl }

    /// The 15 variables as `Rgba::css()` strings — the raw form a table-external paint hands a
    /// consumer that reads `StyleTable::vars` (`scene_build::popup_event::Tokens::of`).
    pub fn raw_vars(&self) -> BTreeMap<String, String> {
        self.pal.all().into_iter().map(|(k, c)| (k.to_string(), c.css())).collect()
    }

    /// The same table with its `vars` replaced by [`Ink::raw_vars`]. Only the resolved palette
    /// changes: the table's geometry, signatures and profile are untouched.
    pub fn raw_table(&self, table: &StyleTable) -> StyleTable {
        let mut out = table.clone();
        out.vars = self.raw_vars();
        out
    }

    /// The Lists dock's tokens (`dashboard/lists-dock.css`).
    pub fn dock(&self) -> DockInk { DockInk::of(&self.pal) }

    /// The keyboard's tokens (`control/theme-weather.css:52-55`, `messages-osk.css:35-49,169`,
    /// `consistency.css:9-19`).
    pub fn osk(&self) -> OskInk { OskInk::of(&self.pal, &self.ctrl) }

    /// The shared text field (`control/consistency.css:48-60,68-77`).
    pub fn field(&self) -> FieldInk { FieldInk::of(&self.pal) }
}

fn s(c: Rgba) -> String { c.css() }

/// The dock's colour vocabulary, per rule (`lists-dock.css`).
#[derive(Clone, Debug, PartialEq)]
pub struct DockInk {
    /// `#listsdock{background:var(--bg)}` / `.listsdock-head{background:var(--bg)}` (`:28,41`).
    pub bg: String,
    /// `#listsdock{color:var(--fg)}`, the title and every body label (`:29,72,102,133`).
    pub fg: String,
    /// `.listsdock-count{color:var(--dim)}` (`:45`).
    pub dim: String,
    /// `#listsdock{border-top:1px solid var(--line)}` (`:30`), tab/toolbar/empty borders.
    pub line: String,
    /// The ticker pill and the task rows: `border:1px solid var(--line-soft)` (`:52,112,121`).
    pub line_soft: String,
    /// `.listsdock-ticker` / `.listsdock-tab` / `.listsdock-task` `background:var(--panel)`.
    pub panel: String,
    /// `.listsdock-action` / `.listsdock-tab.on` `background:var(--card)` (`:71,102`).
    pub card: String,
    /// `.listsdock-action.primary`, `.listsdock-check`, `.listsdock-task-person` (`:77,123,140`).
    pub accent: String,
}

impl DockInk {
    fn of(p: &Palette) -> DockInk {
        DockInk {
            bg: s(p.bg()), fg: s(p.fg()), dim: s(p.dim()),
            line: s(p.line()), line_soft: s(p.line_soft()), panel: s(p.panel()),
            card: CARD.to_string(), accent: s(p.accent()),
        }
    }
    /// The `basic` ink — what the committed dock captures were painted with.
    pub fn basic() -> DockInk { DockInk::of(&Palette::basic()) }
}

/// The keyboard's colour vocabulary.
#[derive(Clone, Debug, PartialEq)]
pub struct OskInk {
    /// `#osk{background:var(--ctrl-fill)}` (`theme-weather.css:52-55` over `messages-osk.css`).
    pub fill: String,
    /// `#osk{border-color:var(--ctrl-line)}` (the panel's single painted top edge).
    pub line: String,
    /// `.oskkey{border:1px solid var(--line)}` re-declared `var(--ctrl-line)` (`messages-osk.css:46`).
    pub key_line: String,
    /// `#osk .oskkey{color:var(--fg)}` (`control-overlay.css:80`).
    pub fg: String,
    /// `#osk .oskhint{color:var(--dim)}` (`theme-weather.css:56`).
    pub dim: String,
    /// `.osksubmit{border-color:var(--accent)}` (`messages-osk.css:169`).
    pub accent: String,
    /// `.osksubmit` / `.oskkey.on` `background:var(--ctrl-accent-bg)`.
    pub accent_bg: String,
    /// `.oskkey.on{border-color:var(--ctrl-accent-border)}` (`consistency.css:14-19`).
    pub accent_border: String,
    /// The literal key cap (`control-overlay.css:80`).
    pub key_bg: String,
}

impl OskInk {
    fn of(p: &Palette, c: &CtrlTokens) -> OskInk {
        OskInk {
            fill: s(c.fill), line: s(c.line), key_line: s(c.line), fg: s(p.fg()),
            dim: s(p.dim()), accent: s(p.accent()), accent_bg: s(c.accent_bg),
            accent_border: s(c.accent_border), key_bg: KEY_BG.to_string(),
        }
    }
    /// The `basic` ink — what the committed `osk` captures were painted with.
    pub fn basic() -> OskInk { OskInk::of(&Palette::basic(), &ctrl_tokens(&Palette::basic())) }
}

/// The shared text field's colour vocabulary (`consistency.css:48-60,68-77`).
#[derive(Clone, Debug, PartialEq)]
pub struct FieldInk {
    /// `input.oskfield{border:1px solid var(--line)}`.
    pub line: String,
    /// The focus border: `.oskfocus{border-color:var(--accent)}`.
    pub accent: String,
    /// `color:var(--fg)`.
    pub fg: String,
    /// `::placeholder{color:var(--dimmer)}`.
    pub dimmer: String,
    /// `background:var(--panel)`.
    pub panel: String,
}

impl FieldInk {
    fn of(p: &Palette) -> FieldInk {
        FieldInk { line: s(p.line()), accent: s(p.accent()), fg: s(p.fg()), dimmer: s(p.dimmer()), panel: s(p.panel()) }
    }
    /// The `basic` ink — what the committed `control*` field captures were painted with.
    pub fn basic() -> FieldInk { FieldInk::of(&Palette::basic()) }
}
