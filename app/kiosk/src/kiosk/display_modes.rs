//! F3g-display — the two DISPLAY MODES as a POST-COMPOSE step: night dim and burn-in pixel shift.
//!
//! Neither belongs to a section builder: 1.5.26 attaches both to the composited page, never to a
//! layout box, so nothing here can move a layout rect or a section fingerprint.
//!
//! * NIGHT DIM is one permanent, pointer-transparent black overlay ABOVE the dashboard
//!   (`#nightdim`, `base.css:136-137`: `position:fixed;inset:0;z-index:90;background:#000;
//!   opacity:var(--nightdim-opacity)`), switched on with `classList.toggle("show")` only when the
//!   resolved opacity is > 0 (`display-health.js:137-140`). It is deliberately NOT a body
//!   `filter:brightness()` — the JS comment records that a whole-page filter forces an expensive
//!   composite/repaint path on Lite WebKit. So the port is a source-over black fill at the
//!   resolved alpha over exactly the rects being presented, after every blit/fade — `level` is a
//!   brightness floor, the overlay's opacity is `1-level` (capped at 0.92).
//! * PIXEL SHIFT is `document.body.style.transform="translate(x px,y px)"`
//!   (`display-health.js:159-164`): the WHOLE page moves by an integer offset, one step per minute,
//!   and text stays crisp because the offsets are integral (`parent.translate` — no sub-pixel
//!   animation; `transform` is not in body's CSS transition list). The background moves with it:
//!   `body{background:var(--bg)}` (`base.css:106`) propagates to the canvas, and a canvas
//!   background does not translate, so the strip the page vacates shows the page background colour
//!   — the fill rule below.
//!
//! The composition is unchanged: [`Modes::present`] translates a copy of the finished frame at
//! present time (the JS body transform is a compositor operation on the finished page, and doing it
//! here keeps every damage repaint, layer blit and fade painting the canonical, untranslated frame).
//! With both modes idle (the shipped switches default ON, `settings-runtime.js:9`; at a daytime hour
//! before the first minute tick neither acts — or with an explicit `false` on both), `present` hands
//! the untouched pixmap and the same rects to the host, so the frame is byte-identical to a build
//! without this module. The hour/step come from the frame's own clock, never `SystemTime::now`, so a
//! pinned host clock replays the identical dim and offset.
//!
//! Overlays: `#nightdim` sits at z-index 90, BELOW interactive surfaces (Control, popups) so their
//! text never loses contrast. This build opens no surface (`OverlaySlot` starts empty), so the
//! dim/re-shift pass covers the whole presented frame; a chunk that opens one must present it after
//! [`Modes::present`], exactly like the CSS order.
use tiny_skia::{Color, Paint, Pixmap, Rect, Transform};

use crate::data::displaytype::DisplayType;
use crate::data::model::Settings;
use crate::time::tz::LocalTime;

use super::display_shift;
use super::host::Host;

/// One resolved build's display modes plus the state the minute tick derives from them.
pub struct Modes {
    /// The resolved settings (`data::displaytype`), retargeted when an accepted load carries new ones.
    pub dt: DisplayType,
    /// The opacity the overlay currently paints (`nightDimOpacity`), 0 = no overlay at all.
    dim: f32,
    /// `_shiftStep` (`display-health.js:147`): incremented once per minute, 0 = never shifted.
    step: u64,
    /// `_lastShiftTransform` as an offset; `(0,0)` = the untranslated frame (no body transform).
    off: (i32, i32),
    /// The last minute the tick ran for, so a per-second clock never re-steps the pattern.
    last: (u32, u32),
    /// `off`/`dim` moved since the last present: the screen must be rebuilt from the frame, not
    /// patched, because the whole page just moved under the previous position.
    dirty: bool,
    /// FX78: the strips the in-place shift destroys and restores (`display_shift`). Reused across
    /// presents, a few KB — the frame-sized mirror this replaced was 8.29 MB.
    undo: display_shift::Undo,
    /// Bytes `undo` held on the last shifted present (the memory gate's number).
    undo_bytes: usize,
}

impl Modes {
    /// Resolve for a build. The dim of the FIRST frame is decided here, like `boot.js:104`
    /// (`applyNightDim()` before the first paint); the shift does not run until the first minute
    /// tick (`boot.js:122`), so the body starts untranslated.
    pub fn new(dt: DisplayType, t: &LocalTime) -> Modes {
        let dim = dt.night.opacity(t.hour as f64);
        Modes { dt, dim, step: 0, off: (0, 0), last: (t.hour, t.min), dirty: false, undo: display_shift::Undo::new(), undo_bytes: 0 }
    }

    pub fn from_settings(s: &Settings, t: &LocalTime) -> Modes {
        Modes::new(DisplayType::from_settings(s), t)
    }

    /// Adopt a newly accepted settings payload, exactly like `applySettings` — the values take
    /// effect on the next minute tick, which is when 1.5.26 re-runs both passes.
    pub fn retarget(&mut self, s: &Settings) {
        self.dt = DisplayType::from_settings(s);
    }

    /// The resolved overlay opacity (`nightDimOpacity`, 0..=0.92).
    pub fn dim(&self) -> f32 {
        self.dim
    }

    /// The current integer body translation (`translate(x px,y px)`).
    pub fn offset(&self) -> (i32, i32) {
        self.off
    }

