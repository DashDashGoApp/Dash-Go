//! F4 follow-up — LIVE map style/zoom taps inside the open event popup (`loadEventMap`'s two
//! `click` listeners, `app/ui/js/event-maps.js:94-96`).
//!
//! 1.5.26's rule, verbatim:
//! * `if(next===currentStyle)return;` / `if(def.z===currentZoom)return;` — a press on the SELECTED
//!   button changes nothing and is consumed (`MapReady::select` returns `None`);
//! * otherwise the toolbar repaints its `.on` pair, `.mapmsg` goes back to `"Loading … map…"` and
//!   `img.src` is re-assigned (`:84-85`): ONE new `GET /api/event-map-img?lat=…&lon=…&z=…&style=…`,
//!   never another `/api/event-map` metadata read (`EVENT_MAP_CACHE` is the meta cache, `:4,108`);
//! * 5 s later, if no tile has landed, `.mapmsg` becomes `"Trying map providers…"` (`:86`).
//!
//! The native port reuses every existing seam: the button rects come from the popup the builder
//! actually painted (`EventPopup::map_origin` + `event_map::hits`), the new state from
//! `MapReady::select`, the tile from [`crate::kiosk::evmap::reload`], and the picture is replaced
//! through the same `OverlaySlot::open` the initial trigger used — so `frame.rs` does not grow.
use std::sync::Mutex;

use crate::render::{Replay, Scene};
use crate::scene_build::event_map::{self, MapChoice, MapState};
use crate::scene_build::{build_popup_event_map, EventFacts, EventPopup};
use crate::time::tz::Zone;
use crate::visual::styles::StyleTable;

use super::overlay::{OverlayKind, OverlaySlot};

/// What the open event popup's map needs to answer a press.
struct Armed {
    facts: EventFacts,
    zone: Zone,
    map: MapState,
    hits: Vec<(MapChoice, [f64; 4])>,
    inner_w: f64,
    vw: f64,
    vh: f64,
    /// F21: the `.locbtn` box when the popup painted the interactive-map trigger.
    locbtn: Option<[f64; 4]>,
    /// FX10: the evmap lane task this popup is waiting on (0 = none — a synchronous `arm` or an
    /// `Off` map). `pickup` only ever collects the answer addressed to THIS popup's task.
    seq: u64,
}

static ARMED: Mutex<Option<Armed>> = Mutex::new(None);

/// Record the map an event popup just painted, and the worker task it is waiting on
/// (`seq`, the value [`crate::kiosk::evmap::start`] returned; 0 = nothing in flight).
/// `None` clears it (every other surface).
///
/// FX20: the arm must survive a frame that has NO toolbar. `MapState::Loading` paints
/// `.eventmap.loading` — a skeleton with no `.maptoolbar` — so `EventPopup::map_origin` (the
/// toolbar's origin) is `None`, and with `showInteractiveMaps` off there is no `.locbtn` either.
/// Before FX20 that cleared the arm, and `pickup` — which drops the lane while the event popup is
/// up — threw the answer away: the popup kept its skeleton to the end of time (the owner's
/// "the maps still do not load"). The task, not the toolbar, is what the popup is armed FOR.
pub fn arm(ev: &EventPopup, facts: &EventFacts, zone: &Zone, map: &MapState, table: &StyleTable, seq: u64) {
    let mut slot = match ARMED.lock() {
        Ok(s) => s,
        Err(_) => return,
    };
    let (vw, vh) = (table.viewport[0] as f64, table.viewport[1] as f64);
    let hits = ev.map_origin.map(|o| event_map::hits(ev.map_inner_w, vw, vh, o[0], o[1])).unwrap_or_default();
    // Nothing to press (no toolbar box yet), nothing to open (no `.locbtn`) and nothing in flight:
    // this popup has no map at all, and an arm would only hold a stale copy of it.
    if hits.is_empty() && ev.locbtn.is_none() && seq == 0 {
        *slot = None;
        return;
    }
    *slot = Some(Armed {
        facts: facts.clone(),
        zone: zone.clone(),
        map: map.clone(),
        hits,
        inner_w: ev.map_inner_w,
        vw,
        vh,
        locbtn: ev.locbtn,
        seq,
    });
}

/// Drop the armed map (the popup closed or another surface opened).
pub fn clear() {
    if let Ok(mut s) = ARMED.lock() {
        *s = None;
    }
}

