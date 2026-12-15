// The MIT-SHM segment lifecycle (owner finding 2026-11-27: the native kiosk died with SIGBUS
// (rc=135) 2 s after boot on the dev device, and kiosk.sh fell back to web).
//
// Mechanism: the segment lived in /dev/shm under `/dashgo-kiosk-<pid>` and was only unlinked by
// Drop. A kiosk stopped by a signal (lightdm restart, the kiosk.sh watchdog) never runs Drop, so
// every restart stranded 8,294,400 bytes in a 232 MB tmpfs; after ~28 restarts it was 100 % full,
// shm_open + ftruncate still succeed, and the first write into the mmap faults as SIGBUS.
// Two gates, both biting:
//   1. the segment must already be UNLINKED while it is still mapped (unlinked-after-attach:
//      the object survives for our fd and the X server's attach_fd, so no death can strand it);
//   2. startup must sweep segments left by a DEAD pid and leave a live one alone.
use std::fs;
use std::path::{Path, PathBuf};

use dashgo_kiosk::x11;

const PREFIX: &str = "dashgo-kiosk-";

/// Removes the fixture files and reaps the live fixture children even when an assertion fires
/// mid-test (a plain cleanup line at the end of the test leaks them on every red run).
struct FixtureGuard { files: Vec<PathBuf>, children: Vec<std::process::Child> }

impl Drop for FixtureGuard {
    fn drop(&mut self) {
        for p in &self.files { let _ = fs::remove_file(p); }
        for c in self.children.drain(..) { let mut c = c; let _ = c.kill(); let _ = c.wait(); }
    }
}

/// The segment name is `/dashgo-kiosk-<pid>`, so EVERY test in this binary creates the SAME path
/// (one process, one pid). Two of them therefore race inside the shm_open(O_EXCL)→unlink window and
/// one loses with EEXIST — found by the 2026-11-27 release suite, where this binary's third test
/// also wrote a fixture FILE under our own pid's name. Both creators hold this lock; a poisoned lock
/// (an earlier red) must not cascade, hence `into_inner`.
static SEG_SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn seg_lock() -> std::sync::MutexGuard<'static, ()> {
    SEG_SERIAL.lock().unwrap_or_else(|p| p.into_inner())
}

fn path_for(pid: u32) -> PathBuf { PathBuf::from(format!("/dev/shm/{PREFIX}{pid}")) }

/// A pid that is provably dead: a child we reaped, verified with the sweep's own liveness rule
/// (the sweep must skip it, so a recycled pid would make this test vacuous rather than wrong).
fn dead_pid() -> u32 {
    for _ in 0..32 {
        let Ok(mut child) = std::process::Command::new("sleep").arg("0").spawn() else { continue };
        let pid = child.id();
        let _ = child.wait(); // reaped: this pid is now dead
        if pid != std::process::id() && pid > 1 && !Path::new(&format!("/proc/{pid}")).exists() {
            return pid;
        }
    }
    panic!("could not obtain a dead pid for the sweep gate");
}

#[test]
fn segment_is_unlinked_while_still_mapped() {
    let _serial = seg_lock(); // same segment name as the other creator test; see SEG_SERIAL
    // 4 KiB keeps the gate cheap; the device segment is 1920*1080*4.
    let seg = x11::shm_segment(4096).expect("a 4 KiB POSIX shm segment must be creatable here");
    let mine = path_for(std::process::id());
    assert!(!mine.exists(),
        "the segment must be unlinked from /dev/shm immediately after creation: a kiosk killed by a \
         signal never runs Drop, and every stranded 8.3 MB segment is one step towards the full \
         tmpfs that faults the next boot as SIGBUS (found at {mine:?})");
    // Non-vacuity: the mapping is real and writable at both ends after the unlink.
    unsafe {
        *seg.ptr = 0x5A;
        *seg.ptr.add(seg.len - 1) = 0xA5;
        assert_eq!(*seg.ptr, 0x5A, "the mapping must still be writable after the unlink");
        assert_eq!(*seg.ptr.add(seg.len - 1), 0xA5, "the last page must be writable after the unlink");
    }
    drop(seg);
    assert!(!mine.exists(), "dropping the segment must leave nothing in /dev/shm");
}

