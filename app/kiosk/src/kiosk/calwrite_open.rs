//! FX62-2 — the calendar-writeback REGISTRY read at PRESS time, off the frame thread.
//!
//! 1.5.26's rule (`app/ui/js/calendar-event-form.js:127-132` + `calendar-writeback.js:106-112`):
//!
//! * `openCalendarEventForm` reads the registry FIRST — `if(!status)status=await
//!   calendarWritebackStatus();` — and only then `popupOpenTransaction(...)`. The await never
//!   freezes the page: whatever surface the household is looking at stays exactly as it was until
//!   the answer lands, and the form REPLACES it then (a failed read is `{enabled:false,calendars:[]}`,
//!   so nothing opens at all: `if(!calendars.length)return;` `:130`).
//! * `calendarWritebackRecurringManage`/`calendarWritebackConfirm` receive the capability the popup
//!   was PAINTED with (`calendarWritebackEventActions`' `.then`, `:113-120`); the press performs no
//!   read of its own.
//!
//! The kiosk instead called `calwrite::status()` — the BLOCKING door — from the press seam: the
//! frame that handled the press froze input, the clock and the glass for up to `CONNECT_TIMEOUT`
//! 1.5 s / `READ_TIMEOUT` 5 s (`data/http.rs:13-15`) whenever the cache was cold (a successful
//! save/skip/delete drops it: `calwrite_form::save`/`delete`, `calwrite_write::skip`,
//! `calwrite::invalidate`). This module ports the await:
//!
//! * the press paints 1.5.26's pre-answer frame (the surface it came from — nothing moves) and hands
//!   the request to the request lane ([`super::req_lane`], the `FX40` recipe);
//! * the frame step's once-per-frame [`poll`] folds the answer into the CACHED registry
//!   ([`calwrite::adopt`]) and opens the surface the press asked for;
//! * ONE read in flight per port (`req_lane::key`), like `calendarWritebackStatus` sharing its
//!   promise; a second press while it is out replaces the pending request, which is what
//!   `popupOpenTransaction` does to the surface under it.
//!
//! The capability a press already holds is remembered in [`mark_cap`]/[`cap`] so `Manage recurring
//! event` never re-derives it (1.5.26 closes over it), and a press on that button with NO captured
//! capability dials the same lane instead of blocking.
use std::sync::{Mutex, MutexGuard, OnceLock};

use crate::data::model::CalendarEvent;
use crate::render::{Replay, Scene};
use crate::time::tz::Zone;
use crate::visual::styles::StyleTable;

use super::calwrite::{self as cw, Cap, Scope, Status};
use super::overlay::OverlaySlot;
use super::req_lane::{self, Lane};

/// What the press asked for and could not build yet.
enum Pending {
    /// `openCalendarEventForm({day})` — the day popup's `+ Add event` row.
    Create { day_ms: Option<i64>, now_ms: i64 },
    /// `openCalendarEventForm({event, scope, occurrenceMs})` — the event popup's own actions.
    Event { ev: CalendarEvent, scope: Scope, occurrence_ms: i64 },
    /// `calendarWritebackRecurringManage(ev, cap)` with no capability in hand.
    Manage { ev: CalendarEvent },
}

/// The armed request + the zone it formats with (`openCalendarEventForm` reads the wall clock for
/// its default 09:00 start, and every scope's labels are localized).
struct Armed {
    p: Pending,
    zone: Zone,
}

static ARM: Mutex<Option<Armed>> = Mutex::new(None);
/// The capability the OPEN event popup was painted with (`calendarWritebackEventActions`' closure).
static CAP: Mutex<Option<Cap>> = Mutex::new(None);

/// The one read per port: the registry is the same answer whatever press asked for it.
const KEY: &str = "calendar-registry";
/// `calendarWritebackStatus`'s body cap — the same 1 MiB the blocking door reads with.
const MAX_STATUS: usize = 1 << 20;

fn lane() -> MutexGuard<'static, Lane<Option<Status>>> {
    static LANE: OnceLock<Mutex<Lane<Option<Status>>>> = OnceLock::new();
    LANE.get_or_init(|| Mutex::new(Lane::new("calreg"))).lock().unwrap_or_else(|e| e.into_inner())
}

/// One status read on the worker. `None` = the read failed (1.5.26's `.catch(...)` paints an empty
/// registry, so the press opens nothing).
fn dial(port: u16) -> bool {
    lane().submit(req_lane::key(KEY, port), move || {
        let body = crate::data::http::get(port, cw::STATUS_PATH, MAX_STATUS).ok()?;
        let v: serde_json::Value = serde_json::from_slice(&body).ok()?;
        Some(cw::parse_status(&v))
    })
}

