//! F3g-overlay — the overlay SLOT: ONE already-built surface (day popup, launcher, OSK) held above
//! the dashboard base scene, dismissed by a tap outside its panel or by `Escape`.
//!
//! The slot owns no trigger. `scene_build::{build_popup_day, build_launcher_overlay, build_osk}`
//! paint their surface independently; the caller hands the painted items and the panel rect to
//! [`OverlaySlot::open`] and the slot only decides how they compose and when they go away:
//! * [`compose_over`] appends the overlay's items AFTER the base's, so the surface paints on top
//!   (paint order is list order — `Scene.items` is pre-sorted, never re-sorted here);
//! * a closed slot returns the base scene untouched (same items, same order, same count): the
//!   dashboard's own frame is byte-identical whether or not this module exists;
//! * a tap inside `rect` is consumed but keeps the surface open; a tap inside the surface's own
//!   DISMISS box (`dismiss`, e.g. the day popup's `#popclose`) or anywhere outside `rect` closes
//!   it; and `Escape` closes it. Everything else is not an overlay concern.
//!
//! F3g-eventtrig: a surface may also carry the CARD HITS it painted (`card_at`) together with the
//! event facts those cards stand for (`facts`). The slot never builds anything from them — it only
//! remembers what its own picture says each card IS; `surfaces::tap` asks, then hands the fact to
//! `scene_build::build_popup_event`. That keeps the hit geometry and the facts in the same object
//! as the items they were painted from, so a tap can never resolve against a stale picture.
//!
//! This module also holds the base-scene composer ([`compose`]) that used to live in `frame.rs`:
//! the frame loop sits at its hard 400-line cap, and the composer is a pure base-scene edit
//! (clock text, live message lane, TODAY away opacity) with no loop state of its own.
use std::sync::Arc;

use super::msglane;
use super::popscroll::{self, ScrollBox};
use super::regions;
use super::snapback;
use crate::render::{Item, Scene};
use crate::scene_build::EventFacts;

/// Which surface the slot currently holds. Carried for the caller's benefit only — the slot's
/// compose/dismiss rules are the same for all three.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKind {
    DayPopup,
    /// The EVENT popup a day-popup card opens (`#pop.eventpop`), in the same slot.
    EventPopup,
    /// The WEATHER DAY popup a forecast cell opens (`#pop.weatherpop`), in the same slot.
    WeatherPopup,
    /// The WEATHER ALERT popup (`#pop`, the generic shell) — `alertpop::open`.
    AlertPopup,
    /// The MESSAGE OPTIONS popup (`#pop.messagepop`) — `msgopts::open`.
    MessagePopup,
    /// F6: a shared small-modal `#pop` (`kiosk::simplepop`) — health warnings, managed schedule,
    /// app-calendar groups. Its buttons are the caller's own hit table, not the slot's chrome.
    Simple,
    Launcher,
    Osk,
    /// A household APP mounted in the shared modal shell (`kiosk::apps`): scrim + panel + head +
    /// body port. Its close/Escape/scrim semantics are the slot's own, unchanged.
    App,
    /// F23-3: the FIT DOCK SHEET (`#fitdocksheet`) — the docked sidebar section moved into a modal
    /// panel. Close control = `#fitdockclose`, backdrop = a tap outside the panel, and `Escape`
    /// closes it (and only it: the sheet is the slot's one surface).
    FitDockSheet,
}

/// One painted event CARD of a surface: the screen-space box a tap must land in, and the index of
/// the [`EventFacts`] (in [`Overlay::facts`]) that card stands for. Produced by the surface's own
/// builder from the items it painted (`daypop::cards`), never guessed from layout maths.
#[derive(Clone, Copy, Debug)]
pub struct CardHit {
    pub rect: [f64; 4],
    pub fact: usize,
}

