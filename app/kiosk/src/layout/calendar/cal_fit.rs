//! `cal_fit` — T3(C5c) port of the calendar auto-fit PIPELINE that composes the already-ported
//! pieces: the span-offset pass (`cal_spans_fit::collect_span_offsets`, from
//! `calendar-grid-spans.js`) feeds every cell's measured event-list box into
//! `cal_autofit::apply_day_event_list_fit`, exactly as `runCalendarFitPipeline` /
//! `finishCalendarDayEvents` (`calendar-grid.js:94-106,77-93` + `calendar-layout-finish.js`) do.
//!
//! DOM-read seam (recorded per phase by `tools/recorder/cal_fit_cases.mjs`; the Rust seam asks
//! for the same quantities):
//!   1. reset  (rAF#1, writes only): every evlist -> marginTop cleared, --cell-span-offset=0px.
//!   2. collect (rAF#1-scheduled read tick): `#calscroll .weekrow` list; per row that has >=1 bar
//!      and >=1 cell: row getBoundingClientRect().top; per bar: dataset.c0, dataset.c1,
//!      getBoundingClientRect().bottom; per cell: dataset.cellLanes, and for lanes>0 cells the
//!      evlist getBoundingClientRect().top (== cell top + `--cell-head`, offsets just reset).
//!   3. apply (writes): updates push marginTop="" + --cell-span-offset=<offset>px.
//!   4. finish (rAF#3-scheduled): getComputedStyle(first evlist).rowGap (calendarFlexGap);
//!      prepare per evlist: dataset.totalEvents; measure per non-skip evlist: clientHeight,
//!      per candidate offsetHeight, more-row offsetHeight; apply per non-skip: dataset.cap.
//! The CSS coupling the order encodes: calendar.css pins `.daycell .evlist` at
//! `top:var(--cell-head); bottom:4px` and calendar.css:135 consumes the offset as
//! `margin-top:var(--cell-span-offset)`, so each applied px pushes the box down AND shrinks its
//! clientHeight by exactly that px (clamped at 0) before the event rows are measured.
use super::cal_autofit::{apply_day_event_list_fit, FitInput};
use super::cal_geom::tier_tokens;
use super::cal_spans_fit::{BarGeom, collect_span_offsets};

/// Plan side of one day cell (the datasets renderCalendar writes): lane count gates the offset
/// push, total/cap drive the fit decision. Candidate count = `measures.heights.len()`.
#[derive(Clone, Debug)]
pub struct CellPlan {
    pub lanes: usize,
    pub total: usize,
    pub cap: usize,
}
#[derive(Clone, Debug)]
pub struct RowPlan {
    pub cells: Vec<CellPlan>,
}

/// Measure side of one span bar: c0/c1 mirror the plan's span-item datasets (dataset.c0/c1 read
/// in the collect phase); `top`/`height` are the measured rendered rect, row-relative (the same
/// T2/C3 measure seam that supplies offsetHeight — resetCalendarSpanOffsets forces rows live
/// first, so these are the settled single-or-multi-line boxes).
#[derive(Clone, Debug)]
pub struct BarMeasure {
    pub c0: i32,
    pub c1: i32,
    pub top: f64,
    pub height: f64,
}
/// Measure side of one day cell: `evlist_h0` = evlist clientHeight with offset 0; `heights` =
/// per-candidate offsetHeight; `more_h` = more-row offsetHeight.
#[derive(Clone, Debug)]
pub struct CellMeasure {
    pub evlist_h0: f64,
    pub heights: Vec<f64>,
    /// The same rows with the title cut to one line (`cal_clamp::one_line_height`); empty = the
    /// caller offers no shortening (a replayed capture).
    pub one_line: Vec<f64>,
    pub more_h: f64,
}
#[derive(Clone, Debug)]
pub struct RowMeasure {
    pub bars: Vec<BarMeasure>,
    pub cells: Vec<CellMeasure>,
}

/// Final per-cell pipeline state: applied --cell-span-offset, candidate visibility, more row,
/// and the bottom of the visible event content (offset push + rows + gaps + more row) measured
/// from the evlist's offset-0 top. FX107 decor seam: `cell_facts` compares this against the
/// decal zone — calendar.css pins `.daycell .evlist` at `bottom:4px`, so the evlist bottom sits
/// 4px above the cell padding-box bottom (the same coupling the JS measurement uses).
#[derive(Clone, Debug, PartialEq)]
pub struct CellFit {
    pub offset: f64,
    pub vis: Vec<bool>,
    /// The height each row is drawn at; below `CellMeasure::heights` = its title is one line.
    pub heights: Vec<f64>,
    pub more_text: String,
    pub more_hidden: bool,
    pub content_bottom: f64,
}

/// `requestCalendarLayoutFit` gate (calendar-grid.js:112): the pipeline runs unless the layout
/// signature is unchanged AND the caller did not force. The caller stores `sig` as the new
/// `last_sig` whenever this returns true (calendar-grid.js:115).
pub fn should_refit(sig: &str, last_sig: &str, force: bool) -> bool {
    force || sig != last_sig
}

