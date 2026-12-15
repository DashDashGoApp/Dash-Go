//! C3/C5 — the EVENT TAP: a dashboard agenda row, a calendar chip or an all-day bar opens the
//! detail popup of the event it stands for, resolved by `uid`.
//!
//! 1.5.26 passes the event OBJECT to `showEventPopup(ev)`, so the tap can never mean "the row
//! under the finger" — it means that event:
//! * agenda row — delegated `click` reads `[data-agenda-evid]`, indexes `list._agendaEvents` and
//!   calls `showEventPopup(ev)` (`calendar-agenda.js:9-15`);
//! * chip / all-day bar — the element's own listener calls `showEventPopup(ev)`
//!   (`calendar-grid-rows.js:120`, `:64`);
//! * `+N more` (`div.more`) has NO listener: it bubbles to the day cell's
//!   `showDayPopup(day, evs)` (`calendar-grid-rows.js:132`) — still `Action::DayPopup`.
//!
//! The scene carries that identity in the owner key (`scene_build::evuid`), so [`super::actions`]
//! resolves a tap to `Action::EventPopup`/`Action::AgendaEventPopup { uid, .. }` without ever
//! consulting an index, and this module turns the uid back into the cache row. Everything the
//! popup paints is the same derivation `daypop` uses for its cards (`EventFacts`), and the surface
//! itself is `scene_build::build_popup_event` — no geometry is computed here.
//!
//! ## Writeback eligibility
//! `calendarWritebackEventActions` (`calendar-writeback.js:106-112`) is gated on
//! `ev.writeback.candidate === true` **and** the LIVE status registry
//! (`calendarWritebackStatus().then(...)` → `calendarWritebackEventCapability`), which removes the
//! whole section when the calendar is not writable. The registry read is a PROMISE in 1.5.26, so
//! the popup's first frame never carries the section — it is appended when the answer lands
//! (`root.hidden=true` → `replaceChildren()`, `:107-120`).
//!
//! FX58 ports exactly that: [`facts`] carries the capability's INPUTS (`writeback_input`) with the
//! section UNPAINTED, and `kiosk::calcap` dials `/api/calendar/writeback/status` on the request
//! lane and rebuilds this popup in place when the answer lands. Nothing here reads the registry
//! on the frame thread, and a popup whose event cannot have a section never dials at all.
use crate::data::model::CalendarEvent;
use crate::data::DashboardData;
use crate::render::{Replay, Scene};
use crate::scene_build::event_map::MapState;
use crate::scene_build::{build_popup_event_map, EventFacts, EventPopup};
use crate::time::tz::Zone;
use crate::visual::styles::StyleTable;

use super::actions::Action;
use super::evmap;
use super::overlay::{Overlay, OverlayKind, OverlaySlot};

pub use crate::scene_build::evuid::{mark, uid_of};

/// The owner key truncated through the `div.<class>` segment — the ELEMENT the tap belongs to
/// (`ev` = a calendar chip / all-day bar, `agev` = an agenda row). The class token must match
/// whole: `div.evlist` is not `div.ev`, so a chip's container can never stand in for the chip.
pub fn element(key: &str, class: &str) -> Option<String> {
    let segs: Vec<&str> = key.split('>').collect();
    let i = segs.iter().position(|seg| {
        let mut p = seg.split(['.', '#', '[']);
        p.next() == Some("div") && p.any(|c| c == class)
    })?;
    Some(segs[..=i].join(">"))
}

/// The `uid` a resolved tap action carries, if it is an event tap.
pub fn action_uid(a: &Action) -> Option<&str> {
    match a {
        Action::EventPopup { uid, .. } | Action::AgendaEventPopup { uid, .. } => Some(uid),
        _ => None,
    }
}

/// `EventFacts` of the cache row that owns `uid` — the popup's own inputs (`popup_event.rs`):
/// title/when from the row, location/description/calendar as the cache carries them.
pub fn facts(data: &DashboardData, uid: &str) -> Option<EventFacts> {
    let e: &CalendarEvent = data.events.events.iter().find(|e| !uid.is_empty() && e.uid == uid)?;
    Some(facts_of(e))
}

/// One cache row's popup inputs. The writeback section is NOT painted (1.5.26 appends it from a
/// promise) and the row's own `writeback` + `calUrl` travel with the facts so the answer can be
/// applied to THIS popup later (`kiosk::calcap`).
pub fn facts_of(e: &CalendarEvent) -> EventFacts {
    EventFacts {
        title: e.title.clone(),
        start_ms: e.start_ms,
        end_ms: e.end_ms,
        all_day: e.all_day,
        location: e.location.clone(),
        description: e.desc.clone(),
        calendar: e.cal_name.clone(),
        writeback: false,
        writeback_recurring: false,
        writeback_pin: false,
        writeback_note: None,
        writeback_input: writeback_input(&e.raw),
    }
}

