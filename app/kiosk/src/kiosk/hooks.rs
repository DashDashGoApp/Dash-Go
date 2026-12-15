//! T6-C1 — the lifecycle hook seam (plan:163, audit §3, decision D10).
//!
//! The web client listens for `visibilitychange` in 7 files, `pagehide` in one, and has no
//! `beforeunload` at all (audit §3). The native kiosk has no lifecycle module today. This module
//! is that single seam: later chunks (C5 signal handling, C6 display-sleep, C7 SSE) register a
//! [`Participant`] here instead of growing another set of ad-hoc branches in the frame loop.
//!
//! # Named events
//! [`LifecycleEvent`] maps the plan's three names onto the two real flush sites:
//! * `Suspend`       — `messages-core.js:193` (hidden): flush message history + prefs; later also
//!   radar stop, oauth poll stop, idle-timer pause;
//! * `Resume`        — `messages-fit.js:382` / `oauth-display.js:83` / `settings-idle-scroll.js:196`:
//!   re-reconcile what the suspend paused;
//! * `ShutdownEarly` — `messages-core.js:192` (`pagehide`): flush before exit.
//!
//! # The SHUTDOWN_EARLY ordering rule (T6:163)
//! [`Hooks::shutdown_early`] runs **every participant's flush first, in registration order, and
//! only then writes the beat**. The beat is a liveness/freshness record; a beat written before
//! the flushes would claim "clean shutdown" for state that had not reached disk yet. The same
//! rule holds for `Suspend`/`Resume` (they are state changes too, so they also beat) and for
//! [`Hooks::tick`], which dispatches nothing and only gates the periodic beat.
//!
//! A participant that fails must not abort the dispatch: `Participant::on` returns `()`, so one
//! broken store cannot stop the others from flushing, nor stop the beat. `BeatWriter::write`
//! returns the error (the beat is a file) and the seam reports it to the caller.
//!
//! # The rotator flush (FX42-4)
//! `rotator.rs` used to persist both documents synchronously on **every** rotate, which made a
//! `SUSPEND`/`SHUTDOWN_EARLY` flush equivalent-by-construction (audit §3 row 1) and is why C1
//! registered no participant. FX42-4 moved the write onto a one-slot coalescing worker
//! (`msgstore::Persist`), so there IS now queued state: `msgstore::RotatorFlush` is the
//! participant that flushes it, and it must be registered (`Rotator::flusher`) to inherit the
//! ordering above. The `Persist` value's own `Drop` also flushes, so the loop's exit path is
//! covered even where the participant is not registered.
//!
//! # The beat (D10, plan:84)
//! `~/dashboard/state/kiosk-beat.json` = `{"seq":N,"bootEpoch":E,"ts":ISO,"version":"X.Y.Z"}`,
//! written on boot, on a state change, and at most every 10 minutes — **never per frame**.
//! [`Hooks`] owns the seq counter (monotonic across a boot; a new process re-reads it in C5),
//! the boot epoch and the interval gate. [`BeatWriter`] is the storage seam: [`NullBeat`] (the
//! default the loop uses until C5 wires the real path), [`MemoryBeat`] for tests, and
//! [`FileBeat`], a real atomic writer to a **caller-given** directory (temp file + fsync +
//! rename, so a reader never sees a half-written beat). C1 writes no file from the loop.
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// D10: the periodic beat interval — "at most every 10 min".
pub const BEAT_INTERVAL_MS: u64 = 10 * 60 * 1000;
/// D10: the beat document's file name inside the caller-given state directory.
pub const BEAT_FILE: &str = "kiosk-beat.json";

/// The plan's three named lifecycle events (plan:163).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LifecycleEvent {
    Suspend,
    Resume,
    ShutdownEarly,
}

impl LifecycleEvent {
    /// The upstream name, for logs (`SUSPEND` / `RESUME` / `SHUTDOWN_EARLY`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Suspend => "SUSPEND",
            Self::Resume => "RESUME",
            Self::ShutdownEarly => "SHUTDOWN_EARLY",
        }
    }
}

/// One registered lifecycle participant: a flush, an idle-timer pause, an SSE reconnect — one
/// small object per concern, so the loop needs no knowledge of any of them.
pub trait Participant {
    /// Stable name for the dispatch log.
    fn name(&self) -> &'static str;
    /// Handle one event. Called in registration order; must not panic on a store error (log and
    /// carry on) so a single broken participant cannot block the others' flushes.
    fn on(&mut self, ev: LifecycleEvent, now_ms: u64);
}

