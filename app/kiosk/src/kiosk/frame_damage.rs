//! FX22 — the damage a changed SURFACE needs, taken from the presented display lists.
//!
//! The loop turns every overlay stamp change into a whole-frame damage
//! (`frame.rs`: `if ov.stamp() != ov_before { damage.push(full[0]) }`). That is correct but it is
//! what makes the two reports slow, because a stamp changes on EVERY accepted scroll step of a
//! surface body and on every console rebuild:
//!
//! * the weather popup's `Show hourly` drag (`kiosk::popscroll`: `OverlaySlot::scroll_by` bumps the
//!   generation) repaints all 1920x1080 px for a 1017x577 px port;
//! * a Dashboard Control page switch / drag step (`kiosk::control_route`: `rebuild_control` then
//!   `OverlaySlot::open`) repaints the frame for one page port.
//!
//! The replacement is the renderer's own damage oracle: [`diff_damage`] over the PREVIOUS composed
//! scene and the one about to be presented. Its contract (`render/damage.rs`) is exactly what this
//! lever needs — "full(old) → repaint(new, diff_damage(old, new)) is byte-identical to full(new)" —
//! and the comparison runs on the items' precomputed content hashes, so it costs one pass over the
//! item list and nothing is serialized.
//!
//! Why the diff (rather than "the scroll port is the damage"): the same call sites also carry card
//! expands, view switches, keyboard raises, page switches and surface opens/closes, each with a
//! different changed rect. The diff prices all of them at once and can never damage less than the
//! change: an item that moved is a NEW content hash (`popscroll::shift` re-keys, the console's
//! builder re-lays the page out at the new `scrollTop`), so it lands in the multiset difference.
//!
//! The tracker holds the last PRESENTED scene. `diff` is called after the recompose and `resync`
//! at the end of every iteration, so the comparison is always "what is on the glass" vs "what is
//! about to be".
use crate::render::{diff_damage, Scene};

/// The last presented display list, for the next frame's damage.
#[derive(Default)]
pub struct Tracker {
    prev: Option<Scene>,
}

impl Tracker {
    /// The damage that turns the presented frame into `cur`. The first call (nothing presented
    /// yet) asks for the whole frame: there is no previous picture to trust.
    pub fn diff(&mut self, cur: &Scene) -> Vec<[i32; 4]> {
        let Some(prev) = self.prev.take() else {
            self.prev = Some(cur.clone());
            let (w, h) = (crate::render::scene::W as i32, crate::render::scene::H as i32);
            return vec![[0, 0, w, h]];
        };
        let d = diff_damage(&prev, cur);
        self.prev = Some(cur.clone());
        d
    }

    /// The frame now shows `cur` (a full paint, or the end of an iteration): re-base the tracker.
    ///
    /// FX45: called at the end of EVERY loop iteration — most of which present nothing new, and the
    /// recompose frames already stored `cur` in [`Self::diff`]. Re-cloning the scene (one atomic per
    /// item, ~1100 on the dashboard, plus two allocations) is skipped when the stored scene already
    /// has the same paint list (item content hashes, fades, page background).
    pub fn resync(&mut self, cur: &Scene) {
        if self.prev.as_ref().is_some_and(|p| same(p, cur)) { return }
        self.prev = Some(cur.clone());
    }
}

fn same(a: &Scene, b: &Scene) -> bool {
    a.bg_raw == b.bg_raw
        && a.items.len() == b.items.len() && a.items.iter().zip(&b.items).all(|(x, y)| x.hash == y.hash)
        && a.fades.len() == b.fades.len() && a.fades.iter().zip(&b.fades).all(|(x, y)| x.hash == y.hash)
}
