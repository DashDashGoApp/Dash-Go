//! F27b-2 — `pauseWhileOpen` (`config-defaults.js:89`, shipped **true**): while a UI surface is up,
//! the dashboard's own clock TEXT and its message rotation are held, because both are painted
//! behind that surface. Everything else 1.5.26 does on a timer KEEPS RUNNING — see below.
//!
//! ## What 1.5.26 holds
//! * the clock TEXT — `tickClock` returns at its very first line,
//!   `if(CONFIG.pauseWhileOpen!==false && uiOverlayActive()) return;` (`clock.js:25-26`), so no DOM
//!   write and no repaint of the digits. The deadline it is scheduled on is a separate concern.
//! * the message rotation — `complimentsPaused()` ORs the same test into every scheduling decision
//!   (`messages-core.js:275-277`), and `rotateCompliment` answers a due timer by RE-POLLING 5 s:
//!   `pauseComplimentMotion(); scheduleNextCompliment(_lastCompText||"", 5000); return;`
//!   (`messages-rotation.js:18-19`). Opening and closing re-arm nothing: `resumeUiAfterOverlay`
//!   (`map-interactive.js:49-54`) touches the clock and the deferred work only — the 3 s re-arm
//!   (`messages-core.js:273`) belongs to the message LONG-PRESS pause, a different feature.
//!
//! ## What the HOLD does not cover — the DEFERRAL
//! The once-a-minute pass is a SEPARATE 60 s interval (`boot.js:105-125`): the day rollover
//! (`renderCalendar(); renderAgenda();`) and `applyNightDim(); updateStale(); applyPixelShift();
//! checkTheme();`. Under a popup, the launcher, an app or the map it keeps running — that is the
//! hold's documented gap, not a rule. Only the CHALKBOARD defers it, through a second mechanism
//! with its own latch: `chalkboardFocusActive()` (`map-interactive.js:21-23`) →
//! `deferDashboardWork("minute-visuals", …)` (`:24-28`) → `flushDeferredDashboardWork` (`:33-40`)
//! on close. F27b-3 ports that in [`crate::kiosk::chalk_defer`] (the kinds and the catch-up rule)
//! and [`crate::kiosk::frame_pause::chalk_focus_active`] (the predicate); this module owns only
//! the clock TEXT / rotation hold and knows nothing about it.
//!
//! ## Surfaces — 1.5.26's `uiOverlayActive()` member by member
//!
//! | 1.5.26 | where | native counterpart |
//! |---|---|---|
//! | `#ctrl.show` (Control console) | `popup-overlays.js:7` | `app: Option<Session>` (`Session::open_control`) + its slot overlay |
//! | `#scrim.show` / `#pop.show` (day, event, weather, alert, message, shared small modal) | `:8` | `OverlaySlot::is_open()` (`OverlayKind::{DayPopup,EventPopup,WeatherPopup,AlertPopup,MessagePopup,Simple}`) |
//! | `#applauncher.show` | `:9` | `OverlaySlot::is_open()` (`OverlayKind::Launcher`) |
//! | `#chorewheel.show` | `:10` | `OverlaySlot::is_open()` + `app: Option<Session>` (the chore-wheel app) |
//! | `#familyboard.show` | `:11` | same (family-board app) |
//! | `#maintenance.show` | `:12` | same (maintenance app) |
//! | `#routines.show` | `:13` | same (routines app) |
//! | `#listsapp.show` | `:14` | same (the household list apps) |
//! | `fitDockSheetIsOpen()` | `:15` | MOOT: the native dock has no sheet. Its `expanded` state re-lays the app grid IN FLOW (`dock.rs`), so nothing is painted over the clock or the lane |
//! | `mapFullIsOpen()` (`#mapfull.show`) | `map-interactive.js:17` | `OverlaySlot::is_open()` (`map_route::open_at`) |
//! | `chalkboardIsOpen()` (`#chalkboard.show`) | `:18` | `OverlaySlot::is_open()` + `app` (`Session::open_chalk`) |
//! | `appLauncherHandoffActive()` | `:19` | `app: Option<Session>` — the handoff IS the app session that replaced the launcher |
//! | `#oauthdisplay` — deliberately NOT a member | `oauth-display.css:2` | `OverlaySlot::set_above`, which leaves `is_open()` false — the same answer 1.5.26 gives |
//!
//! ## This module
//! The latch and the deadline arithmetic only; the loop passes in the one surface test
//! (`uiOverlayActive`) and the two deadlines it owns. Nothing here skips a frame block: holding the
//! clock text is [`crate::kiosk::frame_clock::Tick::text_held`], and the fade settle lives in
//! [`crate::kiosk::frame_pause`].

