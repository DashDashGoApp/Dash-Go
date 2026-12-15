//! G6b — the live lane's rotation driver: 1.5.26's picker (`messages::pick_next`) wired to
//! the frame loop. Each dwell deadline assembles the pool from the four message payloads,
//! gates every candidate through the lane's own lite-fit planner (`msgtext::lane_plan`, so
//! "readable" means exactly "the planner renders it in this lane at ≥ the 1.5.26 minimum
//! size"), paints the planner's size + line breaks through the A09 fade, and persists the
//! rotation documents.
//!
//! Persistence: the state dir is `DASHGO_KIOSK_STATE_DIR` (default `$XDG_CACHE_HOME/dashgo`,
//! else `$HOME/.cache/dashgo`) — never under `app/ui`. The two files carry the byte shape of
//! 1.5.26's localStorage keys `dashboard:messageRotation:v1` /
//! `dashboard:messageCategoryPrefs:v1` (`RotationState::to_rotation_json`/`to_prefs_json`,
//! `messages-core.js:131-204`; T6 migrates the browser copies). Writes are atomic
//! (temp file + rename) and — since FX42-4 — deduplicated and coalesced onto a worker thread
//! (`msgstore`), never on the frame thread. The unreadable memory stays session-only, like the
//! web geometry-revision-scoped `COMP_UNREADABLE` (`messages-fit.js:25-31`).
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;

use crate::data::{DashboardData};
use crate::data::model::Settings;
use crate::layout::lite_fit::typography_multiplier;
use crate::messages::{
    eligible_from, pick_next, schedule::{active_scheduled_messages, active_temp_messages},
    MessageItem, PickOutcome, PickRng, PoolCache, PoolPayloads, RotationState,
};
use crate::render::Replay;
use crate::time::tz::Zone;

use super::msglane::{self, Lane};
use super::msgstore::{FileStore, MsgState, Persist, RotatorFlush};

/// The state-dir file holding the `dashboard:messageRotation:v1` document.
pub const ROTATION_FILE: &str = "dashboard-messageRotation-v1.json";
/// The state-dir file holding the `dashboard:messageCategoryPrefs:v1` document.
pub const PREFS_FILE: &str = "dashboard-messageCategoryPrefs-v1.json";

/// Where the rotation documents live (never under `app/ui`).
pub fn state_dir() -> PathBuf {
    if let Ok(d) = std::env::var("DASHGO_KIOSK_STATE_DIR")
        && !d.is_empty() {
            return PathBuf::from(d);
        }
    if let Ok(x) = std::env::var("XDG_CACHE_HOME")
        && !x.is_empty() {
            return PathBuf::from(x).join("dashgo");
        }
    match std::env::var("HOME") {
        Ok(h) if !h.is_empty() => PathBuf::from(h).join(".cache").join("dashgo"),
        _ => std::env::temp_dir().join("dashgo"),
    }
}

/// Wall-clock seed for the one draw stream, mixed once at startup (the JS lane seeds nothing —
/// `Math.random`; a seeded stream keeps the lane's decision sequence reproducible).
fn seed_from_clock(epoch_ms: i64) -> u32 {
    let x = (epoch_ms as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    ((x >> 32) as u32) ^ (x as u32)
}

/// `messageTextSize` → the fit multiplier (`complimentTypographyMultiplier`,
/// messages-fit.js:66-69; absent key → `Number(undefined)` → NaN → multiplier 1).
pub fn lane_multiplier(s: &Settings) -> f64 {
    let raw = s.raw.get("messageTextSize");
    let v = match raw {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(t)) => t.trim().parse::<f64>().unwrap_or(f64::NAN),
        _ => f64::NAN,
    };
    typography_multiplier(v)
}

// FX42-2: the gate lives in `msgfit` (lazy verdicts + the plan the lane paints); the eager
// `warm` + `Readable` pair is kept there as the equivalence reference.
pub use super::msgfit::{FitGate, LaneGate, LanePlan};

/// One rotate step's outcome for the frame loop.
pub enum Step {
    /// Fade in these fitted items; hold for `dwell_ms` (the JS `scheduleNextCompliment(new
    /// text)` dwell, messages-rotation.js:1-6).
    Swap { items: Vec<Arc<crate::render::Item>>, dwell_ms: u64, text: String },
    /// Nothing renderable this step: keep the current message, retry after `wait_ms`
    /// (messages-rotation.js:31 `scheduleNextCompliment(previousText, 5000)`).
    Retry { wait_ms: u64 },
}

/// The lane's rotation driver: picker state + the one seeded RNG + the fit gate + the
/// persisted documents.
pub struct Rotator {
    state: RotationState,
    rng: PickRng,
    zone: Zone,
    /// The shipped 1.5.26 built-in list is empty (`config-defaults.js:145` — defaults are
    /// seeded into `config/compliments.json` at device setup), so the pool draws entirely
    /// from the four payloads.
    builtin: Value,
    gate: FitGate,
    /// FX42-3: the pool's time-independent tail, parsed once per payload revision.
    pool: PoolCache,
    /// FX42-4: the two rotation documents, written on a coalescing worker (never on this thread).
    store: Persist,
    /// The item the lane is showing (survives rebuilds; None until the first pick).
    pub current: Option<MessageItem>,
    /// The item `current` replaced on the last pick — the text the lane still PAINTS until the
    /// fade's in leg commits, so an interrupted OUT leg can put it back (1.5.26's swap paused
    /// branch refits `previousText`, `messages-rotation.js:38-43`).
    pub prev: Option<MessageItem>,
}

impl Rotator {
    /// Load the persisted documents (missing/corrupt → empty stores, like `_safeJsonLoad`)
    /// and seed the draw stream from the wall clock once.
    pub fn new(epoch_ms: i64) -> Rotator {
        Rotator::with_dir(epoch_ms, state_dir())
    }

