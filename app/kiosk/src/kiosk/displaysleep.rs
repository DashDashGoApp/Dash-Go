//! T6-C6: the native display-sleep **v2 client** — a 1:1 port of
//! `ui/js/settings-display-sleep.js` (tag v1.5.26, 140 lines) plus a thin HTTP effect layer over
//! [`crate::data::http::post_json`].
//!
//! The server owns the screen: `POST /api/display/off` / `POST /api/display/on` shell out to
//! `xset dpms force <state>` (`http_routes_post.go:192-195`, `system_display.go:11-21`). Only a
//! body of `{"automatic":true}` bypasses the PIN gate (`http_routes_post.go:29`), which is why
//! every request this module makes is automatic.
//!
//! Split, like the JS, into a **pure machine** ([`DisplaySleep`], all clocks injected) and an
//! **effect layer** ([`post`], [`run_tick`], [`run_interaction`]) that owns the HTTP call. The
//! machine never sleeps and never talks to the network, so the 9 cases of
//! `app/tests/display-sleep-state-machine-smoke.mjs` replay deterministically.
//!
//! The in-flight race is the reason the API is beg**in/complete** rather than one blocking call:
//! a touch can arrive while the `off` POST is still on the wire (`settings-display-sleep.js:88-96`).
//! [`DisplaySleep::begin_sleep`] returns the request with its serial *before* the POST; the POST
//! runs with the state lock released; [`DisplaySleep::complete_off`] then discards its own result
//! if [`REQUEST_SERIAL`] moved on. A touch in between bumps the serial, clears the pending state,
//! raises [`WAKE_OVERRIDE`] and — if an `off` was in flight — starts one corrective `on`.
//!
//! Source-contract symbols (grep anchors for a later Rust-source smoke, mirroring
//! `source-feature-contract-smoke.mjs:121-127`):
pub const REQUEST_SERIAL: &str = "DISPLAY_SLEEP_REQUEST_SERIAL";
pub const WAKE_OVERRIDE: &str = "DISPLAY_SLEEP_WAKE_OVERRIDE";
pub const RECONCILE_PENDING: &str = "DISPLAY_SLEEP_RECONCILE_PENDING";


use crate::data::http;

/// `POST /api/display/off` — `http_routes_post.go:192-193`.
pub const OFF_PATH: &str = "/api/display/off";
/// `POST /api/display/on` — `http_routes_post.go:194-195`.
pub const ON_PATH: &str = "/api/display/on";
/// The body that bypasses the PIN gate (`http_routes_post.go:29`).
pub const AUTOMATIC_BODY: &[u8] = br#"{"automatic":true}"#;
/// Non-automatic body: the JS sends `{}` (`settings-display-sleep.js:54,73`).
pub const PLAIN_BODY: &[u8] = b"{}";
/// `{"ok":true}` is tiny; the cap only guards against a proxy/hijack answering with a page.
pub const MAX_RESPONSE: usize = 4096;

/// A wall-clock instant, minutes-precision only (`Date#getHours/getMinutes`, JS :37).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Clock {
    pub hour: u32,
    pub minute: u32,
}

impl Clock {
    pub fn at(hour: u32, minute: u32) -> Clock {
        Clock { hour, minute }
    }
    /// `getHours()*60 + getMinutes()` (JS :37).
    pub fn minutes(self) -> u32 {
        self.hour * 60 + self.minute
    }
}

/// `minutesOfDay(hhmm)` — JS :1-5. `^(\d{1,2}):(\d{2})$`, clamped into `0..=1439`.
pub fn parse_clock_minutes(hhmm: &str) -> Option<u32> {
    let (h, m) = hhmm.split_once(':')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(h) || h.len() > 2 || m.len() != 2 || !digits(m) {
        return None; // the JS regex rejects "9:5", "123:00", "aa:bb", trailing junk
    }
    let raw = h.parse::<u32>().ok()? * 60 + m.parse::<u32>().ok()?;
    Some(raw.min(1439)) // Math.max(0, Math.min(1439, …)) — u32 cannot go negative
}

/// `inClockRange(nowMin, startMin, endMin)` — JS :6-9. A null (unparseable) endpoint or an
/// equal pair is never in range; `start > end` wraps past midnight.
pub fn in_clock_range(now: u32, start: Option<u32>, end: Option<u32>) -> bool {
    let (Some(s), Some(e)) = (start, end) else { return false };
    if s == e {
        return false;
    }
    if s < e { now >= s && now < e } else { now >= s || now < e }
}

