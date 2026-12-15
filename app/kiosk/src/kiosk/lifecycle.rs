//! T6-C5 — the LIVE lifecycle wiring: signals, the beat file, and the suspend/resume entry
//! points (plan:163/D10, audit §3, decisions in `hooks`).
//!
//! `hooks` (C1) is the seam; this module is the one owner of it inside the run: it installs the
//! SIGTERM/SIGINT handler, writes the first beat at boot, calls the periodic gate **once per loop
//! wake** (never per frame), and turns a signal into `SHUTDOWN_EARLY`.
//!
//! # Signals — the handler only sets a flag
//! `install_signals` installs one `sigaction` for `SIGTERM` and `SIGINT` whose whole body is an
//! atomic store (async-signal-safe: no allocation, no lock, no `write`). `SA_RESTART` is left
//! **off**, so a blocking `poll(2)` in the X host returns `EINTR` and the loop turns over to look
//! at the flag; the worst-case latency is the loop's regular wake (≤ 1 s: the clock deadline),
//! because `XHost::wait_input` re-polls on `EINTR` until its own deadline. The loop then returns
//! from `wait_input`, `wake` latches `stopping`, the loop breaks, and one `shutdown_early` runs
//! every participant's flush before the final beat — the C1 ordering rule, unchanged.
//!
//! # No new crate
//! `libc` is already a direct dependency (`Cargo.toml`, used by `xhost` for `poll`), so `sigaction`
//! comes from it. `Cargo.lock` is untouched.
//!
//! # Suspend / Resume — driven by display sleep (T6-wire)
//! The web client's `visibilitychange` maps onto display sleep (audit §3): the display-sleep
//! machine (`kiosk::displaysleep`) is the only real hide/visible source. `kiosk::dsleep_wire`
//! calls [`Lifecycle::suspend`] when the machine reports the screen OFF (`complete_off` succeeded)
//! and [`Lifecycle::resume`] when it is back (`complete_on`/`note_wake_interaction`), once per
//! loop wake; this module still **does not poll DPMS or X events for a visibility guess**.
//!
//! What a suspend pauses today (audit §3 rows 1 and 7 — the two native participants that exist):
//! * the **idle-return timer** (`idle_return.rs`, row 7: `clearTimers()` on hidden): the loop
//!   skips `idle.pump`/`idle.on_event` while [`Lifecycle::suspended`] is true;
//! * the **message rotation** (row 1): FX42-4 writes the rotation documents on a coalescing
//!   worker, so `msgstore::RotatorFlush` (registered via `Rotator::flusher`) flushes it on
//!   SUSPEND/SHUTDOWN_EARLY; its dwell deadline is wall-clock based, so a suspend needs no
//!   pause. Resume re-arms the rotation at the next dwell.
//! On resume the loop `reconcile`s the idle lanes (row 7: `reconcile()` on visible) — the
//! per-frame `IdleReturn::reconcile` already adopts regions that appeared while asleep.
//!
//! The pending idle deadline is re-based across a sleep: `IdleReturn::set_visible(false/true)` is
//! the JS `visibilitychange` pair (`settings-idle-scroll.js:186-196`), so the resume re-arms every
//! away lane at the resume instant instead of firing an overdue return (T6-wire).
//!
//! **Follow-ups**: the Control console (`ctrl_open`) is not built natively, so the display-sleep
//! `CTRL_OPEN` guard has no source; oauth poll (row 4) and radar (row 5) have no native target.
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use super::hooks::{FileBeat, Hooks, Participant, seq_on_disk};

/// Set by the signal handler, read by the loop. One bit, no payload: the loop decides what to do.
static SHUTDOWN: AtomicBool = AtomicBool::new(false);

/// Install the SIGTERM/SIGINT handler. Idempotent; call once from `main` (before the run, so a
/// signal during the boot import also reaches the loop).
pub fn install_signals() -> io::Result<()> {
    // SAFETY: `sa` is fully initialised before use; the handler is `extern "C"`, touches only an
    // atomic, and `sa_flags = 0` (no SA_RESTART) is what lets poll(2) wake with EINTR.
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = on_signal as *const () as libc::sighandler_t;
        sa.sa_flags = 0;
        libc::sigemptyset(&mut sa.sa_mask);
        for sig in [libc::SIGTERM, libc::SIGINT] {
            if libc::sigaction(sig, &sa, std::ptr::null_mut()) != 0 {
                return Err(io::Error::last_os_error());
            }
        }
    }
    Ok(())
}

