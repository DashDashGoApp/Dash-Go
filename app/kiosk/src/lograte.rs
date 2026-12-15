//! Session-log rate limiting for the diagnostics that print once per EVENT.
//!
//! The kiosk's runtime channel IS stdout (the launcher redirects it into the session log), and the
//! `SCENE`/`DATA`/`STATS` lines are the product's telemetry. A handful of the error lines are on the
//! frame/poll path, though: one line per refused write, per failed poll, per reconnect attempt. A
//! backend that is down then grows the log at frame or poll rate, which costs SD writes on a device
//! whose log is a file, and buries the line that explains the outage.
//!
//! [`Limiter`] is the rule FX78 applies to those sites: the FIRST occurrence prints immediately, and
//! after that at most ONE summary line per [`WINDOW_MS`] that says how many were swallowed, so the log
//! keeps the first line, the rate and the total and never grows faster than a line a minute.
//!
//! The clock is a plain `u64` passed in, so a test drives the window without sleeping and the
//! production call sites use [`now_ms`] (monotonic since the first call, never the wall clock — a
//! NTP step must not silence a burst or re-print it).
use std::sync::Mutex;
use std::time::Instant;

/// The reporting window: one summary line per minute per site.
pub const WINDOW_MS: u64 = 60_000;

/// First-occurrence + one-summary-per-window gate for ONE log site.
pub struct Limiter {
    /// Start of the window the last printed line opened; `None` until the first print.
    last: Option<u64>,
    /// Lines swallowed since that print.
    suppressed: u32,
}

impl Default for Limiter {
    fn default() -> Self {
        Limiter::new()
    }
}

impl Limiter {
    pub const fn new() -> Limiter {
        Limiter { last: None, suppressed: 0 }
    }

    /// `Some(n)` = print now, where `n` is how many lines were swallowed since the previous print
    /// (0 for the first line of a burst); `None` = swallow this one. A clock that goes backwards
    /// counts as "still inside the window": the log must never be silenced by a clock step.
    pub fn due(&mut self, now_ms: u64) -> Option<u32> {
        match self.last {
            None => {
                self.last = Some(now_ms);
                self.suppressed = 0;
                Some(0)
            }
            Some(t) if now_ms.saturating_sub(t) < WINDOW_MS => {
                self.suppressed = self.suppressed.saturating_add(1);
                None
            }
            Some(_) => {
                let n = std::mem::take(&mut self.suppressed);
                self.last = Some(now_ms);
                Some(n)
            }
        }
    }

    /// Lines swallowed in the window so far (the counter a test reads).
    pub fn suppressed(&self) -> u32 {
        self.suppressed
    }
}

/// Milliseconds since the first call, monotonic (FX78: a `u64` the limiter can compare).
pub fn now_ms() -> u64 {
    static T0: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Print `line` — the message WITHOUT the count — at most once per [`WINDOW_MS`] per `slot`. The
/// summary form appends `(+N more in the last 60 s)`; the first line of a burst prints unchanged, so
/// the first occurrence is never delayed.
///
/// A poisoned slot still prints (the same recovery the message-store slot uses): a log line must not
/// be the thing that panics a frame.
pub fn throttle(slot: &Mutex<Limiter>, line: impl FnOnce() -> String) {
    if let Some(text) = throttle_at(slot, now_ms(), line) {
        println!("{text}");
        let _ = std::io::Write::flush(&mut std::io::stdout());
    }
}

/// The same gate with an explicit clock — what a test and a fake-clock loop use.
pub fn throttle_at(slot: &Mutex<Limiter>, now_ms: u64, line: impl FnOnce() -> String) -> Option<String> {
    let n = slot.lock().unwrap_or_else(|e| e.into_inner()).due(now_ms)?;
    let text = line();
    Some(if n == 0 { text } else { format!("{text} (+{n} more in the last {} s)", WINDOW_MS / 1000) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FX78-2: the rule is first occurrence + one summary per window, and the summary carries the
    /// count of what it swallowed. A flood of N lines inside one window is TWO lines in the log.
    #[test]
    fn a_flood_is_the_first_line_then_one_summary_per_window() {
        let mut l = Limiter::new();
        assert_eq!(l.due(1_000), Some(0), "the first occurrence prints at once, unchanged");
        for t in 1_001..5_000 {
            assert_eq!(l.due(t), None, "every repetition inside the window is swallowed");
        }
        assert_eq!(l.due(WINDOW_MS + 1_000), Some(3_999), "the summary counts the window's swallows");
        assert_eq!(l.suppressed(), 0, "the count resets with the summary");
        assert_eq!(l.due(WINDOW_MS + 1_001), None);
        assert_eq!(l.due(2 * WINDOW_MS + 1_000), Some(1), "the next window reports only its own");
    }

    /// A clock that steps BACKWARDS (an NTP correction read through a non-monotonic source) must not
    /// re-open the window: without the guard the log would flood again on every repeat.
    #[test]
    fn a_backwards_clock_does_not_reopen_the_window() {
        let mut l = Limiter::new();
        assert_eq!(l.due(50_000), Some(0));
        assert_eq!(l.due(40_000), None);
        assert_eq!(l.due(0), None);
        assert_eq!(l.due(50_000 + WINDOW_MS), Some(2));
    }

    /// The formatted line: unchanged first, then the count appended (what the session log shows).
    #[test]
    fn the_summary_line_carries_the_count() {
        let slot = Mutex::new(Limiter::new());
        let line = || "LISTSYNC connect failed: refused".to_string();
        assert_eq!(throttle_at(&slot, 10, line).as_deref(), Some("LISTSYNC connect failed: refused"));
        assert_eq!(throttle_at(&slot, 11, line), None);
        assert_eq!(throttle_at(&slot, 12, line), None);
        assert_eq!(
            throttle_at(&slot, 10 + WINDOW_MS, line).as_deref(),
            Some("LISTSYNC connect failed: refused (+2 more in the last 60 s)")
        );
    }
}