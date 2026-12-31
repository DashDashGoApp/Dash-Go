//! Notices a settings.json written by someone else (`POST /api/settings`, an SSH edit).
//!
//! Settings otherwise arrive only with the periodic data load, up to `refreshCalMinutes` later. The
//! kiosk runs beside the file, so one `stat` every few seconds, on a wake the loop makes anyway,
//! is enough. With no such file (a development host) this never fires.
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::SystemTime;

const EVERY_MS: u64 = 5_000;

type Stamp = Option<(SystemTime, u64)>;

#[derive(Default)]
struct Watch {
    path: Option<PathBuf>,
    /// The file as of the last fetch START: a write during a fetch is still a change afterwards.
    seen: Option<Stamp>,
    next: u64,
}

thread_local! {
    static WATCH: RefCell<Watch> = RefCell::new(Watch::default());
}

impl Watch {
    fn stamp(&mut self) -> Stamp {
        if self.path.is_none() {
            self.path = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("dashboard/config/settings.json"));
        }
        let m = std::fs::metadata(self.path.as_ref()?).ok()?;
        Some((m.modified().ok()?, m.len()))
    }
}

/// Watch `path` instead of the device's settings file (tests).
pub fn use_path(path: PathBuf) {
    WATCH.with(|w| *w.borrow_mut() = Watch { path: Some(path), ..Watch::default() });
}

/// A fetch starts now, so whatever the file holds is about to be read.
pub fn sync() {
    WATCH.with(|w| {
        let mut w = w.borrow_mut();
        w.seen = Some(w.stamp());
    });
}

/// True when the file changed since the last [`sync`]. The first call only records it. A file that
/// is momentarily missing is not a change.
pub fn changed(now: u64) -> bool {
    WATCH.with(|w| {
        let mut w = w.borrow_mut();
        if w.seen.is_some() && now < w.next {
            return false;
        }
        w.next = now + EVERY_MS;
        let cur = w.stamp();
        match w.seen {
            None => {
                w.seen = Some(cur);
                false
            }
            Some(seen) => cur.is_some() && cur != seen,
        }
    })
}
