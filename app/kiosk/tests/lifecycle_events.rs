//! T6-C5: the LIVE lifecycle wiring (plan:163/D10, audit §3). A fake host drives the real
//! [`Lifecycle`] with injected clocks — no real sleeps, no X server, no signal delivery: the
//! handler's only effect is one atomic flag, so the tests set that same flag directly.
//!
//! What each test pins:
//! * `suspend_then_resume_dispatch_order` — participants in registration order per event, and the
//!   beat strictly after the flushes (C1's rule, now reached through the live entry points);
//! * `resume_reconciles_and_ignores_an_unsolicited_resume`;
//! * `sigterm_latches_then_shutdown_early_writes_one_final_beat` — signal -> flag -> break ->
//!   `ShutdownEarly`, `seq + 1`, `bootEpoch` preserved, exactly one final beat;
//! * `beat_writes_over_a_simulated_hour` — a 60 fps loop for one hour writes boot + 6, never per
//!   frame: **mutation** (write the beat on every wake, i.e. ignore the 10-minute gate) yields
//!   225 001 writes here;
//! * `seq_survives_reboot` — a new `Hooks` over the same state dir continues the counter:
//!   **mutation** (drop the `seq_on_disk` read-back) restarts at 1 and fails;
//! * `malformed_beat_file_is_tolerated` — junk/absent/typed-wrong beat files start the run at 0.
//!
//! All tests in this file serialise on `SERIAL`: the shutdown latch is one process-wide atomic,
//! so the looping tests must not observe the one test that raises it.
use std::sync::{Arc, Mutex, MutexGuard};
use std::sync::atomic::{AtomicUsize, Ordering};

use dashgo_kiosk::kiosk::hooks::{
    seq_on_disk, Beat, BeatWriter, FileBeat, Hooks, LifecycleEvent, Participant, BEAT_INTERVAL_MS,
};
use dashgo_kiosk::kiosk::lifecycle::{clear_shutdown, request_shutdown, Lifecycle};

type Log = Arc<Mutex<Vec<String>>>;
type Beats = Arc<Mutex<Vec<Beat>>>;

/// One process-wide lock: the shutdown flag is global state.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    // Take the lock FIRST: another test may have raised the latch while it held it.
    let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    clear_shutdown();
    g
}

/// A participant that records `flush:<name>:<EVENT>@<now>`.
struct Flusher {
    name: &'static str,
    log: Log,
}

impl Participant for Flusher {
    fn name(&self) -> &'static str {
        self.name
    }
    fn on(&mut self, ev: LifecycleEvent, now_ms: u64) {
        self.log.lock().unwrap().push(format!("flush:{}:{}@{now_ms}", self.name, ev.name()));
    }
}

/// A beat sink that records `beat:<seq>` into the same log AND keeps the whole documents, so one
/// vector carries the flush/beat interleaving and another the D10 fields.
#[derive(Clone)]
struct RecBeat {
    log: Log,
    beats: Beats,
}

impl BeatWriter for RecBeat {
    fn write(&mut self, beat: &Beat) -> std::io::Result<()> {
        self.log.lock().unwrap().push(format!("beat:{}", beat.seq));
        self.beats.lock().unwrap().push(beat.clone());
        Ok(())
    }
}

const BOOT: i64 = 1_764_100_000_000;

fn seam() -> (Lifecycle, Log, Beats) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let beats = Arc::new(Mutex::new(Vec::new()));
    let rec = RecBeat { log: Arc::clone(&log), beats: Arc::clone(&beats) };
    let hooks = Hooks::new(BOOT, Box::new(rec))
        .with(Box::new(Flusher { name: "idle-return", log: Arc::clone(&log) }))
        .with(Box::new(Flusher { name: "listsync", log: Arc::clone(&log) }));
    (Lifecycle::new(hooks), log, beats)
}

fn entries(l: &Log) -> Vec<String> {
    l.lock().unwrap().clone()
}

fn beats(b: &Beats) -> Vec<Beat> {
    b.lock().unwrap().clone()
}

