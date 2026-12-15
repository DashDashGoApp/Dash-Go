//! FX51 — the popup surfaces' per-frame adoption, in ONE seam: the calendar-writeback lane, the
//! shared small-popup lane and (FX58) the calendar-writeback CAPABILITY lane. `frame_step::step`
//! gains exactly one call line for all three, and no lane's answer waits for a press.
pub use crate::kiosk::calcap::poll as calcap;
pub use crate::kiosk::calwrite_lane::poll as calwrite;
pub use crate::kiosk::simplepop_lane::poll as simplepop;

/// Drain the popup lanes. `true` = a surface repainted this frame.
pub fn poll(
    slot: &mut crate::kiosk::overlay::OverlaySlot,
    table: Option<&crate::visual::styles::StyleTable>,
    base: &crate::render::Scene,
    rp: &mut crate::render::Replay,
) -> bool {
    let mut moved = simplepop(slot, table, base, rp);
    moved |= calwrite(slot, table, base, rp);
    // FX58: the event/day popup's writeback capability — the section/row is appended in place
    // when the registry answers (`calendar-writeback.js:113-120`, `:165-170`).
    moved |= calcap(slot, table, base, rp);
    // FX62-2: a PRESS that owed a registry read before it could open the form (`:128-131`). The
    // press painted 1.5.26's pre-answer frame; this opens the surface when the answer lands.
    moved |= crate::kiosk::calwrite_open::poll(slot, table, base, rp);
    // FX65: the app-calendar GROUP popup's opening day read — the press painted `Checking …` and
    // the cell's own rows; this is `render(payload)` (`app-calendar-actions.js:88`).
    moved |= crate::kiosk::simplepop::group_read::poll(slot, table, base, rp);
    moved
}
