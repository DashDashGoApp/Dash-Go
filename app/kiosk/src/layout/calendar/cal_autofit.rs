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
    pub one_line: Vec<f64>,    // the same rows with their title cut to one line (empty = cannot shrink)
    pub more_h: f64,           // more row offsetHeight (0 when no more row)
    pub more_text0: String,    // more row textContent entering the fit (renderCalendar writes "+0 more";
                               // the JS never touches it in the skip/all-fit branches — C5c pipeline)
}

#[derive(Clone, Debug, PartialEq)]
pub struct FitOutput {
    pub vis: Vec<bool>, // per candidate: !autofit-hidden
    pub heights: Vec<f64>, // per candidate: the height it is drawn at
    pub more_text: String,
    pub more_hidden: bool,
}

/// `applyDayEventListFit(item, gap)`. `has_more_row` = the more row exists (it is created only
/// when the cell had at least one candidate row).
pub fn apply_day_event_list_fit(inp: &FitInput, has_more_row: bool) -> FitOutput {
    if inp.skip {
        // prepare left candidate visibility untouched (they render visible); only the more row
        // gets force-hidden. In practice skip implies zero candidates, so `vis` is empty.
        return FitOutput { vis: vec![true; inp.heights.len()], heights: inp.heights.clone(), more_text: inp.more_text0.clone(), more_hidden: true };
    }
    let cap = inp.cap.max(1);
    let limit = inp.heights.len().min(cap);
    let gap = inp.gap.filter(|g| g.is_finite()).unwrap_or(0.0);
    let available = inp.available;
    let full = &inp.heights;
    let one: Vec<f64> = full.iter().enumerate().map(|(i, h)| inp.one_line.get(i).map_or(*h, |o| h.min(*o))).collect();
    let more_h = inp.more_h;

    let sum = |heights: &[f64], n: usize| -> f64 {
        let mut h = 0.0;
        for i in 0..n {
            h += heights.get(i).copied().unwrap_or(0.0); // heights[i]||0
        }
        if n > 1 {
            h += gap * (n - 1) as f64;
        }
        h
    };
    // `show(n, room)`: the first n rows, titles cut to one line from the last row up and only
    // until they fit. A crowded day gives up second title lines before it hides an event.
    let show = |n: usize, room: f64| -> (Vec<bool>, Vec<f64>) {
        let mut heights = full.clone();
        for i in (0..n.min(full.len())).rev() {
            if sum(&heights, n) <= room {
                break;
            }
            heights[i] = one[i];
        }
        ((0..full.len()).map(|i| i < n).collect(), heights)
    };

    if inp.total <= limit && sum(&one, inp.total) <= available {
        // Everything fits and the cap hid nothing: no "+N" row.
        let (vis, heights) = show(inp.total, available);
        return FitOutput { vis, heights, more_text: inp.more_text0.clone(), more_hidden: true };
    }

    // Reserve one row for "+N more" before choosing visible events.
    let mut visible = 0usize;
    let max_visible = limit.min(inp.total).saturating_sub(1);
    for n in 0..=max_visible {
        let h = sum(&one, n) + more_h + if n > 0 { gap } else { 0.0 };
        if h <= available || n == 0 {
            visible = n;
        } else {
            break;
        }
    }
    let (vis, heights) = show(visible, available - more_h - gap);
    let mut more_text = inp.more_text0.clone(); // untouched unless the "+N" branch rewrites it
    let mut more_hidden = true;
    if has_more_row {
        let hidden = inp.total.saturating_sub(visible);
        more_text = format!("+{} more", hidden);
        more_hidden = hidden == 0;
    }
    FitOutput { vis, heights, more_text, more_hidden }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_fit_hides_nothing_and_more() {
        let o = apply_day_event_list_fit(&FitInput { total: 3, cap: 16, gap: Some(3.0), skip: false, available: 200.0, heights: vec![28.0, 28.0, 28.0], one_line: vec![], more_h: 22.0, more_text0: String::new() }, true);
        assert_eq!(o.vis, vec![true, true, true]);
        assert!(o.more_hidden);
    }
    #[test]
    fn reserves_more_row() {
        // available 100, gap 3: 2 rows = 28+28+3=59 <= 78(100-22); 3 rows = 90 > 78 -> visible 2.
        let o = apply_day_event_list_fit(&FitInput { total: 5, cap: 16, gap: Some(3.0), skip: false, available: 100.0, heights: vec![28.0; 5], one_line: vec![], more_h: 22.0, more_text0: String::new() }, true);
        assert_eq!(o.vis, vec![true, true, false, false, false]);
        assert_eq!(o.more_text, "+3 more");
        assert!(!o.more_hidden);
    }
    #[test]
    fn zero_visible_when_more_alone_overflows() {
        let o = apply_day_event_list_fit(&FitInput { total: 1, cap: 16, gap: Some(3.0), skip: false, available: 10.0, heights: vec![28.0], one_line: vec![], more_h: 22.0, more_text0: String::new() }, true);
        assert_eq!(o.vis, vec![false]);
        assert_eq!(o.more_text, "+1 more");
    }
    /// Room for 3 of 4 (+ the more row) shows all 3: "+1 more" is allowed (owner rule since 2.1.2,
    /// replacing 2.0.0's "+2 more" floor, which hid an event that fitted).
    #[test]
    fn every_event_that_fits_shows_above_plus_one() {
        // available 120, h 28, gap 3, more 22: 3 rows + more = 84+6+3+22 = 115 <= 120 -> 3 fit.
        let o = apply_day_event_list_fit(&FitInput { total: 4, cap: 16, gap: Some(3.0), skip: false, available: 120.0, heights: vec![28.0; 4], one_line: vec![], more_h: 22.0, more_text0: String::new() }, true);
        assert_eq!(o.vis, vec![true, true, true, false]);
        assert_eq!(o.more_text, "+1 more");
        assert!(!o.more_hidden);
    }
    #[test]
    fn plus_one_when_only_one_event_shows() {
        // available 55: both = 59 > 55; 1 row + more = 28+3+22 = 53 <= 55 -> 1 visible of 2.
        let o = apply_day_event_list_fit(&FitInput { total: 2, cap: 16, gap: Some(3.0), skip: false, available: 55.0, heights: vec![28.0; 2], one_line: vec![], more_h: 22.0, more_text0: String::new() }, true);
        assert_eq!(o.vis, vec![true, false]);
        assert_eq!(o.more_text, "+1 more");
    }

    fn crowded(total: usize, available: f64, heights: &[f64], one_line: &[f64]) -> FitOutput {
        apply_day_event_list_fit(&FitInput { total, cap: 16, gap: Some(3.0), skip: false, available, heights: heights.to_vec(), one_line: one_line.to_vec(), more_h: 25.0, more_text0: String::new() }, true)
    }
    /// The same four cases, with the same numbers, run against the browser code in
    /// `app/tests/calendar-crowded-day-smoke.mjs`.
    #[test]
    fn a_crowded_day_shortens_titles_before_hiding_events() {
        let (two, one) = ([50.0, 28.0, 50.0, 50.0], [28.0; 4]);
        // Roomy: nothing changes.
        let o = crowded(4, 187.0, &two, &one);
        assert_eq!((o.heights, o.more_hidden), (two.to_vec(), true));
        // 187 needed, 170 there: only the LAST two-line title is cut.
        let o = crowded(4, 170.0, &two, &one);
        assert_eq!((o.vis, o.heights, o.more_hidden), (vec![true; 4], vec![50.0, 28.0, 50.0, 28.0], true));
        // Exactly four one-line rows.
        let o = crowded(4, 121.0, &two, &one);
        assert_eq!((o.vis, o.heights, o.more_hidden), (vec![true; 4], vec![28.0; 4], true));
        // One px less: "+1 more" is allowed, and the shown rows shrink only as needed.
        let o = crowded(4, 120.0, &two, &one);
        assert_eq!((o.vis, o.more_text.as_str()), (vec![true, true, true, false], "+1 more"));
        assert_eq!(o.heights[..3], [28.0; 3]);
    }
}
