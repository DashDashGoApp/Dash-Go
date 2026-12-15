//! `sidebar_geom` — T3(C7c) SIDEBAR column geometry: `#sidebar`, `#clock` (box height only —
//! digit glyph rendering is T5), `#agenda`/`#agendalist`, and `#weather` with `#wxnow`/`#wx14`
//! (content boxes in `sidebar_wx`), computed from the C7b content model (`render_weather`) and
//! the C6b2 sizing seams, then fed to the C7a dock decision (`fit_dock`) to reproduce the
//! classes WebKit applied. Gates: `tests/layout_sidebar_boxes.rs` + `tests/layout_sidebar_dock_e2e.rs`
//! against `fixtures/layout/webkit_sidebar_geom_*.json` (harness `tools/capture/wk_sidebar_geom.py`,
//! WebKitGTK 2.52.6, the dev device locale, four viewports x profile x typography).
//!
//! Box rules proven by those captures:
//! * `#sidebar` = `--sidebarwidth` (C6b2 `sidebar_width`) x full viewport height (grid rows 1+2).
//! * flex split `#agenda` 55% / `#weather` 45%: LayoutUnit percent basis `lu(0.55*H)`; the LU
//!   remainder lands on `#weather` (grow) — every captured H (1080/600/540/480) splits exactly.
//! * `#clock` = tier padding + `.cdate` normal box + 4px margin + digits box (`floor(fs)`,
//!   `line-height:1`, `fs = f32(min(82px, (sidebarW - 40px)/4.3))` — the 40px is hardcoded in
//!   the min(), NOT the padding; quirk Q2) + padding + 1px border. `#app.fit-stack #clock` is
//!   the top strip: padding + max(digits normal box at the RAW 82px, dock-tabs 50px) + padding.
//! * `#agendalist` = agenda flex remainder minus the clock (+46px compact toggle when
//!   `fit-dock-sidebar`); `#weather` = 1px border-top + optional 46px inline toggle + `#wxnow`
//!   + `#wx14`; `#wx14` = grow remainder (0 when the content overflows, free space otherwise).
//! * dock/stack display effects (responsive.css:205-236): `fit-dock-weather` (only) hides
//!   `#wx14` and shows the 46px inline toggle; `fit-dock-sidebar` (not stack) hides `#weather`;
//!   `fit-stack` makes `#sidebar`/`#agenda` `display:contents` (WebKit: 0/0) and hides
//!   `#agendalist`/`#weather`/the compact toggle.
//!
//! Quirks found in 1.5.26 (see also fixtures/quirks note in the gate):
//! Q1: `applyDashboardTypographySettings` writes the weather TEXT sizes/weights and the clock
//!     date/time/suffix sizes as INLINE root vars at boot, so the responsive tier tables for
//!     `--dash-weather-big-size`/meta/sub/day/description/temp and the compact/dense/min
//!     `--dash-clock-time-size` rows are dead — every tier renders the size-0 defaults.
//! Q2: the `#ctime` width clamp hardcodes 40px of clock padding; the dense/min tiers actually
//!     pad 26/24px, so the digits clamp ~1px larger than the real content width implies.
//! Q3: the `#wxnow` padding is fixed 13/20/11 (responsive.css:170 duplicates it identically —
//!     a dead duplicate, not a different value).
//! Q4: `#ctime{contain:layout}` (dashboard.css) synthesizes the flex baseline at the clock digits'
//!     box BOTTOM under `#app.fit-stack` (`#fitclockinfo{align-items:baseline}`): the strip height
//!     is `82px + round(desc@28px of the clock face)`, NOT the font-baseline hang the CSS would
//!     suggest — proven on the mono (91) and DejaVu (89) content heights at 800x480.

use super::calendar::agenda_geom::sidebar_width;
use super::calendar::cal_wx_geom::FaceAt;
use super::fit_dock::{DockMeasure, EPSILON, FitState, fit_state, tier_of};
use crate::data::typography::{ClockType, WxType};

/// LayoutUnit (1/64 px) truncation, toward zero (`LayoutUnit.h` at webkitgtk-2.52.6).
pub fn lu(v: f64) -> f64 {
    (v * 64.0).trunc() / 64.0
}
/// `Math.round` (half toward +inf).
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}
/// A `line-height:normal` box of a measured face (`round(asc)+round(desc)+round(gap)`).
pub fn normal_box(f: &FaceAt) -> f64 {
    (f.ascent.round() + f.descent.round() + f.line_gap.round()) as f64
}
/// `clamp(min, <LayoutUnit-truncated vw term>, max)` for responsive token values.
pub fn clamp_vw(vw: f64, num: f64, min: f64, max: f64) -> f64 {
    let v = lu(vw * num / 100.0);
    v.max(min).min(max)
}

