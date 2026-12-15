//! F18c — the RECURRING-EVENT MANAGE surface's live state and router
//! (`calendarWritebackRecurringManage`, `app/ui/js/calendar-writeback.js:78-104`).
//!
//! The paint is `scene_build::wbmanage`; this module owns what a press means, in 1.5.26's order:
//! * `Edit this occurrence` -> `openCalendarEventForm({event,scope:"occurrence",occurrenceMs})`,
//! * `Skip this occurrence` -> `calendarWritebackConfirm(ev,"skip",occurrenceMs)` (the CONFIRM
//!   panel — nothing is posted until its own `Skip this date` press),
//! * `Edit entire series` -> `openCalendarEventForm({event,scope:"series"})`,
//! * `Back to event` -> `showEventPopup(ev)` (`:102`). 1.5.26 rebuilds that popup from the same
//!   event object; the kiosk restores the picture the event popup had when this surface replaced it
//!   in the slot, which is the same widget from the same inputs (no back stack exists in either).
//! A tap outside the panel or on the close control dismisses this surface only (`:78-80`
//! `popupOpenTransaction` — the event popup is not underneath it any more).
use std::sync::Mutex;

use crate::data::model::CalendarEvent;
use crate::render::{Replay, Scene};
use crate::time::tz::Zone;
use crate::visual::styles::StyleTable;

use super::calwrite::Cap;
use super::calwrite_form::Scope;
use super::calwrite_write::Action;
use super::overlay::{Overlay, OverlayKind, OverlaySlot};
use crate::scene_build::wbform::within;
use crate::scene_build::wbmanage::{self, WbManage};

/// The event popup this surface replaced, kept only so `Back to event` can present it again.
type Back = (Vec<std::sync::Arc<crate::render::Item>>, [f64; 4], Option<[f64; 4]>);

struct State {
    ev: CalendarEvent,
    cap: Cap,
    built: WbManage,
    back: Option<Back>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn store(s: Option<State>) {
    if let Ok(mut g) = STATE.lock() {
        *g = s;
    }
}

pub fn is_open() -> bool {
    STATE.lock().map(|g| g.is_some()).unwrap_or(false)
}

fn caps_of(cap: &Cap) -> wbmanage::Caps {
    wbmanage::Caps {
        occurrence_edit: cap.can_occurrence_edit,
        skip: cap.can_skip,
        series_edit: cap.can_series_edit,
    }
}

/// Open the surface over the event popup the slot currently holds (`slot.active()` is that
/// surface: 1.5.26's `popupOpenTransaction` replaces it in place).
pub fn open(slot: &mut OverlaySlot, ev: &CalendarEvent, cap: &Cap, z: &Zone, table: &StyleTable, base: &Scene, rp: &mut Replay) -> bool {
    let label = wbmanage::occurrence_label(z, cap.occurrence_ms, ev.start_ms);
    let built = wbmanage::build(&label, caps_of(cap), table, base, rp);
    let back = slot
        .active()
        .filter(|o| o.kind() == OverlayKind::EventPopup)
        .map(|o| (o.items().to_vec(), o.rect(), o.dismiss()));
    let (items, panel, close) = (built.items.clone(), built.panel, built.close);
    store(Some(State { ev: ev.clone(), cap: cap.clone(), built, back }));
    slot.open(Overlay::new(OverlayKind::Simple, items, panel).with_dismiss(close));
    true
}

/// A press on the open surface. `true` = consumed (the slot closes only when the press says so).
pub fn tap(slot: &mut OverlaySlot, x: f64, y: f64, z: &Zone, table: &StyleTable, base: &Scene, rp: &mut Replay) -> bool {
    let Some(mut st) = STATE.lock().ok().and_then(|mut g| g.take()) else { return false };
    let hit = st.built.buttons.iter().find(|(_, r)| within(*r, x, y)).map(|(id, _)| *id);
    match hit {
        Some(wbmanage::B_OCCURRENCE) => {
            store(None);
            return super::calwrite_tap::open_event(slot, &st.ev, Scope::Occurrence, st.cap.occurrence_ms, z, table, base, rp);
        }
        Some(wbmanage::B_SERIES) => {
            store(None);
            return super::calwrite_tap::open_event(slot, &st.ev, Scope::Series, 0, z, table, base, rp);
        }
        Some(wbmanage::B_SKIP) => {
            store(None);
            return super::calwrite_tap::open_confirm(slot, &st.ev, Action::Skip, st.cap.occurrence_ms, z, table, base, rp);
        }
        Some(wbmanage::B_BACK) => {
            if let Some((items, panel, dismiss)) = st.back.take() {
                store(None);
                slot.open(Overlay::new(OverlayKind::EventPopup, items, panel).with_dismiss(dismiss));
                return true;
            }
            store(None);
            slot.close();
            return true;
        }
        _ => {}
    }
    let p = st.built.panel;
    let outside = !(x >= p[0] && x < p[0] + p[2] && y >= p[1] && y < p[1] + p[3]);
    let closer = st.built.close.is_some_and(|c| within(c, x, y));
    store(Some(st));
    if outside || closer {
        slot.close();
        store(None);
        return true;
    }
    true
}

// ---------------------------------------------------------------- test witnesses

/// The surface's painted panel / button boxes and its occurrence label.
pub fn witness_panel() -> Option<[f64; 4]> {
    STATE.lock().ok()?.as_ref().map(|s| s.built.panel)
}
pub fn witness_button(id: u16) -> Option<[f64; 4]> {
    STATE.lock().ok()?.as_ref()?.built.buttons.iter().find(|(i, _)| *i == id).map(|(_, r)| *r)
}
pub fn witness_back() -> bool {
    STATE.lock().ok().and_then(|g| g.as_ref().map(|s| s.back.is_some())).unwrap_or(false)
}
/// The capability the surface was opened with (`can_*` bits the buttons were gated on).
pub fn witness_caps() -> Option<(bool, bool, bool)> {
    STATE.lock().ok()?.as_ref().map(|s| (s.cap.can_occurrence_edit, s.cap.can_skip, s.cap.can_series_edit))
}
/// Drop the state without touching the slot (test hygiene).
pub fn reset() {
    store(None);
}
