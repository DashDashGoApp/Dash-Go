//! F3d-b — the IDLE AUTO-RETURN wired into the live frame loop (1.5.26
//! `app/ui/js/settings-idle-scroll.js`, whose decision-exact port is `layout::scroll_idle`).
//!
//! What 1.5.26 does, and the line each rule mirrors:
//! * delay: `dashboardScrollReturnDelay()` = `max(1, snapBackSeconds>0 ? snapBackSeconds : 35) *
//!   1000` (:28-31) — F3e1 resolved once per settings payload into `data::idletype::IdleType`
//!   (the JS `Number()` coercion lives there). FX75 (Q20, deliberate delta): an explicit
//!   `snapBackSeconds: 0` resolves to 0 ms = snap-back OFF (no idle timer); unset / null / junk
//!   still resolve to 35 s.
//! * arm: `state.idleTimer = setTimeout(()=>startReturn(false), delay)` (:133-134), re-armed by
//!   every `scroll` event (:169-176 → `reconcile` :149-157 → `arm` :130-139) — here one `pump`
//!   call per frame, and a scrollTop change between frames is what feeds `on_scroll`.
//! * cancel on input: `dashboardScrollReturnCancel(state,"idleTimer")` on the input path (:65,
//!   inside `cancelForInput` :140-148, wired to pointerdown/touchstart/wheel at :179-181) — here
//!   `on_event`.
//! * the return itself: `startReturn(false)`, the IDLE branch, whose near-the-home form is the
//!   smooth `scrollTo({top:home,behavior:"smooth"})` (:120) and whose far form is the direct
//!   `scrollTop = home` (:85). `:202 returnNow()` (the TODAY button, F3d-a) is the MANUAL branch
//!   and stays exactly where it is, in `actions::apply` — nothing here duplicates it.
//! * one area at a time: `startReturn` returns from the area that is away and leaves an area
//!   already at home alone — `atHome()` short-circuits the return (:106) and `arm` never arms a
//!   home area (:132 `!refreshAway()`), with `atHome` = 8 px on the calendar (:52, :227) and 4 px
//!   on the lists (:49, :247). Both tolerances and the calendar's home target
//!   (`actions::calendar_home_top`) are the ones F3d-a already uses for the button, so the two
//!   features cannot disagree.
//! * away toggles the button (:72 via :230). The native button flip is F3d-a's
//!   `snapback::set_away`, driven by the same target and the same `snapback::AWAY_TOL`; a return
//!   that lands therefore hides the button by itself, so this module never touches it.
//!
//! D32 skip, unchanged from `layout::scroll_idle`: the 400 ms prewarm. 1.5.26 really does arm it
//! (`state.prewarmTimer = setTimeout(prewarm, delay - lead)`, `lead = min(400, max(1, delay-1))`,
//! :135-138, and the same lead inside the far-return re-arm at :108-112), but the callback is
//! `calendarWeekCullPrewarmAt` (calendar-cull-overscan.js:123-130) — pre-rendering the DOM week
//! rows that the row recycler is about to need. Natively a region is ONE full raster
//! (`kiosk::layers`), nothing is culled, so the timer could only burn a wake-up: it stays
//! unscheduled and `IdleOpts.prewarm = false` records that the callback has no native analogue.
//!
//! One hardening over 1.5.26 (the chunk's gesture rule): a live drag must not be interrupted by
//! a return. The JS only gets this indirectly — a live gesture defers scroll repositioning
//! (calendar-grid-rows.js:160-161 `if(!gestureActive)`, settings-scroll-lifecycle.js:59-60) — so
//! the native lane maps "a finger is down" onto the controller's existing `suspended` state
//! (`setSuspended` :158-168): the press clears the timers, the release reconciles and re-arms.
use serde_json::Value;

use crate::data::idletype::IdleType;
use crate::input::xevents::InputEvent;
use crate::layout::scroll_idle::{HomeMode, IdleCtl, IdleOpts, IsFar};
use crate::render::Scene;

use super::{actions, regions, snapback};

/// The lists' `atHome` tolerance: `Math.max(0,Number(opts.tolerance)||4)` (:49) with `tolerance:4`
/// for `#agendalist` / `#wx14` (:244-248).
const LIST_TOL: f64 = 4.0;

/// The home target of lane `name` — the SAME `actions::calendar_home_top` the F3d-a button
/// returns to (`actions::apply`'s `SnapBackHome` row), and 0 for a list (`homeTop:()=>0`, :247).
fn home_top(name: &str, sc: &Scene) -> f64 {
    if name == "calendar" { actions::calendar_home_top(sc) } else { 0.0 }
}