/// `ev.writeback` (only when `candidate===true`, `calendar-writeback.js:108`) + the `calUrl` a
/// registry row is matched by (`:60`). `None` = the event can never paint a section.
pub fn writeback_input(raw: &serde_json::Value) -> Option<(serde_json::Value, String)> {
    let wb = raw.get("writeback")?;
    if !matches!(wb.get("candidate"), Some(serde_json::Value::Bool(true))) {
        return None;
    }
    Some((wb.clone(), raw.get("calUrl").and_then(|v| v.as_str()).unwrap_or("").to_string()))
}

/// The event popup's writeback section (`calendarWritebackEventActions`, `:136-144`), as the three
/// facts the painter needs: `(canEdit, anyRecurrenceCap, deleteRequiresPin)`. 1.5.26 gates each
/// button on its own flag — `Manage event` on `canEdit`, `Manage recurring event` on
/// `canOccurrenceEdit||canSeriesEdit||canSkip` (so the section can exist with ONLY that button),
/// `Delete event` on `canDelete` — and paints the PIN hint when `deleteRequiresPin`.
///
/// FX58: takes the CAPABILITY (the lane's answer applied to the popup's `writeback_input`), not the
/// registry — `None` (no answer yet, or no row) paints nothing, which is the first frame.
/// FX62 — the NON-READY arm the capability selects (`calendar-writeback.js:122-137`): `conflict` /
/// `repair-needed` / `master-off` / `calendar-off` paint one note and no button. `None` for the
/// READY state and for a capability that paints no section at all.
pub fn wb_note(cap: Option<&super::calwrite::Cap>) -> Option<crate::scene_build::WbNote> {
    crate::scene_build::WbNote::of(cap?.state)
}

pub fn wb_facts(cap: Option<&super::calwrite::Cap>) -> (bool, bool, bool) {
    match cap {
        Some(cap) if cap.state == "ready" => (
            cap.can_edit,
            cap.can_occurrence_edit || cap.can_series_edit || cap.can_skip,
            cap.delete_requires_pin,
        ),
        _ => (false, false, false),
    }
}

/// Open the EVENT popup for `uid` in `slot`. False = nothing was opened — no cache row carries
/// that uid (an item with no event: the tap is inert) or no style table themes the surface — and
/// the caller keeps its own `ACTION ... (emitted)` line.
pub fn open(slot: &mut OverlaySlot, data: &DashboardData, uid: &str, z: &Zone, table: Option<&StyleTable>, base: &Scene, rp: &mut Replay) -> bool {
    let (Some(table), Some(facts)) = (table, facts(data, uid)) else { return false };
    let ev_row = data.events.events.iter().find(|e| e.uid == uid).cloned();
    let Some(ev_row) = ev_row else { return false };
    // F4: an event WITH a location appends `.eventmap` between the meta row and the description
    // (`event-popup.js:72-78`); FX10: the task runs on a worker, the press paints the skeleton.
    // FX24: a location this process already decoded paints its map in THIS frame (no task at all).
    let (seq, map) = evmap::open_start(&facts.location);
    let ev = build_popup_event_map(&facts, &map, z, table, base, rp);
    // F4 follow-up: the toolbar's own boxes are armed so a `.mapstyle`/`.mapzoom` press can reload
    // the tile without the frame loop growing a second surface path (`evmap_tap`). FX20: the arm
    // carries the TASK (`seq`), so the skeleton frame — which paints no toolbar — is still
    // collectable by the frame step's `pickup`.
    super::evmap_tap::arm(&ev, &facts, z, &map, table, seq);
    super::calwrite::mark_event(&ev_row);
    // FX58: THIS popup owes the writeback section (1.5.26 appends it from a promise). Arm the
    // capability lane — one loopback read, off this thread — so `calcap` can rebuild the popup in
    // place when the answer lands. An event that cannot have a section arms nothing and dials
    // nothing (`calendar-writeback.js:108` returns before `calendarWritebackStatus()`).
    super::calcap::arm_event(&facts, z);
    mount(slot, ev, None);
    // FX24: a cached map is already IN this popup (no `pickup` will follow), so the profiler's
    // timeline closes on the first present, exactly like the worker's answer does.
    if matches!(&map, MapState::Ready(r) if r.img.is_some()) {
        crate::kiosk::evmap_prof::mark(crate::kiosk::evmap_prof::Mark::Popup);
    }
    true
}

/// Put a built EVENT popup in the slot with `#pop.eventpop`'s own scroll root
/// (`event-popup-compact.css:1-7`: the popup IS the scroll container, `max-height:calc(100vh-24px)`
/// + `overflow-y:auto`), so a popup taller than the viewport can be dragged to its tail. `offset`
/// restores the `scrollTop` when the SAME popup is remounted for a new map tile — 1.5.26's
/// `loadMap` re-assigns `img.src` on the live element and never rebuilds it (`event-maps.js:85`).
pub fn mount(slot: &mut OverlaySlot, ev: EventPopup, offset: Option<f32>) {
    let mut ov = Overlay::new(OverlayKind::EventPopup, ev.items, ev.panel).with_dismiss(ev.close);
    if let Some(mut sc) = ev.scroll {
        if let Some(o) = offset {
            sc.set(o);
        }
        ov = ov.with_body_scroll(sc);
    }
    slot.open(ov);
}
