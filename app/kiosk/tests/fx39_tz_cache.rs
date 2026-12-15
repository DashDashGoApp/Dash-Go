//! FX39 item 9 — `Zone::load_default()` must not re-read and re-parse the TZif file per call.
//!
//! It is on the frame path (every scene build, the clock text, control pages, the rotator), and it
//! used to do `fs::read("/usr/share/zoneinfo/<spec>")` + a full TZif parse every time: a syscall
//! and a few hundred transitions to answer "which offset is it". The memo keyed by the resolved
//! spec makes the second and later calls a clone of one parsed table.
//!
//! This gate is timing LED (a per-call budget with a wide margin over the parse it replaces) plus
//! the identity check that the memo answers what the loader answers.
use std::time::{Duration, Instant};

use dashgo_kiosk::time::tz::Zone;

/// 2026-06-15T05:00Z — inside Chicago's CDT, so the offset is a lookup, not a default.
const T: i64 = 1_781_499_600_000;
const CALLS: u32 = 2_000;

#[test]
fn load_default_is_memoised() {
    let first = Zone::load_default(); // may parse: the memo is cold
    let t0 = Instant::now();
    let mut acc = 0i64;
    for _ in 0..CALLS { acc += Zone::load_default().offset_sec_at_ms(T); }
    let took = t0.elapsed();
    let per = took / CALLS;
    println!("FX39-TZ load_default: {per:?}/call ({CALLS} calls in {took:?}), mean offset {}", acc / CALLS as i64);

    // the memo is a cost, never a look: the same zone, table for table
    let again = Zone::load_default();
    assert_eq!(again.name(), first.name());
    assert_eq!(again.local(T), first.local(T));
    assert_eq!(again.utc_from_local(2026, 3, 8, 2, 30, 0), first.utc_from_local(2026, 3, 8, 2, 30, 0));

    // A TZif read + parse measures ~8.4 us/call on this rig with the file page-cached (and 10-25x
    // that on the device); a clone of the parsed table is ~0.3 us. 2 us sits ~6x above the clone
    // and ~4x below the parse, so a loaded machine cannot fail this by itself.
    assert!(per < Duration::from_micros(2), "load_default still reads/parses per call: {per:?}/call");
}