    pub fn with_dir(epoch_ms: i64, dir: PathBuf) -> Rotator {
        let read = |name: &str| -> Value {
            std::fs::read_to_string(dir.join(name)).ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or(Value::Null)
        };
        Rotator {
            state: RotationState::load(&read(ROTATION_FILE), &read(PREFS_FILE)),
            rng: PickRng::new(seed_from_clock(epoch_ms)),
            zone: Zone::load_default(),
            builtin: Value::Array(Vec::new()),
            gate: FitGate::new(),
            pool: PoolCache::new(),
            store: Persist::new(Box::new(FileStore::new(dir))),
            current: None,
            prev: None,
        }
    }

    /// Replace the writer (tests inject one and count writes; production keeps the file store).
    pub fn attach_store(&mut self, store: Persist) {
        self.store = store;
    }

    /// Block until the queued documents are on disk (the shutdown flush; also what a test that
    /// reads the files right after a rotation calls).
    pub fn flush(&mut self) {
        self.store.flush();
    }

    /// The `hooks` participant that flushes on SUSPEND/SHUTDOWN_EARLY.
    pub fn flusher(&self) -> RotatorFlush {
        self.store.flusher()
    }

    /// Completed document writes (diagnostics/tests).
    pub fn writes(&self) -> usize {
        self.store.writes()
    }

    /// The picker state for diagnostics/tests.
    pub fn state(&self) -> &RotationState {
        &self.state
    }

    /// One rotate step at the dwell deadline (G6b tasks 1+2): assemble the pool from the four
    /// payload documents, warm the fit gate on the lane's box, draw with `pick_next`, persist,
    /// and hand the loop the fitted items.
    pub fn rotate(
        &mut self,
        rp: &mut Replay,
        lane: &Lane,
        data: &DashboardData,
        now_ms: i64,
        show_secs: bool,
        epoch_ms: i64,
    ) -> Step {
        let now = epoch_ms as f64;
        let mult = lane_multiplier(&data.settings);
        let temp = Value::Array(data.messages.temp_items.clone());
        let sched = Value::Array(data.messages.scheduled_items.clone());
        // FX42-3: the calendar events are BORROWED from the loaded document (the old code deep-
        // cloned the whole array every rotation); `messages::holidays` only reads them.
        let events: &[Value] = data
            .events
            .raw
            .get("events")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let docs = PoolPayloads {
            compliments: &data.messages.raw_compliments,
            message_cache: &data.messages.raw_message_cache,
            temp_messages: &temp,
            scheduled_messages: &sched,
        };
        // The time-dependent head (a temporary expires at an exact millisecond, a `once`
        // schedule opens/closes at one) is rebuilt every rotation; the tail is the cached parse.
        let mut head: Vec<MessageItem> = active_temp_messages(&temp, now).iter().map(MessageItem::from_value).collect();
        head.extend(active_scheduled_messages(&sched, now, &self.zone).iter().map(MessageItem::from_value));
        let pool = {
            let tail = self.pool.tail(&docs, &self.builtin);
            eligible_from(&[&head, tail], &self.builtin, events, now, &self.zone)
        };
        // FX42-2: the gate judges a candidate when the picker OFFERS it (1.5.26 only ever fits
        // the drawn candidate), so a rotation runs the planner for the 1-4 items it really
        // considers instead of warming the whole pool first. Same verdicts, same draws.
        let PickOutcome { choice, .. } = {
            let mut gate = LaneGate::new(&mut *rp, lane, mult, &self.gate);
            pick_next(&mut self.state, &pool, now, &mut self.rng, &mut gate)
        };
        self.persist();
        let Some(item) = choice else {
            return Step::Retry { wait_ms: 5_000 };
        };
        // ... and the picked item's fitted lines come from the verdict's own plan: the planner
        // does not run a second time for the paint (`items_plan` is the fallback).
        let items = match self.gate.plan(&item.text, item.priority) {
            Some(Some(plan)) => lane.items_from_plan(plan),
            _ => lane.items_plan(rp, &item.text, item.priority, mult),
        };
        let dwell = msglane::dwell_ms(&item.text, &data.settings, now_ms, show_secs);
        let text = item.text.clone();
        self.prev = self.current.take();
        self.current = Some(item);
        Step::Swap { items, dwell_ms: dwell, text }
    }

    /// Put the item the lane was showing back in `current`: a fade interrupted in its OUT leg
    /// discarded its pick, so the popup must describe the text that stayed on screen. The pick is
    /// NOT undone in the persisted documents (the picker already recorded and persisted it) — see
    /// the F27b-2 residuals: the on-screen text is right, the history counts the lost draw.
    pub fn rollback(&mut self) {
        self.current = self.prev.take();
    }

    /// The items for the message the lane is showing (a rebuild repaints them, so a rotation
    /// survives a data reload); None = keep the freshly built first message.
    pub fn paint_current(&self, rp: &mut Replay, lane: &Lane, data: &DashboardData) -> Option<Vec<Arc<crate::render::Item>>> {
        let cur = self.current.as_ref()?;
        Some(lane.items_plan(rp, &cur.text, cur.priority, lane_multiplier(&data.settings)))
    }

    /// Queue both documents (FX42-4): the serialized pair is compared with the last state
    /// submitted — a rotation that changed nothing (`Step::Retry`) writes nothing — and the write
    /// itself happens on the `msgstore` worker, coalescing to the newest state.
    fn persist(&mut self) {
        self.store.submit(MsgState {
            rotation: self.state.to_rotation_json(),
            prefs: self.state.to_prefs_json(),
        });
    }
}
