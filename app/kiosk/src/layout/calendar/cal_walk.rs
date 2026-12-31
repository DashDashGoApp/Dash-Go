//! `cal_walk` — FX32a: the per-cell day WALK, and the per-cell plan body it feeds.
//!
//! `build_calendar_plan`'s cell construction has two halves. The first — the cell's class string,
//! day label `d`, iso-week badge `wn` and `day_key` — is a function of the cell's calendar
//! position, `today` and `show_iso` alone: no event, no span, no per-pass data. FX31c's per-cell
//! PLAN cache left exactly that walk on the hit path (a hit still needs `day_key` to read the day
//! index, plus the class/labels it re-pushes), so it gets its own level: [`WalkCache`], keyed on
//! `(week_start, today, show_iso)`, one entry per week row.
//!
//! The second half — event rows, `tot`, `+N more` — is [`cell_value`], still keyed by the plan
//! cache's per-cell key, which covers the walk's fields as well; the two levels can never
//! disagree. `decorate_plan_with_wx` stays outside both (weather moves per pass).
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use serde_json::{json, Value};

use crate::time::tz::Zone;

use super::cal_cells::{cell_display_rows, group_title, RowRef};
use super::cal_dates::{add_days, get_day, local_date, local_date_key, local_month, same_day};
use super::cal_plan::{sorted_cls, AUTOFIT_CANDIDATE_CAP};
use super::cal_sig::{fmt_time, iso_week_label, month_short};
use super::cal_spans::CalEvent;

/// One cell's event-independent walk product: precisely what `plan_rows` recomputed per cell
/// (`cls` = `sorted_cls` of the day-class tokens, `d` = the day label, `wn` = the iso badge on the
/// row's first cell, `day_key` = the day index key) plus the day it describes (the plan cache's
/// own key hashes it).
#[derive(Clone)]
pub struct WalkCell {
    pub day: i64,
    pub cls: String,
    pub d: String,
    pub wn: Option<String>,
    pub day_key: String,
}

/// Walk one week row: the 7 cells starting at local midnight `week_start`.
///
/// The walk reads exactly three inputs: `week_start` (the date arithmetic AND the iso badge's
/// clock), `today` (only through `cls`: the "today" token, and "other" via the month compare) and
/// `show_iso` (the only `PlanConfig` field the walk reads — `first_day_of_week`/`weeks_above`
/// reach it only through `week_start`; `span_top`/`lane_step`/`weeks_below` affect bars and the row
/// count, never a cell).
pub fn walk_week(z: &Zone, week_start: i64, today: i64, show_iso: bool) -> [WalkCell; 7] {
    let today_month = local_month(z, today);
    let wn = if show_iso { Some(iso_week_label(z, week_start)) } else { None };
    std::array::from_fn(|i| {
        let day = add_days(z, week_start, i as i64);
        let dow = get_day(z, day);
        let mut tok = vec!["daycell"];
        if same_day(z, day, today) {
            tok.push("today");
        }
        if dow == 6 {
            tok.push("sat");
        } else if dow == 0 {
            tok.push("sun");
        }
        if local_month(z, day) != today_month {
            tok.push("other");
        }
        let date = local_date(z, day);
        let d = if date == 1 {
            format!("{} {}", month_short(local_month(z, day)), date)
        } else {
            date.to_string()
        };
        WalkCell { day, cls: sorted_cls(&tok), d, wn: if i == 0 { wn.clone() } else { None }, day_key: local_date_key(z, day) }
    })
}

/// How many week rows to keep: the dashboard shows 13, and the gate's day-rotation arm walks
/// today, +1 and +2 before returning to today — three grids, each keyed on its own `today`, so
/// 32 rows (2.5 grids) let the third grid evict the rows the return pass is about to ask for
/// (FIFO pops the oldest, which is exactly the next lookup) and no repeated day is ever served.
/// 3 × 13 + 1 covers that sequence and a week scroll on top of it.
pub const WALK_CAP: usize = 40;

