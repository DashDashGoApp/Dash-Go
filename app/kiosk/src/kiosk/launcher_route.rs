//! F23-3 — the APP LAUNCHER's surface builder, moved VERBATIM out of `kiosk::surfaces` for the
//! crate's 400-line guard (the fit dock sheet's dispatch rows needed the room). `surfaces` re-exports
//! [`open`], so every caller keeps its path and its behaviour.
//!
//! `build_launcher_overlay_themed` paints the surface (F25-4: under the dashboard's own theme, since
//! `app-launcher.css` is all `var(--)`), and the slot rects are read back off the built items — the
//! `section.app-launcher-panel` box for the tap-outside test and the
//! `button.app-launcher-close#applauncherclose` box for the dismiss control — so the hit geometry can
//! never drift from the picture.
use std::sync::Arc;

use serde_json::Value;

use crate::data::DashboardData;
use crate::render::{Item, Replay};
use crate::scene_build::build_launcher_overlay_themed;

use super::overlay::{Overlay, OverlayKind, OverlaySlot};

/// The owner suffixes `build_launcher_overlay` paints for the panel and its close button.
const PANEL_KEY: &str = "section.app-launcher-panel[0]";
const CLOSE_KEY: &str = "button.app-launcher-close#applauncherclose[0]";

/// The painted box of the first item whose owner ends with `suffix`, as a screen-space
/// `[x, y, w, h]` (the item's own `bbox` is `[x0, y0, x1, y1]`).
pub fn box_rect(items: &[Arc<Item>], suffix: &str) -> Option<[f64; 4]> {
    let want = format!(">{suffix}");
    items.iter().find_map(|it| {
        let o = it.owner.as_deref()?;
        if !o.ends_with(&want) {
            return None;
        }
        let [x0, y0, x1, y1] = it.bbox;
        let r = [x0 as f64, y0 as f64, (x1 - x0) as f64, (y1 - y0) as f64];
        (r[2] > 0.0 && r[3] > 0.0).then_some(r)
    })
}

/// Build the launcher for `vp` and open it in `slot`. False = nothing was opened (the build painted
/// no panel box); the caller then keeps its `ACTION ... (emitted)` line, so an unopenable launcher
/// leaves the frame exactly as it was.
pub fn open(slot: &mut OverlaySlot, data: &DashboardData, vp: (f64, f64), rp: &mut Replay) -> bool {
    let build = build_launcher_overlay_themed(&Value::Null, vp, &data.settings.profile, &data.theme, rp);
    let Some(panel) = box_rect(&build.items, PANEL_KEY) else { return false };
    let dismiss = box_rect(&build.items, CLOSE_KEY);
    slot.open(Overlay::new(OverlayKind::Launcher, build.items, panel).with_dismiss(dismiss));
    true
}
