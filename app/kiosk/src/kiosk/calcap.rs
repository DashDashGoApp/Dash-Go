//! FX58 — the calendar-writeback CAPABILITY CHECK at event/day popup open, off the frame thread.
//!
//! 1.5.26's rule (`app/ui/js/calendar-writeback.js`), verbatim:
//! * `calendarWritebackStatus()` (`:4-15`) is a `fetch` with `cache:"no-store"` — one read per
//!   POPUP OPEN, never a blocking one, and a read already in flight is SHARED (`:8`).
//! * `calendarWritebackEventActions` (`:106-112`) returns a `<section hidden>` BEFORE the answer and
//!   fills it in `.then(...)` (`:113-120`); a failed read removes it (`:146`). So the FIRST frame of
//!   every event popup paints WITHOUT the writeback section.
//! * `calendarWritebackMountDayAdd` (`:165-170`) inserts `div.calendar-writeback-day-add` into the
//!   open day popup from the same promise — the first frame of every day popup paints WITHOUT the
//!   `+ Add event` row.
//! * both `.then`s are gated on `popupIsCurrent(token)||root.isConnected`: an answer that lands
//!   after the surface went away changes nothing.
//!
//! The kiosk used to answer this check by CALLING the registry from the popup builder
//! (`calwrite::status()`), i.e. a synchronous loopback GET on the frame thread: the press that
//! opened the popup froze input, the clock and the glass for up to `CONNECT_TIMEOUT` 1.5 s /
//! `READ_TIMEOUT` 5 s (`data/http.rs:13-15`), and the row painted in the opening frame — a frame
//! 1.5.26 never paints that way. This module is the port of the promise: the popup is built WITHOUT
//! the row, the read runs on the request lane ([`super::req_lane`], the `FX40` recipe), and the
//! frame step's once-per-frame [`poll`] folds the answer into the CACHED registry
//! ([`calwrite::cached`]) and rebuilds the armed surface in place — keeping the reader's scroll
//! (`loadMap`'s own rule: the element is not re-created, `event-maps.js:85`).
//!
//! FX62: the answer is any of 1.5.26's five states, and FOUR of them (`:122-137`) paint one note and
//! no button — `conflict` ("Sync conflict"), `repair-needed` ("Connection repair"), `master-off`
//! and `calendar-off`. They ride the same lane and the same rebuild; the section they append is the
//! note-only one (`popup_event_actions::WbNote`).
//!
//! ONE in flight per surface key (`req_lane::key`), like `calendarWritebackStatus` sharing its
//! promise: the registry is the same answer whatever popup asked for it, so a second open while a
//! read is out is answered by that read. The surface's own scroll/view state, the map task and the
//! `+ Add event` arm all survive the rebuild.
use std::sync::{Mutex, MutexGuard, OnceLock};

use serde_json::Value;

use crate::render::{Replay, Scene};
use crate::scene_build::event_map::MapState;
use crate::scene_build::EventFacts;
use crate::time::tz::Zone;
use crate::visual::styles::StyleTable;

use super::calwrite::{self, Status};
use super::overlay::{OverlayKind, OverlaySlot};
use super::req_lane::{self, Lane};

/// One answer off the capability lane: the registry, or `None` when the read failed (1.5.26's
/// `.catch(()=>({enabled:false,calendars:[]}))` — the same empty section; a kiosk that keeps no
/// answer simply reads again on the next open instead of caching a false "off").
type Answer = Option<Status>;

/// The one surface key: the registry is ONE read whatever popup asked for it.
const KEY: &str = "calendar-capability";

/// `calendarWritebackStatus`'s body cap — the same 1 MiB the blocking door reads with.
const MAX_STATUS: usize = 1 << 20;

fn lane() -> MutexGuard<'static, Lane<Answer>> {
    static LANE: OnceLock<Mutex<Lane<Answer>>> = OnceLock::new();
    LANE.get_or_init(|| Mutex::new(Lane::new("calcap"))).lock().unwrap_or_else(|e| e.into_inner())
}

/// The popup a landing answer belongs to. Only ONE surface is ever armed — the slot holds one.
enum Armed {
    /// `#pop.eventpop`: the section is APPENDED (`root.replaceChildren()`, `:117-120`).
    Event(EventArm),
    /// `#pop.daytimelinepop`: the `+ Add event` row is INSERTED as `#popbody`'s first child
    /// (`:168-169`), shifting the sticky viewbar and every row below it.
    Day(DayArm),
}