/// Per-tier sidebar tokens (responsive.css `[data-fit]` blocks; asserted against the fixtures'
/// `tokens` dump in the gate). Weather TEXT sizes/weights and clock sizes are the inline
/// typography defaults (Q1), not tier values.
#[derive(Clone, Debug)]
pub struct SbSizes {
    pub fit: String,
    pub sw: f64,
    pub ico: f64,
    pub row_icon: f64,
    pub row_pad_v: f64,
    pub row_pad_x: f64,
    pub day_col: f64,
    pub icon_col: f64,
    pub clock_t: f64,
    pub clock_b: f64,
    pub big_fs: f64,
    pub clock_date_fs: f64,
    pub clock_time_fs: f64,
    /// F3b-1: the settings-resolved clock typography feeding `clock_height`. `sb_sizes` seeds
    /// the defaults (the capture-comparison feed renders the shipped defaults); the dashboard
    /// sidebar pass overwrites it with `ClockType::from_settings` before calling the model.
    pub ct: ClockType,
    /// F3b-2: the settings-resolved weather typography (`data::typography::WxType`) — the six
    /// weather TEXT tokens (`big_fs` is its `.big` clamp resolved at this viewport) and both
    /// weather stacks (carried by `SbFaces`). `sb_sizes` seeds the defaults, exactly like `ct`.
    pub wt: WxType,
    pub wxnow_gap: f64,
    pub row_gap: f64,
}

impl SbSizes {
    /// F3b-2: install the settings-resolved weather typography and re-derive `big_fs` from its
    /// `clamp(min, Xvw, max)` triple. Same Q1 rule as `clock_height` below: settings-runtime
    /// writes `--dash-weather-big-size` as an INLINE `:root` style, so the per-tier
    /// `--dash-weather-*-size` rows for the six weather TEXT tokens are DEAD. Tokens
    /// settings-runtime does NOT write (`wxnow_gap`, `row_gap`, the icon sizes, the row padding,
    /// the grid columns) keep their tier values.
    pub fn set_wx(&mut self, vw: f64, wt: WxType) {
        self.wt = wt;
        self.big_fs = clamp_vw(vw, wt.big.1, wt.big.0, wt.big.2);
    }
}

pub fn sb_sizes(vw: f64, vh: f64, sidebar_pref: f64) -> SbSizes {
    let fit = tier_of(vw, vh);
    let sw = sidebar_width(&fit, sidebar_pref);
    let (ico, row_icon, pad, dc, ic) = match fit.as_str() {
        "xl" => (clamp_vw(vw, 4.6, 84.0, 106.0), 38.0, (11.0, 16.0), 58.0, 40.0),
        "compact" => (68.0, 28.0, (7.0, 10.0), 50.0, 32.0),
        "dense" => (56.0, 25.0, (6.0, 9.0), 45.0, 29.0),
        "min" => (50.0, 23.0, (6.0, 8.0), 42.0, 28.0),
        _ => (clamp_vw(vw, 4.2, 70.0, 84.0), 34.0, (9.0, 12.0), 58.0, 40.0),
    };
    // --dash-clock-pad top/bottom per tier (responsive.css :22/:51/:69/:100/:131 — NOT dead:
    // the inline :root override re-declares only the *-size tokens, not --dash-clock-pad).
    // The trailing two fields document the DEAD responsive --dash-clock-date/time-size tokens
    // (Q1); layout never reads them.
    let clock = match fit.as_str() {
        "xl" => (24.0, 26.0, 32.0, clamp_vw(vh, 7.2, 82.0, 120.0)),
        "compact" => (16.0, 18.0, 24.0, 64.0),
        "dense" => (12.0, 14.0, 20.0, 52.0),
        "min" => (8.0, 9.0, 18.0, 44.0),
        _ => (22.0, 24.0, 28.0, 82.0),
    };
    SbSizes {
        fit,
        sw,
        ico,
        row_icon,
        row_pad_v: pad.0,
        row_pad_x: pad.1,
        day_col: dc,
        icon_col: ic,
        clock_t: clock.0,
        clock_b: clock.1,
        clock_date_fs: clock.2,
        clock_time_fs: clock.3,
        // The shipped-default weather row: `WxType::default().big` = clamp(50px, 2.9vw, 54px),
        // i.e. the pre-F3b-2 constant. The dashboard pass replaces it via `set_wx`.
        big_fs: clamp_vw(vw, 2.9, 50.0, 54.0),
        ct: ClockType::default(),
        wt: WxType::default(),
        wxnow_gap: clamp_vw(vw, 1.15, 14.0, 22.0),
        row_gap: clamp_vw(vw, 0.75, 6.0, 10.0),
    }
}