/// One prebuilt VIEW of a multi-view surface: its display list and the boxes that view presents.
pub struct OverlayView {
    pub items: Vec<Arc<Item>>,
    /// The view's own panel (a day popup's panel grows with its content).
    pub panel: [f64; 4],
    pub dismiss: Option<[f64; 4]>,
    /// `(index into ViewSet::views, rect)` for every toggle button this view paints.
    pub toggles: Vec<(usize, [f64; 4])>,
    /// Every event card THIS view paints, in paint order (empty for a surface with no cards).
    pub cards: Vec<CardHit>,
    /// The view's `#popbody` scroll port, when its content can exceed it (`popscroll`).
    pub scroll: Option<ScrollBox>,
}

/// Every view a surface can present, with the one showing now. The day popup's List/Timeline
/// toggle (`event-popup.js:335-349`) is the only user: both views are built when the popup opens,
/// so a tap is an `Arc` clone of a display list, never a rebuild — and the frame sees a changed
/// [`OverlaySlot::stamp`] and recomposes.
pub struct ViewSet {
    pub views: Vec<OverlayView>,
    pub active: usize,
    /// Views that have been PRESENTED at least once: `dtScrollInitialView`'s `dataset.dtScrolled`
    /// (`day-popup.js:112-114`) — a view jumped to its initial anchor on its FIRST mount only;
    /// afterwards the shared `#popbody` scrollTop simply carries over (clamped to the new extents).
    pub seen: Vec<bool>,
}

/// One built surface: its painted items in paint order plus the panel rect (the tap-outside test
/// area, screen space, `[x, y, w, h]`).
pub struct Overlay {
    kind: OverlayKind,
    items: Vec<Arc<Item>>,
    rect: [f64; 4],
    /// The surface's own dismiss area (its close control), screen space — a tap here closes the
    /// surface from the INSIDE. `None` = an inside tap never dismisses (consumed only).
    dismiss: Option<[f64; 4]>,
    /// The prebuilt views, when the surface has a view toggle. `items`/`rect`/`dismiss` always
    /// mirror `views[active]`.
    views: Option<ViewSet>,
    /// The event cards the ACTIVE view paints (mirrors `views[active].cards`).
    cards: Vec<CardHit>,
    /// The event facts those cards stand for, indexed by `CardHit::fact`.
    facts: Vec<EventFacts>,
    /// The ACTIVE view's scroll port (mirrors `views[active].scroll`).
    scroll: Option<ScrollBox>,
    /// Are the active view's toggles painted INSIDE that scrolled content (the weather popup's
    /// `.wxhourhead` disclosure, which is plain flow in `#popbody`) rather than in fixed chrome
    /// (the day popup's `position:sticky` view bar)? If so their rects travel with the scroll.
    toggles_scroll: bool,
    /// Is this surface one of 1.5.26's `overlayIsOpen()` members, i.e. does the SHARED 3-minute
    /// `POPUP_IDLE_MS` timer own it (`popup-overlays.js:7-19,20-41`)? Surfaces with their own timer
    /// — the interactive map (`MAPFULL_IDLE_MS`), the radar (`RADAR_IDLE_MS`), the chalkboard and
    /// the Control console (which runs the same shared window on its wall clock) — answer `false`,
    /// so two timers can never race to close one surface.
    idle_close: bool,
    /// FX27: what the FRAME's body-port pixels currently show — the unshifted build they were
    /// painted from and the `scrollTop` they encode (see [`super::popscroll::PaintRec`]). Written
    /// only by the paint that actually covers the port, read by the frame step's texture-shift
    /// decision; `NaN` while it cannot be trusted.
    paint: super::popscroll::PaintRec,
}

impl Overlay {
    pub fn new(kind: OverlayKind, items: Vec<Arc<Item>>, rect: [f64; 4]) -> Overlay {
        // `overlayIsOpen()` lists `#scrim`/`#pop`, `#applauncher`, `#ctrl` and every app shell; the
        // standalone `#osk` is NOT one of them (`popup-overlays.js:7-19`).
        Overlay { kind, items, rect, dismiss: None, views: None, cards: Vec::new(), facts: Vec::new(), scroll: None, toggles_scroll: false, idle_close: kind != OverlayKind::Osk, paint: super::popscroll::PaintRec::default() }
    }

