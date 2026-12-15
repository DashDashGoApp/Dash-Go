//! F23-5 — the Lists dock's SMALL-SCREEN CSS branches (`app/ui/css/dashboard/lists-dock.css`):
//!
//! ```css
//! @media(max-width:900px){
//!   :root{--listsdock-compact-h:58px;--listsdock-expanded-h:clamp(128px,27vh,174px);}
//!   .listsdock-head{padding:6px 10px;gap:7px;}
//!   .listsdock-body{padding:0 10px 10px;}
//!   .listsdock-action{min-height:42px;padding:0 11px;font-size:14px;}
//!   .listsdock-ticker{min-height:40px;font-size:14px;}
//!   .listsdock-ticker-copy{line-height:38px;padding-right:40px;}
//!   .listsdock-title{font-size:16px;}  .listsdock-count{font-size:13px;}
//! }                                                                     /* :147-156 */
//! @media(max-width:640px){
//!   .listsdock-summary{gap:5px;}
//!   .listsdock-title{font-size:14px;}  .listsdock-count{font-size:12px;}
//!   .listsdock-toolbar{grid-template-columns:1fr;}
//! }                                                                     /* :157-162 */
//! ```
//!
//! Media queries key on the VIEWPORT width only (there is no `[data-fit]` rule for the dock), so
//! this is a pure function of `vw`. The `wide` branch reproduces `listsdock.rs`'s own constants
//! exactly — at 1920x1080 every number below equals the pre-F23-5 literal, which is what keeps the
//! committed `dock`/`dockexp` captures byte-identical.
use crate::visual::styles::PaintStyle;
use crate::visual::theme_ink::DockInk;

use super::listsdock::{bordered, font, style};

/// `@media(max-width:900px)` (`lists-dock.css:147`).
pub const BREAK_MID: f64 = 900.0;
/// `@media(max-width:640px)` (`lists-dock.css:157`).
pub const BREAK_SMALL: f64 = 640.0;

/// One resolved branch of the dock's token table. Consumed by `listsdock::geom` (layout) and by
/// the painters (typography), so a breakpoint can never be applied to a rect but not its run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bp {
    /// `--listsdock-compact-h` (`:4`) / `58px` (`:148`).
    pub compact_h: f64,
    /// `--listsdock-expanded-h` clamp `(min, vh%, max)` (`:5`) / `(128,27,174)` (`:148`).
    pub expanded: (f64, f64, f64),
    /// `.listsdock-head{padding:8px 16px}` (`:33-41`) / `6px 10px` (`:149`).
    pub head_pad_y: f64,
    pub head_pad_x: f64,
    /// `.listsdock-head{gap:10px}` (`:34`) / `7px` (`:149`).
    pub head_gap: f64,
    /// `.listsdock-action{min-height:46px;padding:0 14px}` (`:67`) / `42px`+`11px`+14px font.
    pub action_h: f64,
    pub action_pad: f64,
    pub action_fs: f64,
    /// `.listsdock-body{padding:0 16px 12px}` (`:80`) / `0 10px 10px` (`:150`).
    pub body_pad_x: f64,
    /// `.listsdock-ticker{min-height:44px}` / `-copy{line-height:42px;padding:0 48px 0 14px}`.
    pub ticker_h: f64,
    pub ticker_fs: f64,
    pub copy_line: f64,
    pub copy_pad_r: f64,
    /// `.listsdock-title{font-size:17px}` / `16px` / `14px`.
    pub title_fs: f64,
    /// `.listsdock-count{font-size:14px}` / `13px` / `12px`.
    pub count_fs: f64,
    /// `.listsdock-summary{gap:8px}` (`:43`) / `5px` (`:158`).
    pub summary_gap: f64,
    /// `.listsdock-toolbar{grid-template-columns:1fr}` at <=640 (`:161`): the two actions stack.
    pub stack_toolbar: bool,
}

/// The branch for viewport width `vw` (`max-width` is INCLUSIVE: 900 and 640 take the branch).
pub fn of(vw: f64) -> Bp {
    if vw <= BREAK_SMALL {
        Bp { summary_gap: 5.0, title_fs: 14.0, count_fs: 12.0, stack_toolbar: true, ..mid() }
    } else if vw <= BREAK_MID {
        mid()
    } else {
        wide()
    }
}

