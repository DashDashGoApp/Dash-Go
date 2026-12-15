//! `cal_wx_geom` — T3(C5b) CSS box model for the calendar header and the day-number chrome:
//! `#calhead` + its seven cells + `.dow-full` labels, and per day cell `.dnum`, `.dwrap`, `.d`,
//! `.weeknum`, `.wx`, `.wx b`. Text metrics are seam inputs ([`FaceAt`], measured by the caller
//! through T2 `Replay::measure`), so this module stays pure.
//!
//! Gate: `tests/layout_cal_wx_boxes.rs` against four WebKitGTK 2.52.6 captures (1920x1080 base,
//! 1024x600 compact; each with the real DM Mono face loaded AND in the font-missing state, where
//! `'DM Mono Fallback'` = DejaVu Sans Mono at `size-adjust:104%`, `base.css:24`).
//!
//! WebKit facts the captures prove (both faces, both tiers):
//! * Monospace glyph advances are rounded to whole px (DM Mono 0.6em: 9.6 -> 10 at 16px,
//!   13.8 -> 14 at 23px, 7.5 -> 8 at 12.5px); letter-spacing is added after EVERY character,
//!   accumulated in f32 (`.dow-full` "SUNDAY" at 21px = 6 x (13 + 1.155) = 84.93 as f32).
//! * A `line-height:normal` box is `round(ascent) + round(descent) + round(lineGap)` at the used
//!   size (DM Mono 16px: 16 + 5 = 21; fallback 16.64px: 15 + 4 = 19).
//! * `.weeknum` `line-height:1.05` at 12.5px = 13.125 lays out as a 13px line.
//!
//! CSS (cascade order base -> responsive -> calendar, `bundle.manifest.json`):
//! * `#calhead>div{padding:8px 10px}` (calendar.css:10) beats responsive.css:157 (same
//!   specificity, later); `.dnum .wx{font-size:16px; margin-left:4px; min-width:0}`
//!   (calendar.css:93) beats responsive.css:160; `:root[data-fit="min"] .dnum .wx{display:none}`
//!   (responsive.css:195) hides the chip on the min tier.
//! * `.daycell{padding:3px 4px 4px; border-right:1px}` except `:last-child` (calendar.css:59-73);
//!   `.dnum{display:flex; justify-content:space-between; align-items:flex-start}` (:82-86);
//!   `.dnum .dwrap{display:inline-flex; gap:7px; flex:0 0 auto}` (:51);
//!   `.weeknum{padding:3px 6px; border:1px; margin-top:1px; letter-spacing:.03em}` (:52-58);
//!   `.daycell.today .dnum .d{padding:0 7px}` (:87-90).
//! * `.dow-abbr` is `display:none` in landscape (calendar.css:12-16), so it has an empty rect;
//!   the portrait swap (`max-width:1150px`) is not captured and not modelled here.
use super::cal_geom::{fr_edges, fr_tracks};

