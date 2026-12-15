//! `cal_autofit` — `calendar-layout-finish.js:applyDayEventListFit` ported. The JS pipeline is
//! prepare -> measure (clientHeight/offsetHeight = T2 Measure seam inputs) -> apply; the measured
//! `heights`/`available`/`moreH` arrive here as plain numbers exactly like C4a's width oracle, so
//! this function is pure. `finishCalendarDayEvents` passes `gap = calendarFlexGap(evlist)`
//! (rowGap of the first evlist).
#[derive(Clone, Debug)]
pub struct FitInput {
    pub total: usize,          // evlist.dataset.totalEvents (candidate rows produced)
    pub cap: usize,            // evlist.dataset.cap
    pub gap: Option<f64>,      // Number.isFinite(gap) ? gap : 0
    pub skip: bool,            // !total || !events.length
    pub available: f64,        // evlist.clientHeight
    pub heights: Vec<f64>,     // per-candidate offsetHeight
    pub more_h: f64,           // more row offsetHeight (0 when no more row)
    pub more_text0: String,    // more row textContent entering the fit (renderCalendar writes "+0 more";
                               // the JS never touches it in the skip/all-fit branches — C5c pipeline)
}

#[derive(Clone, Debug, PartialEq)]
pub struct FitOutput {
    pub vis: Vec<bool>, // per candidate: !autofit-hidden
    pub more_text: String,
    pub more_hidden: bool,
}

/// `applyDayEventListFit(item, gap)`. `has_more_row` = the more row exists (it is created only
/// when the cell had at least one candidate row).
pub fn apply_day_event_list_fit(inp: &FitInput, has_more_row: bool) -> FitOutput {
    if inp.skip {
        // prepare left candidate visibility untouched (they render visible); only the more row
        // gets force-hidden. In practice skip implies zero candidates, so `vis` is empty.
        return FitOutput { vis: vec![true; inp.heights.len()], more_text: inp.more_text0.clone(), more_hidden: true };
    }
    let cap = inp.cap.max(1);
    let limit = inp.heights.len().min(cap);
    let gap = inp.gap.filter(|g| g.is_finite()).unwrap_or(0.0);
    let available = inp.available;
    let heights = &inp.heights;
    let more_h = inp.more_h;

    let sum_heights = |n: usize| -> f64 {
        let mut h = 0.0;
        for i in 0..n {
            h += heights.get(i).copied().unwrap_or(0.0); // heights[i]||0
        }
        if n > 1 {
            h += gap * (n - 1) as f64;
        }
        h
    };

    let mut vis = vec![true; inp.heights.len()];
    let mut more_text = inp.more_text0.clone(); // untouched unless the "+N" branch rewrites it
    let mut more_hidden = true;

    if inp.total <= limit && sum_heights(inp.total) <= available {
        // Everything fits and the cap hid nothing: no "+N" row.
        for i in 0..vis.len() {
            vis[i] = i < inp.total;
        }
        return FitOutput { vis, more_text, more_hidden };
    }

    // Reserve one row for "+N more" before choosing visible events.
    let mut visible = 0usize;
    let max_visible = limit.min(inp.total).saturating_sub(1);
    for n in 0..=max_visible {
        let h = sum_heights(n) + more_h + if n > 0 { gap } else { 0.0 };
        if h <= available || n == 0 {
            visible = n;
        } else {
            break;
        }
    }
    // FX104 (owner rule): "+2 more" is the floor. A lone hidden event reads as a layout mistake
    // (it looks like it would fit where its "+1 more" line sits), so while two or more events are
    // showing, hide one more. "+1 more" stays only when the alternative would be no event at all.
    if has_more_row && inp.total.saturating_sub(visible) == 1 && visible >= 2 {
        visible -= 1;
    }
    for i in 0..vis.len() {
        vis[i] = i < visible;
    }
    if has_more_row {
        let hidden = inp.total.saturating_sub(visible);
        more_text = format!("+{} more", hidden);
        more_hidden = hidden == 0;
    }
    FitOutput { vis, more_text, more_hidden }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_fit_hides_nothing_and_more() {
        let o = apply_day_event_list_fit(&FitInput { total: 3, cap: 16, gap: Some(3.0), skip: false, available: 200.0, heights: vec![28.0, 28.0, 28.0], more_h: 22.0, more_text0: String::new() }, true);
        assert_eq!(o.vis, vec![true, true, true]);
        assert!(o.more_hidden);
    }
    #[test]
    fn reserves_more_row() {
        // available 100, gap 3: 2 rows = 28+28+3=59 <= 78(100-22); 3 rows = 90 > 78 -> visible 2.
        let o = apply_day_event_list_fit(&FitInput { total: 5, cap: 16, gap: Some(3.0), skip: false, available: 100.0, heights: vec![28.0; 5], more_h: 22.0, more_text0: String::new() }, true);
        assert_eq!(o.vis, vec![true, true, false, false, false]);
        assert_eq!(o.more_text, "+3 more");
        assert!(!o.more_hidden);
    }
    #[test]
    fn zero_visible_when_more_alone_overflows() {
        let o = apply_day_event_list_fit(&FitInput { total: 1, cap: 16, gap: Some(3.0), skip: false, available: 10.0, heights: vec![28.0], more_h: 22.0, more_text0: String::new() }, true);
        assert_eq!(o.vis, vec![false]);
        assert_eq!(o.more_text, "+1 more");
    }
    /// FX104: room for 3 of 4 (+ the more row) must read "+2 more" over 2 events, never "+1 more".
    #[test]
    fn never_plus_one_while_two_or_more_show() {
        // available 120, h 28, gap 3, more 22: 3 rows + more = 84+6+3+22 = 115 <= 120 -> 3 fit.
        let o = apply_day_event_list_fit(&FitInput { total: 4, cap: 16, gap: Some(3.0), skip: false, available: 120.0, heights: vec![28.0; 4], more_h: 22.0, more_text0: String::new() }, true);
        assert_eq!(o.vis, vec![true, true, false, false]);
        assert_eq!(o.more_text, "+2 more");
        assert!(!o.more_hidden);
    }
    /// FX104: "+1 more" survives when dropping one more would leave the cell with no event.
    #[test]
    fn plus_one_kept_when_only_one_event_shows() {
        // available 55: both = 59 > 55; 1 row + more = 28+3+22 = 53 <= 55 -> 1 visible of 2.
        let o = apply_day_event_list_fit(&FitInput { total: 2, cap: 16, gap: Some(3.0), skip: false, available: 55.0, heights: vec![28.0; 2], more_h: 22.0, more_text0: String::new() }, true);
        assert_eq!(o.vis, vec![true, false]);
        assert_eq!(o.more_text, "+1 more");
    }
}