/// Build one lane for region `g` — the boot path and the `reconcile` adoption share this, so a
/// region that appears at a refresh gets EXACTLY the controller a boot region would have.
fn lane_for(g: &regions::Region, sc: &Scene) -> Lane {
    let cal = g.name == "calendar";
    let opts = IdleOpts {
        tolerance: if cal { snapback::AWAY_TOL } else { LIST_TOL },
        home: if cal { HomeMode::Fixed(home_top(g.name, sc)) } else { HomeMode::Zero },
        // the calendar's `homeReady` gate (:50, :228) is a DOM-readiness fact; the
        // native home target is always known.
        home_ready_from_global: false,
        // `isFar: distance > cullVh*1.5` (:231-234); the native analogue of
        // `calendarWeekCullViewportHeight()` is the region's own viewport. Lists pass
        // no `isFar` (:247) and so always take the smooth branch.
        is_far: if cal { IsFar::Cal } else { IsFar::None },
        prewarm: false,
        after_direct: false,
    };
    let mut ctl = IdleCtl::new(opts, Default::default(), g.scroller.viewport_h(), 0.0);
    ctl.scroll_top = g.scroller.top();
    Lane { name: g.name, ctl, last_top: g.scroller.top(), dragging: false }
}

/// One scroll region's controller: the 1:1 `dashboardScrollReturnCreate` state (`away`,
/// `returning`, `idleTimer`, `verifyTimer`, `lastInputAt` …) plus the two reads the loop needs.
struct Lane {
    name: &'static str,
    ctl: IdleCtl,
    /// the last scrollTop the controller saw (the JS `root.scrollTop` read); a change is a scroll
    /// event, and a scroll event is what re-arms the deadline after the last movement.
    last_top: f64,
    /// a live drag on this region (the JS `gestureActive`), mapped onto `suspended`
    dragging: bool,
}

/// The loop's idle-return lanes, one per scroll region (`regions::CANDS`).
pub struct IdleReturn {
    lanes: Vec<Lane>,
    /// the controller's decision sink, kept here so a pump allocates nothing
    out: Vec<Value>,
}

impl IdleReturn {
    /// One lane per scroll region, seeded at the scene's current offsets. Nothing is armed at
    /// boot: the grid opens at the current week (F3d-a's `restore_home`), so `refreshAway()` is
    /// false and `arm` refuses to schedule (:132).
    pub fn new(sc: &Scene, regs: &[regions::Region]) -> IdleReturn {
        IdleReturn { lanes: regs.iter().map(|g| lane_for(g, sc)).collect(), out: Vec::new() }
    }

    /// F3d-c: a region that FIRST appears at a DATA refresh — the strip has no `.wxday` rows
    /// before data, so there is no `#wx14` to detect at boot — would otherwise never get a lane.
    /// Adopt any such region as a lane of the same shape a boot lane has; nothing is armed by
    /// the adoption itself (`arm` only ever runs behind a scroll event or an explicit reconcile).
    pub fn reconcile(&mut self, sc: &Scene, regs: &[regions::Region]) {
        for g in regs.iter() {
            if !self.lanes.iter().any(|l| l.name == g.name) { self.lanes.push(lane_for(g, sc)); }
        }
    }

    /// `dashboardScrollReturnDelay()` (:28-31) for a settings payload: `snapBackSeconds` seconds,
    /// the 35 s default when unset/junk/negative (< 1 s clamps per :29-30), and 0 for an explicit
    /// `0` (FX75/Q20: snap-back off). F3e1 moved the coercion into `data::idletype::IdleType`;
    /// this stays a raw-payload mirror because the F3d-b gate feeds fixtures-shaped JSON at the
    /// decision — the LIVE entry point is `pump`.
    pub fn delay_ms(raw: &Value) -> f64 {
        IdleType::from_raw(raw).return_delay_ms
    }

    /// The nearest armed timer (absolute host ms) — the loop's wake-up for a return, or None
    /// while nothing is armed (an idle-at-home kiosk keeps its 1 s clock wake only).
    pub fn next_due(&self) -> Option<u64> {
        let mut best = f64::INFINITY;
        for l in self.lanes.iter() {
            for j in l.ctl.jobs.iter() {
                best = best.min(j.0);
            }
        }
        (best < f64::INFINITY).then(|| best.ceil() as u64)
    }

