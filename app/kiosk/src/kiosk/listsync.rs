//! T6-C7 — the native consumer of `/api/todo/stream` (audit §5, decision row C7).
//!
//! # What it replaces
//! The web UI opened an `EventSource("/api/todo/stream")` and, on `todo` / `sync.state`,
//! refetched the dock through a 140 ms debounce (`lists-dock.js:169-193`,
//! `lists-actions.js:258-270`, `lists-core.js:206-214`). Reconnect timing was whatever the
//! browser's EventSource chose (~3 s default, no reset discipline) and it kept reconnecting
//! while the page was hidden. This module is the native, pinned version of the same thing.
//!
//! # Policy (pinned here, not negotiated with the server)
//! * backoff 1 s → 2 → 4 → 8 → 16 → 30 s cap, ±20 % jitter (`data::sse::Backoff`);
//! * reset to 1 s as soon as the greeting frame (`event: sync.state` + `data: {}`) arrives;
//! * NO reconnect while suspended (the hook seam's `SUSPEND`), one immediately on `RESUME`;
//! * a silent stream is dead: no byte for [`IDLE_TIMEOUT_MS`] (75 s, > 2 × the 30 s ping) closes
//!   the socket and re-enters the ladder;
//! * after every (re)connect and after each event burst, ONE dock refetch, debounced 140 ms.
//!
//! # Shape
//! [`Driver`] is the whole state machine over three injectable seams ([`Endpoint`], [`Clock`],
//! [`Control`]) — so the gate test runs the real HTTP client against a loopback stub with a
//! fake clock (milliseconds, no real sleeps). [`ListSync`] is the production wrapper: it owns
//! the worker thread, and hands a finished [`TodoDock`] to the frame loop through a bounded
//! `mpsc` channel exactly like `refresh::Pickup` adopts `Fetched`. The loop never blocks on
//! HTTP: [`ListSync::poll`] is a `try_recv`.
//!
//! D27 still holds: the only address dialled is the literal `127.0.0.1:<port>` from
//! `data::http`, plain HTTP/1.1, no TLS, no resolver, no new server endpoint.
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, TrySendError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::data::http::{self, Polled};
use crate::data::sse::{Backoff, Debounce, Frame, Parser, IDLE_TIMEOUT_MS};
use crate::data::todo::TodoDock;
use super::hooks::{LifecycleEvent, Participant};

/// The one endpoint this consumer reads (server `todo_http.go:331`); the dock read is the same
/// GET `load.rs:107` performs.
pub const STREAM_PATH: &str = "/api/todo/stream";
pub const DOCK_PATH: &str = "/api/todo/dock";
/// The dock document is small (a summary); the S1 loader uses the same 256 KiB cap.
const CAP_DOCK: usize = 256 * 1024;
/// How long the worker waits before re-checking the suspend flag / debounce deadline.
pub const POLL_MS: u64 = 100;
/// Finished docks buffered for the loop; a full queue drops the result (the next burst refetches).
const DOCK_QUEUE: usize = 4;
/// FX39: how many connect attempts the evidence ring keeps. The suspend/resume gates read one or
/// two entries; 128 covers a day of a flapping server (~one attempt per 30 s at the ladder's top)
/// in 1 KiB, and a device that runs for weeks can no longer grow the `Vec` for ever.
pub const ATTEMPT_LOG_CAP: usize = 128;

/// Why the worker slept — the gate test asserts the BACKOFF ladder off exactly this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nap {
    /// Between stream polls (suspend check, debounce, idle deadline).
    Poll,
    /// Waiting for a reconnect (the pinned ladder).
    Backoff,
}

/// Time seam: real wall clock in production, a recording fake in tests.
pub trait Clock {
    fn now_ms(&self) -> u64;
    fn sleep(&mut self, ms: u64, nap: Nap);
}

/// Lifecycle seam: the hook participant flips these flags; the worker never blocks on them.
pub trait Control {
    fn suspended(&self) -> bool;
    fn stop(&self) -> bool;
}

