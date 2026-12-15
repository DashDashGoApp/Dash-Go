//! FX42-4 — the rotation documents: written once, coalesced, off the frame thread, flushed at
//! shutdown.
//!
//! 1.5.26 writes both `localStorage` keys in the swap handler (`messages-core.js:170-207`); the
//! native port did the same with two atomic file writes on the FRAME THREAD at every dwell
//! deadline, changed or not. `msgstore::Persist` keeps the bytes and the atomicity, and moves the
//! write to one worker thread with a one-slot queue. This file pins the four contract points:
//!
//!  a. an unchanged state (a `Step::Retry` rotation, or a repeated state) is written ONCE;
//!  b. a burst of changed states COALESCES — the worker writes the one in flight plus the newest,
//!     and the newest is what reaches the disk;
//!  c. the `hooks` `Suspend`/`ShutdownEarly` participant flushes BEFORE the beat
//!     (`hooks.rs`'s ordering rule);
//!  d. dropping the `Rotator` (the loop's exit path) flushes — the documents are never lost.
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::msgstore::{MsgState, Persist, StateWriter};
use dashgo_kiosk::kiosk::hooks::{Beat, BeatWriter, Hooks};
use dashgo_kiosk::kiosk::msglane::Lane;
use dashgo_kiosk::kiosk::rotator::{PREFS_FILE, ROTATION_FILE, Rotator, Step};
use dashgo_kiosk::render::Replay;
use dashgo_kiosk::scene_build::msgtext::Face;

/// A store that records every written state.
struct Rec {
    log: Arc<Mutex<Vec<MsgState>>>,
}

impl StateWriter for Rec {
    fn write(&mut self, st: &MsgState) -> io::Result<()> {
        self.log.lock().unwrap().push(st.clone());
        Ok(())
    }
}

fn rec() -> (Persist, Arc<Mutex<Vec<MsgState>>>) {
    let log = Arc::new(Mutex::new(Vec::new()));
    (Persist::new(Box::new(Rec { log: log.clone() })), log)
}

fn st(n: u32) -> MsgState {
    MsgState { rotation: format!("{{\"recent\":[],\"n\":{n}}}"), prefs: format!("{{\"less\":{{}},\"n\":{n}}}") }
}

/// A store whose first write blocks until the test opens the gate.
struct Gate {
    open: Arc<(Mutex<bool>, Condvar)>,
    log: Arc<Mutex<Vec<MsgState>>>,
    entered: Mutex<Option<std::sync::mpsc::Sender<()>>>,
    /// how many writes STARTED (a coalesced-away state never starts)
    started: Arc<AtomicUsize>,
}

impl StateWriter for Gate {
    fn write(&mut self, s: &MsgState) -> io::Result<()> {
        self.started.fetch_add(1, Ordering::SeqCst);
        if let Some(tx) = self.entered.get_mut().unwrap().take() {
            let _ = tx.send(());
        }
        let (lock, cv) = &*self.open;
        let mut open = lock.lock().unwrap();
        while !*open {
            open = cv.wait(open).unwrap();
        }
        drop(open);
        self.log.lock().unwrap().push(s.clone());
        Ok(())
    }
}

fn gate() -> (Persist, Arc<(Mutex<bool>, Condvar)>, Arc<Mutex<Vec<MsgState>>>, std::sync::mpsc::Receiver<()>, Arc<AtomicUsize>) {
    let open = Arc::new((Mutex::new(false), Condvar::new()));
    let log = Arc::new(Mutex::new(Vec::new()));
    let started = Arc::new(AtomicUsize::new(0));
    let (tx, rx) = std::sync::mpsc::channel();
    let w = Gate { open: open.clone(), log: log.clone(), entered: Mutex::new(Some(tx)), started: started.clone() };
    (Persist::new(Box::new(w)), open, log, rx, started)
}

/// A lane with the geometry the pool-empty path never measures (no fonts needed).
fn dummy_lane() -> Lane {
    Lane {
        idxs: vec![0, 1],
        rect: [0.0, 0.0, 200.0, 40.0],
        face: Face { family: "sans-serif".into(), weight: 400, px: 20.0, ls: 0.0, color: [1.0; 4], tier: "base".into() },
        owner: "comptext".into(),
    }
}

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "dg-fx42-persist-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()
    ));
    std::fs::create_dir_all(&d).expect("tmp dir");
    d
}

/// (b) changed states coalesce: the one in flight plus the newest actually reach the store.
#[test]
fn a_burst_of_changed_states_coalesces_to_the_last() {
    let (mut p, open, log, entered, started) = gate();
    p.submit(st(1)); // the worker picks this up and blocks inside write()
    entered.recv_timeout(Duration::from_secs(5)).expect("the worker must start the first write");
    for n in 2..=5 {
        p.submit(st(n)); // all four pile onto the ONE slot: last one wins
    }
    assert_eq!(started.load(Ordering::SeqCst), 1, "only the in-flight write had started");
    {
        let (lock, cv) = &*open;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }
    p.flush();
    let log = log.lock().unwrap().clone();
    assert_eq!(log.len(), 2, "two writes: the one in flight, then the newest state — got {log:?}");
    assert_eq!(log[0], st(1));
    assert_eq!(log[1], st(5), "the LAST submitted state must win");
    assert_eq!(started.load(Ordering::SeqCst), 2, "2 and 3 and 4 were coalesced away");
    assert_eq!(p.writes(), 2);
    assert_eq!(p.errors(), 0);
    assert!(msg_of(&log[1]).contains("\"n\":5"));
}

