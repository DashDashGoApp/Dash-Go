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

use super::control::{ControlSpec, Painter};
use super::control_overview::{body_rail, section};
use super::keys::seg;
use super::Builder;
use super::Rect;

/// One Display card: its summary label (`app/index.html:99-103`).
pub(crate) struct Sec {
    pub title: &'static str,
}

/// The six cards, in document order (the `details.ctrlsec[i]` owner index).
pub(crate) const SECTIONS: [Sec; 6] = [
    Sec { title: "Theme" },
    Sec { title: "Visual style" },
    Sec { title: "Dashboard display" },
    Sec { title: "Weather & alerts" },
    Sec { title: "Event maps & cache" },
    Sec { title: "Screen controls & sleep schedule" },
];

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
}

impl DisplayModel<'_> {
    /// FX63-1: card `i`'s body is still owed to a request in flight (the pre-answer window).
    pub fn is_owed(&self, i: usize) -> bool {
        self.owed & (1 << i) != 0
    }
}

/// The Display page. `cursor` is the ABSOLUTE content y (`page[1] + 12 - scroll`).
pub(crate) fn display(p: &mut Painter, spec: &ControlSpec, page: Rect, cursor: &mut f64, root: &str) -> f64 {
    let root = super::control_overview::page_root(root, "display");
    let (bx, bw) = body_rail(page);
    let mut y = *cursor;
    for (i, sec) in SECTIONS.iter().enumerate() {
        let key = format!("{root}>{}", seg("details", &["ctrlsec"], None, i));
        let open = spec.display_open == Some(i);
        let tag = format!("display:{i}");
        y = section(p, sec.title, &key, &tag, page, y, open, spec.profile, |p, top| {
            body(p, spec, i, &key, bx, bw, top)
        }) + 12.0;
    }
    *cursor = y;
    y
}

/// One card's body content height (its rail box is `[bx, top, bw, …]`).
///
/// `data-lazy`: a card's body exists only after its first `toggle` (`control-lazy-loader.js`), so a
/// card that is NOT the open one paints an EMPTY host and no height — the capture `controldisplay`
/// (six collapsed cards, nothing loaded) is that state. Sections 1-3 additionally need the lazy
/// `DisplayModel`, whose read lands on the same first toggle.
fn body(p: &mut Painter, spec: &ControlSpec, idx: usize, key: &str, bx: f64, bw: f64, top: f64) -> f64 {
    if spec.display_open != Some(idx) {
        return 0.0;
    }
    // FX63-1: between the press that opens a card and the answer to its read, 1.5.26 has
    // something in the body already — a `ctrlSetLoading` state card, the whole card (Visual style /
    // Dashboard display / Screen controls never await) or, for Theme, nothing at all. The mask says
    // which; `control_disp_pending` paints the ones that differ from the card's real body.
    if spec.display.is_some_and(|m| m.is_owed(idx))
        && let Some(h) = super::control_disp_pending::body(p, spec, idx, key, bx, bw, top) {
            return h;
        }
    match idx {
        0 => match spec.display {
            Some(m) => super::control_disp_theme::body(p, key, bx, bw, top, m.themes, m.current, m.base, m.seasonal),
            None => 0.0,
        },
        1 => {
            let Some(m) = spec.display else { return 0.0 };
            let icons = m.settings.weather_icon_style();
            let decor = match m.settings.raw.get("seasonalDecor").and_then(|v| v.as_str()) {
                Some("subtle") => "subtle",
                Some("standard") => "standard",
                _ => "off",
            };
            super::control_disp_visual::body(p, key, bx, bw, top, icons, decor)
        }
        2 => match spec.display {
            Some(m) => super::control_disp_type::body(p, key, bx, bw, top, m.settings, m.target),
            None => 0.0,
        },
        3 => super::control_disp_weather::body(p, spec, &body_host(key, "ctrlweatheralerts"), bx, bw, top),
        4 => super::control_disp_maps::body(p, spec, &body_host(key, "ctrlmapcache"), bx, bw, top),
        5 => super::control_disp_screen::body(p, spec, &body_host(key, "ctrlscreensettings"), bx, bw, top),
        _ => 0.0,
    }
}

/// Sections 4-6's host: the card key's `div.ctrlsecbody` plus that card's own `div#id` root.
pub(crate) fn body_host(key: &str, id: &str) -> String {
    format!("{key}>div.ctrlsecbody[0]>{}", seg("div", &[], Some(id), 0))
}

/// Unused import guard for the builder type the page bodies will use.
#[allow(dead_code)]
fn _unused(_b: &Builder, _i: &Item) {}