/// `SETTINGS.displaySleepEnabled|Off|On` — the three settings keys the client reads (:32-40).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schedule {
    pub enabled: bool,
    pub off: String,
    pub on: String,
}

impl Schedule {
    pub fn new(enabled: bool, off: &str, on: &str) -> Schedule {
        Schedule { enabled, off: off.to_string(), on: on.to_string() }
    }
    /// `displaySleepScheduleSignature` — JS :32-34 (`[enabled, off, on].join("|")`).
    pub fn signature(&self) -> String {
        format!("{}|{}|{}", self.enabled, self.off, self.on)
    }
    /// `displaySleepInScheduledRange` — JS :35-40.
    pub fn in_range(&self, now: Clock) -> bool {
        self.enabled && in_clock_range(now.minutes(), parse_clock_minutes(&self.off), parse_clock_minutes(&self.on))
    }
}

/// `DISPLAY_SLEEP_PENDING` — JS :12. Distinct from `sleeping`: a request is on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Pending {
    #[default]
    None,
    Off,
    On,
}

/// One request the machine has *started*: carry it to the wire, then hand the result back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Off { serial: u64, automatic: bool },
    On { serial: u64, was_sleeping: bool, automatic: bool },
}

impl Request {
    pub fn serial(self) -> u64 {
        match self {
            Request::Off { serial, .. } | Request::On { serial, .. } => serial,
        }
    }
    pub fn path(self) -> &'static str {
        match self {
            Request::Off { .. } => OFF_PATH,
            Request::On { .. } => ON_PATH,
        }
    }
    pub fn body(self) -> &'static [u8] {
        match self {
            Request::Off { automatic, .. } | Request::On { automatic, .. } => {
                if automatic { AUTOMATIC_BODY } else { PLAIN_BODY }
            }
        }
    }
}

/// The pure state machine: the five JS globals plus the schedule signature.
#[derive(Debug, Clone, Default)]
pub struct DisplaySleep {
    /// `DISPLAY_SLEEPING` (:11).
    pub sleeping: bool,
    /// `DISPLAY_SLEEP_PENDING` (:12).
    pub pending: Pending,
    /// [`WAKE_OVERRIDE`] — a manual wake inside the off-range holds the screen on (:14).
    pub wake_override: bool,
    /// [`RECONCILE_PENDING`] — a one-shot "we just woke, refresh everything" flag (:13).
    pub reconcile_pending: bool,
    /// [`REQUEST_SERIAL`] — monotonic; a completion whose serial is stale is discarded (:15).
    pub request_serial: u64,
    /// `DISPLAY_SLEEP_SCHEDULE_SIGNATURE` (:16).
    pub schedule_signature: String,
    /// How many reconciles were consumed (test/telemetry only).
    pub reconciles: u32,
}

impl DisplaySleep {
    pub fn new() -> DisplaySleep {
        DisplaySleep::default()
    }

    /// `reconcileDisplayWake` (:19-31) reduced to its state half: consume the one-shot flag.
    /// The loop turns a `true` into re-render + weather retry + night dim + stale + pixel shift.
    pub fn take_reconcile(&mut self) -> bool {
        if !self.reconcile_pending {
            return false;
        }
        self.reconcile_pending = false;
        self.reconciles += 1;
        true
    }

    /// `displaySleepSetAwake` — JS :41-48. `override` raises [`WAKE_OVERRIDE`] only when the
    /// clock is *inside* the scheduled off-range (otherwise the range end clears it anyway).
    pub fn set_awake(&mut self, override_now: bool, reconcile: bool, now: Clock, schedule: &Schedule) {
        let was_sleeping = self.sleeping || self.pending == Pending::Off;
        self.sleeping = false;
        self.pending = Pending::None;
        if override_now && schedule.in_range(now) {
            self.wake_override = true;
        }
        if was_sleeping {
            self.reconcile_pending = true;
        }
        if reconcile {
            self.take_reconcile();
        }
    }

    /// `requestDisplaySleep` up to the `await` (:49-53). `None` = already asleep / already
    /// pending off, i.e. the JS `return true`.
    pub fn begin_sleep(&mut self, automatic: bool) -> Option<Request> {
        if self.sleeping || self.pending == Pending::Off {
            return None;
        }
        self.request_serial += 1;
        self.pending = Pending::Off;
        Some(Request::Off { serial: self.request_serial, automatic })
    }

