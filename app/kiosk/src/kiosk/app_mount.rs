//! FX60 — one place that mounts an app the way `launchDashboardApp(id)` does.
//!
//! Two DASHBOARD rows open a surface this way rather than through the launcher: the moon's triple
//! tap (`bindTripleTap(moonButton, openCtrl, 650)`, `boot.js:79`) and the family-board footer
//! (`bindTap(root, openFamilyBoard)`, `family-board-footer.js:50`). Both close whatever was open,
//! paint the app's shell, and — for an app with a native body — put its live session on top.
//!
//! Split out of `surfaces.rs` for the 400-line guard; the behaviour is the F22a arm verbatim.
use crate::data::DashboardData;
use crate::kiosk::app_route::Session;
use crate::kiosk::apps;
use crate::kiosk::overlay::OverlaySlot;
use crate::render::Replay;

pub fn mount(id: &str, slot: &mut OverlaySlot, data: &DashboardData, vp: (f64, f64), rp: &mut Replay, app: &mut Option<Session>, port: Option<u16>) {
    apps::dispatch(&apps::AppOpen::new(id), slot, vp, &data.settings.profile, &data.theme, rp);
    if let Some(s) = Session::open(id, port, vp, &data.settings.profile, &data.theme, rp) {
        slot.open(s.overlay());
        *app = Some(s);
    }
}