/// An event popup owed the writeback section: the facts it was built from (the capability's
/// `writeback` + `calUrl` live in `writeback_input`) and the zone it formats with.
struct EventArm {
    facts: EventFacts,
    zone: Zone,
}

/// A day popup owed the `+ Add event` row: its own payload (a rebuild needs no dashboard data) and
/// the viewport the layout was resolved at.
struct DayArm {
    p: super::daypop::Payload,
    zone: Zone,
    vp: (f64, f64),
}

static ARMED: Mutex<Option<Armed>> = Mutex::new(None);

/// The event popup just opened: it owes the writeback section, so arm it and dial. An event that
/// can never have one (`ev.writeback.candidate!==true`, `:108`) returns before
/// `calendarWritebackStatus()` in 1.5.26 — it arms nothing and dials nothing here either.
pub fn arm_event(facts: &EventFacts, zone: &Zone) {
    // FX62: the capability the NEXT answer paints belongs to THIS popup; the one a previous popup
    // captured must never answer a press on this one (`calendarWritebackEventActions`' closure is
    // per-open).
    super::calwrite_open::mark_cap(None);
    if facts.writeback_input.is_none() {
        clear();
        return;
    }
    if let Ok(mut g) = ARMED.lock() {
        *g = Some(Armed::Event(EventArm { facts: facts.clone(), zone: zone.clone() }));
    }
    begin();
}

/// The day popup just opened: `calendarWritebackMountDayAdd` reads the registry whatever the day
/// holds (the row is offered on an EMPTY day too, `day-popup.js:151-154`). Takes the payload by
/// value — the popup's own build is the last reader, so no clone is made.
pub fn arm_day(p: super::daypop::Payload, zone: &Zone, vp: (f64, f64)) {
    if let Ok(mut g) = ARMED.lock() {
        *g = Some(Armed::Day(DayArm { p, zone: zone.clone(), vp }));
    }
    begin();
}

/// Nothing is owed any more (another surface opened, the popup closed, a test reset).
pub fn clear() {
    if let Ok(mut g) = ARMED.lock() {
        *g = None;
    }
}

/// Dial the registry for the surface that just opened: ONE read per key, on the lane's worker, and
/// this call only hands the job over — it never waits.
fn begin() -> bool {
    let Some(port) = super::msgopts::port() else { return false };
    lane().submit(req_lane::key(KEY, port), move || {
        let body = crate::data::http::get(port, calwrite::STATUS_PATH, MAX_STATUS).ok()?;
        let v: Value = serde_json::from_slice(&body).ok()?;
        Some(calwrite::parse_status(&v))
    })
}

/// Is a read out (for this port)?
pub fn busy(port: u16) -> bool {
    lane().busy(&req_lane::key(KEY, port))
}

/// Is anything out? (`wait` returns at once when not, so a test's press helper stays instant.)
pub fn has_inflight() -> bool {
    lane().inflight() > 0
}

/// The frame step's adoption: fold the answer into the CACHED registry and repaint the armed
/// surface. `true` = the picture moved (the caller repaints the frame).
pub fn poll(
    slot: &mut OverlaySlot,
    table: Option<&StyleTable>,
    base: &Scene,
    rp: &mut Replay,
) -> bool {
    let mut moved = false;
    loop {
        // `let … else`: the guard must not outlive this statement (the repaint below re-enters the
        // surface's own state, never the lane).
        let Some(l) = lane().poll() else { break };
        if let Some(st) = l.reply {
            calwrite::adopt(st); // `CALENDAR_WRITEBACK_STATUS=status` (`:14`)
        }
        let Some(table) = table else { continue };
        moved |= repaint(slot, table, base, rp);
    }
    moved
}

/// Rebuild the armed surface from the CACHED registry. The arm is dropped when the surface it
/// belonged to is gone — `if(!popupIsCurrent(token)||!root.isConnected)return` (`:110`, `:166`).
fn repaint(slot: &mut OverlaySlot, table: &StyleTable, base: &Scene, rp: &mut Replay) -> bool {
    let mut guard = match ARMED.lock() {
        Ok(g) => g,
        Err(_) => return false,
    };
    let kind = slot.active().map(|o| o.kind());
    let (moved, stale) = match (guard.as_mut(), kind) {
        (Some(Armed::Event(a)), Some(OverlayKind::EventPopup)) => (repaint_event(slot, a, table, base, rp), false),
        (Some(Armed::Day(a)), Some(OverlayKind::DayPopup)) => (repaint_day(slot, a, table, base, rp), false),
        (Some(_), _) => (false, true),
        (None, _) => (false, false),
    };
    if stale {
        *guard = None;
    }
    moved
}

