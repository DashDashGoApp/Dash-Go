//! FX11 — the clock-tick compose fast path.
//!
//! A plain per-second tick recomposed the WHOLE presented scene: two `O(items)` Arc-vector
//! clones (`compose` + the closed-slot `compose_over`) and two `O(items)` string scans
//! (`away`'s home read, `set_opacity`'s `is_snapback` match) — 3.4 ms/tick on the dev device, the
//! single largest constant in idle CPU. Nothing about that work changes between ticks: only the
//! clock glyph items move.
//!
//! The fast path keeps the live presented scene and edits exactly what a tick changes:
//! the clock item in place, the seconds/AM-PM tail, and the message-lane splice. It is valid
//! ONLY while every other input to the last full compose is unchanged — the base scene's item
//! buffer (pointer + length + rebuild generation), a closed overlay slot with no above-layer,
//! and no away flip. Any doubt falls back to the full compose, which re-seeds the cache. The
//! produced item vector is identical to what `compose_over(&compose(..), &ov)` would return
//! (`compose` order: clock replace, `secs` then `ap` push, lane splice, opacity pass) because
//! the opacity pass is idempotent over already-set items and never rewrites the clock items
//! (`is_snapback` matches only the `button.show#snapback` owner marker).

use std::sync::Arc;

use crate::render::{Item, Scene};

use super::overlay::OverlaySlot;
use super::regions::Clock;

/// Cache of the last full compose's identity. `Default` = nothing composed yet (slow path).
#[derive(Default)]
pub struct TickCache {
    /// pointer to `base.items`' buffer when `cur` was last composed from it
    base_ptr: usize,
    /// `base.items.len()` at that moment
    base_len: usize,
    /// the full compose ran with the slot closed and its above-layer empty
    closed: bool,
}

impl TickCache {
    /// The last `cur` was produced by `compose_over(&compose(base, ..), &ov)` — remember it.
    pub fn note_compose(&mut self, _cur: &Scene, base: &Scene, ov: &OverlaySlot) {
        self.base_ptr = base.items.as_ptr() as usize;
        self.base_len = base.items.len();
        self.closed = ov.active().is_none() && ov.above().is_empty();
    }

    pub fn invalidate(&mut self) {
        self.closed = false;
    }
}

/// Apply one clock tick to the live presented scene IN PLACE. True when the edit reproduced
/// exactly what the full compose would have produced; false on any doubt (caller falls back).
#[allow(clippy::too_many_arguments)]
pub fn clock_tick(
    tc: &mut TickCache,
    cur: &mut Scene,
    base: &Scene,
    clock: Option<&Clock>,
    text: &str,
    secs: &str,
    ap: &str,
    msg: &[Arc<Item>],
    lane: Option<&super::msglane::Lane>,
    ov: &OverlaySlot,
) -> bool {
    if !tc.closed || cur.items.len() < tc.base_len {
        return false; // last compose folded a surface over the base (or the vector shrank): slow path
    }
    if cur.items.as_ptr() as usize == tc.base_ptr {
        return false; // degenerate: cur.items IS the base buffer (compose never aliases; paranoia)
    }
    if base.items.as_ptr() as usize != tc.base_ptr || base.items.len() != tc.base_len {
        return false; // the base scene was rebuilt: slow path
    }
    if ov.active().is_some() || !ov.above().is_empty() {
        return false; // a surface is up (or above-layer items exist): slow path
    }
    let Some(c) = clock else { return false };
    if c.idx >= tc.base_len {
        return false;
    }
    // The clock item must not be an away-managed (snapback) item — the skipped opacity pass is
    // only sound when the replaced/pushed items are ones `set_opacity` never rewrites.
    if super::snapback::is_snapback(&cur.items[c.idx]) {
        return false;
    }
    cur.items.truncate(tc.base_len);
    cur.items[c.idx] = c.item(text);
    if !secs.is_empty() { cur.items.push(c.sec_item(secs)); }
    if !ap.is_empty() { cur.items.push(c.ap_item(ap)); }
    if let Some(l) = lane {
        for (idx, it) in l.idxs.iter().zip(msg) {
            if let Some(slot) = cur.items.get_mut(*idx) { *slot = it.clone(); }
        }
    }
    true
}
