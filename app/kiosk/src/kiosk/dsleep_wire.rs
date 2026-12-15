//! T6-wire — the display-sleep v2 client and the lifecycle, wired into the live frame loop.
//!
//! Three pieces of 1.5.26 meet here, in the order the browser runs them:
//!
//! 1. **the 60 s check** — `setInterval(… checkDisplaySleep(), 60000)` (`boot.js:125`) drives
//!    `checkDisplaySleep()` (`settings-display-sleep.js:106-138`), which posts `/api/display/off`
//!    when the clock enters the scheduled window and `/api/display/on` when it leaves. Native: a
//!    [`Wire::tick`] call gated on an absolute 60 s deadline, only when a control port exists
//!    (no server, no display to sleep). `ctrl_open` is passed `false`: the Control console is
//!    not built natively (follow-up), so the `CTRL_OPEN` guard (:134) has no source.
//! 2. **the wake interaction** — `bindDisplayWakeReconciliation()` (:97-104) listens for
//!    `touchstart`/`pointerdown`/`keydown` with `{capture:true,passive:true}` and calls
//!    `noteDisplayWakeInteraction()` (:88-96). Native: [`Wire::interact`] at the top of the
//!    event loop, **before** every other handler (capture phase). The listeners are `passive`,
//!    i.e. they never call `preventDefault()` — so the touch that wakes the screen **still
//!    reaches the dashboard**: it is a wake AND a click, not a swallow. Nothing here consumes
//!    the event.
//! 3. **the suspend/resume pair** — audit §3 maps `visibilitychange` onto display sleep
//!    (`settings-idle-scroll.js:186-196` for the idle timers, `lifecycle::Lifecycle` for the
//!    hook participants). Native: [`Wire::poll`] reads the machine's state every frame and
//!    drives `Lifecycle::suspend` when the screen is OFF (`complete_off` succeeded) and
//!    `Lifecycle::resume` when it is back (`complete_on`/wake). Resume re-arms every idle lane
//!    (`IdleReturn::set_visible(true, …)`), which is the JS `visible → reconcile()` — the
//!    rebase that keeps an hour-long sleep from firing an overdue return on the first
//!    post-resume pump.
//!
//! `AppState.sleeping` / `sleep_pending_off` (`input::key_state`) are mirrored here on every
//! poll so `key_surfaces::display_sleep_wake` (the keydown path of the same JS listener) can
//! fire; the frame loop does not own an `AppState`, so the mirror is the seam.
//!
//! Reconciled (`take_reconcile`) => the loop does a full rebuild + repaint and re-fetches data
//! at once: the native stand-in for `reconcileDisplayWake()`'s `renderCalendar(); renderAgenda();
//! loadWeather(); applyNightDim(); updateStale(); applyPixelShift(); checkTheme();` (:19-31).
use std::sync::{Arc, Mutex, MutexGuard};

use super::displaysleep::{self, Clock, DisplaySleep, Pending};
use super::idle_return::IdleReturn;
use super::lifecycle::Lifecycle;
use super::regions;
use super::summary::Summary;
use crate::data::dsleeptype::DisplaySleepPrefs;
use crate::data::model::Settings;
use crate::input::key_state::sleep_mirror;
use crate::time::tz::{LocalTime, Zone};

/// `setInterval(…, 60000)` — `boot.js:125`.
pub const TICK_MS: u64 = 60_000;

/// What one [`Wire::step`] did to the frame.
pub struct Step {
    /// A reconcile was consumed: the loop rebuilds, repaints everything and refetches.
    pub full_paint: bool,
}

/// The machine state after one poll.
pub struct Poll {
    /// The display went OFF on this poll (a suspend was driven).
    pub suspended: bool,
    /// The display came back on this poll (a resume was driven).
    pub resumed: bool,
}

/// The loop's single display-sleep owner: the shared machine, the resolved schedule, the tick
/// deadline and the port. Created once per run (`frame::run`), stepped once per loop wake.
pub struct Wire {
    state: Arc<Mutex<DisplaySleep>>,
    prefs: DisplaySleepPrefs,
    sched: displaysleep::Schedule,
    port: Option<u16>,
    /// Absolute host ms of the next 60 s evaluation (None = no port, never ticks).
    next: Option<u64>,
}

fn lock(state: &Mutex<DisplaySleep>) -> MutexGuard<'_, DisplaySleep> {
    state.lock().unwrap_or_else(|e| e.into_inner()) // a panicked poster must not wedge the screen
}

