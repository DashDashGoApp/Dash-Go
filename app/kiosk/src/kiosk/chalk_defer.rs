//! F27b-3 — the CHALKBOARD-only deferral of dashboard work (`deferDashboardWork`).
//!
//! 1.5.26 separates two things that the `pauseWhileOpen` setting covers (`config-defaults.js:89`,
//! shipped **true**):
//!
//! * the **hold** ([`crate::kiosk::pause`]) — the clock TEXT and the message rotation stop for
//!   EVERY surface (`clock.js:25-26`, `messages-core.js:275-277`);
//! * the **deferral** (this module) — the heavier background work is parked, but ONLY while the
//!   CHALKBOARD is up, because a full-screen drawing surface would paint over it anyway:
//!   `chalkboardFocusActive()` is `CONFIG.pauseWhileOpen !== false && chalkboardIsOpen()`
//!   (`map-interactive.js:21-23`) and nothing else. `deferDashboardWork(key, fn)` (`:24-28`)
//!   returns true — work parked — for that surface only; `runOrDeferDashboardWork` (`:29-32`) runs
//!   the work at once everywhere else.
//!
//! `DASH_DEFERRED_WORK` is a `Map`: ONE entry per key, so a later deferral of the same key
//! REPLACES the earlier one. That is the whole "however many minutes were missed, the catch-up
//! runs once" rule. `flushDeferredDashboardWork` (`:33-40`) runs each parked task ONCE, staggered
//! `i*80` ms, and `resumeUiAfterOverlay` (`:49-54`) calls it after `clockResyncTimer()`, i.e. on
//! the closing frame.
//!
//! ## The keys, and what each one is natively
//!
//! | 1.5.26 key | where | native |
//! |---|---|---|
//! | `minute-visuals` | `boot.js:124` (`visualMinute`, `:110-123`) | [`MINUTE`] — the once-a-minute pass and the local-day rollover render inside [`crate::kiosk::frame_clock::tick`] |
//! | `weather-day-rollover` | `boot.js:120` | NOT modelled as its own kind: the native midnight rollover never refetched weather, deferred or not, so a rollover catches up its render only (see the residuals below) |
//! | `calendar-refresh` | `boot.js:14` | [`DATA`] — the refresh deadline in [`crate::kiosk::refresh::Pickup`] |
//! | `weather-refresh` | `boot.js:15` | [`DATA`] (same deadline pair) |
//! | `alerts-refresh` | `boot.js:17` | [`DATA`] — the alerts ride `/api/weather` in the same snapshot |
//! | `calendar-render` / `weather-render` / `alerts-render` | `event-cache.js:163`, `weather.js:47-88`, `settings-alerts.js:40-88` | the adoption itself: the loop rebuilds the scene from the payload, which IS the render, so a finished fetch is not adopted while parked |
//!
//! The three data keys collapse into ONE: the kiosk loader is a single combined snapshot
//! (`host::Loader` -> one `DashboardData` with calendar, weather and alerts), so one parked fetch
//! satisfies all three and `flushDeferredDashboardWork`'s `i*80` ms stagger has nothing left to
//! stagger — the catch-up is one frame. `checkDisplaySleep()` (`boot.js:125`) is NOT deferred:
//! it is the last line of the same 60 s interval, outside `visualMinute`, and the native 60 s
//! check ([`crate::kiosk::dsleep_wire`]) likewise never consults this latch.
//!
//! Not mapped here (reported as residuals): `weather-day-rollover` (`boot.js:120` — the native
//! midnight rollover does not refetch, so the deferral has nothing to park for it and the
//! non-deferred and deferred paths agree), `compliments-refresh` (`boot.js:54`), `compliment-fit`
//! (`:61`), `device-health` (`:105`) and `oauth-display` (`oauth-display.js:77`) — the native
//! kiosk has no such timers (messages and device health arrive on the data snapshot, the OAuth
//! poll is event-driven).
//!
//! ## This module
//! The latch only: [`Latch::step`] once per frame with the surface answer, [`Latch::park`] while
//! it holds, [`Latch::take`] once per parked kind on the closing frame. Nothing here paints.

