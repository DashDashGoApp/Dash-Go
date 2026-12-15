//! `app_grid` — the dashboard `#app` GRID (F23-2): the calendar column, the clock cell and the
//! compliment lane as rects, for the resolved dock/stack classes.
//!
//! 1.5.26 lays `#app` out as a CSS grid with two templates:
//! * plain — `grid-template-columns:minmax(0,1fr) var(--sidebarwidth)`,
//!   `grid-template-rows:minmax(0,1fr) var(--compliment-height)`,
//!   `grid-template-areas:"calendar sidebar" "compliment sidebar"`, `gap:3px`
//!   (`app/ui/css/dashboard/base.css:116-125`; `#calwrap{grid-area:calendar}` `:126`,
//!   `#sidebar{grid-area:sidebar}` `:127-130`, `#compliment{grid-area:compliment}` `:131`).
//! * `#app.fit-stack` — one column, three rows `auto minmax(0,1fr) var(--compliment-height)`,
//!   `grid-template-areas:"clock" "calendar" "compliment"` (`responsive.css:214-218`), with
//!   `#sidebar`/`#agenda` as `display:contents` (`:219`) so `#clock` itself becomes the row-1 grid
//!   item — the slim full-width top strip (`:220-227`).
//!
//! Consequence for the calendar column, which is what this module computes: under the stack the
//! `#calwrap` box starts one row lower (the strip plus the row gap) and spans the FULL viewport
//! width minus nothing. The compliment lane always starts one grid gap under `#calwrap`.
//!
//! Witnesses: `fixtures/layout/dash_grid_<W>H.json` (WebKit, `tools/capture/capture_dash_grid.sh`,
//! forced class states) — 1000x540 stack rows `118/320/96`, 800x480 stack rows `109/281/84`, and
//! the plain rows at both. Gate: `tests/dash_stack_grid.rs`.

/// `dockEligible` (`dashboard-fit.js:145`) — the tiers the dock/stack decision may fire on.
/// `xl`/`base`/`compact` NEVER carry a dock class (the calendar column and the 55/45 sidebar
/// split are tall enough there); the two small tiers are the whole dock family's home.
pub fn dock_eligible(fit: &str) -> bool {
    fit == "dense" || fit == "min"
}

/// `#app` grid gap, px (`base.css:124`). The compliment lane's rect starts one gap below
/// `#calwrap`; under the stack the calendar row sits one gap below the clock strip.
pub const APP_GRID_GAP: f64 = 3.0;

/// The lane box offset the captures show: `#compliment`'s painted height is its
/// `--compliment-height` token and its top is `#calwrap.bottom + gap`, so a viewport-derived
/// "height taken by the lane" is the token PLUS that one gap (base 127 = 124 + 3 at 1080p).
pub const LANE_BOX_OFFSET: f64 = APP_GRID_GAP;

/// `--compliment-height` per tier (`responsive.css` token blocks: `xl` `clamp(124px,12vh,200px)`
/// :41, `base` 124 :59, `compact` 112 :90, `dense` 96 :121, `min` 84 :158).
pub fn lane_token(fit: &str, vh: f64) -> f64 {
    match fit {
        "xl" => (vh * 0.12).clamp(124.0, 200.0),
        "compact" => 112.0,
        "dense" => 96.0,
        "min" => 84.0,
        _ => 124.0, // base
    }
}

/// The lane height a viewport loses to the compliment lane: the tier token + one grid gap.
pub fn lane_h(fit: &str, vh: f64) -> f64 {
    lane_token(fit, vh) + LANE_BOX_OFFSET
}

/// The three `#app` regions this module owns. `wrap` is `#calwrap`'s border box (the calendar
/// column), `clock` the `#clock` cell (`#sidebar`'s width when not stacked, the full-width strip
/// when stacked), `lane` the `#compliment` row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AppGrid {
    pub wrap: [f64; 4],
    pub clock: [f64; 4],
    pub lane: [f64; 4],
}

impl AppGrid {
    /// `#compliment` sits one gap under `#calwrap` and runs to the frame bottom — true in both
    /// templates (the lane is the LAST row).
    fn lane_under(wrap: [f64; 4], vh: f64) -> [f64; 4] {
        let y = wrap[1] + wrap[3] + APP_GRID_GAP;
        [wrap[0], y, wrap[2], (vh - y).max(0.0)]
    }

    /// The plain two-column template (`base.css:116-125`): the calendar column is the `1fr` beside
    /// `--sidebarwidth`, the clock cell the top of the sidebar column.
    pub fn plain(vw: f64, vh: f64, sw: f64, lane_token: f64, clock_ch: f64) -> AppGrid {
        let wrap = [0.0, 0.0, (vw - sw - APP_GRID_GAP).max(1.0), (vh - lane_token - APP_GRID_GAP).max(1.0)];
        AppGrid {
            wrap,
            clock: [vw - sw, 0.0, sw, clock_ch + 1.0], // +1: `border-bottom:1px`
            lane: Self::lane_under(wrap, vh),
        }
    }

    /// The `fit-stack` template (`responsive.css:214-218`): row 1 is the `#clock` strip (`auto`),
    /// row 2 the calendar (`1fr`), row 3 the compliment lane; the column is the full width.
    /// `strip_ch` is `#clock`'s client height in the strip state (padding + the digit/date line).
    pub fn stack(vw: f64, vh: f64, lane_token: f64, strip_ch: f64) -> AppGrid {
        let clock = [0.0, 0.0, vw, strip_ch + 1.0]; // +1: `border-bottom:1px`
        let wrap_h = (vh - clock[3] - lane_token - 2.0 * APP_GRID_GAP).max(1.0);
        let wrap = [0.0, clock[3] + APP_GRID_GAP, vw, wrap_h];
        AppGrid { wrap, clock, lane: Self::lane_under(wrap, vh) }
    }
}
