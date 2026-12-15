//! FX57-8 — the managed-schedule override's ANSWER, folded (`managed-schedules-popup.js:100-108`).
//!
//! A successful override normally closes the popup (`closeScrim()`), and that is all the pre-FX57
//! code did. 1.5.26 has a second arm: when the server's own `adjustment.collision` is set, the panel
//! STAYS UP, the trailing row is replaced by `Done` / `Edit recurring schedule`
//! (`actions.replaceChildren(…)`, `:105-107`) and the message line reads
//! `Saved. Another occurrence of this schedule is also on <date>.` (`:103`) — the occurrence was
//! saved, but another instance of the same rule already sits on that date, so the household must
//! decide whether to keep both or change the rule.
//!
//! Split out of `simplepop.rs` for the 400-line guard; a child module can reach the parent's popup
//! context (`super::CTX`) and its `Kind`, so the fold stays the one switch it always was.
use serde_json::Value;

use super::{close, Kind, CTX};
use crate::scene_build::simplepop::build;
use crate::scene_build::simplepop_dates::Day;
use crate::scene_build::simplepop_managed as man;
use crate::visual::styles::StyleTable;

/// Fold `Done::Managed(Ok(v))` into the OPEN managed popup. `true` = the picture moved.
pub(super) fn fold(
    slot: &mut crate::kiosk::overlay::OverlaySlot,
    reply: Result<Value, String>,
    info: &man::Info,
    title: &str,
    when: &str,
    locked: bool,
    table: Option<&StyleTable>,
    base: &crate::render::Scene,
    rp: &mut crate::render::Replay,
) -> bool {
    let Ok(v) = reply else { return false };
    let adj = v.get("adjustment").filter(|a| a.is_object());
    let collision = adj.and_then(|a| a.get("collision")).and_then(Value::as_bool).unwrap_or(false);
    if !collision {
        close(slot);
        return true;
    }
    let Some(table) = table else { return false };
    // `adjustment.actualDate || actualDate` (`:103`): the server names the day it collided on.
    let day = adj
        .and_then(|a| a.get("actualDate"))
        .and_then(Value::as_str)
        .and_then(Day::parse_iso)
        .or(info.actual)
        .unwrap_or(info.nominal);
    let text = man::collision_message(day);
    let spec = man::spec_with(title, when, info, &text, true);
    let p = build(&spec, table, base, rp);
    let hits = p.hits.clone();
    slot.open(crate::kiosk::overlay::Overlay::new(crate::kiosk::overlay::OverlayKind::Simple, p.items, p.panel).with_dismiss(p.close));
    if let Ok(mut c) = CTX.lock()
        && let Some(c) = c.as_mut() {
            c.hits = hits;
            if let Kind::Managed { message, .. } = &mut c.kind {
                *message = text;
            }
        }
    let _ = locked;
    true
}
