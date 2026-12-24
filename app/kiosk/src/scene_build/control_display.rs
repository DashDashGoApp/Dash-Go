//! F22c/F22d/F22e — the Dashboard Control console's DISPLAY page (`#ctrlpage-display`), section by
//! section.
//!
//! Six `details.ctrlsec[data-lazy]` cards in the order `app/index.html:98-103` declares them:
//! Theme, Visual style, Dashboard display, Weather & alerts, Event maps & cache, Screen controls &
//! sleep schedule. The page is `data-accordion` + `data-lazy`, so 1.5.26 opens ONE card at a time
//! and each card's body is rendered on its first `toggle` only (`control-lazy-loader.js`), which is
//! why a card that has never been opened paints NO body rows at all (its host div is empty).
//!
//! The frame (border 1, padding 12, 76 px summary, `[open]` 1 px border-bottom + 8 px gap) is
//! `control_overview::section`, the shared card every Control page uses. The six bodies live in
//! `control_disp_theme` / `control_disp_visual` / `control_disp_type` (sections 1-3, F22d) and
//! `control_disp_weather` / `control_disp_maps` / `control_disp_screen` (sections 4-6, F22e); every
//! one of them takes the CARD KEY and appends its own `div.ctrlsecbody`.
use crate::render::scene::Item;
use super::Builder;

/// The three cards' live models: `/api/themes` (`renderCtrlTheme`, `control-theme.js:1-6`) and the
/// loaded `config/settings.json` the other cards read (`control-visual-style.js:13,35`,
/// `control-display-weather.js:14-19`).
pub struct DisplayModel<'a> {
    /// `themes` from `GET /api/themes` — the card list `renderCtrlThemeData` filters (`:18`).
    pub themes: &'a [String],
    /// `current` — the active theme slug.
    pub current: &'a str,
    /// `base` — the between-holidays base theme slug (`t.base||"basic"`).
    pub base: &'a str,
    /// `seasonal` — the seasonal-rotation flag the second action's label renders (`:102`).
    pub seasonal: bool,
    pub settings: &'a crate::data::model::Settings,
    /// FX63-1: `DisplayState::owed` — the cards whose body is still owed to a read in flight.
    pub owed: u8,
    /// FX66-3: `CTRL_DASHBOARD_TYPOGRAPHY_TARGET`'s index into `control_disp_type::TARGETS` — the
    /// target the Dashboard-display card's picker highlights and its size/weight/font rows edit.
    pub target: usize,
    /// The swatch picked but not applied yet.
    pub chosen: &'a str,
}

impl DisplayModel<'_> {
    /// FX63-1: card `i`'s body is still owed to a request in flight (the pre-answer window).
    pub fn is_owed(&self, i: usize) -> bool {
        self.owed & (1 << i) != 0
    }
}

/// Unused import guard for the builder type the page bodies will use.
#[allow(dead_code)]
fn _unused(_b: &Builder, _i: &Item) {}