/// The per-week-row WALK cache, one level under `PlanCache`. A hit is an `Rc` clone instead of
/// ~8 zone conversions and three string allocations per cell; the row is shared, never mutated.
#[derive(Default)]
pub struct WalkCache {
    map: HashMap<u64, Rc<[WalkCell; 7]>>,
    ring: VecDeque<u64>,
}


impl WalkCache {
    pub fn new() -> WalkCache {
        WalkCache::default()
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.ring.clear();
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// The walked row for `(week_start, today, show_iso)` — served, or walked and remembered.
    pub fn row(&mut self, z: &Zone, week_start: i64, today: i64, show_iso: bool) -> Rc<[WalkCell; 7]> {
        use std::sync::atomic::Ordering::Relaxed;
        W_LOOKUPS.fetch_add(1, Relaxed);
        if !enabled() {
            return Rc::new(walk_week(z, week_start, today, show_iso));
        }
        let key = walk_key(week_start, today, show_iso);
        if let Some(v) = self.map.get(&key) {
            W_HITS.fetch_add(1, Relaxed);
            return Rc::clone(v);
        }
        let v: Rc<[WalkCell; 7]> = Rc::new(walk_week(z, week_start, today, show_iso));
        self.map.insert(key, Rc::clone(&v));
        self.ring.push_back(key);
        while self.ring.len() > WALK_CAP {
            if let Some(old) = self.ring.pop_front() {
                self.map.remove(&old);
            }
        }
        v
    }
}

/// The walk's whole input set. `week_start` is load-bearing beyond the date arithmetic: it is the
/// iso badge's clock, so two rows of one grid (`today` and `show_iso` equal) must never share an
/// entry. `today` is load-bearing for `cls` alone — intra-day passes are byte-identical with or
/// without it, and the pass it corrupts is the first one after midnight (the day-rotation arm).
fn walk_key(week_start: i64, today: i64, show_iso: bool) -> u64 {
    let mut h = DefaultHasher::new();
    week_start.hash(&mut h);
    today.hash(&mut h);
    show_iso.hash(&mut h);
    h.finish()
}

static W_LOOKUPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static W_HITS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static W_OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `false` recomputes the walk per row (the pre-FX32a path): the bench's A/B switch. The plan
/// cache being off implies this cache is off too (the base path must stay one path).
pub fn set_walk_cache_enabled(on: bool) {
    W_OFF.store(!on, std::sync::atomic::Ordering::Relaxed);
}

/// `DASHGO_FX32A_NOWALK=1` is the same switch from the environment — the rig A/B's sub-lever, so a
/// sibling-owned bench binary can take it without a code edit (NOPLAN's shape).
fn enabled() -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    if W_OFF.load(Relaxed) || !super::cal_plan::plan_cache_enabled() {
        return false;
    }
    static ENV_OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    !*ENV_OFF.get_or_init(|| std::env::var("DASHGO_FX32A_NOWALK").is_ok())
}

/// `(lookups, hits)` since the process started — the gate's non-vacuity evidence.
pub fn walk_cache_stats() -> (u64, u64) {
    use std::sync::atomic::Ordering::Relaxed;
    (W_LOOKUPS.load(Relaxed), W_HITS.load(Relaxed))
}

/// One day cell's plan inputs: its walk product (`cls`/`d`/`wn`/`day_key`, all precomputed), the
/// week state its value reads, and the identity of the events projecting into it.
#[derive(Clone, Copy)]
pub struct CellIn<'a> {
    pub z: &'a Zone,
    pub w: &'a WalkCell,
    pub i: usize,
    pub today: i64,
    pub week_start: i64,
    pub show_iso: bool,
    pub clock24: bool,
    pub cell_lanes: i32,
    pub cell_evs: &'a [usize],
    pub events: &'a [CalEvent],
}