    /// The `await api("/api/display/off")` half (:54-64). A stale serial discards its result;
    /// a fresh failure rolls the pending state back to awake and re-raises the error.
    pub fn complete_off(&mut self, serial: u64, result: Result<(), String>) -> Result<bool, String> {
        match result {
            Ok(()) => {
                if serial != self.request_serial {
                    return Ok(false); // :55-56 — a newer request superseded this one
                }
                self.pending = Pending::None;
                self.sleeping = true;
                Ok(true)
            }
            Err(e) => {
                if serial == self.request_serial {
                    self.pending = Pending::None;
                    self.sleeping = false;
                }
                Err(e)
            }
        }
    }

    /// `requestDisplayWake` up to the `await` (:65-72). Always starts a request (unlike
    /// `begin_sleep`, a wake is never "already done").
    pub fn begin_wake(&mut self, automatic: bool, override_now: bool, now: Clock, schedule: &Schedule) -> Request {
        if override_now && schedule.in_range(now) {
            self.wake_override = true;
        }
        self.request_serial += 1;
        let was_sleeping = self.sleeping || self.pending == Pending::Off;
        self.pending = Pending::On;
        Request::On { serial: self.request_serial, was_sleeping, automatic }
    }

    /// The `await api("/api/display/on")` half (:73-85).
    pub fn complete_on(&mut self, serial: u64, was_sleeping: bool, result: Result<(), String>) -> Result<bool, String> {
        match result {
            Ok(()) => {
                if serial != self.request_serial {
                    return Ok(false);
                }
                self.pending = Pending::None;
                self.sleeping = false;
                if was_sleeping {
                    self.reconcile_pending = true;
                }
                self.take_reconcile();
                Ok(true)
            }
            Err(e) => {
                if serial == self.request_serial {
                    self.pending = Pending::None;
                    self.sleeping = was_sleeping;
                }
                Err(e)
            }
        }
    }

    /// `noteDisplayWakeInteraction` — JS :88-96. A touch/keydown/visible while asleep (or while
    /// an `off` is in flight) wakes the screen, holds it awake, and — for the in-flight case —
    /// returns the one corrective `on` the caller must post.
    pub fn note_wake_interaction(&mut self, now: Clock, schedule: &Schedule) -> Option<Request> {
        if !self.sleeping && self.pending != Pending::Off {
            return None;
        }
        let interrupted_off = self.pending == Pending::Off;
        self.request_serial += 1; // invalidate whatever is on the wire (:91)
        self.set_awake(true, true, now, schedule);
        if interrupted_off {
            Some(self.begin_wake(true, true, now, schedule))
        } else {
            None
        }
    }

    /// `checkDisplaySleep` — JS :106-138 (the timer-driven evaluation).
    pub fn tick(&mut self, schedule: &Schedule, now: Clock, ctrl_open: bool) -> Option<Request> {
        let signature = schedule.signature();
        if signature != self.schedule_signature {
            self.schedule_signature = signature;
            self.wake_override = false; // :108-111 — new schedule, new override decision
        }
        if !schedule.enabled {
            self.wake_override = false;
            if self.sleeping || self.pending == Pending::Off {
                return Some(self.begin_wake(true, false, now, schedule)); // :120-121
            }
            self.set_awake(false, true, now, schedule);
            return None;
        }
        if !schedule.in_range(now) {
            self.wake_override = false;
            if self.sleeping || self.pending == Pending::Off {
                return Some(self.begin_wake(true, false, now, schedule)); // :127-128
            }
            self.set_awake(false, true, now, schedule);
            return None;
        }
        if self.wake_override || ctrl_open || self.pending == Pending::On {
            return None; // :134 — never sleep over a manual wake, Control, or a wake in flight
        }
        if !self.sleeping && self.pending != Pending::Off {
            return self.begin_sleep(true); // :135-137
        }
        None
    }
}

// T6-C6 effect layer: the HTTP side, in its own file so this one stays a pure machine.
#[path = "displaysleep_effects.rs"]
mod effects;
pub use effects::{TickOutcome, in_flight, post, post_and_complete, run_interaction, run_tick, spawn_interaction, spawn_tick};
