//! FX42-4 — the rotation documents' writer: deduplicated, coalescing, off the frame thread.
//!
//! 1.5.26 writes both `localStorage` keys synchronously in the swap handler
//! (`messages-core.js:170-207`); the native port mirrored that with two `create_dir_all` +
//! `write` + `rename` triples on the FRAME THREAD at every dwell deadline (`rotator::persist`),
//! changed or not. An SD card's metadata operations are tens of milliseconds and unbounded under
//! a wear-levelling stall, and they landed on the frame that starts the message fade.
//!
//! This module keeps the same on-disk contract (same atomic temp+rename, same bytes, same file
//! names) and changes only WHEN the write happens:
//!
//! * [`Persist::submit`] compares the serialized state with the last one submitted and drops an
//!   unchanged state on the floor (a `Retry` rotation writes nothing);
//! * the write itself runs on one worker thread with a ONE-SLOT queue: a state submitted while an
//!   earlier one is still being written REPLACES any other pending state, so the last state always
//!   wins and a burst of rotations costs at most two writes (`tests/message_persist_worker.rs`);
//! * [`Persist`]'s `Drop` and [`RotatorFlush`] (the `hooks` `Suspend`/`ShutdownEarly` participant
//!   `hooks.rs` documents) both flush the slot before the process exits.
//!
//! The writer is a trait so the tests inject one and count writes without touching a filesystem.
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;

use super::hooks::{LifecycleEvent, Participant};
use super::rotator::{PREFS_FILE, ROTATION_FILE};

/// One rotation's persisted state: the two documents' exact bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MsgState {
    pub rotation: String,
    pub prefs: String,
}

/// Where the two documents go. `write` receives the whole state (both documents), so a store can
/// never half-persist a pair.
pub trait StateWriter: Send + 'static {
    fn write(&mut self, st: &MsgState) -> io::Result<()>;
}

/// The production writer: `dir/dashboard-messageRotation-v1.json` and
/// `dir/dashboard-messageCategoryPrefs-v1.json`, each through a pid-suffixed temp file + rename.
pub struct FileStore {
    dir: PathBuf,
}

impl FileStore {
    pub fn new(dir: impl Into<PathBuf>) -> FileStore {
        FileStore { dir: dir.into() }
    }
}

impl StateWriter for FileStore {
    fn write(&mut self, st: &MsgState) -> io::Result<()> {
        write_atomic(&self.dir.join(ROTATION_FILE), st.rotation.as_bytes())?;
        write_atomic(&self.dir.join(PREFS_FILE), st.prefs.as_bytes())
    }
}

/// temp file + rename — a reader never sees a half-written document.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

struct Slot {
    /// the one pending state (last wins)
    job: Option<MsgState>,
    writing: bool,
    stop: bool,
    alive: bool,
}

struct Shared {
    slot: Mutex<Slot>,
    cv: Condvar,
    writes: AtomicUsize,
    errors: AtomicUsize,
    reported: AtomicBool,
}

impl Shared {
    /// FX78: the ONE way this mutex is taken. FX28 contains a panic on the loop's stack, but a panic
    /// that unwinds while a producer holds this slot POISONS it: every later `.lock().unwrap()`
    /// panics, the guard counts three in 60 s, and one bad frame step becomes an exit. Recovery keeps
    /// the data (`into_inner` — the slot is a couple of `Option`s and three flags, never half-updated)
    /// and CLEARS the poison, so `Condvar::wait` keeps parking instead of returning `Err` forever.
    fn slot(&self) -> MutexGuard<'_, Slot> {
        match self.slot.lock() {
            Ok(g) => g,
            Err(e) => {
                self.slot.clear_poison();
                e.into_inner()
            }
        }
    }

    /// Park on the condvar, recovering from a poison. A `wait` on a poisoned mutex returns `Err`
    /// IMMEDIATELY, so leaving the poison in place would turn a parked writer into a busy spin until
    /// the next submit — the same recovery, and the same clearing, as [`Shared::slot`].
    fn wait<'a>(&self, g: MutexGuard<'a, Slot>) -> MutexGuard<'a, Slot> {
        match self.cv.wait(g) {
            Ok(g) => g,
            Err(e) => {
                self.slot.clear_poison();
                e.into_inner()
            }
        }
    }

    fn submit(&self, st: MsgState) {
        let mut g = self.slot();
        g.job = Some(st); // last-wins: an unwritten state is replaced, never queued
        self.cv.notify_all();
    }

    /// Block until the worker is idle (nothing pending, nothing in flight) or gone.
    fn flush(&self) {
        let mut g = self.slot();
        while g.alive && (g.writing || g.job.is_some()) {
            g = self.wait(g);
        }
    }

    fn stop(&self) {
        self.slot().stop = true;
        self.cv.notify_all();
    }

    fn quit(&self) {
        let mut g = self.slot();
        g.alive = false;
        self.cv.notify_all();
    }
}