fn tmpdir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("dg-life-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

#[test]
fn suspend_then_resume_dispatch_order() {
    let _g = serial();
    let (mut life, log, _b) = seam();
    life.boot(0, BOOT).unwrap();
    assert_eq!(entries(&log), vec!["beat:1"], "the boot beat is written before frame 1");

    // SUSPEND: the two named participants, in registration order, then the beat (a state change).
    life.suspend(1_000, BOOT + 1_000).unwrap();
    assert!(life.suspended(), "the loop gates idle.pump on this (frame.rs)");
    assert_eq!(
        entries(&log),
        vec!["beat:1", "flush:idle-return:SUSPEND@1000", "flush:listsync:SUSPEND@1000", "beat:2"],
        "registration order inside the event, beat strictly after every flush"
    );

    // A repeated suspend is not a new state change: no second dispatch, no second beat.
    life.suspend(1_500, BOOT + 1_500).unwrap();
    assert_eq!(entries(&log).len(), 4);

    // RESUME: same order, and the flag clears so the idle timer pumps again.
    life.resume(2_000, BOOT + 2_000).unwrap();
    assert!(!life.suspended());
    assert_eq!(
        entries(&log),
        vec![
            "beat:1",
            "flush:idle-return:SUSPEND@1000",
            "flush:listsync:SUSPEND@1000",
            "beat:2",
            "flush:idle-return:RESUME@2000",
            "flush:listsync:RESUME@2000",
            "beat:3",
        ]
    );
    assert_eq!(life.hooks().names(), vec!["idle-return", "listsync"]);
}

#[test]
fn resume_reconciles_and_ignores_an_unsolicited_resume() {
    let _g = serial();
    let (mut life, log, _b) = seam();
    life.boot(0, BOOT).unwrap();
    // A resume with no suspend in force (a spurious display event) is not a state change.
    life.resume(500, BOOT + 500).unwrap();
    assert_eq!(entries(&log), vec!["beat:1"], "no dispatch, no beat for a phantom resume");

    // Suspend inside the beat window: the resume still reconciles (it IS a state change).
    life.suspend(600, BOOT + 600).unwrap();
    life.resume(700, BOOT + 700).unwrap();
    let e = entries(&log);
    assert_eq!(e[e.len() - 1], "beat:3");
    assert_eq!(e[e.len() - 2], "flush:listsync:RESUME@700");
}

#[test]
fn sigterm_latches_then_shutdown_early_writes_one_final_beat() {
    let _g = serial();
    let (mut life, log, bs) = seam();
    life.boot(0, BOOT).unwrap();
    assert_eq!(life.hooks().seq(), 1);

    // What the signal handler does (the real one only stores this bit).
    request_shutdown();
    life.wake(1_000, BOOT + 1_000).unwrap();
    assert!(life.stopping(), "the loop breaks on this");
    assert_eq!(beats(&bs).len(), 1, "latching alone writes no beat; the exit flushes first");

    life.shutdown_early(1_100, BOOT + 1_100).unwrap();
    let b = beats(&bs);
    assert_eq!(b.len(), 2);
    assert_eq!(b[1].seq, 2, "the final beat is seq + 1");
    assert_eq!(b[1].boot_epoch, BOOT, "bootEpoch is the process's, preserved across the event");
    assert_eq!(b[1].ts, BOOT + 1_100);
    // The flushes came first, and the final document is on disk-shaped order.
    let e = entries(&log);
    assert_eq!(&e[e.len() - 3..], &["flush:idle-return:SHUTDOWN_EARLY@1100", "flush:listsync:SHUTDOWN_EARLY@1100", "beat:2"]);

    // Idempotent: the `--seconds` exit and the signal exit cannot double-write the final beat.
    life.shutdown_early(1_200, BOOT + 1_200).unwrap();
    assert_eq!(beats(&bs).len(), 2);
    assert!(life.stopping());
}

#[test]
fn beat_writes_over_a_simulated_hour() {
    let _g = serial();
    let (mut life, _log, bs) = seam();
    life.boot(0, BOOT).unwrap();
    // A 60 fps loop: one `wake` per frame, virtual clock, no sleeps.
    let mut t = 0u64;
    while t < 3_600_000 {
        t += 16;
        life.wake(t, BOOT + t as i64).unwrap();
    }
    let b = beats(&bs);
    assert_eq!(b.len(), 7, "boot + one per 10 minutes in the hour, NOT per frame (would be 225001)");
    let seqs: Vec<u64> = b.iter().map(|x| x.seq).collect();
    assert_eq!(seqs, vec![1, 2, 3, 4, 5, 6, 7], "seq strictly advances, one per write");
    // The gaps are the interval, never a frame.
    for (i, w) in b.windows(2).enumerate() {
        let gap = (w[1].ts - w[0].ts) as u64;
        assert!(gap >= BEAT_INTERVAL_MS, "write {} came {gap} ms after the previous one", i + 2);
        assert!(gap < BEAT_INTERVAL_MS + 16, "write {} is not late either: {gap} ms", i + 2);
    }
    // A state change inside the window still beats (D10: on boot, on state change, <= 10 min).
    life.suspend(3_600_001, BOOT + 3_600_001).unwrap();
    assert_eq!(beats(&bs).len(), 8);
}

#[test]
fn seq_survives_reboot() {
    let _g = serial();
    let dir = tmpdir("reboot");
    // Boot 1: nothing on disk -> seq starts at 0, the boot beat is 1.
    let mut h = Hooks::new_at(BOOT, Box::new(FileBeat::new(&dir)), seq_on_disk(&dir));
    assert_eq!(seq_on_disk(&dir), 0, "absent file starts the run at 0");
    h.tick(0, BOOT).unwrap();
    h.shutdown_early(1_000, BOOT + 1_000).unwrap();
    let first = h.seq();
    assert_eq!(first, 2, "boot beat 1 + shutdown beat 2");

    // Boot 2 over the same dir: the counter continues, it does not restart.
    let cont = seq_on_disk(&dir);
    assert_eq!(cont, first, "the previous boot's seq is read back");
    let mut h2 = Hooks::new_at(BOOT + 60_000, Box::new(FileBeat::new(&dir)), seq_on_disk(&dir));
    h2.tick(0, BOOT + 60_000).unwrap();
    assert_eq!(h2.seq(), cont + 1, "the first beat of the reboot strictly advances");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(FileBeat::new(&dir).path()).unwrap()).unwrap();
    assert_eq!(doc["seq"], cont + 1);
    assert_eq!(doc["bootEpoch"], BOOT + 60_000, "the new run has its own boot epoch");

    // Boot 3: still advancing (D10's gate wants 5 advances across 3 boots).
    h2.tick(1_000, BOOT + 61_000).unwrap();
    let cont2 = seq_on_disk(&dir);
    let mut h3 = Hooks::new_at(BOOT + 120_000, Box::new(FileBeat::new(&dir)), seq_on_disk(&dir));
    h3.tick(0, BOOT + 120_000).unwrap();
    assert_eq!(h3.seq(), cont2 + 1);
    assert!(cont2 > cont);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn malformed_beat_file_is_tolerated() {
    let _g = serial();
    let dir = tmpdir("malformed");
    std::fs::create_dir_all(&dir).unwrap();
    let path = FileBeat::new(&dir).path().to_path_buf();
    for junk in ["", "not json at all", "{\"seq\":", "{\"seq\":\"seven\"}", "{\"seq\":-1}", "[1,2,3]"] {
        std::fs::write(&path, junk).unwrap();
        assert_eq!(seq_on_disk(&dir), 0, "junk {junk:?} must read as 0, never panic");
        // The kiosk still boots and the next write repairs the file.
        let mut h = Hooks::new_at(BOOT, Box::new(FileBeat::new(&dir)), seq_on_disk(&dir));
        h.tick(0, BOOT).unwrap();
        assert_eq!(h.seq(), 1);
        assert_eq!(seq_on_disk(&dir), 1, "the boot beat replaced the junk");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The loop calls `wake` exactly once per wake: prove it is called per iteration but writes per
/// interval by counting calls against a shared counter in a writer that records nothing.
#[test]
fn tick_is_called_per_wake_but_writes_per_interval() {
    let _g = serial();
    let calls = Arc::new(AtomicUsize::new(0));
    struct Counting(Arc<AtomicUsize>);
    impl BeatWriter for Counting {
        fn write(&mut self, _b: &Beat) -> std::io::Result<()> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
    let mut life = Lifecycle::new(Hooks::new(BOOT, Box::new(Counting(Arc::clone(&calls)))));
    life.boot(0, BOOT).unwrap();
    let mut t = 0;
    for _ in 0..1_000 {
        t += BEAT_INTERVAL_MS / 100; // 6 s per wake: 1000 wakes = 100 minutes
        life.wake(t, BOOT + t as i64).unwrap();
    }
    assert_eq!(calls.load(Ordering::SeqCst), 11, "boot + one per 6 s-per-100 slices (10 min gate)");
}