    /// Opt this surface OUT of the shared idle close (it carries its own timer).
    pub fn without_idle_close(mut self) -> Overlay {
        self.idle_close = false;
        self
    }

    /// Set whether the shared `POPUP_IDLE_MS` timer owns this surface (see [`Overlay::idle_close`]).
    pub fn with_idle_close(mut self, idle: bool) -> Overlay {
        self.idle_close = idle;
        self
    }

    /// Does the shared overlay idle timer own this surface?
    pub fn idles(&self) -> bool {
        self.idle_close
    }

    /// The event facts this surface's cards stand for (`CardHit::fact` indexes this).
    pub fn with_facts(mut self, facts: Vec<EventFacts>) -> Overlay {
        self.facts = facts;
        self
    }

    /// The toggles are painted inside the scrolled body, so a tap is tested at the SCROLLED rect
    /// (`#pop.weatherpop` scrolls the panel: `.wxhourhead` is flow content of `#popbody`,
    /// `popups-alerts-maps.css:141`, with no `position:sticky`).
    pub fn with_scrolling_toggles(mut self) -> Overlay {
        self.toggles_scroll = true;
        self
    }

    /// Give the surface a close control: a tap inside this rect dismisses it.
    pub fn with_dismiss(mut self, dismiss: Option<[f64; 4]>) -> Overlay {
        self.dismiss = dismiss;
        self
    }

    /// Give the surface a body scroll port (the app shell's `#<app>-body`, the same `ScrollBox`
    /// the day popup's `#popbody` uses). Content below `ScrollBox::key` translates; chrome does not.
    pub fn with_body_scroll(mut self, s: ScrollBox) -> Overlay {
        self.scroll = Some(s);
        self
    }

    /// Give the surface prebuilt views; the active one becomes what this overlay presents.
    pub fn with_views(mut self, mut set: ViewSet) -> Overlay {
        if set.views.is_empty() {
            return self;
        }
        set.active = set.active.min(set.views.len() - 1);
        set.seen.resize(set.views.len(), false);
        set.seen[set.active] = true;
        self.views = Some(set);
        self.sync();
        self
    }

    /// Point `items`/`rect`/`dismiss` at the active view.
    fn sync(&mut self) {
        if let Some(s) = &self.views {
            let v = &s.views[s.active];
            self.items = v.items.clone();
            self.rect = v.panel;
            self.dismiss = v.dismiss;
            self.cards = v.cards.clone();
            self.scroll = v.scroll.clone();
        }
    }

    /// The view index a tap at `(x, y)` selects, if it lands on one of this view's toggles.
    pub fn toggle_at(&self, x: f64, y: f64) -> Option<usize> {
        let s = self.views.as_ref()?;
        // The rects are read off the UNSROLLED build, where the content sits `dy` LOWER than it
        // paints (`painted = built + dy`), so a painted point maps back by subtracting it.
        let y = if self.toggles_scroll { y - self.scroll.as_ref().map_or(0.0, |s| s.dy()) as f64 } else { y };
        s.views[s.active].toggles.iter().find(|(_, r)| Overlay::within(*r, x, y)).map(|(t, _)| *t)
    }

    /// Present view `i`. False when that is already the active view (`if(key!==selected)` never
    /// calls `onPick`, `event-popup.js:344`).
    pub fn select(&mut self, i: usize) -> bool {
        let Some(s) = &mut self.views else { return false };
        if i >= s.views.len() || i == s.active {
            return false;
        }
        // `day-popup.js:167-182`: `mountView` swaps `host`'s child, then `dtScrollInitialView`
        // jumps the SHARED `#popbody` only the FIRST time that view mounts (its own
        // `dataset.dtScrolled` gate). A view already seen keeps the carried-over scrollTop,
        // clamped into its own extents — so switching back does NOT jump to the top.
        let carried = self.scroll.as_ref().map(|c| c.offset);
        let seen = s.seen.get(i).copied().unwrap_or(false);
        if seen
            && let (Some(c), Some(sc)) = (carried, s.views[i].scroll.as_mut()) {
                sc.set(c);
            }
        if let Some(f) = s.seen.get_mut(i) { *f = true; }
        s.active = i;
        self.sync();
        true
    }

