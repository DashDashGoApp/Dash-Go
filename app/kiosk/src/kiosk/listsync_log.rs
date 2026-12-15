//! FX78 — the three LISTSYNC lines that can print at RECONNECT rate, through
//! [`crate::lograte`] (first occurrence, then one summary a minute).
//!
//! These are the crate's `src/kiosk/listsync.rs:157,165,221` diagnostics. The loop backs off
//! 1 s → 30 s, so a server that is down turns three lines per attempt into a log that grows for as
//! long as the outage lasts; the first line still prints immediately, so nothing is lost — what the
//! limiter removes is the repeat rate. Kept here (rather than as `static`s inside `listsync.rs`)
//! because that file is at the 400-line guard.
use std::sync::Mutex;

use crate::lograte::{self, Limiter};

fn connect() -> &'static Mutex<Limiter> {
    static SLOT: Mutex<Limiter> = Mutex::new(Limiter::new());
    &SLOT
}
fn ended() -> &'static Mutex<Limiter> {
    static SLOT: Mutex<Limiter> = Mutex::new(Limiter::new());
    &SLOT
}
fn refetch() -> &'static Mutex<Limiter> {
    static SLOT: Mutex<Limiter> = Mutex::new(Limiter::new());
    &SLOT
}

/// `LISTSYNC connect failed` — once per minute under a reconnect storm.
pub fn connect_failed(e: &dyn std::fmt::Display) {
    lograte::throttle(connect(), || format!("LISTSYNC connect failed: {e}"));
}

/// `LISTSYNC stream ended` — one line per session that ends, summarised past the first per minute.
pub fn stream_ended(reason: &str) {
    lograte::throttle(ended(), || format!("LISTSYNC stream ended: {reason}"));
}

/// `LISTSYNC dock refetch failed` — the debounced refetch, at most once a minute of failures.
pub fn refetch_failed(e: &dyn std::fmt::Display) {
    lograte::throttle(refetch(), || format!("LISTSYNC dock refetch failed: {e}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FX78-2: the production entry point really is behind the limiter — three failed connects inside
    /// one window leave TWO swallowed, i.e. one printed line (the first), not three.
    #[test]
    fn a_reconnect_storm_prints_one_line_per_window() {
        for i in 0..3 {
            connect_failed(&format!("refused #{i}"));
        }
        let swallowed = connect().lock().unwrap_or_else(|e| e.into_inner()).suppressed();
        assert_eq!(swallowed, 2, "the first line printed, the other two were counted into the summary");
    }
}