/// Append the READY section to the open event popup (`calendar-writeback.js:122-144`). A capability
/// that paints no section leaves the frame alone — `root.remove()` (`:113`) — and a popup that
/// already carries the answer is not rebuilt twice.
fn repaint_event(slot: &mut OverlaySlot, a: &mut EventArm, table: &StyleTable, base: &Scene, rp: &mut Replay) -> bool {
    let Some(st) = calwrite::cached() else { return false };
    let Some((wb_raw, source)) = a.facts.writeback_input.as_ref() else { return false };
    let cap = calwrite::capability(Some(wb_raw), source, &st);
    // FX62: `Manage recurring event` presses the capability the section was PAINTED with — 1.5.26
    // hands it to `calendarWritebackRecurringManage` from this very `.then` (`:113-120`), so the
    // press never re-reads the registry.
    super::calwrite_open::mark_cap(cap.clone());
    let (edit, recurring, pin) = super::evtap::wb_facts(cap.as_ref());
    // FX62: the four NON-READY arms paint ONE note and no button (`:122-137`), so they are part of
    // the answer even though `wb_facts` is all-false for them.
    let note = super::evtap::wb_note(cap.as_ref());
    if !edit && !recurring && note.is_none() {
        return false; // a state that paints no section: the frame is already what 1.5.26 paints
    }
    if (a.facts.writeback, a.facts.writeback_recurring, a.facts.writeback_pin, a.facts.writeback_note) == (edit, recurring, pin, note) {
        return false; // this popup already paints the answer
    }
    let mut facts = a.facts.clone();
    facts.writeback = edit;
    facts.writeback_recurring = recurring;
    facts.writeback_pin = pin;
    facts.writeback_note = note;
    // The map block is NOT re-read: the popup is rebuilt around the SAME map state and the SAME
    // worker task (`evmap_tap`), so a tile still in flight lands on this popup.
    let (map, seq) = match super::evmap_tap::state() {
        Some(m) => (m, super::evmap_tap::task()),
        None => (MapState::Off, 0),
    };
    let ev = crate::scene_build::build_popup_event_map(&facts, &map, &a.zone, table, base, rp);
    super::evmap_tap::arm(&ev, &facts, &a.zone, &map, table, seq);
    // `loadMap` re-assigns `img.src` on the LIVE element and never rebuilds it
    // (`event-maps.js:85`): the reader's `scrollTop` survives the repaint.
    let offset = slot.active().and_then(|o| o.scroll()).map(|s| s.offset);
    super::evtap::mount(slot, ev, offset);
    a.facts = facts;
    true
}

/// Insert the `+ Add event` row into the open day popup (`calendarWritebackMountDayAdd`). The
/// rebuild keeps the view the reader is on, its `scrollTop` and which views have been presented.
fn repaint_day(slot: &mut OverlaySlot, a: &mut DayArm, table: &StyleTable, base: &Scene, rp: &mut Replay) -> bool {
    let Some(st) = calwrite::cached() else { return false };
    if calwrite::active(&st).is_empty() {
        return false; // no writable calendar: 1.5.26 mounts nothing, the frame stands
    }
    let old = slot.active();
    let keep = super::daypop::Keep {
        active: old.and_then(|o| o.active_view()).unwrap_or(0),
        offset: old.and_then(|o| o.scroll()).map_or(0.0, |s| s.offset),
        seen: old.map(|o| o.view_seen()).unwrap_or_default(),
    };
    let Some(b) = super::daypop::build(&a.p, &a.zone, table, base, a.vp, true, Some(keep), rp) else { return false };
    super::calwrite_tap::arm_day_add(b.add, b.day_ms);
    slot.open(b.ov); // same kind: the shared idle deadline is kept (`OverlaySlot::open`)
    true
}

/// TEST / one-shot door: block (bounded) for the next answer and fold it. The frame loop never
/// calls this — [`poll`] is its once-per-frame `try_recv`.
pub fn wait(
    ms: u64,
    slot: &mut OverlaySlot,
    table: &StyleTable,
    base: &Scene,
    rp: &mut Replay,
) -> bool {
    if !has_inflight() {
        return false; // nothing was sent: do not sit out the whole budget
    }
    let Some(l) = lane().wait_for(ms) else { return false };
    if let Some(st) = l.reply {
        calwrite::adopt(st);
    }
    repaint(slot, table, base, rp)
}
