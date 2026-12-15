//! The radar overlay's small STATE answers: what can animate, what has a picture, and the two
//! strings the stamp/attribution paint. Split out of `radar_route.rs` (line budget) — the rules
//! cite `radar-overlay.js` exactly as they did there.
use crate::data::radar;

use crate::kiosk::overlay::OverlaySlot;
use std::sync::Arc;

use crate::render::radar_compose;
use super::radar_frames::{BUILD_POLL_MS, FADE_MS, FADE_STEPS};
use crate::kiosk::radar_pool;
use super::Run;
use crate::scene_build::radar as paint;

impl Run {
    /// `radarCanAnimate()` (`radar-overlay.js:84`): the provider animates and there is more than one
    /// frame. (The Lite arm's `radarLiteCanAnimate` went with the Lite overlay, OT7-8.)
    pub fn can_animate(&self) -> bool {
        radar::can_animate(false, self.animated, self.frames.len())
    }

    /// Is there a PICTURE on the stage? Lite: a committed composite for the selected frame. Base:
    /// an assembled stage picture (OT7/P1) — before it lands the stage is the flat stage colour,
    /// which is the blank stage FX85 named ("the radar does not open"). The `#radarbusy` pill is
    /// exactly `!has_picture()` (`radarSetBusy(true)` … `await radarRenderFrame()` … `finally
    /// radarSetBusy(false)`, `radar-overlay.js:186,205-210`).
    pub fn has_picture(&self) -> bool {
        self.pic.is_some()
    }

    /// `#radarstamp` — `radarFrameLabel(frame)` (`radar-overlay.js:29-34`), or the Lite stamp with
    /// its `k/N` counter / refresh guard (`radarDrawLiteFrame` `:236-239`).
    pub fn stamp(&self, now_ms: i64) -> String {
        crate::kiosk::radar_snapshot::stamp(&self.frames, self.frame, now_ms, self.clock24)
    }

    /// `radarSetAttribution(meta)` (`radar-overlay.js:141`).
    pub fn attribution(&self) -> String {
        crate::kiosk::radar_snapshot::attribution(&self.label)
    }
}

/// How soon the loop must wake: the frame interval while playing, and the budget's own deadline
/// while a refused tile is waiting for the control server's window (`throttled_until`).
pub fn wake_step_ms(slot: &OverlaySlot) -> Option<u64> {
    let run = slot.radar.as_ref()?;
    // A build's drain poll, the fade's next step, the cadence, the deferred preload (P4) and the
    // budget's own deadline (P5) all live in `radar_frames::base_wake`: the earliest wins.
    run.base_wake(run.now_ms)
}

/// The animating viewport (`#radarstage`) — the ONLY damage a frame advance may touch.
pub fn stage_rect(slot: &OverlaySlot) -> Option<[f64; 4]> {
    let run = slot.radar.as_ref()?;
    // Lite: the stamp (frame label + `k/N` counter) animates with the picture, so its box rides
    // the same damage — the frame loop damages exactly one rect per tick.
    let r = run.stage;
    (r[2] > 0.0 && r[3] > 0.0).then_some(r)
}

impl Run {
    /// How soon the loop must wake: a build's drain poll, the fade's next step, the cadence, and the
    /// two deadlines the state carries (the deferred preload and the budget's window).
    pub fn base_wake(&self, now_ms: i64) -> Option<u64> {
        let mut step: Option<u64> = None;
        let mut take = |v: u64| step = Some(step.map_or(v, |s: u64| s.min(v)));
        if self.build.is_some() && !self.build_ready() {
            take(BUILD_POLL_MS);
        }
        if let Some(f) = self.fade.as_ref() {
            let next = (f.last_step + 1) * FADE_MS / FADE_STEPS;
            take((f.start_ms + next - now_ms).max(1) as u64);
        }
        if self.playing && self.can_animate() {
            take((self.last_advance_ms + self.interval_ms - now_ms).max(1) as u64);
        }
        for at in [self.prefetch_at, self.throttled_until] {
            if at > 0 {
                take((at - now_ms).max(1) as u64);
            }
        }
        step
    }
}

impl Run {
    /// OT7 (P4): `radarPrefetchFrames` (`radar-overlay.js:170-177`) — warm the tile CACHE for the two
    /// nearest older frames. Nothing is composed and nothing is painted, so the shown frame does not
    /// move; the bytes are simply there when one of those frames is asked for.
    pub fn base_prefetch(&mut self) {
        let Some(port) = radar::port() else { return };
        // Only the slots the stage can show: a slot that hangs off it would be warmed for nothing.
        let (rects, tile_px) = paint::tile_rects(self.lat, self.lon, self.zoom, self.stage);
        let step = radar_compose::tile_step(tile_px);
        let live: Vec<usize> = rects
            .iter()
            .filter(|(_, r)| radar_compose::visible_tile(*r, self.stage, step).is_some())
            .map(|(i, _)| *i)
            .collect();
        let (n, f) = (self.frames.len(), self.frame);
        for k in 1..=2.min(n.saturating_sub(1)) {
            let Some(frame) = self.frames.get((f + n - k) % n).cloned() else { continue };
            for i in &live {
                let (z, x, y) = paint::slot_coords(self.lat, self.lon, self.zoom, *i);
                let path = radar::tile_path(&self.provider, &frame, z, x, y);
                radar_pool::warm_one(port, &self.provider, &path, &mut self.throttled_until);
            }
        }
    }

    /// OT7 (P5): the window a refused tile named has freed — rebuild the frame on the glass if its
    /// picture had holes, so a deferral is a wait and never a permanent gap.
    pub fn base_retry(&mut self) {
        if self.build.is_none() && !self.picture_whole() {
            let idx = self.pic.as_ref().map(|p| p.idx).unwrap_or(self.frame);
            self.base_build(idx);
        }
    }
}

impl Run {
    /// OT7-7: turn the parked outgoing picture back into a reusable buffer, once nothing else holds
    /// it (`Arc::try_unwrap`). Called after every paint, which is where the surface that cloned the
    /// `Arc` is replaced; a still-shared picture simply stays parked and is freed the normal way.
    pub fn recycle(&mut self) {
        if self.spare.is_some() {
            self.retiring = None;
            return;
        }
        let Some(arc) = self.retiring.take() else { return };
        match Arc::try_unwrap(arc) {
            Ok(px) => self.spare = Some(px),
            Err(arc) => self.retiring = Some(arc),
        }
    }
}
