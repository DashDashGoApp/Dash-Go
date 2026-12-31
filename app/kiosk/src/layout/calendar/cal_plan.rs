//! `cal_plan` — the DOM-decision half of `renderCalendar` (calendar-grid-rows.js) replayed
//! without a DOM: week rows (parity stripe, `--lanes`), span bars (classify/other, calc() styles,
//! continuation/time/title kids), day cells (today/sat/sun/other, `--cell-lanes`, dnum, iso
//! badge), and the candidate rows fed to the autofit seam (events + more row at its render-time
//! state). DOM mechanics that don't move layout (fragments, listeners, scroll restore, seasonal
//! decor = T5, wx chips: WX is null in the C5a fixtures, Lite cull = C5-follow-up) are documented
//! seams, not ported. Output is a serde_json::Value in the exact shape the recorder's DOM walker
//! serialized, so the replay test is a plain deep-equal.
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use serde_json::{json, Value};

use crate::time::tz::Zone;

use super::cal_cells::build_day_index;
use super::cal_dates::{add_days, js_round, local_month, start_of_day, start_of_week, DAY_MS};
use super::cal_sig::js_num;
use super::cal_spans::{build_span_layout, CalEvent};
use super::cal_walk::{self, cell_key, cell_value, CellIn, WalkCell, WalkCache};

pub const AUTOFIT_CANDIDATE_CAP: usize = 16; // calendar-grid.js:CALENDAR_AUTOFIT_CANDIDATE_CAP

pub struct PlanConfig {
    pub weeks_above: i64,
    pub weeks_below: i64,
    pub first_day_of_week: i64,
    pub show_iso: bool,
    pub clock24: bool,
    pub span_top: i64,   // --cell-head parsed (max(0, parseFloat||34))
    pub lane_step: i64,  // --spanbar-lane-step parsed (max(1, parseFloat||30))
}

pub(super) fn sorted_cls(tokens: &[&str]) -> String {
    let mut t: Vec<&str> = tokens.iter().copied().filter(|s| !s.is_empty()).collect();
    t.sort_unstable();
    t.join(" ")
}

/// Build the full renderCalendar decision tree for `today_ms` against `events`.
pub fn build_calendar_plan(z: &Zone, today_ms: i64, cfg: &PlanConfig, events: &[CalEvent]) -> Value {
    plan_rows(z, today_ms, cfg, events, None)
}

/// FX31c: the same tree with the per-cell PLAN cache serving (§`PlanCache`). Byte-identical to
/// [`build_calendar_plan`] — every cell either comes from the cache under a key that covers
/// everything its value is a function of, or is built by the SAME code path.
pub fn build_calendar_plan_cached(z: &Zone, today_ms: i64, cfg: &PlanConfig, events: &[CalEvent], cache: &mut PlanCache) -> Value {
    plan_rows(z, today_ms, cfg, events, Some(cache))
}

