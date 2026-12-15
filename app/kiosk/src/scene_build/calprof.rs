//! FX31b — stage attribution for the calendar pass, and the per-cell item-run cache's counters.
//!
//! FX31a attributed the calendar section's rebuild to "`build_calendar_plan` + per-item paint
//! prep" without splitting the pass; this module makes the split measurable so the fix targets
//! the biggest slice instead of the guessed one. `bench_refresh` reads it through
//! [`take`] after each timed refresh and prints one row per stage.
//!
//! * `plan`   — `cal_events` + `build_calendar_plan` + `decorate_plan_with_wx` + the uid index
//!              (the serde_json `Value` tree for 35 cells and their candidates).
//! * `clamp`  — the per-cell chip-height loop (`chip_clamp` per candidate, `cal_clamp`).
//! * `decor`  — `DecorPlan::resolve` (seasonal-decal placements; `off` = no work).
//! * `emit`   — the row/cell/chip item emission (owner keys, style lookups, text runs, wrap).
//!   * `style`  — of which: the time spent inside `style_rep`/`cell_style`/`chip_style` lookups.
//! * `bars`   — `calspan::paint_bars`.
//! * `finish` — the `#calwrap::after` fade, `#snapback`, body bg + scene finish.
//!
//! Everything is an unconditional monotonic-clock read (ten per pass, ~250 ns together); the
//! per-lookup `style` timer is the only one that is gated, because it sits on the hottest path
//! (`calprof::on()` — set by `DASHGO_CAL_PROF=1`, which the benches always set).
use std::cell::RefCell;
use std::sync::OnceLock;
use std::time::Instant;

use crate::visual::styles::{PaintStyle, StyleTable};

/// Per-stage accumulators of the calendar pass (nanoseconds, last [`take`]).
#[derive(Default, Clone, Copy)]
pub struct Stages {
    pub plan: u64,
    pub clamp: u64,
    pub decor: u64,
    pub emit: u64,
    pub style: u64,
    pub bars: u64,
    pub finish: u64,
    /// Style lookups served, and cells served from the item-run cache (FX31b).
    pub style_calls: u64,
    pub cells: u64,
    pub cells_hit: u64,
}

thread_local! {
    static ACC: RefCell<Stages> = RefCell::new(Stages::default());
}

/// The stages a caller can mark.
#[derive(Clone, Copy)]
pub enum St {
    Plan,
    Clamp,
    Decor,
    Emit,
    Bars,
    Finish,
}

/// A start instant to hand back to [`mark`].
pub fn start() -> Instant {
    Instant::now()
}

/// Add one stage's elapsed time.
pub fn mark(st: St, t0: Instant) {
    let d = t0.elapsed().as_nanos() as u64;
    ACC.with(|a| {
        let mut s = a.borrow_mut();
        match st {
            St::Plan => s.plan += d,
            St::Clamp => s.clamp += d,
            St::Decor => s.decor += d,
            St::Emit => s.emit += d,
            St::Bars => s.bars += d,
            St::Finish => s.finish += d,
        }
    });
}

/// `true` when the per-lookup timer is worth paying (bench runs only).
pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| matches!(std::env::var("DASHGO_CAL_PROF").as_deref(), Ok("1") | Ok("yes")))
}

/// One style lookup's cost (only called when [`on`]).
pub fn style(ns: u64) {
    ACC.with(|a| {
        let mut s = a.borrow_mut();
        s.style += ns;
        s.style_calls += 1;
    });
}

/// One cell's cache outcome: served from the cached item run, or rebuilt.
pub fn cell(hit: bool) {
    ACC.with(|a| {
        let mut s = a.borrow_mut();
        s.cells += 1;
        if hit {
            s.cells_hit += 1;
        }
    });
}

/// Take (and clear) the accumulators of the passes since the last call.
pub fn take() -> Stages {
    ACC.with(|a| std::mem::take(&mut *a.borrow_mut()))
}

/// The same lookup `rowkeys::style_rep` performs, timed when [`on`] is set (the bench's
/// "style-lookup" slice of the emission stage). A drop-in for the plain function: `calendar.rs`
/// imports this under the name `style_rep`, so every owner-key resolution in the cell emission is
/// counted with no call-site change.
pub fn timed_style<'a>(t: &'a StyleTable, owner: &str, tag: &str, classes: &[&str], missing: &mut Vec<String>) -> Option<&'a PaintStyle> {
    if !on() {
        return super::rowkeys::style_rep(t, owner, tag, classes, missing);
    }
    let t0 = Instant::now();
    let r = super::rowkeys::style_rep(t, owner, tag, classes, missing);
    style(t0.elapsed().as_nanos() as u64);
    r
}