/// The D10 beat document. `ts` is Unix ms here and rendered ISO-8601 UTC in [`Beat::json`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beat {
    /// Monotonic write counter (D10's `seq`; advances on every write, never resets mid-run).
    pub seq: u64,
    /// The process's boot wall clock (Unix ms), constant for the run (D10's `bootEpoch`).
    pub boot_epoch: i64,
    /// Wall clock of this write (Unix ms) (D10's `ts`).
    pub ts: i64,
    /// The kiosk version (D10's `version`).
    pub version: String,
}

impl Beat {
    /// The exact on-disk shape: `{"seq":N,"bootEpoch":E,"ts":"…Z","version":"X.Y.Z"}` — field
    /// order as D10 names it, no trailing newline, no other keys.
    pub fn json(&self) -> String {
        format!(
            "{{\"seq\":{},\"bootEpoch\":{},\"ts\":\"{}\",\"version\":\"{}\"}}",
            self.seq,
            self.boot_epoch,
            iso_utc(self.ts),
            self.version
        )
    }
}

/// Where the beat goes. The seam owns the write cadence; the writer only stores one document.
pub trait BeatWriter {
    fn write(&mut self, beat: &Beat) -> io::Result<()>;
}

/// The default until C5 wires the real path: accepts every write and stores nothing, so the
/// loop's clean-exit call is behaviour-neutral (C1's hard requirement).
pub struct NullBeat;

impl BeatWriter for NullBeat {
    fn write(&mut self, _beat: &Beat) -> io::Result<()> {
        Ok(())
    }
}

/// The test/evidence writer: keeps every beat in memory, in write order.
#[derive(Default, Debug)]
pub struct MemoryBeat {
    pub writes: Vec<Beat>,
}

impl BeatWriter for MemoryBeat {
    fn write(&mut self, beat: &Beat) -> io::Result<()> {
        self.writes.push(beat.clone());
        Ok(())
    }
}

/// A real atomic writer to a caller-given state directory: `dir/kiosk-beat.json`, written as a
/// pid-suffixed temp file, fsynced, then renamed over the target — a reader (the updater, a
/// doctor check) never sees a half-written document, and a power cut leaves either the old or
/// the new beat, never a truncated one.
pub struct FileBeat {
    path: PathBuf,
}

impl FileBeat {
    /// `dir` is created on first write. The kiosk's production dir is `$HOME/dashboard/state`.
    pub fn new(dir: &Path) -> Self {
        Self { path: dir.join(BEAT_FILE) }
    }
    /// The document this writer maintains.
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// The `seq` of the document already at [`FileBeat::path`], if it is readable and carries a
    /// non-negative integer `seq`. Absent, unreadable or malformed => `None`: D10's counter must
    /// survive a reboot, but a corrupt file must never stop the kiosk from booting (C5).
    pub fn read_seq(&self) -> Option<u64> {
        let text = std::fs::read_to_string(&self.path).ok()?;
        let v: serde_json::Value = serde_json::from_str(&text).ok()?;
        v.get("seq")?.as_u64()
    }
}

/// The `seq` to continue from in `dir`: the previous boot's beat, or 0 when there is nothing
/// usable there (first boot, wiped state dir, truncated write, junk).
pub fn seq_on_disk(dir: &Path) -> u64 {
    FileBeat::new(dir).read_seq().unwrap_or(0)
}

impl BeatWriter for FileBeat {
    fn write(&mut self, beat: &Beat) -> io::Result<()> {
        if let Some(d) = self.path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = self.path.with_extension(format!("json.tmp.{}", std::process::id()));
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(beat.json().as_bytes())?;
        f.sync_all()?; // D10: survives a power cut, not just a process exit
        drop(f);
        std::fs::rename(&tmp, &self.path)
    }
}

/// The seam: the ordered participant registry, the beat cadence and the boot epoch. Constructed
/// once by the owner (`frame::run` today, `xhost`/`main` from C5 on) and driven by the loop.
pub struct Hooks {
    parts: Vec<Box<dyn Participant>>,
    beat: Box<dyn BeatWriter>,
    seq: u64,
    boot_epoch: i64,
    /// Monotonic ms of the last beat write; None = nothing written yet (boot beat is due).
    last_beat: Option<u64>,
}

impl Hooks {
    /// A seam with `beat` as its writer. `boot_epoch` is `Host::epoch_ms()` at startup.
    pub fn new(boot_epoch: i64, beat: Box<dyn BeatWriter>) -> Self {
        Self::new_at(boot_epoch, beat, 0)
    }

    /// As [`Hooks::new`], continuing from `seq` — the previous boot's last `seq` (C5 reads it
    /// back from `kiosk-beat.json` with [`seq_on_disk`]), so the counter strictly advances across
    /// restarts and D10's updater gate (`≥ 5 advances across ≥ 3 boot epochs`) can be met.
    pub fn new_at(boot_epoch: i64, beat: Box<dyn BeatWriter>, seq: u64) -> Self {
        Self { parts: Vec::new(), beat, seq, boot_epoch, last_beat: None }
    }