// Inline typography defaults `applyDashboardTypographySettings` writes at every boot (Q1).
// F3b-1: these three clock values are now `ClockType::default()`'s numbers (data/typography.rs)
// — kept as the feed/gate reference constants; the clock height path reads `sz.ct`.
pub const CLOCK_DATE_FS: f64 = 28.0;
pub const CLOCK_TIME_FS: f64 = 82.0;
pub const CLOCK_WEIGHT: u32 = 600;
// F3b-2: the six weather TEXT sizes and the four weather weights are now `WxType::default()`'s
// numbers (data/typography.rs) — the dashboard path reads `sz.wt`, so the old WX_*_FS/WX_*_WEIGHT
// pins are gone. The pill keeps its own size: `.pill{font-size:14px}` (weather-alerts.css:59)
// carries NO `--dash-weather-*` token, so `weatherTextSize` cannot move it (its WEIGHT is
// inherited from `.meta` = `--dash-weather-meta-weight`, and does follow the setting).
pub const WX_PILL_FS: f64 = 14.0;

/// Faces/stacks the model measures with (caller-resolved via `fontpresets::area_stacks` + the
/// T2 `Replay`): `face(stack, weight, px)` returns the used face metrics.
pub struct SbFaces<'a> {
    pub face: &'a dyn Fn(&str, u32, f64) -> FaceAt,
    pub stack_sans: &'a str,
    pub stack_display: &'a str,
    pub stack_mono: &'a str,
    pub stack_clock: &'a str,
}

/// True when WebKit's whole-CSS-px mono advance rounding applies to this stack (DM Mono /
/// DejaVu Sans Mono slots; the `readable` stacks resolve to proportional DejaVu Sans).
pub fn is_mono_stack(stack: &str) -> bool {
    stack.contains("DM Mono") || stack.contains("Sans Mono")
}

/// `#clock` clientHeight (`+1` for the border-bottom rect). `strip` = the `#app.fit-stack`
/// top-strip state (`font-size:var(--dash-clock-time-size)` raw, `margin-top:0`).
/// F3b-1: sizes/weight come from `sz.ct` (the settings-resolved `ClockType`) and the stack
/// from `faces.stack_clock` (the caller-resolved clock stack — the settings path passes
/// `ClockType.stack`; the feed/gate path passes its own). With default settings these are
/// exactly the pinned Q1 defaults (28/82/600, mono stack).
pub fn clock_height(sz: &SbSizes, strip: bool, faces: &SbFaces) -> f64 {
    let digits = if strip {
        // #fitclockinfo aligns #cdate and #ctime on one baseline, BUT #ctime carries
        // `contain:layout` (dashboard.css): CSS Containment synthesizes the element's baseline
        // from its BORDER BOX, so the flex baseline sits at the BOTTOM of the digits' 82px
        // `line-height:1` box — not the font baseline (quirk Q4). The strip content is then the
        // digits box plus the cdate face's ROUNDED DESCENT hanging below it (cdate box top =
        // baseline - round(asc@28), bottom = baseline + round(desc@28); proven live on both the
        // mono lane (82+9=91) and the readable DejaVu fallback (82+7=89)).
        // (#fitdocktabs = 38+2+10 = 50px never wins here.)
        (sz.ct.time_fs_cap + f64::from((faces.face)(faces.stack_clock, sz.ct.weight, sz.ct.date_fs).descent.round())).max(50.0)
    } else {
        // Q1: `applyDashboardTypographySettings` re-declares the clock sizes on :root as an
        // INLINE style (bundle.manifest order: settings-runtime.js after responsive.css), so
        // the responsive per-tier `--dash-clock-*-size` rows are DEAD RULES: every tier
        // renders the inline token values (date 28, time 82), with only the
        // `min(token, (sidebarwidth - 40px)/4.3)` clamp shrinking the digits on narrow sides.
        let fs = ((sz.sw - 40.0) / 4.3).min(sz.ct.time_fs_cap);
        normal_box(&(faces.face)(faces.stack_clock, sz.ct.weight, sz.ct.date_fs)) + 4.0 + fs.floor()
    };
    sz.clock_t + digits + sz.clock_b
}

