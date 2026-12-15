//! `cal_geom` — CSS-derived geometry for the calendar chrome (week rows, 1fr day-cell grid,
//! span-bar lanes, cell event layer insets), the pieces of `renderCalendar` output that CSS
//! owns. Validated against two WebKitGTK 2.52.6 captures in `tests/layout_cal_boxes.rs`:
//! the live-page display list (`fixtures/main.json`, 1920x1080) and the synthetic-scene
//! geometry capture (`fixtures/layout/webkit_cal_geom_1024x600.json`, compact tier).
//! Rules proven there (same ones the C2/C3 gates pinned, from GridTrackSizingAlgorithm.cpp):
//! LayoutUnit = 1/64 px with raw truncation; fr tracks run the f64 leftover loop; a
//! `calc(p% ± vpx)` string round-trips through CSSOM at 6 decimals, then WebKit sums
//! `p × container_LU ± v × 64` in a double and truncates ONCE.

/// LayoutUnit: 1/64 CSS px (LayoutUnit.h — the double ctor truncates `value*64` raw).
pub const LPU: f64 = 64.0;

/// Truncate a CSS-px double to the layout grid (WebKit rounds positions via LayoutUnit).
pub fn trunc64(px: f64) -> f64 {
    (px * LPU).trunc() / LPU
}

/// CSSOM round trip: `el.style.left = "calc(" + (c0/7*100) + "% + 4px)"` serializes the number
/// at 6 decimals (rounded, trailing zeros trimmed) and WebKit re-parses THAT string.
pub fn cssom6(x: f64) -> f64 {
    format!("{:.6}", x).parse::<f64>().unwrap()
}

/// `repeat(7,1fr)` (and `repeat(3,1fr)`) track widths per WebKit 2.52.6 GridTrackSizingAlgorithm
/// (skill dashgo-webkit-layout-parity): iterate in f64 — `frShare = F + leftover;
/// t = (frShare*64) as int (trunc); leftover = max(frShare - t/64, 0)`. `usable_px` must itself
/// be on the LU grid. Never simplify to integer remainder math: whether the last track lands
/// +1/64 above the floor is f64 boundary noise WebKit reproduces deterministically.
pub fn fr_tracks(usable_px: f64, n: usize) -> Vec<f64> {
    let usable_lu = (usable_px * LPU).trunc();
    let f = usable_lu / LPU / (n as f64);
    let mut leftover = 0.0f64;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let fr_share = f + leftover;
        let t = (fr_share * LPU).trunc() as i64;
        leftover = (fr_share - (t as f64) / LPU).max(0.0);
        out.push((t as f64) / LPU);
    }
    out
}

/// Cumulative x offsets of `fr_tracks` widths starting at `x0` (also LU-exact doubles).
pub fn fr_edges(x0: f64, tracks: &[f64]) -> Vec<f64> {
    let mut x = (x0 * LPU).trunc();
    let mut out = vec![x / LPU];
    for t in tracks {
        x += (t * LPU).trunc();
        out.push(x / LPU);
    }
    out
}

/// `.spanbar` inline styles are `calc((k/7*100)% + 4px)` / `calc((w/7*100)% - 8px)` against the
/// `.weekrow` width (the row is the containing block). Sum in LU doubles, truncate once.
pub fn calc_offset(pct: f64, container_px: f64, offset_px: f64) -> f64 {
    let v_lu = cssom6(pct) / 100.0 * (container_px * LPU) + offset_px * LPU;
    v_lu.trunc() / LPU
}

/// Per-tier calendar tokens from `css/dashboard/responsive.css` (`--cell-head`,
/// `--spanbar-lane-step`, and the `--rowheight: clamp(min, pref, max)` bound pair, where pref =
/// `--dash-rowheight-preference`).
pub struct TierTokens {
    pub cell_head: f64,
    pub lane_step: f64,
    pub row_min: f64,
    pub row_max: f64,
}

pub fn tier_tokens(fit: &str) -> TierTokens {
    match fit {
        "xl" => TierTokens { cell_head: 40.0, lane_step: 33.0, row_min: 150.0, row_max: 300.0 },
        "compact" => TierTokens { cell_head: 30.0, lane_step: 27.0, row_min: 132.0, row_max: 168.0 },
        "dense" => TierTokens { cell_head: 27.0, lane_step: 24.0, row_min: 104.0, row_max: 132.0 },
        "min" => TierTokens { cell_head: 26.0, lane_step: 23.0, row_min: 96.0, row_max: 116.0 },
        // "base" is the :root/base tier (also the fallback for unset data-fit).
        _ => TierTokens { cell_head: 34.0, lane_step: 30.0, row_min: 150.0, row_max: 280.0 },
    }
}

/// `--rowheight: clamp(var(--tier-rowheight-min), var(--dash-rowheight-preference), max)`.
pub fn row_height(t: &TierTokens, preference_px: f64) -> f64 {
    t.row_min.max(preference_px).min(t.row_max)
}

/// `.daycell .evlist` absolute layer: `left:4px; right:4px; top:var(--cell-head); bottom:4px`.
/// Absolute insets resolve against the cell's PADDING box, so a `.daycell` border-right (1px on
/// every column except `:last-child`) shrinks the layer: `w = cell_w - 8 - border_right`.
/// Captures prove both variants exactly (main.json col3 chip = cellw-9; last-column chip = w-8).
pub fn evlist_box(cell_x: f64, cell_y: f64, cell_w: f64, cell_h: f64, head: f64, border_right: bool) -> (f64, f64, f64, f64) {
    (cell_x + 4.0, cell_y + head, cell_w - 8.0 - if border_right { 1.0 } else { 0.0 }, cell_h - head - 4.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fr_loop_matches_captured_uniform_cells() {
        // 681px / 7 (compact capture) and 1537px / 7 (main.json) both measured 6226/64 and
        // 14052/64 LU per track.
        assert_eq!(fr_tracks(681.0, 7)[0], 6226.0 / 64.0);
        assert_eq!(fr_tracks(1537.0, 7)[0], 14052.0 / 64.0);
    }
    #[test]
    fn cssom6_matches_serialized_percents() {
        assert_eq!(cssom6(2.0 / 7.0 * 100.0), 28.571429);
        assert_eq!(cssom6(5.0 / 7.0 * 100.0), 71.428571);
        assert_eq!(cssom6(0.0), 0.0);
        assert_eq!(cssom6(100.0), 100.0);
    }
}