/// A connected `text/event-stream` body.
pub trait SseStream {
    fn read_poll(&mut self, buf: &mut [u8]) -> io::Result<Polled>;
}

/// The two requests this consumer makes. Separate from the socket so the driver can be run
/// against any loopback stub.
pub trait Endpoint {
    fn open(&mut self) -> Result<Box<dyn SseStream>, String>;
    fn dock(&mut self) -> Result<TodoDock, String>;
}

/// The state machine: connect, greet, read frames, debounce one refetch, die and back off.
pub struct Driver {
    parser: Parser,
    backoff: Backoff,
    deb: Debounce,
    /// Connect attempts (successful or refused) — the "no storm" counter.
    pub attempts: u64,
    /// Successful connects.
    pub connects: u64,
    /// Named frames seen (`todo` / `sync.state`).
    pub events: u64,
    /// Dock refetches performed.
    pub refetches: u64,
    /// Fake-clock ms of the last refetch / connect attempt (test evidence; 0 = never).
    pub last_refetch_ms: u64,
    pub last_attempt_ms: u64,
    /// Fake-clock ms of the last [`ATTEMPT_LOG_CAP`] connect attempts, in order (the suspend/resume
    /// evidence — a RING since FX39: the device runs for weeks and every failed attempt used to push
    /// onto a Vec nothing ever trimmed).
    pub attempt_log: Vec<u64>,
}

impl Driver {
    /// `seed` makes the ±20 % jitter reproducible.
    pub fn new(seed: u64) -> Self {
        Self {
            parser: Parser::new(),
            backoff: Backoff::new(seed),
            deb: Debounce::new(),
            attempts: 0,
            connects: 0,
            events: 0,
            refetches: 0,
            last_refetch_ms: 0,
            last_attempt_ms: 0,
            attempt_log: Vec::new(),
        }
    }

    /// Record one connect attempt: the counters stay honest, the log stays bounded.
    ///
    /// FX39: `attempt_log` is evidence for the suspend/resume gates, not a history. It was an
    /// unbounded `Vec` on the reconnect path (a server that is down costs one push every 30 s, for
    /// as long as the kiosk runs): the oldest entry is dropped past [`ATTEMPT_LOG_CAP`].
    pub fn note_attempt(&mut self, at: u64) {
        if self.attempt_log.len() >= ATTEMPT_LOG_CAP {
            self.attempt_log.remove(0);
        }
        self.attempt_log.push(at);
        self.attempts += 1;
        self.last_attempt_ms = at;
    }

    /// Run until `ctl.stop()`. Every accepted dock is handed to `out` (never blocks).
    pub fn run<E: Endpoint, C: Clock, K: Control>(&mut self, ep: &mut E, clk: &mut C, ctl: &mut K, out: &mut dyn FnMut(TodoDock)) {
        loop {
            if ctl.stop() {
                return;
            }
            if ctl.suspended() {
                clk.sleep(POLL_MS, Nap::Poll); // no reconnect while suspended
                continue;
            }
            self.note_attempt(clk.now_ms());
            let mut stream = match ep.open() {
                Ok(s) => {
                    self.connects += 1;
                    s
                }
                Err(e) => {
                    super::listsync_log::connect_failed(&e);
                    self.backoff_wait(clk);
                    continue;
                }
            };
            self.parser.reset();
            self.deb.arm(clk.now_ms()); // (re)connect => one dock refetch once the burst settles
            if let Some(reason) = self.session(ep, clk, ctl, out, &mut *stream) {
                super::listsync_log::stream_ended(reason.as_str());
            }
            if ctl.stop() {
                return;
            }
            if ctl.suspended() {
                continue; // resume reconnects immediately; the ladder is not consumed
            }
            self.backoff_wait(clk);
        }
    }

    fn backoff_wait<C: Clock>(&mut self, clk: &mut C) {
        let d = self.backoff.next_delay_ms();
        clk.sleep(d, Nap::Backoff);
    }