    /// The 1.5.26 input path (:179-181 → `cancelForInput` :140-148). `pointerdown`/`touchstart`
    /// cancel the lane under the finger (the JS listeners are per-root, so a press elsewhere does
    /// not disarm this area); `wheel`/`Key` cancel every lane and — unlike the JS, which waits
    /// for the `scroll` event a wheel causes (:185) — re-arm at once, because a native key or
    /// wheel that moves nothing would otherwise leave an away list disarmed forever.
    pub fn on_event(&mut self, ev: &InputEvent, regs: &[regions::Region], now: u64) {
        let aimed = |g: &regions::Region, ev: &InputEvent| match ev {
            InputEvent::PointerDown { x, y, .. } | InputEvent::TouchBegin { x, y, .. } => regions::contains(g.rect, *x, *y),
            InputEvent::Wheel { .. } | InputEvent::Key { .. } => true,
            _ => false,
        };
        let mut out = std::mem::take(&mut self.out);
        for lane in self.lanes.iter_mut() {
            let Some(g) = regs.iter().find(|g| g.name == lane.name) else { continue };
            if !aimed(g, ev) { continue; }
            out.clear();
            lane.ctl.now = lane.ctl.now.max(now as f64);
            lane.ctl.on_input(&mut out);
            lane.ctl.reconcile(&mut out);
        }
        out.clear();
        self.out = out;
    }

    /// `document.visibilitychange` (`settings-idle-scroll.js:186-196`) — the pair the display
    /// sleep drives (audit §3): `visible == false` clears every lane's timers (the JS `hidden`
    /// branch, :188-193), `visible == true` reconciles each lane (:194), which re-arms an away
    /// lane at the NEW `now`. That re-arm is the rebase: a deadline that was armed before a long
    /// screen-off must not be overdue on the first post-resume pump, and the JS has exactly the
    /// same property because `arm` computes `now + delay` when it runs.
    ///
    /// Unlike `on_event`, this is not aimed at a region: the browsers' listener is on the
    /// document, so every lane sees it. The lane's `scroll_top` is synced first — the JS
    /// `reconcile` reads `root.scrollTop`, which may have moved while the screen was off.
    pub fn set_visible(&mut self, visible: bool, now: u64, regs: &[regions::Region]) {
        let mut out = std::mem::take(&mut self.out);
        for lane in self.lanes.iter_mut() {
            let Some(g) = regs.iter().find(|g| g.name == lane.name) else { continue };
            lane.ctl.now = lane.ctl.now.max(now as f64);
            lane.ctl.set_scroll_top(g.scroller.top());
            lane.last_top = g.scroller.top();
            out.clear();
            lane.ctl.on_visibility(!visible, &mut out);
        }
        out.clear();
        self.out = out;
    }

    /// One pump per frame: honour a live gesture, feed scrollTop changes (the JS `scroll` event),
    /// fire due timers, and carry a fired return into that region's scroller. F3e1: `idle` is the
    /// delay resolved ONCE for the current settings payload (`data::idletype`), not the raw JSON —
    /// feeding `cfg_seconds` from `return_delay_ms / 1000` is lossless over the delay's image
    /// (asserted in `tests/idle_type.rs`), so `IdleCtl::arm` recomputes the same f64 deadline.
    pub fn pump(&mut self, now: u64, sc: &Scene, regs: &mut [regions::Region], idle: &IdleType) {
        let secs = idle.return_delay_ms / 1000.0;
        let mut out = std::mem::take(&mut self.out);
        for lane in self.lanes.iter_mut() {
            let Some(g) = regs.iter_mut().find(|g| g.name == lane.name) else { continue };
            let home = home_top(lane.name, sc);
            lane.ctl.cfg_seconds = secs;
            lane.ctl.opts.home = HomeMode::Fixed(home);
            lane.ctl.cull_vh = g.scroller.viewport_h();
            lane.ctl.now = lane.ctl.now.max(now as f64);
            out.clear();
            // (the LIVE region scrollers are stepped once per frame by frame.rs:252)
            let dragging = g.scroller.dragging();
            if dragging != lane.dragging {
                lane.dragging = dragging;
                lane.ctl.set_suspended(dragging, &mut out);
            }
            let top = g.scroller.top();
            if (top - lane.last_top).abs() > 0.001 {
                lane.last_top = top;
                lane.ctl.on_scroll(top, &mut out);
            }
            out.clear();
            lane.ctl.fire_due(now as f64, &mut out);
            for d in out.iter() {
                match d.get("t").and_then(Value::as_str).unwrap_or("") {
                    // :120 `scrollTo({top, behavior:"smooth"})` vs :85 `root.scrollTop = top`
                    "scrollTo" | "st" => {
                        let to = d.get("top").or_else(|| d.get("v")).and_then(Value::as_f64).unwrap_or(home);
                        // `step` first, so the scroller's virtual clock is at `now`: it is only
                        // ever stepped while moving, so after an idle gap its `last_step_ms` is
                        // stale by the whole gap and the FIRST `step` would run the tween out in
                        // one mega-jump instead of WebKit's ~200 ms of frames.
                        g.scroller.step(now);
                        g.scroller.scroll_to(to, d["t"] == "scrollTo");
                    }
                    _ => {}
                }
            }
        }
        out.clear();
        self.out = out;
    }
}