/// Arm `p` and dial if nothing is out for this port. `false` = there is no registry to read at all
/// (no port, no worker): the press behaves exactly like 1.5.26's failed fetch and opens nothing.
fn arm(p: Pending, zone: &Zone) -> bool {
    let Some(port) = super::msgopts::port() else { return false };
    let key = req_lane::key(KEY, port);
    let busy = lane().busy(&key);
    if let Ok(mut g) = ARM.lock() {
        *g = Some(Armed { p, zone: zone.clone() });
    }
    if busy {
        return true; // the read already out is the answer this press wants
    }
    if dial(port) {
        return true;
    }
    clear();
    false
}

/// `openCalendarEventForm({day})` with no registry in hand.
pub fn need_create(day_ms: Option<i64>, now_ms: i64, z: &Zone) -> bool {
    arm(Pending::Create { day_ms, now_ms }, z)
}

/// `openCalendarEventForm({event, scope, occurrenceMs})` with no registry in hand.
pub fn need_event(ev: &CalendarEvent, scope: Scope, occurrence_ms: i64, z: &Zone) -> bool {
    arm(Pending::Event { ev: ev.clone(), scope, occurrence_ms }, z)
}

/// `calendarWritebackRecurringManage(ev, cap)` with no capability in hand: read the registry, then
/// re-derive the capability from it (the popup's own `writeback_input` + the `calUrl` row).
pub fn need_manage(ev: &CalendarEvent, z: &Zone) -> bool {
    arm(Pending::Manage { ev: ev.clone() }, z)
}

/// Nothing is owed any more (a surface opened over it, a close, a test reset).
pub fn clear() {
    if let Ok(mut g) = ARM.lock() {
        *g = None;
    }
}

/// The capability the open event popup was painted with (`:113-120`'s closure), if any.
pub fn cap() -> Option<Cap> {
    CAP.lock().ok()?.clone()
}

/// Remember the capability this popup answers with; a new popup clears it first
/// ([`super::calcap::arm_event`]), so a stale one can never answer the next press.
pub fn mark_cap(cap: Option<Cap>) {
    if let Ok(mut g) = CAP.lock() {
        *g = cap;
    }
}

/// Is a registry read out for this port? (Tests read this before `wait`.)
pub fn busy(port: u16) -> bool {
    lane().busy(&req_lane::key(KEY, port))
}

/// Is anything out? (`wait` returns at once when not, so a press helper stays instant.)
pub fn has_inflight() -> bool {
    lane().inflight() > 0
}

/// The frame step's adoption: fold the answer into the CACHED registry and open what the press
/// asked for. `true` = the picture moved.
pub fn poll(slot: &mut OverlaySlot, table: Option<&StyleTable>, base: &Scene, rp: &mut Replay) -> bool {
    let mut moved = false;
    loop {
        // `let … else`: the guard must not outlive this statement (the open below re-enters the
        // surface's own state, never the lane).
        let Some(l) = lane().poll() else { break };
        let Some(armed) = ARM.lock().ok().and_then(|mut g| g.take()) else { continue };
        if let Some(st) = l.reply {
            cw::adopt(st.clone());
            let Some(table) = table else { continue };
            moved |= open_now(slot, armed, &st, table, base, rp);
        }
    }
    moved
}

/// Open the surface the press asked for from the answer's own registry.
fn open_now(slot: &mut OverlaySlot, armed: Armed, st: &Status, table: &StyleTable, base: &Scene, rp: &mut Replay) -> bool {
    let z = &armed.zone;
    match armed.p {
        Pending::Create { day_ms, now_ms } => super::calwrite_tap::open_create_with(slot, st, day_ms, z, now_ms, table, base, rp),
        Pending::Event { ev, scope, occurrence_ms } => {
            super::calwrite_tap::open_event_with(slot, st, &ev, scope, occurrence_ms, z, table, base, rp)
        }
        Pending::Manage { ev } => {
            let source = ev.raw.get("calUrl").and_then(serde_json::Value::as_str).unwrap_or("");
            match cw::capability(ev.raw.get("writeback"), source, st) {
                Some(cap) => super::calwrite_manage::open(slot, &ev, &cap, z, table, base, rp),
                None => false,
            }
        }
    }
}

/// TEST / one-shot door: block (bounded) for the next answer and fold it. The frame loop never
/// calls this — [`poll`] is its once-per-frame `try_recv`.
pub fn wait(ms: u64, slot: &mut OverlaySlot, table: &StyleTable, base: &Scene, rp: &mut Replay) -> bool {
    if !has_inflight() {
        return false; // nothing was sent: do not sit out the whole budget
    }
    let Some(l) = lane().wait_for(ms) else { return false };
    let Some(armed) = ARM.lock().ok().and_then(|mut g| g.take()) else { return false };
    let Some(st) = l.reply else { return false };
    cw::adopt(st.clone());
    open_now(slot, armed, &st, table, base, rp)
}