    /// One connected stream. Returns the reason it ended (`None` = stop requested).
    fn session<E: Endpoint, C: Clock, K: Control>(
        &mut self,
        ep: &mut E,
        clk: &mut C,
        ctl: &mut K,
        out: &mut dyn FnMut(TodoDock),
        stream: &mut dyn SseStream,
    ) -> Option<String> {
        let mut last_rx = clk.now_ms();
        let mut buf = [0u8; 4096];
        loop {
            if ctl.stop() {
                return None;
            }
            if ctl.suspended() {
                return Some("suspended".into());
            }
            match stream.read_poll(&mut buf) {
                Ok(Polled::Data(n)) => {
                    last_rx = clk.now_ms();
                    self.parser.push(&buf[..n]);
                    while let Some(f) = self.parser.poll() {
                        self.on_frame(&f, clk.now_ms());
                    }
                }
                Ok(Polled::Empty) => clk.sleep(POLL_MS, Nap::Poll),
                Ok(Polled::Closed) => return Some("closed by peer".into()),
                Err(e) => return Some(format!("read: {e}")),
            }
            let now = clk.now_ms();
            if self.deb.due(now) {
                self.deb.clear();
                match ep.dock() {
                    Ok(d) => {
                        self.refetches += 1;
                        self.last_refetch_ms = now;
                        out(d);
                    }
                    Err(e) => super::listsync_log::refetch_failed(&e),
                }
            }
            if now.saturating_sub(last_rx) > IDLE_TIMEOUT_MS {
                return Some(format!("idle {}ms", now - last_rx));
            }
        }
    }

    /// One dispatched frame: the greeting resets the ladder, a named event arms the debounce.
    /// Comments (`: ping`) and unknown event names do nothing — they still count as traffic.
    fn on_frame(&mut self, f: &Frame, now: u64) {
        if f.is_greeting() {
            self.backoff.reset();
            println!("LISTSYNC greeting");
        }
        if f.is_todo_event() {
            self.events += 1;
            self.deb.arm(now);
        }
    }
}

// ---------------------------------------------------------------- production wiring

/// The lifecycle participant the hook seam owns: it only flips the shared flags, so `SUSPEND`
/// can never block on the network thread.
pub struct ListSyncHandle {
    flags: Arc<Flags>,
}
impl ListSyncHandle {
    pub fn stop(&self) {
        self.flags.stop.store(true, Ordering::SeqCst);
    }
}
impl Participant for ListSyncHandle {
    fn name(&self) -> &'static str {
        "listsync"
    }
    fn on(&mut self, ev: LifecycleEvent, _now_ms: u64) {
        match ev {
            LifecycleEvent::Suspend => self.flags.suspend.store(true, Ordering::SeqCst),
            LifecycleEvent::Resume => self.flags.suspend.store(false, Ordering::SeqCst),
            LifecycleEvent::ShutdownEarly => self.flags.stop.store(true, Ordering::SeqCst),
        }
    }
}

#[derive(Default)]
struct Flags {
    suspend: AtomicBool,
    stop: AtomicBool,
}

struct FlagCtl(Arc<Flags>);
impl Control for FlagCtl {
    fn suspended(&self) -> bool {
        self.0.suspend.load(Ordering::SeqCst)
    }
    fn stop(&self) -> bool {
        self.0.stop.load(Ordering::SeqCst)
    }
}

struct SysClock(Instant);
impl Clock for SysClock {
    fn now_ms(&self) -> u64 {
        self.0.elapsed().as_millis() as u64
    }
    fn sleep(&mut self, ms: u64, _nap: Nap) {
        std::thread::sleep(Duration::from_millis(ms));
    }
}

/// The real endpoint: `data::http` against the configured loopback port, nothing else.
pub struct HttpEndpoint {
    port: u16,
}

