//! FX62-4 — the managed-schedule popup's ONE navigation: `managedScheduleOpenControl()`
//! (`app/ui/js/managed-schedules-popup.js:36-53`), ported.
//!
//! 1.5.26, verbatim:
//! ```js
//! window.DASH_CONTROL_PENDING_SECTION={page:"calendars",lazy:"schedules"};
//! closeScrim();
//! const open=()=>{ const pending=typeof lazyOpenCtrl==="function"?lazyOpenCtrl():openCtrl();
//!   Promise.resolve(pending).then(()=>{ const route=()=>{
//!       if(typeof ctrlOpenPendingSection==="function"){
//!         if(ctrlOpenPendingSection())return;
//!         if(CTRL_LOCK_STATUS&&CTRL_LOCK_STATUS.enabled&&!CTRL_TOKEN)return; }
//!       setTimeout(route,20); }; route(); }).catch(()=>{}); };
//! setTimeout(open,45);
//! ```
//! * the popup closes (`closeScrim()`) and nothing else happens on the dashboard;
//! * Dashboard Control opens and, once it is INTERACTIVE (its gate answered — a locked console
//!   stops the retry right there), the console switches to the Calendars page and opens the
//!   Household Schedules card (`data-lazy="schedules"`), which `focusCtrlSection`
//!   (`control-navigation.js:110-125`) then scrolls into the page port.
//!
//! The kiosk painted that row and dismissed it (`simplepop::managed_act`'s named gap). This module
//! arms the same intent on the press ([`request`]), mounts the console from the tap seam
//! ([`open`]) and applies the pending section from the console's own frame step ([`apply`]) the
//! moment its gate has answered — the native equivalent of `Promise.then(route)`.
use std::sync::atomic::{AtomicBool, Ordering};

use crate::kiosk::app_route::Session;
use crate::kiosk::apps::control::Tab;
use crate::kiosk::apps;
use crate::kiosk::overlay::OverlaySlot;
use crate::render::Replay;

/// `window.DASH_CONTROL_PENDING_SECTION` (`:37`): armed by the popup's press, consumed once by the
/// console's frame step.
static PENDING: AtomicBool = AtomicBool::new(false);
/// TEST witness: `(tab slug, open card, page scrollTop, the card sits in the port's ±6 px band)` as
/// the applied section left the console — `focusCtrlSection`'s own post-condition.
static APPLIED: std::sync::Mutex<Option<(String, Option<usize>, f64, bool)>> = std::sync::Mutex::new(None);

/// What [`apply`] did, for a gate. `None` = the section has not been applied in this process.
pub fn witness_applied() -> Option<(String, Option<usize>, f64, bool)> {
    APPLIED.lock().ok()?.clone()
}

/// `managedScheduleOpenControl()`'s first two lines: the pending section, then `closeScrim()`
/// (which the press itself does — `simplepop::act` returns `false` right after this call).
pub fn request() {
    PENDING.store(true, Ordering::SeqCst);
}

/// Nothing owed (a test's reset, or the console closed before its gate answered).
pub fn clear() {
    PENDING.store(false, Ordering::SeqCst);
    if let Ok(mut g) = APPLIED.lock() {
        *g = None;
    }
}

/// Is the section still owed? (Test witness.)
pub fn waiting() -> bool {
    PENDING.load(Ordering::SeqCst)
}

/// `setTimeout(open,45)` — mount Dashboard Control exactly as `lazyOpenCtrl()`/`openCtrl()` do.
/// `false` = nothing was armed, or there is no control server to mount.
pub fn open(
    slot: &mut OverlaySlot,
    app: &mut Option<Session>,
    vp: (f64, f64),
    profile: &str,
    theme: &str,
    port: Option<u16>,
    rp: &mut Replay,
) -> bool {
    if !PENDING.load(Ordering::SeqCst) {
        return false;
    }
    apps::dispatch(&apps::AppOpen::new("dashboard-control"), slot, vp, profile, theme, rp);
    let Some(s) = Session::open("dashboard-control", port, vp, profile, theme, rp) else {
        clear();
        return false;
    };
    slot.open(s.overlay());
    *app = Some(s);
    // The gate is still out: [`apply`] runs the pending section as soon as it answers (1.5.26's
    // `Promise.resolve(pending).then(route)`), so the console paints its loading shell FIRST.
    true
}

/// `ctrlOpenPendingSection()` (`:44-49`): switch to the Calendars page, open the Household Schedules
/// card and let `focusCtrlSection` bring it into the page port. `false` = still owed (the gate has
/// not answered, or the console is locked — 1.5.26 stops retrying there too).
///
/// Called once per console frame from `tick_control`; the wait is the gate's own, never a sleep.
pub fn apply(s: &mut Session, rp: &mut Replay) -> bool {
    if !PENDING.load(Ordering::SeqCst) {
        return false;
    }
    let Some(c) = s.control.as_ref() else { return false };
    // 1.5.26's `route()` gives up on a locked console: `if(CTRL_LOCK_STATUS.enabled&&!CTRL_TOKEN)return;`
    if c.gate_pending || c.locked {
        return false;
    }
    PENDING.store(false, Ordering::SeqCst);
    let now = c.now_ms;
    let mut moved = false;
    // `{page:"calendars"}`: the tab switch IS `setCtrlPage("calendars")` (the page's
    // `data-default-open` card is opened by the same switch, exactly as 1.5.26 does).
    if c.tab != Tab::Calendars {
        if let Some(c) = s.control.as_mut() {
            let _ = c.tap("tab:calendars", now);
        }
        s.rebuild_control(rp);
        moved = true;
    }
    let tag = format!("sec:calendars:{}", schedules_idx());
    // The card's frame BEFORE it opens: `focus_opened_card` needs it to tell a growth from a
    // collapse (`focusCtrlSection`'s `scrollIntoView({block:"nearest"})`).
    let Some(prev) = s.control_build.as_ref().and_then(|b| b.cards.iter().find(|(t, _)| *t == tag).map(|(_, r)| *r)) else {
        return moved;
    };
    if let Some(c) = s.control.as_mut() {
        let _ = c.tap(&tag, now);
    }
    s.rebuild_control(rp);
    s.focus_opened_card(&tag, prev, rp);
    // `focusCtrlSection`'s post-condition, recorded for the gate: the card sits inside the page
    // port's ±6 px band (or is taller than the port, which then aligns its top).
    if let (Some(cb), Some(c)) = (s.control_build.as_ref(), s.control.as_ref()) {
        let in_band = cb.cards.iter().find(|(t, _)| *t == tag).map(|(_, r)| {
            let (ptop, pbot) = (cb.page[1] + 6.0, cb.page[1] + cb.page[3] - 6.0);
            (r[1] >= ptop && r[1] + r[3] <= pbot) || r[3] > cb.page[3]
        }).unwrap_or(false);
        if let Ok(mut g) = APPLIED.lock() {
            *g = Some((c.tab.slug().to_string(), c.cal_open, c.scroll, in_band));
        }
    }
    true
}

/// `data-lazy="schedules"` — the Household Schedules card's index in the Calendars page's own
/// section table (`scene_build::control_calendars::SECTIONS`, document order).
fn schedules_idx() -> usize {
    crate::scene_build::control_calendars::SECTIONS.iter().position(|s| s.lazy == "schedules").unwrap_or(5)
}
