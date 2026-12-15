//! The console's LIVE FEED — the last accepted dashboard load, shared with the console's open path.
//! Split out of `control_route.rs` for the 400-line guard; `control_route` re-exports all of it, so
//! every call site keeps saying `control_route::live()`.
//!
//! 1.5.26's `lastCalOK` / `lastWxOK` / `EVENTS` globals are filled by the PAGE's loaders
//! (`calendar-data.js`, `data-sources.js`) and read back into the Overview card
//! (`control-status-health.js:42-44`), so the console must take them from the live loader here,
//! never from the control server's payload.
use crate::data::control_api::Fresh;
use crate::kiosk::app_route::Session;

/// The dashboard client's own freshness state.
#[derive(Clone, Default)]
pub struct Live {
    pub fresh: Fresh,
    pub settings: Option<crate::data::model::Settings>,
    /// F25-2: the theme the DASHBOARD is painting (`DashboardData::theme`). The console shell reads
    /// its colours from this palette, so a theme tap in Control repaints the console on its next
    /// rebuild exactly as 1.5.26's `var(--ctrl-*)` chain does live.
    pub theme: String,
}

/// The last ACCEPTED dashboard load, shared with the console's open path (the app is opened from a
/// tap handler that has no `DashboardData` in scope).
static LIVE: std::sync::Mutex<Option<Live>> = std::sync::Mutex::new(None);

/// `Fresh` off one accepted `DashboardData`: a source that reported an error this round keeps its
/// previous stamp (the JS loader only moves `lastCalOK` when its fetch succeeded).
pub fn fresh_of(data: &crate::data::DashboardData, prev: &Fresh, epoch_ms: i64) -> Fresh {
    let failed = |name: &str| data.errors.iter().any(|e| e.source == name);
    Fresh {
        cal_ok_ms: if failed("calendars") { prev.cal_ok_ms } else { Some(epoch_ms) },
        wx_ok_ms: if failed("weather") { prev.wx_ok_ms } else { Some(epoch_ms) },
        events: if failed("events") { prev.events } else { data.events.events.len() },
        boot_ms: prev.boot_ms.or(Some(epoch_ms)),
    }
}

/// Record one accepted load for the console's open path; returns the merged state.
pub fn record_live(data: &crate::data::DashboardData, epoch_ms: i64) -> Live {
    let mut g = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let prev = g.clone().unwrap_or_default();
    let fresh = fresh_of(data, &prev.fresh, epoch_ms);
    let live = Live { fresh, settings: Some(data.settings.clone()), theme: data.theme.clone() };
    *g = Some(live.clone());
    live
}

/// The last accepted load, if the dashboard has one.
pub fn live() -> Option<Live> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The refresh-path feed: record the accepted load and push it into the open console, if any.
pub fn seed_live(app: &mut Option<Session>, data: &crate::data::DashboardData, epoch_ms: i64) {
    let l = record_live(data, epoch_ms);
    let Some(c) = app.as_mut().and_then(|s| s.control.as_mut()) else { return };
    c.set_live(l.fresh, c.now_ms, l.settings.as_ref());
}