    pub fn active_view(&self) -> Option<usize> {
        self.views.as_ref().map(|s| s.active)
    }

    /// Which views have been PRESENTED at least once (`dtScrollInitialView`'s `dataset.dtScrolled`,
    /// `day-popup.js:112-114`) — a REPAINT carries this over so a view already seen never jumps
    /// back to its initial anchor.
    pub fn view_seen(&self) -> Vec<bool> {
        self.views.as_ref().map(|s| s.seen.clone()).unwrap_or_default()
    }

    pub fn kind(&self) -> OverlayKind {
        self.kind
    }

    pub fn rect(&self) -> [f64; 4] {
        self.rect
    }

    pub fn dismiss(&self) -> Option<[f64; 4]> {
        self.dismiss
    }

    /// The surface's painted items, in paint order (what `compose_over` appends).
    pub fn items(&self) -> &[Arc<Item>] {
        &self.items
    }

    /// The surface as it must PAINT: the active view's items with the body's scroll applied
    /// (`popscroll::painted`). Identical `Arc`s — a byte-identical frame — when unscrolled.
    pub fn painted(&self) -> Vec<Arc<Item>> {
        popscroll::painted(&self.items, self.scroll.as_ref())
    }

    /// FX27: the body port's paint record (what the FRAME's port pixels currently show).
    pub fn paint_rec(&self) -> &super::popscroll::PaintRec {
        &self.paint
    }

    /// The active view's `#popbody` scroll port, if it has one.
    pub fn scroll(&self) -> Option<&ScrollBox> {
        self.scroll.as_ref()
    }

    /// Is `(x, y)` inside the active view's scroll port?
    pub fn in_body(&self, x: f64, y: f64) -> bool {
        self.scroll.as_ref().is_some_and(|s| s.hits(x, y))
    }

    /// `scrollTop += d` on the body. True when the picture moved (the caller bumps the stamp).
    pub fn scroll_by(&mut self, d: f32) -> bool {
        let Some(s) = self.scroll.as_mut() else { return false };
        s.scroll_by(d)
    }

    /// The facts of the event popup a card tap would open (empty for a surface with no cards).
    pub fn facts(&self) -> &[EventFacts] {
        &self.facts
    }

    /// The fact index of the CARD painted at `(x, y)`, if the active view painted one there. The
    /// FIRST hit wins (paint order = list order, so that is the card on top).
    pub fn card_at(&self, x: f64, y: f64) -> Option<usize> {
        // FX105: only where the port SHOWS a card (not on the pinned add row / view bar above it).
        if self.scroll.as_ref().is_some_and(|s| !s.hits(x, y)) { return None; }
        // The card rects are read off the UNSCROLLED build; the content PAINTS at `built + dy`
        // (`popscroll::painted`), so a painted point maps back by subtracting it (as `toggle_at`).
        let y = y - self.scroll.as_ref().map_or(0.0, |s| s.dy()) as f64;
        self.cards.iter().find(|c| Overlay::within(c.rect, x, y)).map(|c| c.fact)
    }

    /// Is the point inside `r`? (Left/top inclusive, right/bottom exclusive — the same half-open
    /// convention `regions::contains` uses.)
    fn within(r: [f64; 4], x: f64, y: f64) -> bool {
        let [rx, ry, rw, rh] = r;
        x >= rx && x < rx + rw && y >= ry && y < ry + rh
    }

    /// Is the point inside the panel?
    pub fn hit(&self, x: f64, y: f64) -> bool {
        Overlay::within(self.rect, x, y)
    }

    /// Is the point inside the surface's own dismiss control?
    pub fn on_close(&self, x: f64, y: f64) -> bool {
        self.dismiss.is_some_and(|d| Overlay::within(d, x, y))
    }
}

