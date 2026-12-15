//! FX31b — what the LAST sectioned pass actually rebuilt, per section.
//!
//! The partial-refresh log line (`kiosk/refresh.rs`) printed `items=<n>` for the whole SPLICED
//! scene — 1131 on the live document — which reads like a full-page rebuild on every refresh and
//! sent a previous chunk hunting for one. The spliced count is honest but useless for "what did
//! this refresh rebuild"; the sectioned builder knows exactly that, one runner at a time, so it
//! publishes the per-section item counts here and the log prints the dirty ones.
//!
//! A plain thread-local: the frame loop is single-threaded and the bench drives it on the test
//! thread, so no lock and no ordering assumption beyond "read it after the refresh returned".
use std::cell::RefCell;

use super::sections::SECTIONS;

thread_local! {
    static LAST: RefCell<[usize; 9]> = const { RefCell::new([0; 9]) };
}

/// Forget the previous pass's counts (called at the top of every sectioned run).
pub fn reset() {
    LAST.with(|l| *l.borrow_mut() = [0; 9]);
}

/// One section rebuilt its item run with `n` items.
pub fn note(idx: usize, n: usize) {
    LAST.with(|l| {
        if let Some(s) = l.borrow_mut().get_mut(idx) {
            *s = n;
        }
    });
}

/// The last pass's per-section rebuilt item counts, in scene (splice) order. Sections that were
/// not rebuilt read 0 (they kept their previous run).
pub fn last() -> Vec<(&'static str, usize)> {
    LAST.with(|l| SECTIONS.iter().copied().zip(l.borrow().iter().copied()).collect())
}
