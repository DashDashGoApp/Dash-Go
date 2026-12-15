//! T6-C6 effect layer for [`super`] (the display-sleep machine): the only code here that
//! touches the network. Split out so `displaysleep.rs` stays a pure, clock-injected machine.
//!
//! Every POST is `automatic:true` (`http_routes_post.go:29` is the PIN-gate bypass). The
//! state lock is released across each request, so a touch arriving mid-flight is seen by
//! [`DisplaySleep::note_wake_interaction`] and can supersede the in-flight serial.
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

use super::{http, Clock, DisplaySleep, Request, Schedule, MAX_RESPONSE};

/// Display-sleep POSTs on the wire right now, per control port.
///
/// A fake clock steps a whole deadline per few hundred microseconds of real time, so a tick's
/// POST can still be in flight when virtual time has already passed the poll that would have
/// folded it into the machine (the suspend, the resume that re-bases the idle timers). A loop
/// test settles on `in_flight(port) == 0` — the same witness `system_poll_lane::busy(port)`
/// gives the Control pages. Test/telemetry only: no production path reads it.
static IN_FLIGHT: Mutex<Vec<(u16, usize)>> = Mutex::new(Vec::new());

fn bump(port: u16, up: bool) {
    let Ok(mut g) = IN_FLIGHT.lock() else { return };
    let n = match g.iter_mut().find(|(p, _)| *p == port) {
        Some((_, n)) => n,
        None => {
            g.push((port, 0));
            &mut g.last_mut().expect("just pushed").1
        }
    };
    *n = if up { *n + 1 } else { n.saturating_sub(1) };
}

/// How many display-sleep requests to `port` are started but not yet completed (their result
/// not yet folded into the machine).
pub fn in_flight(port: u16) -> usize {
    IN_FLIGHT.lock().ok().and_then(|g| g.iter().find(|(p, _)| *p == port).map(|(_, n)| *n)).unwrap_or(0)
}

/// Holds the in-flight count for as long as a spawned request exists (panic-safe).
struct Wire(Option<u16>);

impl Wire {
    fn enter(port: u16) -> Wire {
        bump(port, true);
        Wire(Some(port))
    }
}

impl Drop for Wire {
    fn drop(&mut self) {
        if let Some(p) = self.0.take() {
            bump(p, false);
        }
    }
}

/// Perform one request. The only network call this module makes.
pub fn post(port: u16, req: Request) -> Result<(), String> {
    http::post_json(port, req.path(), req.body(), MAX_RESPONSE).map(|_| ()).map_err(|e| e.to_string())
}

/// Start a request, post it with the lock released, then complete it — the JS `await` shape.
/// Use this on the HTTP lane; for the touch path see [`run_interaction`].
pub fn post_and_complete(state: &Mutex<DisplaySleep>, port: u16, req: Request) -> Result<bool, String> {
    let result = post(port, req);
    let mut m = lock(state);
    match req {
        Request::Off { serial, .. } => m.complete_off(serial, result),
        Request::On { serial, was_sleeping, .. } => m.complete_on(serial, was_sleeping, result),
    }
}

/// What one [`run_tick`] did — enough for the loop to know whether to log or reconcile.
#[derive(Debug, Default)]
pub struct TickOutcome {
    pub request: Option<Request>,
    pub result: Option<Result<bool, String>>,
    /// True when this tick consumed a reconcile (the loop must now refresh + re-dim).
    pub reconciled: bool,
}

/// `checkDisplaySleep()` with effects: evaluate, post if the machine asks, fold the result in.
/// Call from the loop's 60 s timer (JS :106, driven by `boot.js:51,125`); a POST failure is
/// reported, never fatal (the JS swallows it with `.catch(_=>{})`).
pub fn run_tick(state: &Mutex<DisplaySleep>, schedule: &Schedule, now: Clock, ctrl_open: bool, port: u16) -> TickOutcome {
    let (req, before) = {
        let mut m = lock(state);
        let req = m.tick(schedule, now, ctrl_open);
        (req, m.reconciles)
    };
    let Some(req) = req else {
        return TickOutcome::default();
    };
    let result = post_and_complete(state, port, req);
    let reconciled = lock(state).reconciles > before;
    TickOutcome { request: Some(req), result: Some(result), reconciled }
}

/// `noteDisplayWakeInteraction()` with effects: wake + (if needed) one corrective `on`.
///
/// The corrective POST is blocking (up to the http timeouts). A caller that runs this directly
/// from the X input thread should instead call [`DisplaySleep::note_wake_interaction`] and hand
/// the returned [`Request`] to the HTTP lane, so a slow server cannot stall input.
pub fn run_interaction(state: &Mutex<DisplaySleep>, schedule: &Schedule, now: Clock, port: u16) -> Option<Result<bool, String>> {
    let req = lock(state).note_wake_interaction(now, schedule)?;
    Some(post_and_complete(state, port, req))
}

fn lock(state: &Mutex<DisplaySleep>) -> MutexGuard<'_, DisplaySleep> {
    state.lock().unwrap_or_else(|e| e.into_inner()) // a panicked poster must not wedge the screen
}

/// Loop-facing tick: evaluate off the frame path. Returns whether a request was started.
///
/// The POST runs on its own thread (a stuck control server must never stall the frame loop;
/// the JS is async for exactly the same reason). Reconciles consumed by such a tick are visible
/// in the machine's `reconciles` counter, since nothing here returns an outcome.
pub fn spawn_tick(state: &Arc<Mutex<DisplaySleep>>, schedule: &Schedule, now: Clock, ctrl_open: bool, port: u16) -> bool {
    let req = { lock(state).tick(schedule, now, ctrl_open) };
    let Some(req) = req else { return false };
    let state = Arc::clone(state);
    // The witness is raised HERE, on the loop's thread: raised inside the closure it would leave a
    // window in which the request is spawned but not yet counted.
    let wire = Wire::enter(port);
    thread::spawn(move || {
        let _wire = wire; // drops when the result has been folded into the machine
        let _ = post_and_complete(&state, port, req); // `.catch(_=>{})` — never fatal
    });
    true
}

/// Loop-facing wake interaction (touch/keydown/visible): wake now, post any corrective `on` off
/// the frame path. Returns whether a request was started (i.e. an `off` was in flight).
pub fn spawn_interaction(state: &Arc<Mutex<DisplaySleep>>, schedule: &Schedule, now: Clock, port: u16) -> bool {
    let req = { lock(state).note_wake_interaction(now, schedule) };
    let Some(req) = req else { return false };
    let state = Arc::clone(state);
    let wire = Wire::enter(port); // raised on the loop's thread (see `spawn_tick`)
    thread::spawn(move || {
        let _wire = wire;
        let _ = post_and_complete(&state, port, req);
    });
    true
}