#[test]
fn sweep_reclaims_a_dead_pids_segment_and_spares_a_live_one() {
    let dead = dead_pid();
    // NEVER a fixture under our own pid: this file is created with a plain write, and the two
    // segment tests in this binary create `/dev/shm/dashgo-kiosk-<our pid>` with O_EXCL — the file
    // made them fail with EEXIST whenever the tests overlapped (release suite, 2026-11-27). The
    // live-pid gates are satisfied just as well by live pids that are not ours.
    let live_a = std::process::Command::new("sleep").arg("30").spawn().expect("live fixture process A");
    let live_b = std::process::Command::new("sleep").arg("30").spawn().expect("live fixture process B");
    let (live, foreign_live) = (live_a.id(), live_b.id());
    assert_ne!(live, std::process::id(), "a live fixture pid must never be this process");
    assert_ne!(foreign_live, std::process::id(), "a live fixture pid must never be this process");
    let (f_dead, f_live) = (path_for(dead), path_for(live));
    let f_foreign = path_for(foreign_live);
    let junk_notapid = PathBuf::from(format!("/dev/shm/{PREFIX}notapid"));
    let junk_other = PathBuf::from(format!("/dev/shm/other-{dead}"));
    for p in [&f_dead, &f_live, &f_foreign, &junk_notapid, &junk_other] {
        assert!(!p.to_string_lossy().contains(&format!("{PREFIX}{}", std::process::id())),
            "no fixture may claim this process's own segment name");
        fs::write(p, b"x").expect("fixture segment file");
    }
    let _guard = FixtureGuard {
        files: [&f_dead, &f_live, &f_foreign, &junk_notapid, &junk_other].map(|p| p.clone()).to_vec(),
        children: vec![live_a, live_b],
    };
    assert!(!Path::new(&format!("/proc/{dead}")).exists(), "the sweep's dead pid must still be dead");
    assert!(Path::new(&format!("/proc/{foreign_live}")).exists(), "the sweep's foreign live pid must be alive");

    let swept = x11::sweep_stale_segments();
    assert!(!f_dead.exists(), "a segment owned by a DEAD pid must be reclaimed (the leak: {f_dead:?})");
    assert!(f_live.exists(), "a segment whose pid is ALIVE must never be unlinked ({f_live:?})");
    assert!(f_foreign.exists(),
        "a segment of any OTHER LIVE pid must never be unlinked — liveness, not just 'not me' ({f_foreign:?})");
    assert!(junk_notapid.exists(), "a name that is not `dashgo-kiosk-<pid>` must be left alone");
    assert!(junk_other.exists(), "another program's file must be left alone");
    assert!(swept >= 1, "the sweep must report what it reclaimed (got {swept})");
}

#[test]
fn a_segment_the_free_tmpfs_cannot_back_refuses_instead_of_faulting() {
    let _serial = seg_lock(); // same segment name as the other creator test; see SEG_SERIAL
    // The device failure mode, made safe: a size the shm tmpfs cannot back must come back as an
    // error (the caller then paints through the plain PutImage path), never as a mapping that
    // faults as SIGBUS on the first present. Sized from the live tmpfs, not a constant, so this
    // is the same gate on the 232 MB device and a 31 GB rig.
    let small = x11::shm_segment(4096).expect("non-vacuity: a small segment must map here");
    drop(small);
    let free = x11::shm_free_bytes().expect("/dev/shm must be statvfs-able on every supported host");
    let over = free as usize + 64 * 1024 * 1024;
    match x11::shm_segment(over) {
        Err(why) => {
            eprintln!("OK: {over} bytes refused up front ({free} free): {why}");
            assert!(!path_for(std::process::id()).exists(),
                "a refused segment must leave nothing behind in /dev/shm");
        }
        Ok(seg) => {
            // If it mapped anyway, prove the guard is what we think: the write probe must have
            // backed the last page, so writing through the mapping cannot fault.
            unsafe {
                *seg.ptr.add(seg.len - 1) = 3;
                assert_eq!(*seg.ptr.add(seg.len - 1), 3, "a mapped oversized segment must be writable, not SIGBUS");
            }
            panic!("a segment {over} bytes wide with only {free} free must be refused, not mapped");
        }
    }
}