fn plan_rows(z: &Zone, today_ms: i64, cfg: &PlanConfig, events: &[CalEvent], mut cache: Option<&mut PlanCache>) -> Value {
    let today = start_of_day(z, today_ms);
    let first_week = add_days(z, start_of_week(z, today, cfg.first_day_of_week), -cfg.weeks_above * 7);
    let total_weeks = (cfg.weeks_above + 1 + cfg.weeks_below) as usize;
    let spans = build_span_layout(z, first_week, total_weeks, events);
    let day_index = build_day_index(z, events);
    let span_set: Vec<bool> = {
        let mut v = vec![false; events.len()];
        for &i in &spans.span_set {
            v[i] = true;
        }
        v
    };
    let today_month = local_month(z, today);

    // FX32a: walk every row up front. The plan cache's HITS still need each cell's `day_key` (their
    // own key reads the day index) plus the class/labels they re-push, so the walk was the hit
    // path's floor; `WalkCache` serves a whole row for one hash, keyed on its true inputs.
    let weeks: Vec<(i64, Rc<[WalkCell; 7]>)> = (0..total_weeks)
        .map(|w| {
            let week_start = add_days(z, first_week, (w as i64) * 7);
            let walk = match cache.as_deref_mut() {
                Some(c) => c.walk.row(z, week_start, today, cfg.show_iso),
                None => Rc::new(cal_walk::walk_week(z, week_start, today, cfg.show_iso)),
            };
            (week_start, walk)
        })
        .collect();

    let mut rows: Vec<Value> = Vec::new();
    for (w, (week_start, walk)) in weeks.iter().enumerate() {
        let week_start = *week_start;
        let mut row_cls = vec!["weekrow"];
        if (js_round(week_start as f64 / (7.0 * DAY_MS)) as i64) % 2 == 0 {
            row_cls.push("alt");
        }
        let wk = &spans.weeks[w];
        let mut bars: Vec<Value> = Vec::new();
        for it in &wk.items {
            let ev = &events[it.ev];
            // segOther: no covered day lands in the current month.
            let mut seg_other = true;
            for d in it.c0..=it.c1 {
                if local_month(z, add_days(z, week_start, d as i64)) == today_month {
                    seg_other = false;
                    break;
                }
            }
            let pay = super::cal_sig::pay_match(&ev.title);
            let cls_tok = if ev.cal_tag == "holiday" {
                ["spanbar", "holiday"].to_vec()
            } else if ev.cal_tag == "birthday" {
                ["spanbar", "birthday"].to_vec()
            } else if pay {
                ["spanbar", "pay"].to_vec()
            } else {
                ["spanbar"].to_vec()
            };
            let mut cls_tok = cls_tok;
            if seg_other {
                cls_tok.push("other");
            }
            let left = format!("calc({}% + 4px)", js_num(it.c0 as f64 / 7.0 * 100.0));
            let width = format!("calc({}% - 8px)", js_num((it.c1 - it.c0 + 1) as f64 / 7.0 * 100.0));
            let top = format!("{}px", cfg.span_top + (it.lane as i64) * cfg.lane_step);
            let blc = if ev.cal_color.is_empty() { "var(--accent)".to_string() } else { ev.cal_color.clone() };
            // fillSpanBar kids (DOM order); textContent fallback when no time/continuation parts
            // — C5e: the decision lives in ONE port (cal_spanbar) shared with the spanbar gate.
            let item = super::cal_spanbar::SpanBarItem {
                all_day: ev.all_day,
                start_ms: Some(ev.start_ms),
                end_ms: ev.end_ms,
                title: &ev.title,
                cont_l: it.cont_l,
                cont_r: it.cont_r,
            };
            let kids = super::cal_spanbar::content_kids_strings(&super::cal_spanbar::fill_span_bar(z, cfg.clock24, &item));
            bars.push(json!({
                "cls": sorted_cls(&cls_tok), "left": left, "width": width, "top": top,
                "c0": it.c0.to_string(), "c1": it.c1.to_string(), "blc": blc, "kids": kids,
            }));
        }

        let mut cells: Vec<Value> = Vec::new();
        for (i, wc) in walk.iter().enumerate() {
            let cell_lanes = wk.items.iter().fold(0i32, |m, it| if i as i32 >= it.c0 && (i as i32) <= it.c1 { m.max(it.lane + 1) } else { m });
            // events: DAY_INDEX lookup, span-bar members excluded (the same list the cell's value
            // is built from, so the cache key below is computed from exactly its inputs).
            let evs_on_day: Vec<usize> = day_index.get(&wc.day_key).cloned().unwrap_or_default();
            let cell_evs: Vec<usize> = evs_on_day.iter().copied().filter(|&e| !span_set[e]).collect();
            let cin = CellIn { z, w: wc, i, today, week_start, show_iso: cfg.show_iso, clock24: cfg.clock24, cell_lanes, cell_evs: &cell_evs, events };
            // FX31c: a hit re-pushes the Value a cold walk would have built (the key covers the
            // cell's date, the events projecting into it, the tier's span geometry and `today`).
            let ck = cache.as_ref().map(|_| cell_key(&cin));
            let cellv = match (cache.as_deref_mut(), ck) {
                (Some(c), Some(k)) => match c.get(k) {
                    Some(v) => v.clone(),
                    None => {
                        let v = cell_value(&cin);
                        c.put(k, v.clone());
                        v
                    }
                },
                _ => cell_value(&cin),
            };
            cells.push(cellv);
        }
        let lanes = if wk.items.is_empty() { "0".to_string() } else { wk.lane_count.to_string() };
        rows.push(json!({
            "cls": sorted_cls(&row_cls),
            "id": if (w as i64) == cfg.weeks_above { "currentweek" } else { "" },
            "lanes": lanes,
            "bars": bars,
            "cells": cells,
        }));
    }
    json!({ "rows": rows, "built": "1" })
}

