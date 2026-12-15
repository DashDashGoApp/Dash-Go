//! FX28: panic containment for the frame loop — a family kiosk must not die of one bad frame.
//!
//! Before this module any panic on the loop's stack (a stale index, a Pixmap allocation hiccup, a
//! malformed payload field) unwound out of `frame::run`, killed the process, cost the launcher a
//! relaunch and — three times in 24 h — fell the session back to the web runtime. The policy here:
//!
//! * a step is run inside [`Guarded::step`] (`std::panic::catch_unwind`); a panic is LOGGED once,
//!   through the same stdout channel the `SCENE`/`MSG`/`STATS` runtime lines use (the launcher
//!   redirects it into the session log), and the loop runs on with the last good frame;
//! * a PANIC STORM — more than [`MAX_PANICS`] in [`WINDOW_MS`] — is a broken binary, not a bad
//!   frame: the guard latches `limit`, the loop leaves and the run exits non-zero so the existing
//!   strike/watchdog machinery (`kiosk.sh`: non-0 rc ⇒ a `crash` strike) does its job.
//!
//! `catch_unwind` needs the panic's LOCATION, which only the panic hook sees: the hook is installed
//! once, records `file:line` in a thread-local (the loop is single-threaded) and then chains to the
//! previous hook, so the ordinary stderr report is still printed and other threads are untouched.
//!
//! Containment is NOT a licence to leave obvious out-of-bounds math in place (the root causes are
//! fixed where cheap); it is the last line of defence for the frame that nobody predicted.
use std::cell::RefCell;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Once;

/// More than this many caught panics inside [`WINDOW_MS`] is a storm, not a bad frame.
pub const MAX_PANICS: usize = 3;
/// The storm window, ms (the loop's monotonic clock).
pub const WINDOW_MS: u64 = 60_000;

thread_local! {
    /// The panicking thread's `file:line`, filled by the hook and consumed by `step`.
    static WHERE: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Install the location-recording hook once per process (chaining to whatever was there).
fn install_hook() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let prev = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            let at = match info.location() {
                Some(l) => format!("{}:{}", l.file(), l.line()),
                None => String::from("<unknown>"),
            };
            WHERE.with(|w| *w.borrow_mut() = Some(at));
            prev(info);
        }));
    });
}

/// The process panic hook is a single global: whoever `set_hook`s last owns it. Tests that SWAP it
/// (this module's location recording, and radar-lite's injected-panic fixtures, which install a
/// noop hook for a window) must not overlap, or a neighbour's noop swallows the location this
/// module records and its gate reads `<unknown>`. One lock for every swapper.
#[cfg(test)]
pub(crate) static HOOK_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// One panic's payload as text (`&str`/`String` panics; anything else is named as such).
fn payload(p: &(dyn std::any::Any + Send)) -> &str {
    if let Some(s) = p.downcast_ref::<&str>() { return s; }
    if let Some(s) = p.downcast_ref::<String>() { return s.as_str(); }
    "<non-string panic payload>"
}

/// The frame loop's panic ledger — one per loop.
pub struct Guarded {
    /// when the panics inside the window happened (loop ms), oldest first
    hits: Vec<u64>,
    /// every panic this loop contained, storm or not
    total: usize,
    /// the lines this guard printed (the tests read them back; empty on a clean run)
    lines: Vec<String>,
    /// the storm latch: the loop must leave, the run must exit non-zero
    limit: bool,
}

impl Default for Guarded { fn default() -> Self { Guarded::new() } }

impl Guarded {
    pub fn new() -> Guarded {
        install_hook();
        Guarded { hits: Vec::new(), total: 0, lines: Vec::new(), limit: false }
    }

    /// Run one frame step, containing a panic: `Some(v)` when it completed, `None` when it
    /// panicked (already logged). Never propagates — the caller keeps looping.
    pub fn step<R>(&mut self, what: &str, now: u64, f: impl FnOnce() -> R) -> Option<R> {
        match panic::catch_unwind(AssertUnwindSafe(f)) {
            Ok(v) => Some(v),
            // `&*p` (not `&p`): a `&Box<dyn Any>` would unsize to `&dyn Any` over the BOX,
            // which never downcasts to `&str`/`String` — the payload would read as "non-string".
            Err(p) => { self.caught(what, now, &*p); None }
        }
    }

