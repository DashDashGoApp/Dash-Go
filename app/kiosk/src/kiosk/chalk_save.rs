//! FX38 — the CHALKBOARD save, off the frame thread (`scheduleSave` / `flush`, `chalkboard.js:164-165`).
//!
//! 1.5.26 never saves on the release itself: `scheduleSave()` marks the board dirty and, unless a
//! save is already scheduled or in flight, arms ONE timer (`SAVE_DELAY` 1500 ms, `LITE_SAVE_DELAY`
//! 5200 ms on lite). `flush()` then POSTs `{board, strokes}` asynchronously; a failure re-marks the
//! board dirty, paints `Unlock Dashboard Control to save` / `Save failed: …`, and its `finally`
//! re-schedules while the board is still dirty. The native port used to POST synchronously on every
//! release — the frame loop (input, clock, paint) stopped for the whole round trip, once per stroke.
//!
//! [`Saver`] is that state machine. The POST runs on a worker thread with a clone of the session's
//! [`AuthClient`]; the frame step polls the answer ([`Saver::step`]). Dropping the board while a save
//! is still owed (the chalkboard closes) fires one last POST on a detached thread (`flush` on close).
use std::sync::mpsc::{self, Receiver, TryRecvError};

use serde_json::Value;

use crate::data::auth::AuthClient;

/// `SAVE_DELAY` / `LITE_SAVE_DELAY` (`chalkboard.js:2`).
pub const SAVE_DELAY_MS: i64 = 1500;
pub const LITE_SAVE_DELAY_MS: i64 = 5200;

/// The wall clock the chalkboard runs on: strokes carry EPOCH ms (`createdAt`/`expiresAt` are
/// persisted and read back by 1.5.26's `fadePass`), never the input pump's monotonic stamps.
pub fn epoch_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// One finished POST: `Ok` or the error text the status line paints.
pub type SaveResult = Result<(), String>;

#[derive(Default)]
pub struct Saver {
    /// `S.dirty`.
    pub dirty: bool,
    /// `S.saveT`: when the armed save fires (epoch ms).
    pub due: Option<i64>,
    inflight: Option<Receiver<SaveResult>>,
    /// The session's token client, refreshed on every schedule (a close-time flush has no session).
    pub(crate) auth: Option<AuthClient>,
}

/// The status line `flush()` paints for an answer (`chalkboard.js:165`).
pub fn status_of(r: &SaveResult) -> String {
    match r {
        Ok(()) => "Saved".into(),
        Err(m) if m.to_lowercase().contains("locked") => "Unlock Dashboard Control to save".into(),
        Err(m) => format!("Save failed: {m}"),
    }
}

impl Saver {
    /// `scheduleSave()`: dirty, and arm the timer unless one is armed or a save is in flight.
    pub fn schedule(&mut self, now: i64, lite: bool, persist: bool, auth: Option<&AuthClient>) {
        self.dirty = true;
        if let Some(a) = auth { self.auth = Some(a.clone()) }
        if !persist || self.due.is_some() || self.inflight.is_some() { return }
        self.due = Some(now + if lite { LITE_SAVE_DELAY_MS } else { SAVE_DELAY_MS });
    }

    /// True while a save is owed or running.
    pub fn busy(&self) -> bool { self.due.is_some() || self.inflight.is_some() }

    /// One frame: adopt a finished POST (returns its result), or start the armed one when it is
    /// due. `body` builds the payload only when a POST actually starts.
    pub fn step(&mut self, now: i64, lite: bool, persist: bool, body: impl FnOnce() -> Value) -> Option<SaveResult> {
        if let Some(rx) = &self.inflight {
            let got = match rx.try_recv() {
                Ok(r) => r,
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => Err("save worker stopped".into()),
            };
            self.inflight = None;
            if got.is_err() { self.dirty = true }
            // `finally { if (S.dirty && S.persist) scheduleSave(); }`
            if self.dirty && persist && self.due.is_none() {
                self.due = Some(now + if lite { LITE_SAVE_DELAY_MS } else { SAVE_DELAY_MS });
            }
            return Some(got);
        }
        if self.due.is_some_and(|d| now >= d) {
            self.start(persist, body());
        }
        None
    }

    /// `flush()`: start the POST now (clears the timer). Not persistent -> just clean.
    pub fn start(&mut self, persist: bool, body: Value) {
        self.due = None;
        if !persist { self.dirty = false; return }
        if self.inflight.is_some() { self.dirty = true; return }
        if !self.dirty { return }
        self.dirty = false;
        let Some(mut auth) = self.auth.clone() else {
            self.dirty = true;
            return;
        };
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("chalk-save".into()).spawn(move || {
            let r = auth.post_json_auth("/api/chalkboard", &body).map(|_| ()).map_err(|e| e.message());
            let _ = tx.send(r);
        });
        match spawned {
            Ok(_) => self.inflight = Some(rx),
            Err(e) => { self.dirty = true; eprintln!("CHALK save worker spawn failed: {e}") }
        }
    }

    /// Test/close seam: block until the in-flight POST (if any) answers.
    pub fn wait(&mut self) -> Option<SaveResult> {
        let rx = self.inflight.take()?;
        Some(rx.recv().unwrap_or_else(|_| Err("save worker stopped".into())))
    }

    /// The chalkboard closes with a save owed: one detached POST (`flush` on close).
    pub fn flush_detached(&mut self, persist: bool, body: Value) {
        if !persist || !(self.dirty || self.due.is_some()) { return }
        let Some(mut auth) = self.auth.clone() else { return };
        self.dirty = false;
        self.due = None;
        let _ = std::thread::Builder::new().name("chalk-save-close".into()).spawn(move || {
            if let Err(e) = auth.post_json_auth("/api/chalkboard", &body) {
                eprintln!("CHALK close save failed: {}", e.message());
            }
        });
    }
}

use crate::kiosk::apps::chalk::{Chalk, Stroke, FOLD_MS, FOLD_POINTS};

/// FX38: the fold bookkeeping (kept here for `apps/chalk.rs`'s 400-line guard).
impl Chalk {
    /// FX38: every stroke paints from the board svg again (a non-append edit, or the pen rested).
    pub(crate) fn settle_all(&mut self) { self.settled = self.strokes.len() }

    /// FX38: test/witness seams.
    pub fn last_up_ms(&self) -> i64 { self.last_up }
    pub fn settle_all_now(&mut self) { self.settle_all() }

    /// FX38: the committed strokes that still paint as segments.
    pub fn pending(&self) -> &[Stroke] { &self.strokes[self.settled.min(self.strokes.len())..] }

    /// FX38: true when the pending strokes should fold into the board svg now.
    pub fn fold_due(&self, now: i64) -> bool {
        let p = self.pending();
        if p.is_empty() || self.current().is_some() { return false }
        now - self.last_up >= FOLD_MS || p.iter().map(|s| s.pts.len()).sum::<usize>() > FOLD_POINTS
    }
}

/// FX38: `flush()` on close — a save still owed when the board goes away is posted once.
impl Drop for Chalk {
    fn drop(&mut self) {
        if self.persist && (self.saver.dirty || self.saver.due.is_some()) {
            let body = self.save_body();
            self.saver.flush_detached(self.persist, body);
        }
    }
}