/// The applied dock classes for a pass (the box dump state). Public: F23-2 resolves them before
/// the grid is laid out, and F23-3's dock sheet/buttons read the same three flags.
#[derive(Clone, Copy, Debug, PartialEq)]
#[derive(Default)]
pub struct Classes {
    pub dock_weather: bool,
    pub dock_sidebar: bool,
    pub stack: bool,
}
impl Classes {
    pub const NONE: Classes = Classes { dock_weather: false, dock_sidebar: false, stack: false };
    /// `dashboardFitApplyDockClasses` — the class set the controller writes on `#app`
    /// (`dashboard-fit.js:74-82`) from `dashboardFitState` (`:143-156`).
    pub fn from_state(s: &FitState) -> Classes {
        Classes { dock_weather: s.dock_weather, dock_sidebar: s.dock_sidebar, stack: s.stack }
    }
    /// `#app.fit-dock-weather:not(.fit-dock-sidebar):not(.fit-stack) #fitdock-weather-toggle{
    /// display:flex}` (`responsive.css:205-206`): the 46 px inline toggle inside `#weather`.
    /// `0` = the toggle is not shown (F23-3 paints it).
    pub fn inline_toggle(self) -> f64 {
        if self.dock_weather && !self.dock_sidebar && !self.stack { 46.0 } else { 0.0 }
    }
    /// `#app.fit-dock-sidebar:not(.fit-stack) #fitdock-weather-compact{display:flex}`
    /// (`responsive.css:209-210`): the 46 px compact toggle inside `#agenda`.
    pub fn compact_toggle(self) -> f64 {
        if self.dock_sidebar && !self.stack { 46.0 } else { 0.0 }
    }
    /// `#weather{display:none}` under `fit-dock-sidebar` (not stacked) and under `fit-stack`
    /// (`responsive.css:209,227`). A `display:none` section paints no box and lays nothing out.
    pub fn weather_hidden(self) -> bool {
        self.dock_sidebar && !self.stack || self.stack
    }
    /// `#wx14{display:none}` under `fit-dock-weather`-only (`responsive.css:205`) — on top of the
    /// weather section's own hiding.
    pub fn wx14_hidden(self) -> bool {
        self.weather_hidden() || (self.dock_weather && !self.dock_sidebar && !self.stack)
    }
    /// `#agendalist{display:none}` under `fit-stack` (`responsive.css:227`).
    pub fn agendalist_hidden(self) -> bool {
        self.stack
    }
    /// `dashboardFitWeatherDayLimit` (`dashboard-fit.js:211-224`): the `#wx14` strip builds a
    /// 3-day preview while `#app` carries `fit-dock-weather` — and the whole window in every other
    /// state and while the dock sheet is OPEN (`:212`:
    /// `dashboardFitLiteProfile()||dashboardFitSheetIsOpen()` -> `0`; the sheet re-renders the full
    /// list, `fitdocksheet_body`). D52: the kiosk never resolves the Lite blank state, so only the
    /// sheet decides `0` here. The dock controller's replay gate reads it through this one
    /// definition (`layout::fit_dock::DockController::weather_day_limit`).
    pub fn weather_day_limit(self, sheet_open: bool) -> i64 {
        if sheet_open {
            0
        } else if self.dock_weather {
            3
        } else {
            0
        }
    }
    /// `#sidebar,#agenda{display:contents}` under `fit-stack` (`responsive.css:219`): both boxes
    /// stop existing (WebKit reports 0/0) and `#clock` is promoted to the grid's row 1.
    pub fn flattened(self) -> bool {
        self.stack
    }
}

/// `#clock`'s horizontal padding per tier. MEASURED (C7c fixtures: base 20, compact 16, dense 13,
/// min 12 px) — the CSS token is not folded into `SbSizes`, so this is a named constant, not a
/// re-derived value. Also `--dash-clock-pad`'s left/right, which the stacked strip uses as its
/// content inset (`responsive.css:222`).
pub fn clock_pad_x(fit: &str) -> f64 {
    match fit {
        "compact" => 16.0,
        "dense" => 13.0,
        "min" => 12.0,
        _ => 20.0,
    }
}

/// `#app.fit-stack #fitclockinfo{display:flex;align-items:baseline;gap:10px}` — the strip's one
/// row gap between the date and the digits (`responsive.css:224`), and between the info block and
/// `#fitdocktabs` (`#clock{display:flex;gap:10px}`, `:221`).
pub const STRIP_GAP: f64 = 10.0;