/// The composed pipeline for one render: span-bar offsets (tier's `--cell-head` as the evlist
/// collect-phase top origin) -> per-cell available height (clientHeight shrinks by the offset,
/// clamped at 0) -> `apply_day_event_list_fit` for every cell with the shared flex `gap`.
pub fn fit_calendar(plan: &[RowPlan], measures: &[RowMeasure], tier: &str, gap: Option<f64>) -> Vec<Vec<CellFit>> {
    let head = tier_tokens(tier).cell_head;
    let mut out = Vec::with_capacity(plan.len());
    for (rp, rm) in plan.iter().zip(measures.iter()) {
        let bars: Vec<BarGeom> = rm.bars.iter().map(|b| BarGeom { c0: b.c0, c1: b.c1, top: b.top, height: b.height }).collect();
        let lanes: Vec<usize> = rp.cells.iter().map(|c| c.lanes).collect();
        let offs = collect_span_offsets(&bars, &lanes, head);
        let mut row = Vec::with_capacity(rp.cells.len());
        for (ci, cp) in rp.cells.iter().enumerate() {
            let offset = offs.iter().find(|o| o.cell == ci).map_or(0.0, |o| o.offset);
            let m = &rm.cells[ci];
            let available = (m.evlist_h0 - offset).max(0.0);
            let skip = cp.total == 0 || m.heights.is_empty(); // prepareDayEventListForMeasure
            let has_more = cp.total > 0; // renderCalendar creates the more row iff total > 0
            let f = apply_day_event_list_fit(
                &FitInput {
                    total: cp.total,
                    cap: cp.cap,
                    gap,
                    skip,
                    available,
                    heights: m.heights.clone(),
                    one_line: m.one_line.clone(),
                    more_h: m.more_h,
                    more_text0: if has_more { "+0 more".to_string() } else { String::new() },
                },
                has_more,
            );
            // FX107: bottom of the visible content, offset-0-evlist-top relative — rows stack
            // from the box top with the shared flex gap; a visible "+N more" row adds gap + more_h.
            let more_vis = !f.more_hidden && !f.more_text.is_empty();
            let gapv = gap.filter(|g| g.is_finite()).unwrap_or(0.0);
            let n_vis = f.vis.iter().filter(|v| **v).count();
            let mut extent = 0.0;
            if n_vis > 0 {
                for i in 0..n_vis {
                    extent += f.heights.get(i).copied().unwrap_or(0.0);
                }
                extent += gapv * (n_vis - 1) as f64;
                if more_vis {
                    extent += gapv + m.more_h;
                }
            } else if more_vis {
                extent = m.more_h;
            }
            row.push(CellFit { offset, vis: f.vis, heights: f.heights, more_text: f.more_text, more_hidden: f.more_hidden, content_bottom: offset + extent });
        }
        out.push(row);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cp(lanes: usize, total: usize, cap: usize) -> CellPlan {
        CellPlan { lanes, total, cap }
    }
    fn cm(evlist_h0: f64, heights: &[f64], more_h: f64) -> CellMeasure {
        CellMeasure { evlist_h0, heights: heights.to_vec(), one_line: vec![], more_h }
    }
    #[test]
    fn refit_gate_matrix() {
        assert!(!should_refit("a", "a", false)); // unchanged sig, no force: pipeline must NOT run
        assert!(should_refit("a", "a", true)); // force overrides the signature gate
        assert!(should_refit("b", "a", false)); // any signature change re-runs it
    }
    #[test]
    fn offsets_shrink_available() {
        // base tier: bar (top 34, h 24) over cell 1 -> offset ceil(34+24+2-34)=26;
        // h0 120 -> available 94: n=2 fits (84), n=3 misses (115) -> 2 rows + "+3 more",
        // where at offset 0 (available 120) n=3 fits (115) -> 3 rows + "+2 more".
        let plan = vec![RowPlan { cells: vec![cp(0, 0, 16), cp(1, 5, 16)] }];
        let meas = vec![RowMeasure {
            bars: vec![BarMeasure { c0: 1, c1: 1, top: 34.0, height: 24.0 }],
            cells: vec![cm(100.0, &[], 0.0), cm(120.0, &[28.0; 5], 22.0)],
        }];
        let out = fit_calendar(&plan, &meas, "base", Some(3.0));
        assert_eq!(out[0][1].offset, 26.0);
        assert_eq!(out[0][1].vis, vec![true, true, false, false, false]);
        assert_eq!(out[0][1].more_text, "+3 more");
        assert_eq!(out[0][1].content_bottom, 110.0); // 26 + (28+28+3) + 3+22
        // no bars -> offset 0 -> one more row fits.
        let meas0 = vec![RowMeasure { bars: vec![], cells: meas[0].cells.clone() }];
        let o0 = fit_calendar(&plan, &meas0, "base", Some(3.0));
        assert_eq!(o0[0][1].vis, vec![true, true, true, false, false]);
        assert_eq!(o0[0][1].more_text, "+2 more");
        assert_eq!(o0[0][1].content_bottom, 115.0); // 0 + (28*3+3*2) + 3+22
    }
    #[test]
    fn client_height_never_negative() {
        let plan = vec![RowPlan { cells: vec![cp(2, 1, 16)] }];
        let meas = vec![RowMeasure {
            bars: vec![BarMeasure { c0: 0, c1: 0, top: 64.0, height: 24.0 }], // offset 56 > h0 40
            cells: vec![cm(40.0, &[28.0], 22.0)],
        }];
        let out = fit_calendar(&plan, &meas, "base", Some(3.0));
        assert_eq!(out[0][0].offset, 56.0);
        assert_eq!(out[0][0].vis, vec![false]);
        assert_eq!(out[0][0].more_text, "+1 more");
        assert_eq!(out[0][0].content_bottom, 78.0); // 56 + more row 22 (no visible rows)
    }
}
