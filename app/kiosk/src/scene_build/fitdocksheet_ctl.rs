//! F23-3 — the DOCK CONTROLS that open the fit dock sheet: `#fitdocktabs` (the two tab buttons in
//! the `#clock` strip) and the two `.fitdock-inline-toggle` buttons.
//!
//! 1.5.26: markup `app/index.html:33-43`; CSS `css/dashboard/responsive.css:198-236`; visibility
//! `js/dashboard-fit.js:115-126` (`dashboardFitControls`) — the forecast toggle only in
//! `fit-dock-weather` WITHOUT `fit-dock-sidebar`/`fit-stack` (`:206`), the compact one only in
//! `fit-dock-sidebar` without `fit-stack` (`:210`), the tab pill and its two buttons only in
//! `fit-stack` (`:227,236`). A control that is not shown paints NO box, which is why an invisible
//! button cannot be tapped: `kiosk::actions` resolves owner keys, and a hidden one has none.
use crate::layout::sidebar_geom::Classes;
use crate::render::Replay;
use crate::visual::styles::StyleTable;

use super::fitdocksheet::{
    box_style, edge_style, text_style, Tokens, SANS, TAB_FS, TAB_GAP, TAB_H, TAB_PAD_X, TAB_PILL_PAD,
    TAB_WEIGHT, TOGGLE_DETAIL_WEIGHT, TOGGLE_FS, TOGGLE_H, TOGGLE_PAD_X, TOGGLE_WEIGHT,
};
use super::sidebar::SideGeom;
use super::{keys, Builder, Rect};

/// `.fitdock-inline-toggle` labels (`index.html:39,43`).
pub const TOGGLE_LABEL: &str = "Weather";
pub const TOGGLE_FC_DETAIL: &str = "Forecast ▾";
pub const TOGGLE_WX_DETAIL: &str = "Open forecast";
pub const TAB_AGENDA: &str = "Agenda";
pub const TAB_WEATHER: &str = "Weather";
// ---- the dock controls -------------------------------------------------------------------------

/// Everything the dock controls need from the sidebar pass that placed the column.
pub struct Controls<'a> {
    /// `#app`'s applied dock/stack classes (`Classes::from_state` of the resolved `FitState`).
    pub classes: Classes,
    /// `#clock`'s border box (`g.got.clock.r`).
    pub clock: Rect,
    pub clock_ch: f64,
    pub clock_pad_t: f64,
    pub clock_pad_b: f64,
    /// `#clock`'s horizontal tier padding (`sidebar::clock_pad_x`).
    pub clock_pad_x: f64,
    /// The sidebar column's x and width, and `#agenda`'s bottom edge.
    pub col_x: f64,
    pub sw: f64,
    pub agenda_bottom: f64,
    /// `#weather`'s top edge (the forecast toggle sits on its 1 px border).
    pub weather_top: f64,
    pub vw: f64,
    /// The three enclosing sections' own keys (`#clock`, `#agenda`, `#weather`) — the buttons'
    /// owner paths, so a tap resolves them exactly like the capture's.
    pub clock_key: &'a str,
    pub ag_key: &'a str,
    pub w_key: &'a str,
}

/// The six controls' boxes. A zero width means "not painted in this state" — the app sets
/// `hidden` (`dashboardFitSetButtonState`, `dashboard-fit.js:110-114`) and CSS never displays it,
/// so nothing is painted and nothing can be tapped.
#[derive(Clone, Copy, Debug, Default)]
pub struct ControlBoxes {
    pub forecast: Rect,
    pub compact: Rect,
    pub pill: Rect,
    pub agenda_tab: Rect,
    pub weather_tab: Rect,
}