    /// The once-a-minute tick (`boot.js:122`: `applyNightDim(); … applyPixelShift();`). Steps the
    /// burn-in pattern and re-reads the hour; the per-second clock calls it, the minute guard keeps
    /// it to the JS cadence. `true` = the composited page changed and the whole frame must repaint.
    pub fn clock(&mut self, t: &LocalTime) -> bool {
        if (t.hour, t.min) == self.last {
            return false;
        }
        self.last = (t.hour, t.min);
        self.step += 1;
        let (off, dim) = (self.dt.shift.offset(self.step), self.dt.night.opacity(t.hour as f64));
        let changed = off != self.off || dim != self.dim;
        self.off = off;
        self.dim = dim;
        self.dirty |= changed;
        changed
    }

    /// Put `rects` of the finished frame on the screen with both modes applied. `bg` is the page
    /// background the vacated strip shows when the frame is translated.
    ///
    /// FX78: the shift no longer goes through a frame-sized mirror. The region the present touches is
    /// shifted IN PLACE ([`display_shift`]), presented from the canonical pixmap, and shifted back, so
    /// the frame is byte-identical afterwards and resident memory drops by one frame (8.29 MB); the
    /// undo holds only the `|dx|` columns and `|dy|` rows the shift destroys. `Host::present` is
    /// untouched: it still reads pixels at absolute rect coordinates.
    pub fn present<H: Host>(&mut self, host: &mut H, pm: &mut Pixmap, rects: &[[i32; 4]], bg: [u8; 4]) {
        if rects.is_empty() {
            return;
        }
        // FX24: the frame that carries a finished event map is the one that closes the profiler's
        // timeline (`DASHGO_KIOSK_EVMAP_PROF`); a no-op with the knob off.
        super::evmap_prof::present();
        if self.dim > 0.0 {
            for rc in rects {
                dim_rect(pm, *rc, self.dim);
            }
        }
        if self.off == (0, 0) {
            host.present(pm, rects);
            return;
        }
        let (w, h) = (pm.width(), pm.height());
        let full = [0, 0, w as i32, h as i32];
        let whole = self.dirty || (rects.len() == 1 && rects[0][0] <= 0 && rects[0][1] <= 0 && rects[0][2] >= full[2] && rects[0][3] >= full[3]);
        self.dirty = false;
        // The dest rects are what the mirror used to be presented with; the region is everything the
        // shift may read or write (each rect's source AND its shifted destination), so the frame can
        // be restored exactly. A whole-frame present shifts the whole frame, which is the old
        // mirror-filled-with-bg path.
        let mut moved: Vec<[i32; 4]> = Vec::with_capacity(rects.len());
        let mut region: Option<[i32; 4]> = None;
        for rc in rects {
            let Some(d) = shifted(*rc, self.off, w as i32, h as i32) else { continue };
            moved.push(d);
            let b = union(*rc, d);
            region = Some(match region {
                None => b,
                Some(r) => union(r, b),
            });
        }
        if moved.is_empty() {
            return;
        }
        // FX101: a host that can read the frame at `-off` while presenting (MIT-SHM) never moves it.
        let dst: &[[i32; 4]] = if whole { &[full] } else { &moved };
        if host.present_shifted(pm, dst, self.off, bg) {
            self.undo_bytes = 0;
            return;
        }
        let region = if whole { full } else { region.unwrap_or(full) };
        let region = [region[0].max(0), region[1].max(0), region[2].min(full[2]), region[3].min(full[3])];
        let mut undo = std::mem::take(&mut self.undo);
        display_shift::apply(pm, region, self.off, bg, &mut undo);
        self.undo_bytes = undo.bytes();
        if whole {
            host.present(pm, &[full]);
        } else {
            host.present(pm, &moved);
        }
        display_shift::undo(pm, region, self.off, bg, &undo);
        self.undo = undo;
    }

    /// Bytes the burn-in shift keeps resident (FX78: the undo strips — a few KB, never a frame).
    /// The memory gate asserts this instead of a frame-sized mirror.
    pub fn shift_bytes(&self) -> usize {
        self.undo_bytes
    }
}

/// The bounding union of two rects.
fn union(a: [i32; 4], b: [i32; 4]) -> [i32; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

/// `opacity.toFixed(3)` then the overlay's source-over black fill (`#nightdim{background:#000}`).
fn dim_rect(pm: &mut Pixmap, rc: [i32; 4], opacity: f32) {
    let a = (opacity * 1000.0).round() / 1000.0;
    let Some(r) = Rect::from_ltrb(rc[0] as f32, rc[1] as f32, rc[2] as f32, rc[3] as f32) else { return };
    let mut p = Paint::default();
    p.set_color(Color::from_rgba8(0, 0, 0, (a * 255.0).round().clamp(0.0, 255.0) as u8));
    p.anti_alias = false;
    let _ = pm.fill_rect(r, &p, Transform::identity(), None);
}

/// `rc` translated by `off` and clipped to the frame; `None` when nothing of it lands on screen.
fn shifted(rc: [i32; 4], off: (i32, i32), w: i32, h: i32) -> Option<[i32; 4]> {
    let d = [rc[0] + off.0, rc[1] + off.1, rc[2] + off.0, rc[3] + off.1];
    let d = [d[0].max(0), d[1].max(0), d[2].min(w), d[3].min(h)];
    (d[2] > d[0] && d[3] > d[1]).then_some(d)
}