fn wide() -> Bp {
    Bp {
        compact_h: 64.0,
        expanded: (142.0, 28.0, 238.0),
        head_pad_y: 8.0,
        head_pad_x: 16.0,
        head_gap: 10.0,
        action_h: 46.0,
        action_pad: 14.0,
        action_fs: 15.0,
        body_pad_x: 16.0,
        ticker_h: 44.0,
        ticker_fs: 15.0,
        copy_line: 42.0,
        copy_pad_r: 48.0,
        title_fs: 17.0,
        count_fs: 14.0,
        summary_gap: 8.0,
        stack_toolbar: false,
    }
}

fn mid() -> Bp {
    Bp {
        compact_h: 58.0,
        expanded: (128.0, 27.0, 174.0),
        head_pad_y: 6.0,
        head_pad_x: 10.0,
        head_gap: 7.0,
        action_h: 42.0,
        action_pad: 11.0,
        action_fs: 14.0,
        body_pad_x: 10.0,
        ticker_h: 40.0,
        ticker_fs: 14.0,
        copy_line: 38.0,
        copy_pad_r: 40.0,
        title_fs: 16.0,
        count_fs: 13.0,
        summary_gap: 8.0,
        stack_toolbar: false,
    }
}

impl Bp {
    /// `--listsdock-expanded-h` at this branch.
    pub fn expanded_h(&self, vh: f64) -> f64 {
        let (lo, pct, hi) = self.expanded;
        (vh * pct / 100.0).clamp(lo, hi)
    }

    /// `.listsdock-title{font-size;font-weight:850;line-height:1.1}` (`:44`) — `var(--fg)`.
    pub fn title_style(&self, ink: &DockInk) -> PaintStyle {
        style("rgba(0, 0, 0, 0)", &ink.fg, &ink.line, [0.0; 4], 0.0, font(self.title_fs, "850", "1.1"))
    }

    /// `.listsdock-count{color:var(--dim);font-size;font-weight:750}` (`:45`).
    pub fn count_style(&self, ink: &DockInk) -> PaintStyle {
        style("rgba(0, 0, 0, 0)", &ink.dim, &ink.line, [0.0; 4], 0.0, font(self.count_fs, "750", "normal"))
    }

    /// `.listsdock-ticker{background:var(--panel);border:1px solid var(--line-soft);radius:999}`.
    pub fn ticker_style(&self, ink: &DockInk) -> PaintStyle {
        bordered(&ink.panel, &ink.fg, &ink.line_soft, [true; 4], [1.0; 4], 999.0, font(self.ticker_fs, "750", "1"))
    }

    /// `.listsdock-ticker-copy` — inherits the pill's 15/14 px font, `var(--fg)`.
    pub fn copy_style(&self, ink: &DockInk) -> PaintStyle {
        style("rgba(0, 0, 0, 0)", &ink.fg, &ink.line_soft, [0.0; 4], 0.0, font(self.ticker_fs, "750", "normal"))
    }

    /// `.listsdock-action` + `.primary` (`:67-77`).
    pub fn toggle_style(&self, ink: &DockInk) -> PaintStyle {
        bordered(&ink.card, &ink.accent, &ink.accent, [true; 4], [1.0; 4], 14.0, font(self.action_fs, "800", "1"))
    }

    /// A non-primary `.listsdock-action` (the body's `Open full list`).
    pub fn action_style(&self, ink: &DockInk) -> PaintStyle {
        bordered(&ink.card, &ink.fg, &ink.line, [true; 4], [1.0; 4], 14.0, font(self.action_fs, "800", "1"))
    }

    /// The toggle's own text run — `var(--accent)`.
    pub fn toggle_text_style(&self, ink: &DockInk) -> PaintStyle {
        style("rgba(0, 0, 0, 0)", &ink.accent, &ink.line, [0.0; 4], 0.0, font(self.action_fs, "800", "1"))
    }
}
