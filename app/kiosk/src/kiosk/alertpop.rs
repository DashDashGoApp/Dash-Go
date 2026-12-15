//! R7 — the WEATHER ALERT POPUP trigger seam: `showAlertPopup(a)` (`settings-alerts.js:141-160`)
//! opens the alert text in the ONE `#pop` panel.
//!
//! ## Where it opens from (and what is NOT built)
//! On the device the popup is reached by a tap on the banner (`#alertbar .abtxt`,
//! `settings-alerts.js:120`) or, when the bar is docked, on the corner tab (`#alerttab`,
//! `:104-110`). **Neither the banner nor the tab is painted natively yet** — the dashboard's
//! `#alertbar` is `position:fixed;top:0` over the whole screen (`weather-alerts.css:4-14`) and its
//! text is a `-webkit-line-clamp:2` box, i.e. real chrome work, so it is a NAMED FOLLOW-UP (spec
//! §R7's "alert tab"). This module therefore exposes the honest seam WITHOUT inventing a trigger:
//! [`open`] takes the alert the caller already resolved, exactly as the tap handler does.
//!
//! ## Stacks vs replaces
//! REPLACES. `showAlertPopup` calls `setPopupMode("")` — it does not just skip a mode, it STRIPS
//! every mode class (`popup-overlays.js:42-47`) — then fills the same `#pophead`/`#popbody` and
//! calls `openScrim()`. There is no back stack, so dismissing returns to the dashboard, which is
//! what [`OverlaySlot::open`] does ("opening replaces whatever it held").
//!
//! ## Live data
//! [`open`] takes a typed [`crate::data::alerts::Alert`]; [`crate::data::alerts::active_alerts`]
//! is the port of the JS filter. Fetching `alerts/active?point=` through the control server, the
//! `CONFIG.weatherAlerts` enabled/`minSeverity` gate and the 5-minute refresh stay OPEN (see that
//! module's header) — nothing here polls, and no URL is dialled.
use crate::data::alerts::Alert;
use crate::render::{Replay, Scene};
use crate::scene_build::popup_alert::{build_popup_alert, AlertFacts, AlertPopup};
use crate::time::tz::Zone;
use crate::visual::styles::StyleTable;

use super::overlay::{Overlay, OverlayKind, OverlaySlot};

/// The builder's input from the data model — one field-for-field move, so the popup paints the
/// strings the banner would have shown.
pub fn facts(a: &Alert) -> AlertFacts {
    AlertFacts {
        event: a.event.clone(),
        severity: a.severity.clone(),
        area: a.area.clone(),
        headline: a.headline.clone(),
        desc: a.desc.clone(),
        instruction: a.instruction.clone(),
        ends_ms: a.ends_ms,
    }
}

/// Build the popup for `alert` and open it in `slot`. `now_ms` is the caller's clock — it is what
/// `fmtUntil` compares `ends` against to decide whether the day prefix is painted. False = nothing
/// was opened (no style table); the caller then keeps its own `ACTION ... (emitted)` line, the same
/// posture `wxpop::open` takes.
pub fn open(slot: &mut OverlaySlot, alert: &Alert, now_ms: i64, z: &Zone, table: Option<&StyleTable>, base: &Scene, rp: &mut Replay) -> bool {
    let Some(table) = table else { return false };
    let p: AlertPopup = build_popup_alert(&facts(alert), now_ms, z, table, base, rp);
    slot.open(Overlay::new(OverlayKind::AlertPopup, p.items, p.panel).with_dismiss(p.close));
    true
}
