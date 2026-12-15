//! `cal_spans_fit` — the span-offset pass of the fit pipeline (`calendar-grid-spans.js`) ported.
//! After `renderCalendar`, the fit pipeline batches reset → collect → apply: every `.evlist`
//! whose cell is crossed by span lanes gets `margin-top` cleared and `--cell-span-offset` set so
//! the absolute event layer starts just under the real span stack. All inputs are values the
//! port already computes or measures: the per-cell lane count (dataset.cellLanes, `cal_spans`),
//! the measured rendered bar heights (the T2/C3 measure seam — same rule as `clientHeight`/
//! `offsetHeight` inputs in `cal_autofit`; `resetCalendarSpanOffsets` forces the rows live first,
//! so heights are the settled single-or-multi-line boxes), the CSS head, and the evlist top that
//! `cal_geom::evlist_box` already derives. JS `Math.ceil` is ported as ceil directly (the
//! measured offset is always an integer px here, so the ceil is exact in replay).
use serde_json::json;

pub struct BarGeom {
    pub c0: i32,
    pub c1: i32,
    pub top: f64,
    pub height: f64,
}

/// Per-cell result for one week row (cells with no crossing lanes carry offset 0 and are not
/// applied by the JS either).
pub struct CellSpanOffset {
    pub cell: usize, // column index 0..6
    pub offset: f64, // px written into --cell-span-offset
}

/// `collectCalendarSpanOffsets` for one week row. `cell_lane_counts` is the dataset.cellLanes
/// per cell (0 when the cell has no lane). `evlist_top` is the evlist top relative to the row,
/// i.e. the CSS `top: var(--cell-head)` origin after `resetCalendarSpanOffsets` (margin 0).
pub fn collect_span_offsets(bars: &[BarGeom], cell_lane_counts: &[usize], evlist_top: f64) -> Vec<CellSpanOffset> {
    let mut out = Vec::new();
    if bars.is_empty() || cell_lane_counts.is_empty() {
        return out;
    }
    for (idx, &lanes) in cell_lane_counts.iter().enumerate() {
        if lanes == 0 {
            continue; // JS: if(!evlist || +(cell.dataset.cellLanes||0)<=0) return;  // usizes: <=0 is ==0
        }
        let mut span_bottom = 0.0f64;
        for b in bars {
            if (idx as i32) < b.c0 || (idx as i32) > b.c1 {
                continue;
            }
            let bottom = b.top + b.height;
            if bottom > span_bottom {
                span_bottom = bottom;
            }
        }
        let offset = if span_bottom != 0.0 { (span_bottom + 2.0 - evlist_top).ceil().max(0.0) } else { 0.0 };
        out.push(CellSpanOffset { cell: idx, offset });
    }
    out
}

/// The `--cell-span-offset` value per cell of a row as CSS (0 cells render `0px` after reset,
/// untouched cells have no inline value — the recorder's computed-style read returns "0px" for
/// both; this mirrors the applied value used by `cal_geom::evlist_box` + margin-top).
pub fn offsets_css(row_offsets: &[CellSpanOffset]) -> Vec<String> {
    (0..7)
        .map(|c| row_offsets.iter().find(|o| o.cell == c).map(|o| format!("{}px", o.offset as i64)).unwrap_or_else(|| "0px".to_string()))
        .collect()
}

/// JSON projection for the recorder's DOM dump (evlist `--cell-span-offset` + marginTop).
pub fn offsets_json(row_offsets: &[CellSpanOffset]) -> Vec<serde_json::Value> {
    offsets_css(row_offsets).iter().map(|v| json!({"spanOffset": v, "marginTop": ""})).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zero_lane_cells_untouched() {
        assert!(collect_span_offsets(&[], &[0, 0], 30.0).is_empty());
        let bars = vec![BarGeom { c0: 1, c1: 3, top: 57.0, height: 29.0 }];
        let out = collect_span_offsets(&bars, &[0, 2, 1, 1, 0], 30.0);
        assert_eq!(out.iter().map(|o| (o.cell, o.offset)).collect::<Vec<_>>(), vec![(1, 58.0), (2, 58.0), (3, 58.0)]);
    }
}