/// F19: the slot (and its above-layer) moved to `slot.rs` for the 400-line guard.
pub use super::slot::OverlaySlot;

/// The base scene with the slot's surface painted over it. Closed ⇒ the base, unchanged. Open ⇒
/// the base's items in their own order, then the overlay's items (later in the list = on top).
pub fn compose_over(base: &Scene, slot: &OverlaySlot) -> Scene {
    let above = slot.above();
    let Some(o) = slot.active() else {
        if above.is_empty() {
            return base.clone();
        }
        let mut items = base.items.clone();
        items.extend(above.iter().cloned());
        return base.with_items(items);
    };
    let mut items = base.items.clone();
    items.extend(o.painted());
    items.extend(above.iter().cloned()); // F19: `#oauthdisplay` (z 220) paints over the surface
    base.with_items(items)
}

pub use super::overpaint::{glyph_cull_enabled, pinned_rects, repaint_over, set_glyph_cull, shift_step};

/// The scene a SECTIONWISE refresh presents: the rebuilt base with the live clock/lane edits
/// applied ([`compose`]), then the slot folded back over it ([`compose_over`]). `refresh` calls
/// exactly this; composing the base alone there is the bypass that made an open surface vanish on
/// every refresh, so the two steps are one named call a caller cannot half-perform.
#[allow(clippy::too_many_arguments)]
pub fn compose_refreshed(base: &Scene, regs: &[regions::Region], clock: Option<&regions::Clock>, text: &str, secs: &str, ap: &str, msg: &[Arc<Item>], lane: Option<&msglane::Lane>, slot: &OverlaySlot) -> Scene {
    compose_over(&compose(base, regs, clock, text, secs, ap, msg, lane), slot)
}

/// One tap at screen `(x, y)`. True when the overlay consumed it: inside the panel it is swallowed
/// (the surface keeps its own taps) unless it lands on the surface's dismiss control, which closes
/// it; outside it closes and is also swallowed — the dashboard underneath must not see the
/// dismissing tap. A tap on a VIEW TOGGLE of a multi-view surface switches the presented view and
/// is consumed (`dtBuildViewBar`'s `onPick`, `event-popup.js:335-349`); a tap on the ACTIVE button
/// is consumed and changes nothing (`:344`). A closed slot consumes nothing.
pub fn on_tap(slot: &mut OverlaySlot, x: f64, y: f64) -> bool {
    let Some(o) = slot.cur.as_ref() else { return false };
    if !o.hit(x, y) || o.on_close(x, y) {
        slot.close();
        return true;
    }
    if let Some(target) = o.toggle_at(x, y) {
        let switched = slot.cur.as_mut().is_some_and(|o| o.select(target));
        if switched {
            slot.generation += 1;
        }
    }
    true
}

pub use super::overinput::{drag_begin, on_key};

/// Rebuild the presented scene from the base list: region translates, then the clock.
/// (`pub` since F3g-trigger: `compose_refreshed` is the refresh path's entry point and the tests
/// assert a CLOSED slot reproduces this composer's output byte for byte.)
pub fn compose(base: &Scene, regs: &[regions::Region], clock: Option<&regions::Clock>, text: &str, secs: &str, ap: &str, msg: &[Arc<Item>], lane: Option<&msglane::Lane>) -> Scene {
    // F2a: scroll regions are NOT translated here any more — the region content layer
    // (`layers.rs`) is blitted over the region rect per frame instead.
    let mut items = base.items.clone();
    if let Some(c) = clock {
        items[c.idx] = c.item(text);
        if !secs.is_empty() { items.push(c.sec_item(secs)); }
        if !ap.is_empty() { items.push(c.ap_item(ap)); }
    }
    if let Some(l) = lane {
        for (idx, it) in l.idxs.iter().zip(msg) { items[*idx] = it.clone(); }
    }
    snapback::set_opacity(snapback::away(base, regs), &mut items); // F3d-a: TODAY shows only away (idle-scroll.js:72)
    base.with_items(items)
}