/// `minute-visuals` — the 60 s pass (`boot.js:110-124`): night dim + burn-in shift
/// (`applyNightDim(); updateStale(); applyPixelShift(); checkTheme()`) AND the day rollover's own
/// render (`renderCalendar(); renderAgenda();`). 1.5.26 keeps both inside the ONE `visualMinute`
/// body, so one native kind is exactly right: the rollover's day detection lives in the same pass
/// (`lastDay` is only written there), which is why a midnight under the chalkboard is not rolled
/// until the catch-up.
pub const MINUTE: u8 = 1 << 0;

/// `calendar-refresh` / `weather-refresh` / `alerts-refresh` (`boot.js:14-17`) — the native
/// refresh deadlines, one combined fetch.
pub const DATA: u8 = 1 << 1;

/// 1.5.26's `DASH_DEFERRED_WORK` + `chalkboardFocusActive()` for the native loop.
///
/// The loop steps it once per frame (in [`crate::kiosk::frame_pause::hold`], next to the surface
/// test), reads [`Latch::holding`] where 1.5.26's callers ask `deferDashboardWork` — the clock
/// pass and the fetch pickup — and calls [`Latch::take`] on the frame the surface closes.
#[derive(Clone, Copy, Debug, Default)]
pub struct Latch {
    holding: bool,
    /// the kinds parked during this visit (`DASH_DEFERRED_WORK`)
    parked: u8,
    /// the kinds still owed a run after the close (`flushDeferredDashboardWork`'s tasks)
    flush: u8,
}

impl Latch {
    pub fn new() -> Latch {
        Latch::default()
    }

    /// One frame. `active` is `chalkboardFocusActive()` (`map-interactive.js:21-23`). The
    /// chalkboard closing queues the parked kinds for a back-to-back flush; reopening before the
    /// flush runs would re-park them (1.5.26's `flushDeferredDashboardWork` returns early while
    /// the chalkboard is focus-active, `:34`).
    pub fn step(&mut self, active: bool) {
        if active {
            self.holding = true;
            return;
        }
        if self.holding {
            self.holding = false;
            self.flush |= self.parked;
            self.parked = 0;
        }
    }

    /// True while the chalkboard is focus-active: 1.5.26's `deferDashboardWork` returns true.
    pub fn holding(&self) -> bool {
        self.holding
    }

    /// `DASH_DEFERRED_WORK.set(key, fn)` — one entry per key, so a repeat within the visit is a
    /// no-op (the later task REPLACES the earlier one; the kinds are already collapsed).
    pub fn park(&mut self, kinds: u8) {
        if self.holding {
            self.parked |= kinds;
        }
    }

    /// `flushDeferredDashboardWork`: this kind runs ONCE for the whole visit. True exactly on the
    /// frames after the close where that run is still owed.
    pub fn take(&mut self, kind: u8) -> bool {
        let owed = self.flush & kind != 0;
        self.flush &= !kind;
        owed
    }

    /// Diagnostics/tests: is any catch-up still owed?
    pub fn flushing(&self) -> bool {
        self.flush != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_visit_parks_one_task_per_key_and_flushes_it_once() {
        let mut l = Latch::new();
        l.step(false);
        assert!(!l.holding() && !l.flushing(), "no chalkboard: nothing parked");
        l.park(MINUTE);
        assert!(!l.flushing(), "parking outside a visit is a no-op");
        // the chalkboard opens; three minutes pass
        for _ in 0..3 {
            l.step(true);
            assert!(l.holding());
            l.park(MINUTE);
        }
        assert!(!l.take(MINUTE), "nothing is flushed WHILE the chalkboard is up (`:34`)");
        // the close
        l.step(false);
        assert!(!l.holding() && l.flushing());
        assert!(l.take(MINUTE), "the visit's one catch-up");
        assert!(!l.take(MINUTE), "and only once, however many minutes were missed");
        assert!(!l.flushing());
        // the next close with nothing parked owes nothing
        l.step(false);
        assert!(!l.flushing() && !l.take(MINUTE));
    }

    #[test]
    fn kinds_are_independent() {
        let mut l = Latch::new();
        l.step(true);
        l.park(MINUTE | DATA);
        l.step(false);
        assert!(l.take(DATA), "the data key");
        assert!(!l.take(DATA), "and only once");
        assert!(l.take(MINUTE), "the minute key is untouched by the data flush");
        assert!(!l.flushing());
        assert!(!l.take(MINUTE) && !l.take(DATA), "both drained");
    }
}
