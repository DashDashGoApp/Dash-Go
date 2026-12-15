//! F23-5 — the Weather Radar overlay's `@media(max-width:640px)` branch
//! (`app/ui/css/dashboard/touch-radar.css:63`):
//!
//! ```css
//! @media(max-width:640px){
//!   #radarbar{padding:8px 10px;}
//!   #radarcontrols{grid-template-columns:1fr;padding:8px;gap:6px;}
//!   #radarbuttons{justify-content:center;}
//!   #radarstamp{text-align:center;font-size:14px;}
//!   #radarprovider{font-size:11px;}
//! }
//! ```
//!
//! Below 640 px the bottom bar stops being `auto minmax(0,1fr)` and becomes ONE column: the
//! button row is centred on the first line and the stamp + scrub readout takes the full width
//! below it. Everything above 640 keeps the wide numbers `radar.rs` was written with, so the
//! committed radar captures (1920x1080 / 1024x600) are untouched.
use super::radar::RadarPaint;

/// `@media(max-width:640px)` is INCLUSIVE (`touch-radar.css:63`).
pub const BREAK: f64 = 640.0;

/// The resolved branch. `single_col` is the whole layout switch; the padding/font fields are the
/// numbers the media block changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bp {
    /// `#radarbar{padding:10px 14px}` / `8px 10px`.
    pub bar_pad_y: f64,
    pub bar_pad_x: f64,
    /// `#radarprovider{font-size:13px}` / `11px` (`line-height:1.2` in both).
    pub prov_fs: f64,
    /// `#radarcontrols{padding:9px 12px}` / `8px` — the vertical and horizontal halves.
    pub controls_pad_y: f64,
    pub controls_pad_x: f64,
    /// `#radarcontrols{gap:12px}` / `6px` — the row/column gap between buttons and readout.
    pub controls_gap: f64,
    /// `grid-template-columns:auto minmax(0,1fr)` / `1fr`.
    pub single_col: bool,
    /// `#radarstamp{font-size:16px;text-align:right}` / `14px`, centred.
    pub stamp_fs: f64,
}

/// The branch for viewport width `vw`.
pub fn of(vw: f64) -> Bp {
    if vw <= BREAK {
        Bp { bar_pad_y: 8.0, bar_pad_x: 10.0, prov_fs: 11.0, controls_pad_y: 8.0, controls_pad_x: 8.0, controls_gap: 6.0, single_col: true, stamp_fs: 14.0 }
    } else {
        Bp { bar_pad_y: 10.0, bar_pad_x: 14.0, prov_fs: 13.0, controls_pad_y: 9.0, controls_pad_x: 12.0, controls_gap: 12.0, single_col: false, stamp_fs: 16.0 }
    }
}

impl Bp {
    /// `#radarprovider{margin-top:3px;line-height:1.2}` — the `auto` block's second line box.
    pub fn prov_h(&self) -> f64 { (self.prov_fs * 1.2).floor() }

    /// `#radarbar`'s border box: `2*pad_y + max(copy block, #radarclose 48px)`
    /// (`#radarbar{padding:10px 14px}` / `8px 10px`, `#radarclose{min-height:48px}`).
    pub fn bar_h(&self, title_lh: f64) -> f64 { 2.0 * self.bar_pad_y + (title_lh + 3.0 + self.prov_h()).max(48.0) }

    /// The stamp's line box at this branch's `font-size`. The wide value is the one the captures
    /// pin (19 px at 16 px type); below 640 the box scales with the type.
    pub fn stamp_lh(&self, wide_lh: f64) -> f64 {
        if self.single_col { (self.stamp_fs / 16.0 * wide_lh).floor() } else { wide_lh }
    }

    /// `#radarcontrols`' border box. Wide: one row (`2*9 + max(48, readout) + border`). Compact:
    /// two stacked rows — the 48 px button row, the `gap`, the readout, `2*8` padding + border.
    pub fn controls_h(&self, readout_h: f64) -> f64 {
        if self.single_col {
            2.0 * self.controls_pad_y + 48.0 + self.controls_gap + readout_h + 1.0
        } else {
            2.0 * self.controls_pad_y + 48.0f64.max(readout_h) + 1.0
        }
    }
}

/// `true` when `p`'s viewport takes the compact branch — the painter's one-line switch.
pub fn compact(p: &RadarPaint<'_>) -> bool { p.vp.0 <= BREAK }