/// How far `#pop.eventpop`'s content is PAINTED from where it was BUILT: `painted = built + dy`
/// (`popscroll::ScrollBox::dy`, negative once `scrollTop` grew). Every rect this module arms is
/// built-space, so a press must map back by subtracting this — the same rule `Overlay::card_at`
/// and `Overlay::toggle_at` use for the day popup.
fn scroll_dy(slot: &OverlaySlot) -> f64 {
    slot.active().and_then(|o| o.scroll()).map_or(0.0, |s| s.dy()) as f64
}

/// F21 — the `.locbtn`'s location under `(x, y)`: the trigger `openInteractiveMap(ev.location)`
/// receives (`event-popup.js:42`). `None` = the press is not on the trigger. The box is painted
/// inside the scrolled popup, so the press is mapped back by the live scroll offset first.
pub fn locbtn_at(slot: &OverlaySlot, x: f64, y: f64) -> Option<String> {
    let y = y - scroll_dy(slot);
    let s = ARMED.lock().ok()?;
    let a = s.as_ref()?;
    let l = a.locbtn?;
    (x >= l[0] && x < l[0] + l[2] && y >= l[1] && y < l[1] + l[3]).then(|| a.facts.location.clone())
}

/// The trigger's screen box (tests read it instead of re-deriving the popup's layout).
pub fn locbtn_rect() -> Option<[f64; 4]> {
    ARMED.lock().ok()?.as_ref()?.locbtn
}

/// The button a press at `(x, y)` lands on, for tests and the tap seam.
pub fn hit_at(x: f64, y: f64) -> Option<MapChoice> {
    let s = ARMED.lock().ok()?;
    let a = s.as_ref()?;
    a.hits.iter().find(|(_, r)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]).map(|(c, _)| *c)
}

/// The screen box the armed table gives one toolbar button (tests and operators read it instead
/// of re-deriving the layout).
pub fn rect(choice: MapChoice) -> Option<[f64; 4]> {
    let s = ARMED.lock().ok()?;
    let a = s.as_ref()?;
    a.hits.iter().find(|(c, _)| *c == choice).map(|(_, r)| *r)
}

/// The map state the LIVE popup holds (tests read it back after a tap).
pub fn state() -> Option<MapState> {
    ARMED.lock().ok()?.as_ref().map(|a| a.map.clone())
}

/// FX58: the worker task the armed popup is waiting on (0 = none). A popup rebuilt for another
/// reason (the writeback capability landing) keeps the SAME task, so its tile still lands here.
pub fn task() -> u64 {
    ARMED.lock().ok().and_then(|g| g.as_ref().map(|a| a.seq)).unwrap_or(0)
}

/// One press on a `.mapstyle`/`.mapzoom` button. False = not ours (the slot's own rules apply).
pub fn tap(slot: &mut OverlaySlot, x: f64, y: f64, table: Option<&StyleTable>, base: &Scene, rp: &mut Replay) -> bool {
    let Some(table) = table else { return false };
    if slot.active().is_none_or(|o| o.kind() != OverlayKind::EventPopup) {
        return false;
    }
    let dy = scroll_dy(slot);
    let Some(choice) = hit_at(x, y - dy) else { return false };
    let Ok(mut guard) = ARMED.lock() else { return true };
    let Some(a) = guard.as_mut() else { return false };
    // A map that is not painted has no buttons: the press belongs to the slot's own rules, not to
    // a swallowed "ours" (`MapState::Off`/`Loading` never armed a hit either).
    let MapState::Ready(ready) = a.map.clone() else { return false };
    let bl = event_map::blocks(a.inner_w, a.vw, a.vh);
    // Our own hit table already resolved the choice; `select` re-tests against the built boxes so
    // the "already selected" rule is the builder's (`if(next===currentStyle)return`).
    let next = match choice {
        MapChoice::Style(i) => {
            let r = bl.style_buttons[i];
            ready.select(r[0] + 1.0 + 1.0, r[1] + 1.0, &bl)
        }
        MapChoice::Zoom(i) => {
            let r = bl.zoom_buttons[i];
            ready.select(r[0] + 1.0, r[1] + 1.0, &bl)
        }
    };
    let Some(next) = next else { return true };
    // FX10: `img.src` re-assignment is a WORKER load — the pressed frame repaints with the
    // toolbar switched and `.mapmsg` back to `Loading … map…` (no old tile: `img.style.display=
    // "none"` precedes the new `src`, `event-maps.js:84-85`); the tile lands on `pickup`.
    let seq = super::evmap::start_reload(&next);
    let state = MapState::Ready(next);
    a.map = state.clone();
    let ev = build_popup_event_map(&a.facts, &state, &a.zone, table, base, rp);
    let hits = ev.map_origin.map(|o| event_map::hits(ev.map_inner_w, a.vw, a.vh, o[0], o[1])).unwrap_or_default();
    let facts = a.facts.clone();
    let zone = a.zone.clone();
    let inner_w = ev.map_inner_w;
    let (vw, vh) = (a.vw, a.vh);
    let a_locbtn = ev.locbtn;
    // `loadMap` re-assigns `img.src` on the LIVE popup (`event-maps.js:85`): the element, and so
    // the user's scroll position, is not rebuilt. Keep `#pop.eventpop`'s `scrollTop` on the remount.
    let offset = slot.active().and_then(|o| o.scroll()).map(|s| s.offset);
    drop(guard);
    super::evtap::mount(slot, ev, offset);
    if let Ok(mut g) = ARMED.lock() {
        *g = Some(Armed { facts, zone, map: state, hits, inner_w, vw, vh, locbtn: a_locbtn, seq });
    }
    true
}