/// The handler: an atomic store and nothing else.
extern "C" fn on_signal(_sig: libc::c_int) {
    SHUTDOWN.store(true, Ordering::SeqCst);
}

/// True once a SIGTERM/SIGINT (or [`request_shutdown`]) has been seen.
pub fn shutdown_requested() -> bool {
    SHUTDOWN.load(Ordering::SeqCst)
}

/// Latch a shutdown without a signal (the tests' stand-in for the handler; also the honest entry
/// point for a future in-process watchdog).
pub fn request_shutdown() {
    SHUTDOWN.store(true, Ordering::SeqCst);
}

/// Clear the latch (tests only; the production process never un-asks for a shutdown).
pub fn clear_shutdown() {
    SHUTDOWN.store(false, Ordering::SeqCst);
}

/// The run's lifecycle state machine: the C1 [`Hooks`] registry plus the suspend flag and the
/// stop latch. The frame loop owns exactly one of these.
pub struct Lifecycle {
    hooks: Hooks,
    suspended: bool,
    stopping: bool,
    flushed: bool,
}

impl Lifecycle {
    /// Wrap an already-built seam (the caller chose the beat writer and the continued `seq`).
    pub fn new(hooks: Hooks) -> Self {
        Self { hooks, suspended: false, stopping: false, flushed: false }
    }

    /// The production constructor: the real beat file in `dir`, the `seq` continued from the
    /// previous boot, and the boot beat written immediately (D10). A malformed/absent beat file
    /// starts the run at 0 rather than failing the kiosk.
    pub fn open(boot_epoch: i64, now_ms: u64, dir: &Path) -> Self {
        let mut life = Self::new(Hooks::new_at(boot_epoch, Box::new(FileBeat::new(dir)), seq_on_disk(dir)));
        let _ = life.boot(now_ms, boot_epoch);
        life
    }

    /// The boot beat: written once at startup, before the loop's first frame. `Hooks` sees no
    /// previous write, so `tick` is due immediately.
    pub fn boot(&mut self, now_ms: u64, epoch_ms: i64) -> io::Result<()> {
        self.hooks.tick(now_ms, epoch_ms)
    }

    /// Register a participant (registration order is dispatch order, for every event).
    pub fn add(&mut self, p: Box<dyn Participant>) {
        self.hooks.add(p);
    }

    /// The seam, for inspection (`seq`, `names`, `boot_epoch`).
    pub fn hooks(&self) -> &Hooks {
        &self.hooks
    }

    /// `SUSPEND` — the display went to sleep (C6 calls this; today the tests do).
    pub fn suspend(&mut self, now_ms: u64, epoch_ms: i64) -> io::Result<()> {
        if self.suspended || self.stopping {
            return Ok(()); // idempotent: a repeated suspend is not a new state change
        }
        self.suspended = true;
        self.hooks.suspend(now_ms, epoch_ms)
    }

    /// `RESUME` — the display came back. Yahoo-style imbalance (a resume with no suspend) is a
    /// no-op: it is not a state change, so it does not beat either.
    pub fn resume(&mut self, now_ms: u64, epoch_ms: i64) -> io::Result<()> {
        if !self.suspended {
            return Ok(());
        }
        self.suspended = false;
        self.hooks.resume(now_ms, epoch_ms)
    }

    /// True while a suspend is in force: the loop pauses the idle timer and rotation work.
    pub fn suspended(&self) -> bool {
        self.suspended
    }

    /// One call **per loop wake** (not per frame): latch a pending signal and run the periodic
    /// beat gate. `Hooks::tick` is self-gated to [`super::hooks::BEAT_INTERVAL_MS`], so calling
    /// this 60 times a second writes nothing.
    pub fn wake(&mut self, now_ms: u64, epoch_ms: i64) -> io::Result<()> {
        if shutdown_requested() {
            self.stopping = true;
        }
        if self.stopping {
            return Ok(());
        }
        self.hooks.tick(now_ms, epoch_ms)
    }

    /// True once a signal was latched (or a shutdown was already flushed): the loop exits.
    pub fn stopping(&self) -> bool {
        self.stopping
    }

    /// `SHUTDOWN_EARLY`: every participant's flush first, in registration order, then the beat
    /// (the C1 contract). Idempotent, so the signal path and the `--seconds` path can both call
    /// it and exactly one final beat is written.
    pub fn shutdown_early(&mut self, now_ms: u64, epoch_ms: i64) -> io::Result<()> {
        if self.flushed {
            return Ok(());
        }
        self.stopping = true;
        self.flushed = true;
        self.hooks.shutdown_early(now_ms, epoch_ms)
    }
}