/// `dashboardFitControls` (`:115-126`) as CSS renders it: the forecast toggle only in
/// `fit-dock-weather` WITHOUT `fit-dock-sidebar`/`fit-stack` (`responsive.css:206`), the compact one
/// only in `fit-dock-sidebar` without `fit-stack` (`:210`), the tab pill and its two buttons only in
/// `fit-stack` (`:227,236`).
pub fn control_boxes(c: &Controls, measure: &mut dyn FnMut(&str, u32, f64) -> f64) -> ControlBoxes {
    let mut out = ControlBoxes::default();
    let cl = c.classes;
    if cl.dock_weather && !cl.dock_sidebar && !cl.stack {
        out.forecast = [c.col_x, c.weather_top, c.sw, TOGGLE_H];
    }
    if cl.dock_sidebar && !cl.stack {
        // Inside `#agenda`, after `#agendalist` (`flex:1`): the column's bottom edge.
        out.compact = [c.col_x, c.agenda_bottom - TOGGLE_H, c.sw, TOGGLE_H];
    }
    if !cl.stack {
        return out;
    }
    let bw: Vec<f64> = [TAB_AGENDA, TAB_WEATHER].iter().map(|t| measure(t, TAB_WEIGHT, TAB_FS) + 2.0 * TAB_PAD_X + 2.0).collect();
    let pill_w = 2.0 + 2.0 * TAB_PILL_PAD + bw[0] + TAB_GAP + bw[1];
    let pill_h = 2.0 + 2.0 * TAB_PILL_PAD + TAB_H;
    let x = c.vw - c.clock_pad_x - pill_w;
    let content = (c.clock_ch - c.clock_pad_t - c.clock_pad_b).max(pill_h);
    let y = c.clock[1] + c.clock_pad_t + (content - pill_h) / 2.0;
    out.pill = [x, y, pill_w, pill_h];
    let (bx, by) = (x + 1.0 + TAB_PILL_PAD, y + 1.0 + TAB_PILL_PAD);
    out.agenda_tab = [bx, by, bw[0], TAB_H];
    out.weather_tab = [bx + bw[0] + TAB_GAP, by, bw[1], TAB_H];
    out
}

/// `.fitdock-inline-toggle`'s two runs: the label at the padding edge, the detail right-aligned
/// (`justify-content:space-between`, `padding:0 14px`).
fn toggle_runs(b: &mut Builder, cb: &ControlBoxes, tk: &Tokens, key: &str, detail: &str, rp: &mut Replay) {
    let r = if detail == TOGGLE_FC_DETAIL { cb.forecast } else { cb.compact };
    let ls = text_style(&tk.fg, TOGGLE_FS, TOGGLE_WEIGHT, "1", "start");
    let ds = text_style(&tk.dim, TOGGLE_FS, TOGGLE_DETAIL_WEIGHT, "1", "start");
    let lm = rp.measure_cached(TOGGLE_LABEL, SANS, TOGGLE_WEIGHT, TOGGLE_FS as f32, 0.0);
    let dm = rp.measure_cached(detail, SANS, TOGGLE_DETAIL_WEIGHT, TOGGLE_FS as f32, 0.0);
    let (lh, dh) = ((lm.ascent + lm.descent) as f64, (dm.ascent + dm.descent) as f64);
    let y = r[1] + (r[3] - lh) / 2.0;
    let dy = r[1] + (r[3] - dh) / 2.0;
    let label_key = format!("{}>{}", key, keys::seg("span", &[], None, 0));
    let detail_key = format!("{}>{}", key, keys::seg("span", &["fitdock-tab-detail"], None, 1));
    b.push_text([r[0] + TOGGLE_PAD_X, y, lm.width as f64, lh], TOGGLE_LABEL, &ls, rp, &format!("{label_key}~t0"));
    b.push_text([r[0] + r[2] - TOGGLE_PAD_X - dm.width as f64, dy, dm.width as f64, dh], detail, &ds, rp, &format!("{detail_key}~t0"));
}

/// Which of the three control families a paint call owns — 1.5.26 nests each in a different box
/// (`index.html:33-43`), so each is painted by the SECTION run that paints its parent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// `#fitdocktabs` — inside `#clock`.
    Tabs,
    /// `#fitdock-weather-toggle` — `#weather`'s first child.
    Forecast,
    /// `#fitdock-weather-compact` — `#agenda`'s last child.
    Compact,
}