/// FX31c: how many plan cells to keep (the dashboard shows 35; a day rollover and a week scroll
/// each present a fresh set — the same working-set reasoning as `calcell`'s 288 cell runs).
const PLAN_CAP: usize = 288;

/// The per-cell PLAN cache: the `plan` stage's `build_calendar_plan` + `decorate_plan_with_wx`
/// walk was FX31b's largest remaining calendar slice (0.3 ms rig / ~4 ms device, ~50 % of the
/// build). One entry per day cell, FIFO-capped, owned by the section builder (dropped with the
/// paint table, cleared by `invalidate`).
pub struct PlanCache {
    /// FX32a: the level under this one — the per-week-row day walk a HIT still had to recompute.
    pub walk: WalkCache,
    map: HashMap<u64, Value>,
    ring: VecDeque<u64>,
}

impl Default for PlanCache {
    fn default() -> Self {
        PlanCache { walk: WalkCache::new(), map: HashMap::new(), ring: VecDeque::new() }
    }
}

impl PlanCache {
    pub fn new() -> PlanCache {
        PlanCache::default()
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.ring.clear();
        self.walk.clear();
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Diagnostic: how many week rows the walk level remembers.
    pub fn walk_len(&self) -> usize {
        self.walk.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    fn get(&mut self, key: u64) -> Option<&Value> {
        use std::sync::atomic::Ordering::Relaxed;
        P_LOOKUPS.fetch_add(1, Relaxed);
        if !enabled() {
            return None;
        }
        let v = self.map.get(&key);
        if v.is_some() {
            P_HITS.fetch_add(1, Relaxed);
        }
        v
    }

    fn put(&mut self, key: u64, v: Value) {
        if !enabled() {
            return;
        }
        if self.map.insert(key, v).is_none() {
            self.ring.push_back(key);
            while self.ring.len() > PLAN_CAP {
                if let Some(old) = self.ring.pop_front() {
                    self.map.remove(&old);
                }
            }
        }
    }
}

static P_LOOKUPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static P_HITS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static P_OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `false` turns the plan cache into the base path (every cell rebuilt): the bench's A/B switch.
pub fn set_plan_cache_enabled(on: bool) {
    P_OFF.store(!on, std::sync::atomic::Ordering::Relaxed);
}

fn enabled() -> bool {
    !P_OFF.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether the plan cache (and therefore the walk level under it) is serving — `cal_walk`'s
/// `enabled()` asks, so the base path is one path.
pub(crate) fn plan_cache_enabled() -> bool {
    enabled()
}

/// `(lookups, hits)` since the process started — the gate's non-vacuity evidence.
pub fn plan_cache_stats() -> (u64, u64) {
    use std::sync::atomic::Ordering::Relaxed;
    (P_LOOKUPS.load(Relaxed), P_HITS.load(Relaxed))
}

/// `calendarLayoutSignature`'s pure inputs combined (todayKey..profile minus scroll size): the
/// native renderer decides "rebuild?" with this. `font`/`decor`/`profile` are the runtime tokens.
pub fn calendar_layout_signature(z: &Zone, today_ms: i64, cfg: &PlanConfig, events: &[CalEvent], font: &str, decor: &str, profile: &str, wx_sig: &str) -> String {
    let today_key = super::cal_dates::local_date_key(z, start_of_day(z, today_ms));
    let mut ev_sig_parts: Vec<super::cal_sig::SigEvent> = Vec::new();
    for e in events {
        ev_sig_parts.push(super::cal_sig::SigEvent {
            start_ms: e.start_ms,
            end_ms: e.end_ms,
            title_len: e.title.chars().count(),
            uid_len: e.uid_len,
            cal_name_len: e.cal_name_len,
            owner_len: e.sig_owner_len(),
            all_day: e.all_day,
        });
    }
    let ev_sig = super::cal_sig::calendar_event_signature(&ev_sig_parts);
    [
        today_key.as_str(),
        &cfg.weeks_above.to_string(),
        &cfg.weeks_below.to_string(),
        &cfg.first_day_of_week.to_string(),
        &AUTOFIT_CANDIDATE_CAP.to_string(),
        if cfg.show_iso { "1" } else { "0" },
        if cfg.clock24 { "1" } else { "0" },
        font,
        decor,
        profile,
        &ev_sig,
        wx_sig,
    ]
    .join("|")
}
