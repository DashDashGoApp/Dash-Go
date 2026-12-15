//! FX85c — the radar tile layer's CLOCK seam.
//!
//! The tile cache's freshness and the request budget's rolling window both need "now", and the
//! retry that waits out the budget needs "sleep". Production is [`RealClock`] (monotonic
//! `Instant`, real sleeps). The loop tests install a virtual clock — the stub server reads the
//! same one — so "the minute rolls" is exact and costs no wall clock. `data::radar::use_port`'s
//! shape: one process-global seam, `#[doc(hidden)]`.
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The tile layer's only two time operations.
pub trait Clock: Send + Sync {
    /// Milliseconds, monotonic within one process.
    fn now_ms(&self) -> i64;
    /// Sleep `ms` (a virtual clock advances its own time instead).
    fn sleep_ms(&self, ms: i64);
}

/// The production clock: a monotonic `Instant` origin, real sleeps.
pub struct RealClock {
    origin: Instant,
}

impl Clock for RealClock {
    fn now_ms(&self) -> i64 {
        self.origin.elapsed().as_millis() as i64
    }

    fn sleep_ms(&self, ms: i64) {
        std::thread::sleep(Duration::from_millis(ms.max(0) as u64));
    }
}

static CLOCK: Mutex<Option<Arc<dyn Clock>>> = Mutex::new(None);

/// The clock every tile read and every budget wait uses.
pub fn clock() -> Arc<dyn Clock> {
    let mut g = CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(|| Arc::new(RealClock { origin: Instant::now() })).clone()
}

/// Install a clock for this process. Production never calls it.
#[doc(hidden)]
pub fn use_clock(c: Arc<dyn Clock>) {
    *CLOCK.lock().unwrap_or_else(|e| e.into_inner()) = Some(c);
}