/// One cell's plan entry — the body `build_calendar_plan` always ran, unchanged (FX32a only moved
/// the walk OUT of it; FX31c only decides who calls it).
pub(crate) fn cell_value(c: &CellIn<'_>) -> Value {
    let CellIn { z, w, clock24, cell_lanes, cell_evs, events, .. } = *c;
    let rows_ref: Vec<RowRef> = cell_display_rows(events, cell_evs, &|e| events[e].cal_color.clone());
    let tot = rows_ref.len();
    let candidates = tot.min(AUTOFIT_CANDIDATE_CAP);
    let mut ev_json: Vec<Value> = Vec::new();
    for r in rows_ref.iter().take(candidates) {
        match r {
            RowRef::Event(ei) => {
                let ev = &events[*ei];
                let pay = super::cal_sig::pay_match(&ev.title);
                let mut tok = vec!["ev"];
                if ev.cal_tag == "holiday" {
                    tok.push("holiday");
                } else if ev.cal_tag == "birthday" {
                    tok.push("birthday");
                } else if pay {
                    tok.push("pay");
                }
                let blc = if ev.cal_color.is_empty() { "var(--accent)".to_string() } else { ev.cal_color.clone() };
                let mut kids = Vec::new();
                if !ev.all_day {
                    kids.push(format!("t:{}", fmt_time(z, clock24, ev.start_ms)));
                }
                let title = if ev.title.is_empty() { "(no title)".to_string() } else { ev.title.clone() };
                kids.push(format!("etitle:{}", title));
                ev_json.push(json!({ "cls": sorted_cls(&tok), "blc": blc, "kids": kids }));
            }
            RowRef::Group { owner, label, count, color, .. } => {
                let kids = vec![format!("etitle:{}", group_title(label, *count)), "appgroup-hint:Open".to_string()];
                // `dataset.appOwner` (`calendar-grid-rows.js:108`) is DOM-only for the PAINTER, but
                // the tap needs it: `showAppCalendarGroupPopup(day,rowData)` routes on `rowData.owner`,
                // and the painted title is CLAMPED (`"Chores · 1"` -> `"Cho"` in a narrow cell), so the
                // owner cannot be read back off the text. `own` carries it to the key writer.
                ev_json.push(json!({ "cls": sorted_cls(&["ev", "appcalgroup"]), "blc": color, "own": owner, "kids": kids }));
            }
        }
    }
    let more = if tot > 0 { Some(json!({ "text": "+0 more", "hidden": true })) } else { None };
    json!({
        "cls": w.cls,
        "cl": if cell_lanes > 0 { cell_lanes.to_string() } else { String::new() },
        "cs": if cell_lanes > 0 { Some(cell_lanes.to_string()) } else { None },
        "d": w.d,
        "wn": w.wn,
        "tot": tot.to_string(),
        "cap": AUTOFIT_CANDIDATE_CAP.to_string(),
        "evs": ev_json,
        "more": more,
    })
}

/// A cell's plan identity: its date and `today`, the tier's span geometry that sets its lane count
/// and clock (`cell_lanes`, `i`, `week_start` for the iso badge, `show_iso`), and the IDENTITY of
/// every event that projects into it — the fields `cell_value` reads and no others (an event's
/// `desc`/`location` are not here because the plan never sees them). Unchanged by FX32a: the walk
/// cache is a level UNDER this key, so it can only serve a value this key would have rebuilt.
pub(crate) fn cell_key(c: &CellIn<'_>) -> u64 {
    let mut h = DefaultHasher::new();
    for v in [c.w.day, c.today, c.week_start] {
        v.hash(&mut h);
    }
    (c.i as u64).hash(&mut h);
    c.show_iso.hash(&mut h);
    c.clock24.hash(&mut h);
    c.cell_lanes.hash(&mut h);
    c.cell_evs.len().hash(&mut h);
    for &ei in c.cell_evs {
        let ev = &c.events[ei];
        ev.start_ms.hash(&mut h);
        ev.end_ms.hash(&mut h);
        ev.all_day.hash(&mut h);
        ev.title.hash(&mut h);
        ev.cal_tag.hash(&mut h);
        ev.cal_color.hash(&mut h);
        ev.owner_raw.hash(&mut h);
    }
    h.finish()
}
