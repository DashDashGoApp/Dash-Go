//! F20 — the radar overlay's PRESS handling: its own controls, the backdrop, and nothing else.
//! Split out of `radar_route.rs` (line budget); every branch cites `radar-overlay.js`.
//!
//! Since OT7 (P1) a base press does not fetch tiles itself: it asks the picture workers for the
//! asked frame ([`Run::base_build`]) and the picture lands on a later tick, which is exactly what
//! 1.5.26 does — `radarStep`/`radarJumpLatest`/the scrub handler call `radarRenderFrame(token)` and
//! the tiles arrive when they arrive.
use crate::render::Replay;

use crate::kiosk::overlay::OverlaySlot;
use super::Run;
use super::radar_frames::SLOTS;
use crate::scene_build::radar::RadarHit;

/// A press inside the open radar: one of its controls, the BACKDROP (a stage press closes, the
/// root's own tap at `radar-overlay.js:225`), or nothing. True = consumed.
pub fn tap(slot: &mut OverlaySlot, x: f64, y: f64, now_ms: i64, rp: &mut Replay) -> bool {
    let Some(mut run) = slot.radar.take() else { return false };
    let hit = run.hits.iter().find(|(_, r)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]).map(|(h, r)| (*h, *r));
    let Some((hit, rect)) = hit else {
        // FX85: no control hit ⇒ the radar's BACKDROP — `radar-overlay.js:225`'s root tap
        // (`bindTap(#radarfull, closeRadar)`). The native panel is the whole viewport, so the
        // slot's "outside the panel" rule never fires and the press was swallowed in silence
        // (0 px on the device). A stage press closes, like the root's own.
        if x >= run.stage[0] && x < run.stage[0] + run.stage[2]
            && y >= run.stage[1] && y < run.stage[1] + run.stage[3] {
            slot.close();
            return true;
        }
        slot.radar = Some(run);
        return false;
    };
    run.last_input_ms = now_ms;
    run.now_ms = now_ms;
    match hit {
        RadarHit::Close => {
            slot.close(); // also clears `slot.radar`
            return true;
        }
        // `radarSetPlaying(on)` then, on START, one step at once (`:196`): the base path asks for the
        // next frame's picture and shows it the moment it lands (`due_now`).
        RadarHit::Play => {
            if run.can_animate() {
                run.playing = !run.playing;
                run.last_advance_ms = now_ms;
                if run.playing {
                    run.due_now = true;
                    let n = run.frames.len();
                    let next = (run.frame + 1) % n;
                    run.base_build(next);
                } else {
                    // Paused: the frame on the glass stays. A build in flight would otherwise land
                    // and replace it (`!playing` shows a finished picture at once).
                    run.build = None;
                    run.builder.stop();
                }
            }
        }
        // `radarStep(delta)` (`:227`): stop the clock, ring-step, render.
        RadarHit::Prev | RadarHit::Next => {
            run.playing = false;
            let d = if hit == RadarHit::Prev { -1 } else { 1 };
            let n = run.frames.len() as i64;
            run.base_goto((((run.frame as i64 + d) % n + n) % n) as usize);
        }
        // `radarJumpLatest` (`:228`): the newest frame.
        RadarHit::Now => {
            run.playing = false;
            run.base_goto(run.frames.len().saturating_sub(1));
        }
        // The scrub (`:224`): stop the clock and draw the asked index.
        RadarHit::Scrub => {
            run.playing = false;
            let n = run.frames.len();
            if n > 1 {
                let frac = ((x - rect[0] - 14.0) / (rect[2] - 28.0).max(1.0)).clamp(0.0, 1.0);
                run.base_goto((frac * (n - 1) as f64).round() as usize);
            }
        }
        // Neither control exists on the base tier (`radarSetLiteControls(false)` hides both); the
        // arms are kept so the hit table stays exhaustive.
        RadarHit::Zoom => {}
        RadarHit::Refresh => {
            let f = run.frame;
            run.base_build(f);
        }
    }
    let vp = run.vp;
    super::paint(&mut run, slot, vp, rp);
    slot.radar = Some(run);
    true
}

impl Run {
    /// Show `idx`: the stamp and the scrub move now, the picture when its tiles land
    /// (`radarUpdateFrameChrome` runs before `radarRenderFrame`'s tiles, `:186-196`).
    pub fn base_goto(&mut self, idx: usize) {
        self.frame = idx;
        self.due_now = true;
        self.base_build(idx);
    }

    /// Is the picture on the glass whole? (Bit `i` = slot `i` landed; a slot the budget refused or
    /// the server could not serve stays a hole, exactly as 1.5.26 leaves a failed `<img>`.)
    pub fn picture_whole(&self) -> bool {
        self.pic.as_ref().is_some_and(|p| p.got == (1u16 << SLOTS) - 1)
    }
}