/// Paint the visible dock controls of every family into the running pass (the one-call form: what
/// `build_sidebar_geom` does in one go for the capture gates). Returns how many were painted
/// (0 = the sheet has no way in from this state, which is only true for the class-free states).
pub fn paint_controls(b: &mut Builder, cb: &ControlBoxes, tk: &Tokens, keys: (&str, &str, &str), rp: &mut Replay) -> usize {
    Family::ALL.iter().map(|f| paint_one(b, cb, tk, keys, *f, rp)).sum()
}

impl Family {
    /// The three families, in `dashboardFitControls`' order (`dashboard-fit.js:115-126`).
    pub const ALL: [Family; 3] = [Family::Forecast, Family::Compact, Family::Tabs];
    /// Does this family show itself in `cb` (`dashboardFitSetButtonState`'s `visible`)?
    pub fn shown(self, cb: &ControlBoxes) -> bool {
        match self {
            Family::Tabs => cb.pill[2] > 0.0,
            Family::Forecast => cb.forecast[2] > 0.0,
            Family::Compact => cb.compact[2] > 0.0,
        }
    }
}

/// Paint ONE family's boxes + runs, if its state shows it. 1 = painted, 0 = hidden (nothing is
/// painted, so nothing can be tapped: `kiosk::actions` resolves owner keys).
pub fn paint_one(b: &mut Builder, cb: &ControlBoxes, tk: &Tokens, keys: (&str, &str, &str), f: Family, rp: &mut Replay) -> usize {
    if !f.shown(cb) {
        return 0;
    }
    let (clock_key, ag_key, w_key) = keys;
    match f {
        // `.fitdock-inline-toggle{border-top:1px solid var(--line-soft);background:var(--panel)}`.
        Family::Forecast => {
            let key = format!("{}>{}", w_key, keys::seg("button", &["fitdock-inline-toggle"], Some("fitdock-weather-toggle"), 0));
            b.push_box(cb.forecast, &edge_style(&tk.panel, [1.0, 0.0, 0.0, 0.0], &tk.line_soft), &key);
            toggle_runs(b, cb, tk, &key, TOGGLE_FC_DETAIL, rp);
        }
        Family::Compact => {
            let key = format!("{}>{}", ag_key, keys::seg("button", &["fitdock-inline-toggle"], Some("fitdock-weather-compact"), 0));
            b.push_box(cb.compact, &edge_style(&tk.panel, [1.0, 0.0, 0.0, 0.0], &tk.line_soft), &key);
            toggle_runs(b, cb, tk, &key, TOGGLE_WX_DETAIL, rp);
        }
        Family::Tabs => {
            let pill_key = format!("{}>{}", clock_key, keys::seg("nav", &[], Some("fitdocktabs"), 0));
            b.push_box(cb.pill, &box_style(&tk.bg, 1.0, &tk.line_soft, 999.0, "", &tk.fg), &pill_key);
            for (r, label, id, idx) in [(cb.agenda_tab, TAB_AGENDA, "fitdock-agenda-tab", 0usize), (cb.weather_tab, TAB_WEATHER, "fitdock-weather-tab", 1)] {
                let key = format!("{}>{}", pill_key, keys::seg("button", &[], Some(id), idx));
                b.push_box(r, &box_style(&tk.card, 1.0, &tk.line, 999.0, "", &tk.fg), &key);
                let s = text_style(&tk.fg, TAB_FS, TAB_WEIGHT, "1", "center");
                let m = rp.measure_cached(label, SANS, TAB_WEIGHT, TAB_FS as f32, 0.0);
                let (w, h) = (m.width as f64, (m.ascent + m.descent) as f64);
                b.push_text([r[0] + (r[2] - w) / 2.0, r[1] + (r[3] - h) / 2.0, w.max(1.0), h.max(1.0)], label, &s, rp, &format!("{key}~t0"));
            }
        }
    }
    1
}