/// The one-slot coalescing writer.
pub struct Persist {
    shared: Arc<Shared>,
    handle: Option<JoinHandle<()>>,
    /// producer-side dedupe: the last state submitted (an equal state is not submitted again)
    last: Option<MsgState>,
}

impl Persist {
    /// Spawn the worker for `writer`.
    pub fn new(writer: Box<dyn StateWriter>) -> Persist {
        let shared = Arc::new(Shared {
            slot: Mutex::new(Slot { job: None, writing: false, stop: false, alive: true }),
            cv: Condvar::new(),
            writes: AtomicUsize::new(0),
            errors: AtomicUsize::new(0),
            reported: AtomicBool::new(false),
        });
        let s = shared.clone();
        let handle = std::thread::Builder::new().name("msg-persist".into()).spawn(move || run(s, writer)).ok();
        Persist { shared, handle, last: None }
    }

    /// Queue `st` unless it equals the state already submitted. Never blocks on the disk.
    pub fn submit(&mut self, st: MsgState) {
        if self.last.as_ref() == Some(&st) {
            return;
        }
        self.last = Some(st.clone());
        self.shared.submit(st);
    }

    /// Block until the queue is drained (shutdown/suspend flush).
    pub fn flush(&mut self) {
        self.shared.flush();
    }

    /// Completed writes (evidence for the tests and the summary line).
    pub fn writes(&self) -> usize {
        self.shared.writes.load(Ordering::SeqCst)
    }

    /// Failed writes (the worker keeps the last state and retries on the next submit).
    pub fn errors(&self) -> usize {
        self.shared.errors.load(Ordering::SeqCst)
    }

    /// The `Suspend`/`ShutdownEarly` participant: flushes the queue in place.
    pub fn flusher(&self) -> RotatorFlush {
        RotatorFlush { shared: self.shared.clone() }
    }
}

