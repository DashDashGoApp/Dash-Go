//! R1b — the native kiosk's HANG beacon (Gate T7): one tiny write every 5 s, from the FRAME LOOP
//! itself, to an in-RAM file the launcher watches out of process.
//!
//! Why a file and not a socket/pipe: `kiosk.sh` is plain bash and must be able to answer "is the
//! child's loop still turning?" with `stat`/`/proc` only — no protocol, no extra process, no
//! library. Why tmpfs: the beat costs one 4 KB-ish metadata touch every 5 s, and the SD card must
//! not wear from a liveness signal (the target is `$XDG_RUNTIME_DIR`, else `/dev/shm`).
//!
//! Contract the launcher relies on (`kiosk.sh`, `kiosk_native_hang_watch`):
//! * the file exists while the loop is turning, and its **mtime** is at most `BEAT_MS` old;
//! * the content is `"<pid> <seq>\n"` — `seq` is monotonic within one process, so a stale file
//!   from a previous run can be told apart from a live one;
//! * the beat comes from the loop, NOT a helper thread: a stuck loop stops beating, which is the
//!   whole point. It is written unconditionally — never gated on `lifecycle::suspended()` — so a
//!   display that is asleep (the 60 s `checkDisplaySleep` window, T6-C6) cannot be mistaken for a
//!   hang. [`Alive::next_wake`] is a `frame_step::Wake` deadline source for the same reason: an
//!   idle kiosk with the seconds hidden sleeps until the next minute otherwise.
//!
//! D10's ten-minute `kiosk-beat.json` (the lifecycle's rotate/state beat) is untouched and still
//! owns its own meaning; this file is strictly the 5 s liveness signal.
use std::fs::{File, OpenOptions};
use std::os::unix::fs::FileExt;
use std::path::PathBuf;

/// How often the loop touches the beacon. Small enough that a 20 s stale window is 4 misses.
pub const BEAT_MS: u64 = 5_000;
/// The file name inside `$XDG_RUNTIME_DIR`.
pub const FILE_NAME: &str = "dashgo-kiosk.alive";
/// Fixed record width: every beat overwrites the same bytes, so the file never grows or shrinks
/// (a `truncate` per beat would be one more metadata write for nothing).
const RECORD: usize = 32;

/// Where the beacon lives: `DASHGO_KIOSK_ALIVE_FILE` (tests), else `$XDG_RUNTIME_DIR/dashgo-kiosk.alive`,
/// else the `/dev/shm` fallback named for the uid (a session without a runtime dir).
pub fn path() -> PathBuf {
    if let Ok(p) = std::env::var("DASHGO_KIOSK_ALIVE_FILE")
        && !p.is_empty() {
            return PathBuf::from(p);
        }
    match std::env::var("XDG_RUNTIME_DIR") {
        Ok(d) if !d.is_empty() => PathBuf::from(d).join(FILE_NAME),
        // SAFETY: `getuid` is always safe (no pointer, no state).
        _ => PathBuf::from(format!("/dev/shm/dashgo-kiosk-{}.alive", unsafe { libc::getuid() })),
    }
}

/// The loop's beacon writer: the open fd, the next due instant (monotonic ms) and the sequence.
pub struct Alive {
    fd: Option<File>,
    pid: u32,
    next: u64,
    seq: u64,
}

impl Alive {
    /// Open (create or truncate) the beacon and write the first beat, so the launcher's post-grace
    /// check can never read a *previous* run's mtime. A path that cannot be opened is not an
    /// error: the kiosk runs, the out-of-process watchdog just has nothing to read (and the
    /// launcher's own `kill -0` check still applies).
    pub fn open(now: u64) -> Alive {
        let fd = OpenOptions::new().write(true).create(true).truncate(true).open(path()).ok();
        let mut a = Alive { fd, pid: std::process::id(), next: 0, seq: 0 };
        a.write(now);
        a
    }

    /// The loop's wake for the next beat: never in the past (no busy spin) and never more than
    /// `BEAT_MS` away (so the cadence is independent of every other deadline, asleep or hidden).
    pub fn next_wake(&self, now: u64) -> u64 {
        self.next.max(now + 1).min(now + BEAT_MS)
    }

    /// One loop iteration: self-gated, so the loop can call it on every wake (60 fps during a
    /// fling) and only the 5 s cadence reaches the disk—well, the RAM.
    pub fn beat(&mut self, now: u64) {
        if now >= self.next {
            self.write(now);
        }
    }

    /// Beats written by this process (1 at open). The tests read it back from the file instead;
    /// this is the in-process view, also useful for telemetry.
    pub fn seq(&self) -> u64 {
        self.seq
    }

    fn write(&mut self, now: u64) {
        self.seq += 1;
        self.next = now + BEAT_MS;
        let Some(f) = self.fd.as_ref() else { return };
        let rec = format!("{} {}\n", self.pid, self.seq);
        let n = rec.len().min(RECORD);
        // One positional write: no truncate, no fsync (tmpfs), no allocation besides the record.
        let _ = f.write_at(&rec.as_bytes()[..n], 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_wake_is_never_in_the_past_and_never_more_than_one_cadence_away() {
        let a = Alive { fd: None, pid: 0, next: 40_000, seq: 1 };
        assert_eq!(a.next_wake(0), BEAT_MS, "a far deadline is capped at one cadence");
        assert_eq!(a.next_wake(37_500), 40_000, "an upcoming deadline is honoured");
        assert_eq!(a.next_wake(45_000), 45_001, "an overdue deadline must not spin at 0");
    }
}