    /// C1's production instance: no participants, no file (see [`NullBeat`]). Behaviour-neutral.
    pub fn null(boot_epoch: i64) -> Self {
        Self::new(boot_epoch, Box::new(NullBeat))
    }

    /// Register a participant. Dispatch order is registration order, for every event.
    pub fn add(&mut self, p: Box<dyn Participant>) {
        self.parts.push(p);
    }

    /// Builder form of [`Hooks::add`].
    pub fn with(mut self, p: Box<dyn Participant>) -> Self {
        self.add(p);
        self
    }

    /// The last written beat's seq (0 = nothing written yet).
    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// The process's boot epoch (Unix ms), as written in every beat.
    pub fn boot_epoch(&self) -> i64 {
        self.boot_epoch
    }

    /// The registered participants' names, in dispatch order (the log line's payload).
    pub fn names(&self) -> Vec<&'static str> {
        self.parts.iter().map(|p| p.name()).collect()
    }

    /// `SUSPEND`: dispatch to every participant in order, then beat (a state change).
    pub fn suspend(&mut self, now_ms: u64, epoch_ms: i64) -> io::Result<()> {
        self.emit(LifecycleEvent::Suspend, now_ms, epoch_ms)
    }

    /// `RESUME`: dispatch to every participant in order, then beat (a state change).
    pub fn resume(&mut self, now_ms: u64, epoch_ms: i64) -> io::Result<()> {
        self.emit(LifecycleEvent::Resume, now_ms, epoch_ms)
    }

    /// `SHUTDOWN_EARLY` (plan:163): **every participant's flush first, in registration order,
    /// then the beat write**. This ordering is the contract later chunks rely on.
    pub fn shutdown_early(&mut self, now_ms: u64, epoch_ms: i64) -> io::Result<()> {
        self.emit(LifecycleEvent::ShutdownEarly, now_ms, epoch_ms)
    }

    /// The periodic gate: writes a beat only when the boot beat is still due or
    /// [`BEAT_INTERVAL_MS`] has elapsed since the last write. Dispatches no event, so calling it
    /// every wake is free of side effects — but D10 says "never per frame", so the loop calls it
    /// once per WAKE (and not while idle beats are still inside the window).
    pub fn tick(&mut self, now_ms: u64, epoch_ms: i64) -> io::Result<()> {
        if self.beat_due(now_ms) {
            self.write_beat(now_ms, epoch_ms);
        }
        Ok(())
    }

    /// True when [`Hooks::tick`] at `now_ms` would write: no beat yet, or the interval elapsed.
    pub fn beat_due(&self, now_ms: u64) -> bool {
        match self.last_beat {
            None => true,
            Some(t) => now_ms.saturating_sub(t) >= BEAT_INTERVAL_MS,
        }
    }

    /// Dispatch, then beat: the one place the ordering rule is implemented.
    fn emit(&mut self, ev: LifecycleEvent, now_ms: u64, epoch_ms: i64) -> io::Result<()> {
        for p in &mut self.parts {
            p.on(ev, now_ms);
        }
        // Ordering rule: the flush dispatch above has completed before this line runs.
        let beat = self.next_beat(epoch_ms);
        let r = self.beat.write(&beat);
        if r.is_ok() {
            self.last_beat = Some(now_ms); // a failed write leaves the beat due, so tick retries
        }
        r
    }

    fn write_beat(&mut self, now_ms: u64, epoch_ms: i64) {
        let beat = self.next_beat(epoch_ms);
        match self.beat.write(&beat) {
            Ok(()) => self.last_beat = Some(now_ms),
            // A failed write leaves the beat due; the next tick retries (bounded by the loop's
            // wake rate, not by frames — the kiosk wakes at least once a second).
            Err(e) => eprintln!("BEAT write failed ({e}); will retry"),
        }
    }

    fn next_beat(&mut self, epoch_ms: i64) -> Beat {
        self.seq += 1;
        Beat { seq: self.seq, boot_epoch: self.boot_epoch, ts: epoch_ms, version: env!("CARGO_PKG_VERSION").to_string() }
    }
}

/// ISO-8601 UTC, second precision, from Unix ms (`2026-11-25T18:04:05Z`) — D10's `ts` shape,
/// and the same civil-calendar arithmetic the clock uses (`time::civil::civil_from_days`).
pub fn iso_utc(epoch_ms: i64) -> String {
    let z = epoch_ms.div_euclid(86_400_000);
    let tod = epoch_ms.rem_euclid(86_400_000);
    let (y, m, d) = crate::time::civil::civil_from_days(z);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", tod / 3_600_000, tod / 60_000 % 60, tod / 1000 % 60)
}