/// The `#app.fit-stack #clock` slim TOP STRIP's inner boxes (`responsive.css:220-227`).
///
/// The strip is `display:flex;align-items:center`; its one laid-out child (`#fitdocktabs` is
/// F23-3's) is `#fitclockinfo`, itself a baseline flex row: `#ctime` is
/// `font-size:var(--dash-clock-time-size)` with `line-height:1` (an exact 82 px box at the shipped
/// token) and sits flush with the strip's content top, while `#cdate` (28 px, `line-height:normal`)
/// hangs BELOW it — its box bottom lands on the content box's bottom, so the two text baselines
/// coincide (WebKit 2.52.6, both captures: ctime y = pad top, cdate y = pad top + digits −
/// date box height).
///
/// `#ctime` is a flex item with `flex-basis:auto`: its box is as wide as its run (`nowrap`), NOT
/// the strip's width — `clock_w` is the caller's digit-run width, and the run may overflow the
/// info block (`min-width:0`, `nowrap`).
pub struct ClockStrip {
    pub info: Rect,
    pub cdate: Rect,
    pub ctime: Rect,
}

/// Lay the strip's boxes out. `digits_h` = [`clock_height`]'s strip digit box (the `.hm` line
/// plus the date face's rounded descent, floored at the 50 px `#fitdocktabs` height); `cdate_w`/
/// `cdate_h` the measured date run box; `clock_w` the measured digit run width; `tabs_w` the
/// `#fitdocktabs` width the strip reserves (`0` = the tabs are not shown, so the info block takes
/// the whole content width).
pub fn clock_strip(sz: &SbSizes, vw: f64, digits_h: f64, cdate: (f64, f64), clock_w: f64, tabs_w: f64) -> ClockStrip {
    let pad = clock_pad_x(&sz.fit);
    let info_w = (vw - 2.0 * pad - if tabs_w > 0.0 { tabs_w + STRIP_GAP } else { 0.0 }).max(1.0);
    let time_h = sz.ct.time_fs_cap; // `line-height:1` at the strip's `--dash-clock-time-size`
    let cdate_y = sz.clock_t + digits_h - cdate.1;
    ClockStrip {
        info: Rect { x: pad, y: sz.clock_t, w: info_w, h: digits_h },
        cdate: Rect { x: pad, y: cdate_y, w: cdate.0, h: cdate.1 },
        ctime: Rect { x: pad + cdate.0 + STRIP_GAP, y: sz.clock_t, w: clock_w, h: time_h },
    }
}

/// The 55/45 flex split of the sidebar content height (LU percent; remainder -> #weather).
pub fn flex_split(vh: f64) -> (f64, f64) {
    let agenda = lu(vh * 0.55);
    (agenda, vh - agenda)
}

/// Grid gap between the sidebar and the calendar column (`#app` grid `gap:3px`).
pub const APP_GRID_GAP: f64 = 3.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

// FX31d: the box placement (and the weather half's `WxBoxes`) live in `sidebar_layout_split`, so a
// weather-IN arrival re-places `#weather`/`#wxnow`/`#wx14` without re-laying out the column above.
// Re-exported here: every caller resolves the C7c model through `layout::sidebar_geom`.
pub use super::sidebar_layout_split::{sidebar_layout, Box2, SbAbove, SidebarBoxes, WxBoxes};


/// Raw DOM reads for the C7a decision, computed from the BASE (class-free) layout, so the e2e
/// gate feeds the same numbers the controller measures after stripping the classes.
#[derive(Clone, Debug, Default)]
pub struct SbDockInput {
    pub cal_width: f64,
    pub sidebar_client: f64,
    pub sidebar_scroll: f64,
    pub agenda_client: f64,
    pub weather_client: f64,
    pub clock_scroll: f64,
    pub wxnow_scroll: f64,
}
impl SbDockInput {
    pub fn dock_measure(&self) -> DockMeasure {
        DockMeasure {
            sidebar: true,
            agenda: true,
            weather: true,
            clock: true,
            wxnow: true,
            column_width: ((self.cal_width - 8.0) / 7.0).max(0.0),
            sidebar_height: self.sidebar_client,
            agenda_height: self.agenda_client,
            weather_height: self.weather_client,
            clock_height: self.clock_scroll,
            current_weather_height: self.wxnow_scroll,
            sidebar_overflow: self.sidebar_scroll > self.sidebar_client + EPSILON,
        }
    }
    /// The measured fit state (D52: one tier — the Lite blank state is gone).
    pub fn fit(&self, vw: f64, vh: f64) -> FitState {
        let tier = tier_of(vw, vh);
        fit_state(&tier, &self.dock_measure())
    }
}