impl Drop for Persist {
    fn drop(&mut self) {
        self.shared.stop();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn run(shared: Arc<Shared>, mut writer: Box<dyn StateWriter>) {
    loop {
        let job = {
            let mut g = shared.slot();
            while g.job.is_none() && !g.stop {
                g = shared.wait(g);
            }
            match g.job.take() {
                Some(j) => {
                    g.writing = true;
                    j
                }
                // stop with nothing pending: the shutdown flush found nothing left to write
                None => {
                    drop(g);
                    shared.quit();
                    return;
                }
            }
        };
        let r = writer.write(&job);
        let mut g = shared.slot();
        g.writing = false;
        shared.writes.fetch_add(1, Ordering::SeqCst);
        if let Err(e) = r {
            shared.errors.fetch_add(1, Ordering::SeqCst);
            if !shared.reported.swap(true, Ordering::SeqCst) {
                eprintln!("MSG state save failed ({e}); retrying on the next rotation");
            }
        }
        shared.cv.notify_all();
        drop(g);
    }
}

/// The `hooks` participant: a flush of the queued documents on SUSPEND/SHUTDOWN_EARLY, in
/// registration order (before the beat, which is what `hooks.rs`'s ordering rule asks for).
pub struct RotatorFlush {
    shared: Arc<Shared>,
}

impl Participant for RotatorFlush {
    fn name(&self) -> &'static str {
        "msg-rotation"
    }
    fn on(&mut self, ev: LifecycleEvent, _now_ms: u64) {
        if matches!(ev, LifecycleEvent::Suspend | LifecycleEvent::ShutdownEarly) {
            self.shared.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

    fn shared() -> Arc<Shared> {
        Arc::new(Shared {
            slot: Mutex::new(Slot { job: None, writing: false, stop: false, alive: true }),
            cv: Condvar::new(),
            writes: AtomicUsize::new(0),
            errors: AtomicUsize::new(0),
            reported: AtomicBool::new(false),
        })
    }

    fn st(rotation: &str) -> MsgState {
        MsgState { rotation: rotation.to_string(), prefs: "{}".to_string() }
    }

    /// A panic while a producer holds the slot — exactly what FX28 contains on the loop's stack, and
    /// exactly what used to poison the mutex for the life of the process.
    fn poison_now(s: &Arc<Shared>) {
        let s2 = s.clone();
        let _ = std::thread::spawn(move || {
            let _g = s2.slot.lock().unwrap();
            panic!("a frame step panicked while holding the rotation slot");
        })
        .join();
    }

    /// The same, for a fixture that has no worker thread: nothing else can clear the poison, so
    /// the state can be observed. A test WITH a worker may not use this: clearing the poison is
    /// exactly what `Shared::slot`/`Shared::wait` do on recovery, so the worker can legitimately
    /// clear it between the panic and any assertion here (that was this file's flake: the parked
    /// worker woke, recovered, and the fixture's own assertion failed).
    fn poison(s: &Arc<Shared>) {
        poison_now(s);
        assert!(s.slot.is_poisoned(), "the fixture must leave the mutex poisoned");
    }

    /// FX78-1: after a contained panic poisons the slot, EVERY later call must still work. Before the
    /// fix each of these five was a `.lock().unwrap()` (or `.wait(..).unwrap()`) and panicked, so the
    /// guard's three-in-60 s rule turned one bad frame into an exit.
    #[test]
    fn a_poisoned_slot_never_panics_the_next_step() {
        let s = shared();
        poison(&s);
        s.submit(st("a"));
        s.stop();
        s.quit();
        s.flush(); // blocks on nothing: `quit` already cleared `alive`
        assert!(!s.slot.is_poisoned(), "the recovery clears the poison so `wait` parks again");
        assert_eq!(s.slot().job.as_ref().map(|j| j.rotation.as_str()), Some("a"), "the submitted state survived the poison");
    }

    /// FX78-1: `Shared::wait` handed a POISONED slot recovers instead of reporting the poison
    /// onwards (`Condvar::wait` returns `Err` once it re-acquires a poisoned mutex, which is when a
    /// parked writer sees it). A repeating waker keeps the test free of a lost-notification race:
    /// the waker cannot stop before the wait has re-locked the slot.
    #[test]
    fn a_parked_wait_recovers_from_a_poisoned_slot() {
        let s = shared();
        poison_now(&s);
        assert!(s.slot.is_poisoned(), "nothing else is running: the poison is observable");
        let g = s.slot.lock().unwrap_or_else(|e| e.into_inner()); // the poisoned guard, still poisoned
        assert!(s.slot.is_poisoned(), "taking the guard does not clear the poison");
        let done = Arc::new(AtomicBool::new(false));
        let waker = {
            let (s2, d2) = (s.clone(), done.clone());
            std::thread::spawn(move || {
                for _ in 0..5_000 {
                    if d2.load(Ordering::SeqCst) {
                        return;
                    }
                    s2.cv.notify_all();
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            })
        };
        let g = s.wait(g); // returns only once the mutex is re-acquired, through the poison
        done.store(true, Ordering::SeqCst);
        assert!(g.job.is_none() && !g.stop && g.alive, "the recovered guard is the live slot");
        drop(g);
        let _ = waker.join();
        assert!(!s.slot.is_poisoned(), "`wait` clears the poison so the next park is a real park");
        s.submit(st("c"));
        assert_eq!(s.slot().job.as_ref().map(|j| j.rotation.as_str()), Some("c"), "the slot still works");
    }

    /// FX78-1: the writer WORKER keeps writing across a poison (its parked `wait` returns the poison
    /// error, and the next `slot()` clears it instead of spinning on `Err`).
    #[test]
    fn the_writer_worker_survives_a_poisoned_slot() {
        struct Count(Arc<AtomicU32>);
        impl StateWriter for Count {
            fn write(&mut self, _st: &MsgState) -> io::Result<()> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        }
        let wrote = Arc::new(AtomicU32::new(0));
        let s = shared();
        let s2 = s.clone();
        let done = wrote.clone();
        let h = std::thread::spawn(move || run(s2, Box::new(Count(done))));
        // The worker is parked in `wait`, which released the lock. No `is_poisoned` assertion here:
        // the worker's recovery CLEARS the poison, so whether it is still set when this thread
        // looks is a scheduling race — and the recovery is the behaviour under test.
        poison_now(&s);
        s.submit(st("b"));
        for _ in 0..500 {
            if wrote.load(Ordering::SeqCst) == 1 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(wrote.load(Ordering::SeqCst), 1, "the worker must still perform the write after a poison");
        s.stop();
        s.quit();
        let _ = h.join();
    }
}