/// The JS `new Date()` half of `displaySleepInScheduledRange` (:36-39): local hour/minute.
pub fn clock_at(zone: &Zone, epoch_ms: i64) -> Clock {
    let t: LocalTime = zone.local(epoch_ms);
    Clock::at(t.hour, t.min)
}

impl Wire {
    /// A run with no settings yet: display sleep DISABLED (the shipped default), the first
    /// evaluation one interval after boot. `port: None` disables every effect.
    pub fn new(now_ms: u64, port: Option<u16>) -> Wire {
        let prefs = DisplaySleepPrefs::default();
        Wire {
            state: Arc::new(Mutex::new(DisplaySleep::new())),
            sched: prefs.schedule(),
            prefs,
            port,
            next: port.map(|_| now_ms + TICK_MS),
        }
    }

    /// The loop's wake-up for the next evaluation (None while there is no port).
    pub fn next_tick(&self) -> Option<u64> {
        self.next
    }

    /// Adopt a settings payload (D41: resolved once per payload, not per frame). The machine
    /// itself reacts to a changed `[enabled|off|on]` signature in its next `tick` (:108-111).
    pub fn sync(&mut self, s: &Settings) {
        let prefs = DisplaySleepPrefs::from_settings(s);
        if prefs == self.prefs {
            return;
        }
        self.sched = prefs.schedule();
        self.prefs = prefs;
    }

    /// The resolved schedule (tests/telemetry).
    pub fn schedule(&self) -> &displaysleep::Schedule {
        &self.sched
    }

    /// `checkDisplaySleep()` on the 60 s cadence. Returns true when this call ran the check.
    pub fn tick(&mut self, now: u64, epoch_ms: i64, zone: &Zone) -> bool {
        let (Some(port), Some(due)) = (self.port, self.next) else { return false };
        if now < due {
            return false;
        }
        self.next = Some(now + TICK_MS);
        // ctrl_open: no native Control console yet — documented follow-up, always false.
        displaysleep::spawn_tick(&self.state, &self.sched, clock_at(zone, epoch_ms), false, port);
        true
    }

    /// `noteDisplayWakeInteraction()` (:88-96) from the capture-phase listeners (:97-104).
    /// Returns true when a corrective `on` was posted (the touch raced an in-flight `off`).
    pub fn interact(&mut self, epoch_ms: i64, zone: &Zone) -> bool {
        let Some(port) = self.port else { return false };
        displaysleep::spawn_interaction(&self.state, &self.sched, clock_at(zone, epoch_ms), port)
    }

    /// Consume the one-shot wake reconcile (:13, :19-31).
    pub fn take_reconcile(&mut self) -> bool {
        lock(&self.state).take_reconcile()
    }

    /// Mirror the machine into `AppState` and drive `Lifecycle::suspend`/`resume` from the
    /// display's real state — the audit §3 `visibilitychange` mapping.
    pub fn poll(&mut self, life: &mut Lifecycle, now: u64, epoch_ms: i64) -> Poll {
        let (sleeping, pending_off) = {
            let m = lock(&self.state);
            (m.sleeping, m.pending == Pending::Off)
        };
        sleep_mirror::set(sleeping, pending_off);
        if sleeping && !life.suspended() {
            let _ = life.suspend(now, epoch_ms);
            return Poll { suspended: true, resumed: false };
        }
        if !sleeping && life.suspended() {
            let _ = life.resume(now, epoch_ms);
            return Poll { suspended: false, resumed: true };
        }
        Poll { suspended: false, resumed: false }
    }

    /// One loop-wake step: the 60 s check, the mirror + suspend/resume, the idle-lane rebase and
    /// the reconcile. `frame::run` calls this once per iteration and acts on [`Step`].
    pub fn step(&mut self, life: &mut Lifecycle, sum: &mut Summary, now: u64, epoch_ms: i64, zone: &Zone, idle: &mut IdleReturn, regs: &[regions::Region]) -> Step {
        if self.tick(now, epoch_ms, zone) {
            sum.ds_ticks += 1;
        }
        let p = self.poll(life, now, epoch_ms);
        if p.suspended {
            sum.ds_suspends += 1;
            // `visibilitychange` hidden: clear every idle lane's timers (:186-193).
            idle.set_visible(false, now, regs);
        }
        if p.resumed {
            sum.ds_resumes += 1;
            // `visibilitychange` visible → reconcile() → re-arm at the NEW now (:194) — the
            // rebase: a deadline armed before a long sleep must not be overdue on resume.
            idle.set_visible(true, now, regs);
        }
        Step { full_paint: self.take_reconcile() }
    }
}