/// FX10 — the frame step's PICK-UP: if this popup's worker answer has landed, swap it into the
/// live map block, exactly like 1.5.26's `img.onload` on the same element (`event-maps.js:85`:
/// the element is not rebuilt, `scrollTop` is kept). True = the popup was rebuilt (the caller
/// repaints its panel). While the event popup is NOT up, a lingering answer for its task is
/// dropped instead of kept — a late `img.onload` can never repaint a closed popup.
pub fn pickup(slot: &mut OverlaySlot, table: &StyleTable, base: &Scene, rp: &mut Replay) -> bool {
    if slot.active().is_none_or(|o| o.kind() != OverlayKind::EventPopup) {
        // `wrap.remove()` (`event-maps.js:59`): closing the popup removes the whole element, its
        // hit table and its map state included. Drop the armed table AND any answer its task may
        // have left on the lane, so a late `img.onload`/`img.onerror` can never repaint a gone
        // surface, and nothing about a closed popup stays observable.
        if let Ok(mut g) = ARMED.lock()
            && let Some(a) = g.take() {
                crate::kiosk::evmap::drain(a.seq);
            }
        // The armed table may already be gone while the read is still in flight: the popup is the
        // lane's ONLY consumer, so any answer that lands while no event popup is up is stale.
        crate::kiosk::evmap::drain_any();
        return false;
    }
    let Ok(mut guard) = ARMED.lock() else { return false };
    let Some(a) = guard.as_ref() else { return false };
    if a.seq == 0 {
        return false;
    }
    let Some(state) = crate::kiosk::evmap::take(a.seq) else { return false };
    let offset = slot.active().and_then(|o| o.scroll()).map(|s| s.offset);
    let facts = a.facts.clone();
    let zone = a.zone.clone();
    let (vw, vh) = (a.vw, a.vh);
    let seq = a.seq;
    // `wrap.remove()` (`event-maps.js:59-60`): a refused location rebuilds the popup WITHOUT the
    // map block — the same surface the map-less trigger paints, `.locbtn` and all.
    let ev = build_popup_event_map(&facts, &state, &zone, table, base, rp);
    let hits = ev.map_origin.map(|o| event_map::hits(ev.map_inner_w, vw, vh, o[0], o[1])).unwrap_or_default();
    let inner_w = ev.map_inner_w;
    let locbtn = ev.locbtn;
    *guard = Some(Armed { facts, zone, map: state, hits, inner_w, vw, vh, locbtn, seq });
    drop(guard);
    super::evtap::mount(slot, ev, offset);
    // FX24: the popup is rebuilt — the profiler's last phase before the frame's present.
    crate::kiosk::evmap_prof::mark(crate::kiosk::evmap_prof::Mark::Popup);
    true
}

/// The 5 s slow-provider line on the LIVE map: `event-maps.js:86`'s `setTimeout`. True when the
/// popup's `.mapmsg` changed and the caller must repaint. Never touches a decoded tile (`img`
/// shown ⇒ `img.style.display==="none"` is false and the timer does nothing).
pub fn slow_timer(tick_ms: i64, elapsed_ms: i64) -> bool {
    if elapsed_ms < event_map::SLOW_AFTER_MS || tick_ms < event_map::SLOW_AFTER_MS {
        return false;
    }
    let Ok(mut guard) = ARMED.lock() else { return false };
    let Some(a) = guard.as_mut() else { return false };
    let MapState::Ready(ready) = &mut a.map else { return false };
    ready.slow_providers()
}