    fn caught(&mut self, what: &str, now: u64, p: &(dyn std::any::Any + Send)) {
        self.total += 1;
        let count = self.total;
        self.hits.push(now);
        self.hits.retain(|t| now.saturating_sub(*t) < WINDOW_MS);
        let at = WHERE.with(|w| w.borrow_mut().take()).unwrap_or_else(|| String::from("<unknown>"));
        self.emit(format_args!("PANIC step={what} t={now}ms count={count} at {at} payload={}", payload(p)));
        if self.hits.len() > MAX_PANICS && !self.limit {
            self.limit = true;
            self.emit(format_args!("PANIC LIMIT {} panics in {}s — exiting", self.hits.len(), WINDOW_MS / 1000));
        }
    }

    /// The runtime log channel: `stdout`, like `SCENE`/`MSG`/`STATS` (the launcher redirects it
    /// into the session log), flushed so the line survives a hard exit.
    fn emit(&mut self, args: std::fmt::Arguments<'_>) {
        let line = args.to_string();
        println!("{line}");
        let _ = std::io::Write::flush(&mut std::io::stdout());
        self.lines.push(line);
    }

    /// The storm latch fired: the loop leaves and the run exits non-zero.
    pub fn lost(&self) -> bool { self.limit }
    /// How many panics were contained (the summary's `panics=`).
    pub fn total(&self) -> usize { self.total }
    /// Every line the guard printed, in order.
    pub fn lines(&self) -> &[String] { &self.lines }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::MutexGuard;

    /// These cases read what the PROCESS-GLOBAL panic hook recorded, and `HOOK_LOCK` is what keeps
    /// another hook-swapping test (radar-lite's injected-panic fixtures) from replacing the hook
    /// mid-window. Each case also starts from a clean thread-local: no assertion is relaxed, only
    /// the interleaving is removed.
    fn isolated() -> MutexGuard<'static, ()> {
        let g = HOOK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        WHERE.with(|w| *w.borrow_mut() = None); // no location left over from another case's panic
        g
    }

    /// A contained panic returns `None`, logs its payload + location, and leaves the guard usable.
    #[test]
    fn one_panic_is_logged_and_the_guard_survives() {
        let _serial = isolated();
        let mut g = Guarded::new();
        let v = g.step("build", 1_000, || -> u8 { panic!("boom {}", 7) });
        assert!(v.is_none(), "the panicking step yields None");
        assert_eq!(g.total(), 1);
        assert!(!g.lost(), "one panic is not a storm");
        let line = g.lines().first().cloned().expect("a logged line");
        assert!(line.starts_with("PANIC step=build t=1000ms count=1 at "), "{line}");
        assert!(line.contains("panic_guard.rs:"), "the location is the panicking frame: {line}");
        assert!(line.ends_with("payload=boom 7"), "{line}");
        assert_eq!(g.step("paint", 1_001, || 5u8), Some(5), "the next step still runs");
    }

    /// > MAX_PANICS inside the window latches `limit` once, with its own line.
    #[test]
    fn a_storm_latches_the_limit_once() {
        let _serial = isolated();
        let mut g = Guarded::new();
        for i in 0..MAX_PANICS { assert!(g.step("input", 10 * i as u64, || panic!("again")).is_none()); }
        assert!(!g.lost(), "three panics are still a bad frame");
        assert!(g.step("input", 100, || panic!("fourth")).is_none());
        assert!(g.lost(), "the fourth panic inside the window is a storm");
        let limit: Vec<&String> = g.lines().iter().filter(|l| l.contains("PANIC LIMIT")).collect();
        assert_eq!(limit.len(), 1, "the limit line is printed once: {:?}", g.lines());
        assert!(limit[0].contains("4 panics in 60s"), "{}", limit[0]);
        let before = g.lines().len();
        g.step("input", 200, || panic!("fifth"));
        assert_eq!(g.lines().iter().filter(|l| l.contains("PANIC LIMIT")).count(), 1, "still once");
        assert!(g.lines().len() > before, "later panics are still logged");
    }

    /// Panics older than the window age out: three old ones do not count toward a fresh storm.
    #[test]
    fn the_window_ages_out() {
        let _serial = isolated();
        let mut g = Guarded::new();
        for i in 0..MAX_PANICS { g.step("paint", 0u64 + i as u64, || panic!("old")); }
        // 61 s later the window is empty: this is the first panic of a NEW window
        g.step("paint", WINDOW_MS + 1, || panic!("new"));
        assert!(!g.lost(), "aged-out panics do not add up: {:?}", g.lines());
        assert_eq!(g.total(), MAX_PANICS + 1, "the count is still the honest total");
    }
}
