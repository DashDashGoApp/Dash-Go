//! T6-C1: the lifecycle seam's dispatch contract (plan:163, audit §3, D10).
//!
//! A fake host drives `suspend` -> `resume` -> `shutdown_early` through [`Hooks`] with two
//! recording participants and a recording beat writer, and asserts the exact recorded call order:
//! registration order inside an event, and **every participant's flush before the beat write**.
//! A single mutation of `Hooks::emit` (beat first, then the participants) fails
//! `suspend_resume_shutdown_order` — see the chunk notes; the other test files are untouched by it.
use std::sync::{Arc, Mutex};

use dashgo_kiosk::kiosk::hooks::{iso_utc, Beat, BeatWriter, FileBeat, Hooks, LifecycleEvent, Participant, BEAT_INTERVAL_MS};

type Log = Arc<Mutex<Vec<String>>>;

fn log() -> Log {
    Arc::new(Mutex::new(Vec::new()))
}

fn entries(l: &Log) -> Vec<String> {
    l.lock().unwrap().clone()
}

/// One participant: records `flush:<name>:<EVENT>` per dispatch.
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

/// The fake beat sink: records `beat:<seq>` in the same log, so one vector carries the interleaving.
struct RecBeat(Log);

impl BeatWriter for RecBeat {
    fn write(&mut self, beat: &Beat) -> std::io::Result<()> {
        self.0.lock().unwrap().push(format!("beat:{}", beat.seq));
        Ok(())
    }
}

const BOOT: i64 = 1_764_100_000_000;

fn seam() -> (Hooks, Log) {
    let l = log();
    let hooks = Hooks::new(BOOT, Box::new(RecBeat(Arc::clone(&l))))
        .with(Box::new(Flusher { name: "msgs", log: Arc::clone(&l) }))
        .with(Box::new(Flusher { name: "prefs", log: Arc::clone(&l) }));
    (hooks, l)
}

#[test]
fn suspend_resume_shutdown_order() {
    let (mut h, l) = seam();
    assert_eq!(h.names(), vec!["msgs", "prefs"]);
    h.suspend(1_000, BOOT + 1_000).unwrap();
    h.resume(2_000, BOOT + 2_000).unwrap();
    h.shutdown_early(3_000, BOOT + 3_000).unwrap();

    assert_eq!(
        entries(&l),
        vec![
            "flush:msgs:SUSPEND@1000",
            "flush:prefs:SUSPEND@1000",
            "beat:1",
            "flush:msgs:RESUME@2000",
            "flush:prefs:RESUME@2000",
            "beat:2",
            "flush:msgs:SHUTDOWN_EARLY@3000",
            "flush:prefs:SHUTDOWN_EARLY@3000",
            "beat:3",
        ],
        "registration order inside an event, and the beat strictly after every flush"
    );
    assert_eq!(h.seq(), 3);
    assert_eq!(h.boot_epoch(), BOOT);
}

/// The ordering rule stated as an invariant: in the SHUTDOWN_EARLY segment, the LAST flush comes
/// before the beat. This is the assertion a swapped `emit` breaks first.
#[test]
fn shutdown_flushes_before_the_beat_write() {
    let (mut h, l) = seam();
    h.shutdown_early(500, BOOT).unwrap();
    let e = entries(&l);
    let last_flush = e.iter().rposition(|s| s.starts_with("flush:")).expect("a flush ran");
    let beat = e.iter().position(|s| s.starts_with("beat:")).expect("a beat was written");
    assert!(last_flush < beat, "SHUTDOWN_EARLY must flush before the beat write: {e:?}");
}

#[test]
fn tick_is_gated_to_the_interval() {
    let (mut h, l) = seam();
    assert!(h.beat_due(0), "the boot beat is due on a fresh seam");
    h.tick(0, BOOT).unwrap();
    assert_eq!(entries(&l), vec!["beat:1"], "tick dispatches no lifecycle event");
    h.tick(BEAT_INTERVAL_MS - 1, BOOT).unwrap();
    assert_eq!(entries(&l), vec!["beat:1"], "inside the window tick writes nothing (never per frame)");
    h.tick(BEAT_INTERVAL_MS, BOOT).unwrap();
    assert_eq!(entries(&l), vec!["beat:1", "beat:2"], "at the interval tick writes once");
}

#[test]
fn beat_document_matches_d10() {
    let b = Beat { seq: 7, boot_epoch: BOOT, ts: 0, version: "2.0.0".into() };
    assert_eq!(b.json(), r#"{"seq":7,"bootEpoch":1764100000000,"ts":"1970-01-01T00:00:00Z","version":"2.0.0"}"#);
    // A real timestamp, second precision, UTC with the Z suffix (D10's `ts` shape).
    assert_eq!(iso_utc(BOOT + 3_661_000), "2025-11-25T20:47:41Z");
}

#[test]
fn file_beat_writes_one_atomic_document() {
    let dir = std::env::temp_dir().join(format!("dg-beat-{}-{}", std::process::id(), BOOT));
    let _ = std::fs::remove_dir_all(&dir);
    let mut w = FileBeat::new(&dir);
    w.write(&Beat { seq: 1, boot_epoch: BOOT, ts: BOOT, version: "2.0.0".into() }).unwrap();
    let path = w.path().to_path_buf();
    assert_eq!(path.file_name().unwrap(), "kiosk-beat.json");
    let text = std::fs::read_to_string(&path).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["seq"], 1);
    assert_eq!(v["bootEpoch"], BOOT);
    assert_eq!(v["version"], "2.0.0");
    assert_eq!(v.as_object().unwrap().len(), 4, "exactly the four D10 keys: {text}");
    // Overwrite: still one document, no temp left behind.
    w.write(&Beat { seq: 2, boot_epoch: BOOT, ts: BOOT + 1, version: "2.0.0".into() }).unwrap();
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(v["seq"], 2);
    let left: Vec<String> = std::fs::read_dir(&dir).unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(left, vec!["kiosk-beat.json".to_string()], "temp file must be renamed, not left");
    let _ = std::fs::remove_dir_all(&dir);
}
