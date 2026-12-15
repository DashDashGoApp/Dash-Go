//! FX109 — the interactive map's READ LANE: tile and geocode reads run on two worker threads,
//! never on the frame loop.
//!
//! Before FX109 every `map_route::draw` fetched each missing tile INLINE (`http::get` + PNG
//! decode, up to 3 s apiece), so an open, a zoom preset or a key press froze the loop for the
//! whole grid (32 tiles on the device) — and a pan fetched the entering column under the finger.
//! A grid the server refused (`/api/map/tile`'s 90-a-minute cap answers 429) was re-requested on
//! EVERY draw, because nothing remembered the miss.
//!
//! Shape (the `evmap` lane's, FX10/FX24): the run SUBMITS jobs, two workers read them in order
//! (`/api/map/tile`'s own upstream cap is 2, so a third would only queue on the server), each
//! answer parks on the lane and wakes the loop through `evmap_wake` (the X fd's sibling pipe), and
//! `map_route::step` takes the answers in the frame step. A new view [`retain`]s only the tiles it
//! still needs, so a zoom or a fast pan never waits behind a grid nobody will see.
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use tiny_skia::Pixmap;

use crate::data::map::{self as data, Place};

/// Slippy tile coordinate `(z, x, y)`.
pub type Key = (i64, i64, i64);

/// Concurrent reads: the server's own upstream cap (`<=2`, `internal/weather`).
const WORKERS: usize = 2;

pub enum Job {
    /// `/api/event-map?q=` for the query committed at `seq` (`MAP_STATE.seq`).
    Geo { seq: f64, q: String },
    Tile(Key),
}

pub enum Done {
    /// `None` = the read or the answer failed (`mapResolveQuery`'s silent catch).
    Geo { seq: f64, place: Option<Place> },
    /// `None` = no tile (unwired port, upstream miss, 429, not a PNG).
    Tile { key: Key, px: Option<Arc<Pixmap>> },
}

#[derive(Default)]
struct Lane {
    jobs: VecDeque<Job>,
    done: Vec<Done>,
    /// Reads in flight (a worker popped the job and has not parked the answer yet).
    busy: usize,
    /// Bumped by [`reset`]: an answer read under an older epoch is dropped, not parked.
    epoch: u64,
    workers: usize,
}

static LANE: Mutex<Option<Lane>> = Mutex::new(None);
static CV: Condvar = Condvar::new();

fn lane() -> MutexGuard<'static, Option<Lane>> {
    LANE.lock().unwrap_or_else(|e| e.into_inner())
}

fn run_job(job: Job) -> Done {
    let port = data::port();
    match job {
        Job::Geo { seq, q } => Done::Geo { seq, place: port.and_then(|p| data::geocode(p, &q).ok()) },
        Job::Tile(key) => Done::Tile { key, px: port.and_then(|p| data::fetch_tile(p, key.0, key.1, key.2)) },
    }
}

fn worker() {
    loop {
        let (job, epoch) = {
            let mut g = lane();
            loop {
                let l = g.get_or_insert_with(Lane::default);
                if let Some(j) = l.jobs.pop_front() {
                    l.busy += 1;
                    break (j, l.epoch);
                }
                g = CV.wait(g).unwrap_or_else(|e| e.into_inner());
            }
        };
        let done = run_job(job);
        {
            let mut g = lane();
            let l = g.get_or_insert_with(Lane::default);
            l.busy = l.busy.saturating_sub(1);
            if l.epoch == epoch {
                l.done.push(done);
            }
        }
        super::evmap_wake::notify();
    }
}

/// Queue one read (workers start lazily, on the first job of the process).
pub fn submit(job: Job) {
    let mut g = lane();
    let l = g.get_or_insert_with(Lane::default);
    l.jobs.push_back(job);
    while l.workers < WORKERS {
        let ok = std::thread::Builder::new().name("map-read".into()).stack_size(512 << 10).spawn(worker).is_ok();
        if !ok {
            break;
        }
        l.workers += 1;
    }
    if l.workers == 0 {
        // No thread could start: read inline rather than never (the pre-FX109 behaviour).
        let j = l.jobs.pop_back().expect("just pushed");
        drop(g);
        let d = run_job(j);
        lane().get_or_insert_with(Lane::default).done.push(d);
        return;
    }
    CV.notify_one();
}

/// Drop every QUEUED tile read `keep` rejects (a read already in flight finishes and parks).
/// Returns the dropped keys so the run can forget them as pending.
pub fn retain(keep: impl Fn(&Key) -> bool) -> Vec<Key> {
    let mut g = lane();
    let Some(l) = g.as_mut() else { return Vec::new() };
    let mut dropped = Vec::new();
    l.jobs.retain(|j| match j {
        Job::Tile(k) if !keep(k) => {
            dropped.push(*k);
            false
        }
        _ => true,
    });
    dropped
}

/// The parked answers, oldest first.
pub fn take() -> Vec<Done> {
    lane().as_mut().map(|l| std::mem::take(&mut l.done)).unwrap_or_default()
}

/// Is anything queued, in flight or parked? (The loop's backstop poll and the tests' settle.)
pub fn active() -> bool {
    lane().as_ref().is_some_and(|l| !l.jobs.is_empty() || l.busy > 0 || !l.done.is_empty())
}

/// The surface closed: forget every queued read and every answer still to come.
pub fn reset() {
    let mut g = lane();
    if let Some(l) = g.as_mut() {
        l.jobs.clear();
        l.done.clear();
        l.epoch = l.epoch.wrapping_add(1);
    }
}