/// F23-3: paint the controls for the column the sidebar pass placed. `clock_pad_x` is the tier's
/// `#clock` horizontal padding (the tabs pill is right-aligned to it, `#fitdocktabs{margin-left:auto}`
/// inside `#app.fit-stack #clock{display:flex}`).
///
/// This one-call form paints all three; the SECTION runs use the three split forms below, because
/// where a control paints is part of the tap order: 1.5.26 nests each one in its own box, so it
/// paints AFTER that box and BEFORE its siblings, and `regions::hit` takes the TOPMOST item. Painting
/// all six on the `side` run put them UNDER `#weather`'s own background (painted by the later
/// `weather` run), so a press on the forecast toggle hit `section#weather` and opened nothing.
pub fn paint(g: &SideGeom, b: &mut Builder, table: &StyleTable, replay: &mut Replay, clock_pad_x: f64) -> usize {
    let tk = Tokens::of(table);
    let c = controls(g, clock_pad_x);
    let mut m = |t: &str, w: u32, px: f64| -> f64 { replay.measure_cached(t, SANS, w, px as f32, 0.0).width as f64 };
    let boxes = control_boxes(&c, &mut m);
    paint_controls(b, &boxes, &tk, (&g.ab.clock_key, &g.ab.ag_key, &g.ab.w_key), replay)
}

/// The boxes' inputs: `#clock`'s box/padding, the column, and the three owning sections' keys.
fn controls(g: &SideGeom, clock_pad_x: f64) -> Controls<'_> {
    // The compact toggle sits at `#agenda`'s bottom edge; with `#weather` hidden (the
    // `fit-dock-sidebar` state) `#agenda` is the whole column, so the edge is the viewport's.
    let agenda_bottom = if g.got.weather.r.h > 0.0 { g.got.agenda.r.y + g.got.agenda.r.h } else { g.ab.vh };
    Controls {
        classes: Classes::from_state(&g.fit),
        clock: [g.got.clock.r.x, g.got.clock.r.y, g.got.clock.r.w, g.got.clock.r.h],
        clock_ch: g.got.clock.ch,
        clock_pad_t: g.ab.sz.clock_t,
        clock_pad_b: g.ab.sz.clock_b,
        clock_pad_x,
        col_x: g.ab.col_x,
        sw: g.ab.sw,
        agenda_bottom,
        weather_top: g.got.weather.r.y + 1.0,
        vw: g.ab.vw,
        clock_key: &g.ab.clock_key,
        ag_key: &g.ab.ag_key,
        w_key: &g.ab.w_key,
    }
}

/// The `#fitdocktabs` pill + its two buttons — `#clock`'s child (`index.html:33-36`), so the CLOCK
/// run paints it, after the strip's own boxes and runs.
pub fn paint_tabs(g: &SideGeom, b: &mut Builder, table: &StyleTable, replay: &mut Replay, clock_pad_x: f64) -> usize {
    paint_family(g, b, table, replay, clock_pad_x, Family::Tabs)
}

/// `#fitdock-weather-toggle` — `#weather`'s FIRST child (`index.html:43`), so the WEATHER run paints
/// it, after the section box and before `#wxnow`.
pub fn paint_forecast_toggle(g: &SideGeom, b: &mut Builder, table: &StyleTable, replay: &mut Replay, clock_pad_x: f64) -> usize {
    paint_family(g, b, table, replay, clock_pad_x, Family::Forecast)
}

/// `#fitdock-weather-compact` — `#agenda`'s LAST child (`index.html:39`), so the AGENDA run paints
/// it, after `#agendalist`'s rows.
pub fn paint_compact_toggle(g: &SideGeom, b: &mut Builder, table: &StyleTable, replay: &mut Replay, clock_pad_x: f64) -> usize {
    paint_family(g, b, table, replay, clock_pad_x, Family::Compact)
}

/// One family, from the pass's geometry: the boxes are computed by `control_boxes` (the one
/// definition of where a control goes and when it shows), then its own painter runs.
pub fn paint_family(g: &SideGeom, b: &mut Builder, table: &StyleTable, replay: &mut Replay, clock_pad_x: f64, f: Family) -> usize {
    let tk = Tokens::of(table);
    let c = controls(g, clock_pad_x);
    let mut m = |t: &str, w: u32, px: f64| -> f64 { replay.measure_cached(t, SANS, w, px as f32, 0.0).width as f64 };
    let boxes = control_boxes(&c, &mut m);
    paint_one(b, &boxes, &tk, (&g.ab.clock_key, &g.ab.ag_key, &g.ab.w_key), f, replay)
}