fn msg_of(s: &MsgState) -> String {
    s.rotation.clone()
}

/// (a) the same state submitted N times is written ONCE.
#[test]
fn an_unchanged_state_is_written_once() {
    let (mut p, log) = rec();
    for _ in 0..25 {
        p.submit(st(7));
    }
    p.flush(); // the 7-state reaches the store exactly once, however often it is submitted
    for _ in 0..25 {
        p.submit(st(8));
    }
    p.flush();
    let log = log.lock().unwrap().clone();
    assert_eq!(log.len(), 2, "one write per distinct state — got {log:?}");
    assert_eq!(log[0], st(7));
    assert_eq!(log[1], st(8));
    assert_eq!(p.writes(), 2);
}

/// A rotation with an empty pool (Step::Retry) changes no state: after the first rotation the
/// store sees nothing more, and the frame thread never touches a file.
#[test]
fn a_retry_rotation_writes_nothing_after_the_first() {
    let dir = tmpdir("retry");
    let mut rt = Rotator::with_dir(1_781_000_000_000, dir.clone());
    let (store, log) = rec();
    rt.attach_store(store);
    let mut rp = Replay::new(Vec::new()); // no faces: the empty pool never measures
    let lane = dummy_lane();
    let data = DashboardData::default(); // no compliments, no temp, no scheduled: an empty pool
    for i in 0..20i64 {
        let t = 1_781_000_000_000 + i * 46_000;
        match rt.rotate(&mut rp, &lane, &data, t, false, t) {
            Step::Retry { .. } => {}
            Step::Swap { .. } => panic!("step {i}: the default document has no messages"),
        }
    }
    rt.flush();
    assert_eq!(log.lock().unwrap().len(), 1, "one write for the one (unchanged) state");
    assert_eq!(rt.writes(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// (d) dropping the rotator flushes: the loop's exit path cannot lose the documents.
#[test]
fn dropping_the_rotator_flushes_the_documents() {
    let dir = tmpdir("drop");
    {
        let mut rt = Rotator::with_dir(1_781_000_000_000, dir.clone());
        let mut rp = Replay::new(Vec::new());
        let lane = dummy_lane();
        let data = DashboardData::default();
        match rt.rotate(&mut rp, &lane, &data, 1_781_000_000_000, false, 1_781_000_000_000) {
            Step::Retry { .. } => {}
            Step::Swap { .. } => unreachable!(),
        }
        // no flush(): the Drop must do it
    }
    let rot = std::fs::read_to_string(dir.join(ROTATION_FILE)).expect("rotation document written on drop");
    let prefs = std::fs::read_to_string(dir.join(PREFS_FILE)).expect("prefs document written on drop");
    assert_eq!(rot, "{\"recent\":[]}");
    assert_eq!(prefs, "{\"less\":{}}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A beat writer that logs into the same trace as the store, so the ORDER is visible.
struct LogBeat(Arc<Mutex<Vec<String>>>);

impl BeatWriter for LogBeat {
    fn write(&mut self, _b: &Beat) -> io::Result<()> {
        self.0.lock().unwrap().push("beat".to_string());
        Ok(())
    }
}

/// (c) SHUTDOWN_EARLY: the documents are flushed BEFORE the beat (the `hooks` ordering rule).
#[test]
fn the_shutdown_flush_runs_before_the_beat() {
    let trace = Arc::new(Mutex::new(Vec::new()));
    // a writer that records into `trace`
    struct TraceWriter(Arc<Mutex<Vec<String>>>);
    impl StateWriter for TraceWriter {
        fn write(&mut self, _s: &MsgState) -> io::Result<()> {
            self.0.lock().unwrap().push("write".to_string());
            Ok(())
        }
    }
    let mut p2 = Persist::new(Box::new(TraceWriter(trace.clone())));
    p2.submit(st(1));
    let mut hooks = Hooks::new(1_781_000_000_000, Box::new(LogBeat(trace.clone())));
    hooks.add(Box::new(p2.flusher()));
    hooks.shutdown_early(1_000, 1_781_000_000_000).expect("beat write");
    let t = trace.lock().unwrap().clone();
    assert_eq!(t, vec!["write".to_string(), "beat".to_string()], "flush must precede the beat: {t:?}");
    assert_eq!(hooks.seq(), 1);
}

/// SUSPEND flushes too (the display going to sleep is a shutdown risk on the device).
#[test]
fn suspend_flushes_the_queue() {
    let trace = Arc::new(Mutex::new(Vec::new()));
    struct TraceWriter(Arc<Mutex<Vec<String>>>);
    impl StateWriter for TraceWriter {
        fn write(&mut self, _s: &MsgState) -> io::Result<()> {
            self.0.lock().unwrap().push("write".to_string());
            Ok(())
        }
    }
    let mut p = Persist::new(Box::new(TraceWriter(trace.clone())));
    p.submit(st(3));
    let mut hooks = Hooks::null(0);
    hooks.add(Box::new(p.flusher()));
    hooks.suspend(1_000, 1_000).expect("beat");
    assert_eq!(trace.lock().unwrap().len(), 1, "SUSPEND must flush the pending state");
    hooks.resume(2_000, 2_000).expect("beat");
    assert_eq!(trace.lock().unwrap().len(), 1, "RESUME has nothing to flush");
}