impl HttpEndpoint {
    /// `port` is the control server's loopback port (`127.0.0.1:<port>`, never a host name).
    pub fn new(port: u16) -> Self {
        Self { port }
    }
}
impl SseStream for http::Stream {
    fn read_poll(&mut self, buf: &mut [u8]) -> io::Result<Polled> {
        http::Stream::read_poll(self, buf)
    }
}
impl Endpoint for HttpEndpoint {
    fn open(&mut self) -> Result<Box<dyn SseStream>, String> {
        http::get_stream(self.port, STREAM_PATH).map(|s| Box::new(s) as Box<dyn SseStream>).map_err(|e| e.to_string())
    }
    fn dock(&mut self) -> Result<TodoDock, String> {
        let bytes = http::get(self.port, DOCK_PATH, CAP_DOCK).map_err(|e| e.to_string())?;
        TodoDock::from_json_bytes(&bytes)
    }
}

/// The frame loop's end of the worker: newest dock results in, lifecycle flags out.
pub struct ListSync {
    dock: Receiver<TodoDock>,
    flags: Arc<Flags>,
}

impl ListSync {
    /// Start the worker on its own named thread against the local control server.
    pub fn spawn(port: u16) -> (Self, ListSyncHandle) {
        let (tx, rx) = sync_channel::<TodoDock>(DOCK_QUEUE);
        let flags = Arc::new(Flags::default());
        let wflags = flags.clone();
        std::thread::Builder::new()
            .name("listsync".into())
            .spawn(move || {
                let mut drv = Driver::new(seed_from_clock());
                let mut ep = HttpEndpoint::new(port);
                let mut clk = SysClock(Instant::now());
                let mut ctl = FlagCtl(wflags);
                let mut sink = move |d: TodoDock| match tx.try_send(d) {
                    Ok(()) | Err(TrySendError::Full(_)) => {} // a full queue is fine: next burst refetches
                    Err(TrySendError::Disconnected(_)) => {}
                };
                drv.run(&mut ep, &mut clk, &mut ctl, &mut sink);
            })
            .expect("spawn listsync thread");
        (Self { dock: rx, flags: flags.clone() }, ListSyncHandle { flags })
    }

    /// The latest dock result, if the worker finished one since the last call. Never blocks.
    pub fn poll(&self) -> Option<TodoDock> {
        self.dock.try_recv().ok()
    }

    /// Ask the worker to exit (shutdown path); the thread joins itself when the loop ends.
    pub fn stop(&self) {
        self.flags.stop.store(true, Ordering::SeqCst);
    }
}

/// A per-process jitter seed (no crate; only the ORDER of ladder steps matters, so a coarse
/// clock reading is enough to decorrelate kiosks that boot together).
fn seed_from_clock() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    now.as_nanos() as u64 ^ ((std::process::id() as u64) << 32)
}

/// Test-only helper: a `Null` sink for callers that just want the side effect.
pub fn drain(rx: &Receiver<TodoDock>) -> Vec<TodoDock> {
    let mut v = Vec::new();
    while let Ok(d) = rx.try_recv() {
        v.push(d);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FX39: the reconnect path must not grow a Vec for ever. The ring keeps the LAST
    /// `ATTEMPT_LOG_CAP` attempts while the counters stay honest about the total.
    #[test]
    fn the_attempt_log_is_a_bounded_ring() {
        let mut d = Driver::new(7);
        let total = ATTEMPT_LOG_CAP as u64 * 3;
        for t in 0..total { d.note_attempt(t); }
        assert_eq!(d.attempt_log.len(), ATTEMPT_LOG_CAP, "the log is a ring, not a history");
        assert_eq!(d.attempt_log[0], total - ATTEMPT_LOG_CAP as u64, "the oldest entry is the one dropped");
        assert_eq!(*d.attempt_log.last().unwrap(), total - 1);
        assert_eq!(d.attempts, total, "the attempt COUNT is still the honest total");
        assert_eq!(d.last_attempt_ms, total - 1);
    }
}