/// `scheduleNextCompliment(_lastCompText||"", 5000)` (`messages-rotation.js:19`) — the hold's
/// RE-POLL: a rotation that falls due under a surface is retried 5 s later, never run.
pub const ROTATION_REPOLL_MS: u64 = 5000;

/// What one frame's gate decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Neither held nor just released: the loop runs every block as before.
    Idle,
    /// The surface opened ON this frame (an in-flight fade is settled here).
    First,
    /// Still held.
    Held,
    /// Released on this frame: ONE clock resync pass (`clockResyncTimer`).
    Resumed,
}

/// The latch between frames (1.5.26's `_compRotateTimer` presence is the loop's `msg_due`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Gate {
    paused: bool,
}

impl Gate {
    pub fn new() -> Self {
        Gate { paused: false }
    }

    /// True while the surface holds the dashboard's clock text and message rotation.
    pub fn paused(&self) -> bool {
        self.paused
    }
}

/// One frame of the gate. `enabled` is `CONFIG.pauseWhileOpen` (default true; only the literal
/// `false` in `config.local.js` turns it off), `surface` is `uiOverlayActive()` in native terms.
///
/// While held the clock deadline is NOT touched: the loop must still wake for the once-a-minute
/// pass, and [`crate::kiosk::frame_clock`] is told to keep the TEXT still. A rotation that falls
/// due is re-polled 5 s out, exactly like `rotateCompliment`'s paused branch — no pick is taken.
/// On release the clock deadline becomes `now`, which makes the next pass the single resync
/// (`resumeUiAfterOverlay` → `clockResyncTimer`, `map-interactive.js:49-54`); the rotation deadline
/// is left exactly where the last re-poll put it.
pub fn step(
    g: &mut Gate,
    enabled: bool,
    surface: bool,
    now: u64,
    next_clock: &mut u64,
    msg_due: &mut u64,
) -> Step {
    let want = enabled && surface;
    let was = g.paused;
    g.paused = want;
    if want {
        // `rotateCompliment` while paused: re-poll, never pick (`messages-rotation.js:18-19`).
        if *msg_due > 0 && now >= *msg_due {
            *msg_due = now + ROTATION_REPOLL_MS;
        }
        return if was { Step::Held } else { Step::First };
    }
    if was {
        *next_clock = now; // `clockResyncTimer()`: one tick now
        return Step::Resumed;
    }
    Step::Idle
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holds_the_clock_text_but_not_its_deadline() {
        let mut g = Gate::new();
        let (mut nc, mut due) = (1_000, 5_000);
        // No surface: idle, deadlines untouched.
        assert_eq!(step(&mut g, true, false, 1_000, &mut nc, &mut due), Step::Idle);
        assert_eq!((nc, due), (1_000, 5_000));
        // Open at t=1_000: the clock deadline is the LOOP's — the minute pass still runs on it.
        assert_eq!(step(&mut g, true, true, 1_000, &mut nc, &mut due), Step::First);
        assert_eq!(nc, 1_000, "the clock deadline must keep ticking for the minute pass");
        assert_eq!(due, 5_000, "a rotation that is not due is left alone");
        // 60 s of hold: still not due, still held, the deadline still the loop's.
        assert_eq!(step(&mut g, true, true, 2_000, &mut nc, &mut due), Step::Held);
        assert_eq!((nc, due), (1_000, 5_000), "nothing re-arms while the surface is up");
        // The rotation falls due while held: 5 s re-poll, no pick.
        assert_eq!(step(&mut g, true, true, 5_000, &mut nc, &mut due), Step::Held);
        assert_eq!(due, 10_000, "paused: re-poll 5 s (`messages-rotation.js:19`)");
        // A minute later the clock deadline is STILL the loop's (the minute pass runs) …
        assert_eq!(step(&mut g, true, true, 60_000, &mut nc, &mut due), Step::Held);
        assert_eq!((nc, due), (1_000, 65_000));
        // Close: ONE clock pass now, and the rotation deadline is exactly the re-poll's.
        assert_eq!(step(&mut g, true, false, 60_100, &mut nc, &mut due), Step::Resumed);
        assert_eq!((nc, due), (60_100, 65_000));
        // The next frame is plain idle: nothing re-arms.
        assert_eq!(step(&mut g, true, false, 60_200, &mut nc, &mut due), Step::Idle);
        assert_eq!((nc, due), (60_100, 65_000));
    }

    #[test]
    fn the_setting_off_holds_nothing_even_with_a_surface_up() {
        let mut g = Gate::new();
        let (mut nc, mut due) = (1_000, 5_000);
        for t in [1_000u64, 2_000, 60_000] {
            assert_eq!(step(&mut g, false, true, t, &mut nc, &mut due), Step::Idle);
        }
        assert_eq!((nc, due), (1_000, 5_000), "the clock and rotation deadlines are the loop's");
        assert!(!g.paused());
    }
}