/// One face at one used font size, as T2 Measure reports it (`TextMetrics` of "0").
#[derive(Clone, Copy, Debug)]
pub struct FaceAt {
    pub adv: f32,
    pub ascent: f32,
    pub descent: f32,
    pub line_gap: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct R {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// WebKit's whole-px advance for a monospace glyph.
pub fn mono_adv(f: &FaceAt) -> f32 {
    f.adv.round()
}

/// `line-height:normal` box height.
pub fn line_box_h(f: &FaceAt) -> f64 {
    (f.ascent.round() + f.descent.round() + f.line_gap.round()) as f64
}

/// Width of an `n`-character monospace run with letter-spacing `ls` (f32 accumulation).
pub fn run_w(n: usize, f: &FaceAt, ls: f32) -> f64 {
    let mut w = 0f32;
    for _ in 0..n {
        w += mono_adv(f) + ls;
    }
    w as f64
}

/// Per-tier font sizes (responsive.css `:root[data-fit]` blocks; base == base.css:49-50).
#[derive(Clone, Copy, Debug)]
pub struct ChromeTier {
    pub dow_px: f64,
    pub day_px: f64,
    /// `.wx` font size; `None` on the min tier (chip hidden).
    pub wx_px: Option<f64>,
}

pub fn chrome_tier(fit: &str) -> ChromeTier {
    let (dow, day) = match fit {
        "xl" => (24.0, 26.0),      // responsive.css:23-24
        "compact" => (18.0, 20.0), // :70-71
        "dense" => (16.0, 18.0),   // :101-102
        "min" => (15.0, 17.0),     // :132-133
        _ => (21.0, 23.0),         // base, :52-53 (== base.css:49-50)
    };
    ChromeTier { dow_px: dow, day_px: day, wx_px: if fit == "min" { None } else { Some(16.0) } }
}

pub const HEAD_PAD_V: f64 = 8.0;
pub const HEAD_PAD_H: f64 = 10.0;
pub const HEAD_LS_EM: f32 = 0.055;
pub const WEEKNUM_PX: f64 = 12.5;
pub const WEEKNUM_LS: f32 = 0.375; // .03em x 12.5px

pub struct HeadBoxes {
    pub head: R,
    pub cells: Vec<R>,
    pub labels: Vec<R>,
}

/// `#calhead` (grid of seven 1fr tracks over `row_w`, `border-bottom:1px`) and its labels;
/// `labels` are the uppercased `.dow-full` strings.
pub fn head_boxes(row_w: f64, dow: &FaceAt, dow_px: f64, labels: &[String]) -> HeadBoxes {
    let tracks = fr_tracks(row_w, 7);
    let edges = fr_edges(0.0, &tracks);
    let lh = line_box_h(dow);
    let cell_h = HEAD_PAD_V * 2.0 + lh;
    let ls = HEAD_LS_EM * dow_px as f32;
    let cells: Vec<R> = (0..7).map(|c| R { x: edges[c], y: 0.0, w: tracks[c], h: cell_h }).collect();
    let labels = labels
        .iter()
        .enumerate()
        .map(|(c, s)| R { x: edges[c] + HEAD_PAD_H, y: HEAD_PAD_V, w: run_w(s.chars().count(), dow, ls), h: lh })
        .collect();
    HeadBoxes { head: R { x: 0.0, y: 0.0, w: row_w, h: cell_h + 1.0 }, cells, labels }
}

/// What one day cell shows in its `dnum` row.
pub struct DayChromeIn<'a> {
    pub cell: R,
    pub last_col: bool,
    pub today: bool,
    pub d_text: &'a str,
    pub weeknum_text: Option<&'a str>,
    /// `(hi run "71°", whole chip "71°/0°")` when the cell has weather and the tier shows it.
    pub chip: Option<(&'a str, &'a str)>,
}

pub struct DayChrome {
    pub dnum: R,
    pub dwrap: R,
    pub d: R,
    pub weeknum: Option<R>,
    pub wx: Option<R>,
    pub wx_b: Option<R>,
}

pub fn day_chrome(i: &DayChromeIn, day: &FaceAt, weeknum: &FaceAt, wx: &FaceAt) -> DayChrome {
    let x = i.cell.x + 4.0;
    let y = i.cell.y + 3.0;
    let w = i.cell.w - 8.0 - if i.last_col { 0.0 } else { 1.0 };
    let d = R { x, y, w: run_w(i.d_text.chars().count(), day, 0.0) + if i.today { 14.0 } else { 0.0 }, h: line_box_h(day) };
    let wn = i.weeknum_text.map(|t| R {
        x: d.x + d.w + 7.0,
        y: y + 1.0,
        w: run_w(t.chars().count(), weeknum, WEEKNUM_LS) + 12.0 + 2.0,
        h: (WEEKNUM_PX * 1.05).round() + 6.0 + 2.0,
    });
    let dwrap = R {
        x,
        y,
        w: d.w + wn.map_or(0.0, |b| 7.0 + b.w),
        h: d.h.max(wn.map_or(0.0, |b| b.y - y + b.h)),
    };
    let (chip, chip_b) = match i.chip {
        None => (None, None),
        Some((hi, all)) => {
            let content = run_w(all.chars().count(), wx, 0.0);
            let avail = w - dwrap.w - 4.0; // .wx margin-left:4px; dwrap never shrinks
            let cw = if content <= avail { content } else { avail.max(0.0) }; // only .wx shrinks (min-width:0)
            let r = R { x: x + w - cw, y, w: cw, h: line_box_h(wx) };
            (Some(r), Some(R { x: r.x, y, w: run_w(hi.chars().count(), wx, 0.0), h: r.h }))
        }
    };
    let h = dwrap.h.max(chip.map_or(0.0, |c| c.h));
    DayChrome { dnum: R { x, y, w, h }, dwrap, d, weeknum: wn, wx: chip, wx_b: chip_b }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DM16: FaceAt = FaceAt { adv: 9.6, ascent: 15.872, descent: 4.96, line_gap: 0.0 };

    #[test]
    fn mono_rounding_and_line_box() {
        assert_eq!(mono_adv(&DM16), 10.0);
        assert_eq!(line_box_h(&DM16), 21.0);
        assert_eq!(run_w(8, &DM16, 0.0), 80.0); // "100°/56°"
    }

    #[test]
    fn chip_shrinks_into_the_leftover_space_and_pins_right() {
        let cell = R { x: 0.0, y: 0.0, w: 97.28125, h: 160.0 };
        let day = FaceAt { adv: 12.0, ascent: 19.84, descent: 6.2, line_gap: 0.0 };
        let wn = FaceAt { adv: 7.5, ascent: 12.4, descent: 3.875, line_gap: 0.0 };
        let c = day_chrome(&DayChromeIn { cell, last_col: false, today: false, d_text: "15", weeknum_text: Some("W46"), chip: Some(("71°", "71°/0°")) }, &day, &wn, &DM16);
        assert_eq!(c.dwrap.w, 24.0 + 7.0 + 39.125);
        let wx = c.wx.unwrap();
        assert_eq!(wx.w, 88.28125 - 70.125 - 4.0); // 14.15625: content 70 does not fit
        assert_eq!(wx.x + wx.w, 4.0 + 88.28125);
        assert_eq!(c.wx_b.unwrap().w, 30.0); // the <b> keeps its run width under the clip
    }

    #[test]
    fn min_tier_hides_the_chip() {
        assert!(chrome_tier("min").wx_px.is_none());
        assert_eq!(chrome_tier("compact").wx_px, Some(16.0));
    }
}
