//! FX24 — the event-map worker's IMMEDIATE wake.
//!
//! FX20 made the map land, but the loop only learns about it on its next wake, and the only wake
//! the lane had was a 100 ms poll (`evmap::MAP_POLL_MS`). On a Pi Zero that poll IS the hand-off
//! latency: the worker finishes, the answer parks on the lane, and the loop sleeps up to a full
//! poll period before `evmap_tap::pickup` can take it.
//!
//! This is the eventfd the frame loop already had available: `XHost::wait_input` blocks in
//! `poll(2)` on the X connection fd, so one more fd costs nothing. The worker writes one byte after
//! delivering; the host drains it and returns an EMPTY event list, which is exactly "a wake with no
//! input" — the loop then runs its frame step, `pickup` takes the answer, and the popup is rebuilt
//! and presented in that same iteration. The 100 ms poll stays as the BACKSTOP for hosts that do
//! not watch the fd (offscreen shots, the test hosts), so nothing can be lost.
use std::os::fd::RawFd;
use std::sync::OnceLock;

/// `DASHGO_KIOSK_EVMAP_POLL=1` restores the pre-FX24 wake (the lane's 100 ms poll only) — the
/// measurement A-side and the field rollback, on the same binary.
pub fn watched() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("DASHGO_KIOSK_EVMAP_POLL").map_or(true, |v| v != "1"))
}

/// `(read, write)`, non-blocking + close-on-exec. A failed pipe is not fatal: every caller treats
/// `None` as "no immediate wake" and the poll covers it.
static PIPE: OnceLock<Option<(RawFd, RawFd)>> = OnceLock::new();

fn pipe() -> Option<(RawFd, RawFd)> {
    *PIPE.get_or_init(|| {
        let mut fds = [0i32; 2];
        // SAFETY: `pipe2` writes exactly two fds into a two-element array.
        let r = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) };
        (r == 0).then_some((fds[0], fds[1]))
    })
}

/// The read end the input wait polls (`None` = no pipe: keep polling on a timer).
pub fn read_fd() -> Option<RawFd> {
    watched().then(|| pipe().map(|p| p.0)).flatten()
}

/// Wake the loop. Called once per delivered map, from the worker; a full pipe is already a wake
/// (`EAGAIN`), so the byte is best-effort by design.
pub fn notify() {
    if !watched() {
        return;
    }
    let Some((_, w)) = pipe() else { return };
    let b = 1u8;
    // SAFETY: one byte from a live stack slot into an owned, non-blocking pipe fd.
    unsafe { libc::write(w, &b as *const u8 as *const libc::c_void, 1) };
}

/// Consume every pending byte (several maps, or a superseded delivery, can stack up).
pub fn drain() {
    let Some((r, _)) = pipe() else { return };
    let mut buf = [0u8; 64];
    loop {
        // SAFETY: bounded read into a live buffer from an owned, non-blocking pipe fd.
        let n = unsafe { libc::read(r, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
        if n <= 0 {
            return;
        }
    }
}
