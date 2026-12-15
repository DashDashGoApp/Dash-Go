//! F20 — the radar overlay's LIVE half: open → status → timeline, and the per-frame tick that
//! advances the animation with the only damage being `#radarstage`.
//!
//! Frame cadence is 1.5.26's `radarFrameInterval()` (`radar-overlay.js:88`: 350 ms enhanced,
//! 500 ms otherwise) and the `setInterval` rule (`:196`): the index advances by one, modulo the
//! frame count, and the overlay re-renders. Pause/step/scrub/now all stop the interval first
//! (`radarSetPlaying(false)` at `:198`, `:203`, `:205`, `:217`), which is what makes a step land on
//! the frame the operator asked for.
//!
//! # OT7 (P1): the picture, not the tiles
//! A frame's stage picture — the 3×3 mosaic composited and upscaled to `tilePx` — is built ONCE by
//! `kiosk::radar_frames`' workers and kept as one stage-sized bitmap ([`Pic`]). A tick is one 1:1
//! blit of that bitmap, or the 180 ms cross-fade between two of them ([`Fade`], `touch-radar.css:25`).
//! Before this the loop rastered nine 960 px stretches per paint: 313 ms of the device's 481 ms
//! frame (OT4). The pixels are the same bytes — the picture is composed with the same transform and
//! the same blends, at an integer origin — and `tests/ot7_radar_stage_pic.rs` proves it.
//!
//! # OT7 (P5/P4)
//! Tiles come through the shipped cache + request budget (`kiosk::radar_pool`), and the two nearest
//! older frames are preloaded 400 ms AFTER the first paint (`radar-overlay.js:170-177`), never on the
//! open path.
//!
//! # Lite (deleted, D52)
//! The kiosk's Lite radar was unreachable once the tier flip landed (D52: one Balanced tier on every
//! device) and OT7-8 deleted it: `kiosk::radar_lite_*` are gone. `layout::radar_lite` stays — it is
//! the replay-gated port of `radar-lite.js` and is still called by `layout_radar` /
//! `layout_radar_litepx` — and the web fallback keeps its own server-derived Lite.
use std::sync::Arc;

use tiny_skia::Pixmap;

use crate::data::radar::{self, Frame, Status};
use radar_frames::{Builder, Build, Fade, Pic, FADE_MS};
use crate::layout::radar_provider;
use crate::render::radar_compose;
use crate::render::Replay;
use crate::scene_build::radar::{self as paint, RadarPaint};

use super::overlay::{Overlay, OverlayKind, OverlaySlot};

/// `RADAR_IDLE_MS` (`radar-overlay.js:3`) — five minutes without input closes the overlay.
pub const IDLE_MS: i64 = 5 * 60 * 1000;
/// `RADAR_PREFETCH_DELAY_MS` (`radar-overlay.js:7`): the two nearest older frames are preloaded
/// 400 ms AFTER the first paint (`radarSchedulePrefetch`, `:170-177`), never on the open path.
pub const PREFETCH_DELAY_MS: i64 = 400;

#[path = "radar_state.rs"]
mod radar_state;
pub use radar_state::{stage_rect, wake_step_ms};

#[path = "radar_frames.rs"]
pub mod radar_frames;
#[path = "radar_tap.rs"]
mod tap_impl;
pub use tap_impl::tap;

/// One open radar overlay: everything the picture and the timeline need.
pub struct Run {
    pub vp: (f64, f64),
    pub now_ms: i64,
    /// Q15: the app's `clock24` setting — the stamp's hour format (`radar_snapshot::stamp`).
    pub clock24: bool,
    pub provider: String,
    pub label: String,
    pub tier: String,
    pub animated: bool,
    pub lat: f64,
    pub lon: f64,
    pub zoom: i64,
    pub frames: Vec<Frame>,
    pub frame: usize,
    pub playing: bool,
    pub interval_ms: i64,
    pub last_advance_ms: i64,
    pub last_input_ms: i64,
    pub busy: bool,
    pub error: String,
    /// The picture on the glass (OT7/P1), the one being assembled, and the transition between two.
    pub pic: Option<Pic>,
    pub build: Option<Build>,
    pub fade: Option<Fade>,
    /// OT7-7: the picture allocation ping-pong. `spare` is a stage-sized buffer waiting to be
    /// refilled for the next build, `retiring` is the outgoing picture parked until the surface that
    /// still references it has been replaced (then it becomes `spare`). A Play loop therefore
    /// allocates exactly TWO stage pictures for its whole life, and a close frees both.
    pub spare: Option<Pixmap>,
    pub retiring: Option<Arc<Pixmap>>,
    /// How many stage pictures this run allocated (diagnostics + the ping-pong gate).
    pub pic_allocs: u32,
    /// The picture workers, and the generation their tiles are tagged with.
    pub builder: Builder,
    pub pic_gen: u64,
    /// A Play press shows the next finished picture IMMEDIATELY (1.5.26 `:196` steps at once).
    pub due_now: bool,
    pub(crate) stamp_rect: [f64; 4],
    pub stage: [f64; 4],
    pub hits: Vec<(crate::scene_build::radar::RadarHit, [f64; 4])>,
    /// `#radarstamp`/`#radarattribution` inputs, resolved once per paint.
    pub status: Option<Status>,
    /// Tile requests the workers issued (the request-sequence witness the tests read).
    pub requests: Vec<String>,
    /// `prefetch_at` — when the deferred neighbour preload fires (0 = nothing pending).
    pub prefetch_at: i64,
    /// OT7 (P5): the instant the control server's radar budget frees, after a tile was refused
    /// (`Fetched::Throttled`). 0 = nothing is waiting; the loop wakes at it (`wake_step_ms`).
    pub throttled_until: i64,
}

impl Run {
    fn new(vp: (f64, f64), profile: &str, clock24: bool) -> Run {
        let tier = radar_provider::render_tier(&serde_json::json!(profile));
        let pol = radar_provider::policy(tier);
        Run {
            vp, now_ms: 0, clock24,
            provider: "rainviewer".into(), label: "RainViewer".into(), tier: tier.into(), animated: true,
            lat: crate::layout::radar::LAT_DEFAULT, lon: crate::layout::radar::LON_DEFAULT, zoom: pol["zoom"].as_i64().unwrap_or(6),
            frames: vec![Frame::latest()], frame: 0, playing: false, interval_ms: pol["interval"].as_i64().unwrap_or(500),
            last_advance_ms: 0, last_input_ms: 0, busy: true, error: String::new(),
            pic: None, build: None, fade: None, spare: None, retiring: None, pic_allocs: 0,
            builder: Builder::idle(), pic_gen: 0, due_now: false,
            stamp_rect: [0.0; 4], stage: [0.0; 4], hits: Vec::new(), status: None,
            requests: Vec::new(), prefetch_at: 0, throttled_until: 0,
        }
    }
}

/// Paint the run into `slot` (the caller's stamp moves, so the frame recomposes).
pub fn paint(run: &mut Run, slot: &mut OverlaySlot, vp: (f64, f64), rp: &mut Replay) {
    run.vp = vp;
    run.stage = paint::stage_rect(vp);
    // The stage picture(s): one while settled, two inside the 180 ms cross-fade, and — while the
    // FIRST frame is still being composed — its finished strips, painted as they land (1.5.26 shows
    // the base layer and then the frame's tiles; the open's latency is the first TILE's, not the
    // whole frame's).
    let ((ox, oy), _) = radar_compose::picture_box(run.stage);
    let pics: Vec<(Arc<Pixmap>, [f64; 4], f32)> = if let Some(f) = &run.fade {
        let p = radar_compose::blend::incoming_opacity(run.now_ms - f.start_ms, FADE_MS);
        let box_r = [ox, oy, f.to.width() as f64, f.to.height() as f64];
        vec![(f.from.clone(), box_r, 1.0), (f.to.clone(), box_r, p)]
    } else if let Some(pic) = run.pic.as_ref() {
        let box_r = [ox, oy, pic.px.width() as f64, pic.px.height() as f64];
        vec![(pic.px.clone(), box_r, 1.0)]
    } else if let Some(b) = run.build.as_ref() {
        b.strips.iter().map(|(r, px)| (px.clone(), *r, 1.0)).collect()
    } else {
        Vec::new()
    };
    let stamp = run.stamp(run.now_ms);
    // The base tier has no Zoom/Refresh control (`radarSetLiteControls(false)`).
    let zoom_label: Option<&str> = None;
    let provider_text = format!("{} \u{00b7} {}", run.label, run.tier);
    let attribution = run.attribution();
    let p = RadarPaint {
        vp,
        title: "Weather radar",
        provider: &provider_text,
        attribution: &attribution,
        stamp: &stamp,
        busy: run.busy,
        error: &run.error,
        lite: false,
        pics,
        frames: run.frames.len(),
        frame: run.frame,
        playing: run.playing,
        can_animate: run.can_animate(),
        zoom_label,
    };
    let built = paint::build(&p, rp);
    run.stage = built.stage;
    run.stamp_rect = built.stamp_rect;
    run.hits = built.hits.clone();
    let panel = [0.0, 0.0, vp.0, vp.1];
    // The radar's own `RADAR_IDLE_MS` (`radar-overlay.js:3`) owns its close, not the shared timer.
    let o = Overlay::new(OverlayKind::App, built.items, panel).with_dismiss(Some(built.close)).without_idle_close();
    slot.open(o);
    // OT7-7: the surface that held the outgoing picture is gone — take its allocation back.
    run.recycle();
}

/// `openRadar()` — the whole open path: busy frame, status, provider fallback, then the picture
/// (OT7/P1: the tiles are fetched and composed by the workers, so the open no longer waits for them).
pub fn open(slot: &mut OverlaySlot, vp: (f64, f64), profile: &str, clock24: bool, rp: &mut Replay) -> bool {
    open_at(slot, vp, profile, clock24, 0, rp)
}

/// The same open with the loop's clock (the stamp's "N min ago" and the idle timer's origin).
/// `clock24` is the app's clock setting (Q15 — the stamp's hour format).
pub fn open_at(slot: &mut OverlaySlot, vp: (f64, f64), profile: &str, clock24: bool, now_ms: i64, rp: &mut Replay) -> bool {
    if vp.0 < 2.0 || vp.1 < 2.0 {
        return false;
    }
    let mut run = Run::new(vp, profile, clock24);
    let port = radar::port();
    run.now_ms = now_ms;
    run.last_input_ms = now_ms;
    run.last_advance_ms = now_ms;
    run.vp = vp;
    run.stage = paint::stage_rect(vp);
    // 1. The BUSY frame first: "Loading radar…" with the bar already laid out.
    paint(&mut run, slot, vp, rp);
    let mut status: Option<Status> = None;
    if let Some(p) = port {
        match radar::fetch_status(p) {
            Ok(s) => status = Some(s),
            Err(e) => run.error = format!("Radar unavailable \u{2014} {e}"),
        }
    }
    if let Some(s) = &status {
        let prov_id = radar::fallback_provider(s);
        run.provider = prov_id.clone();
        if let Some(row) = radar::provider(s, &prov_id).cloned() {
            run.label = row.label.clone();
            run.tier = row.tier.clone();
            run.animated = row.animated || row.kind == "rainviewer";
        }
        run.lat = s.lat;
        run.lon = s.lon;
        run.frames = radar::frames_for(s, &prov_id);
        run.frame = run.frames.len().saturating_sub(1);
        if let Some(bad) = s.providers.iter().find(|p| p.id == s.provider && p.key_required && !p.has_key) {
            run.error = format!("{} needs a saved key; showing RainViewer instead.", bad.label);
        }
        run.status = status.clone();
    }
    // OT7 (P1): one build job for the frame 1.5.26 opens on; the picture lands on a later tick.
    let idx = run.frame;
    run.base_build(idx);
    // OT7 (P4): the neighbour preload is a deadline, not part of this paint.
    if run.can_animate() {
        run.prefetch_at = now_ms + PREFETCH_DELAY_MS;
    }
    // FX85: nothing on the stage yet keeps the pill up — 1.5.26 arms `#radarbusy` before its first
    // grid read and clears it only when a frame has landed (`radar-overlay.js:186,205-210`).
    run.busy = !run.has_picture() && run.error.is_empty();
    run.playing = false;
    paint(&mut run, slot, vp, rp);
    slot.radar = Some(run);
    true
}

/// One frame tick: the animation cadence, the idle close, and teardown once the slot moved on.
/// True = the picture moved (the caller damages `stage_rect`).
pub fn tick(slot: &mut OverlaySlot, now_ms: i64, rp: &mut Replay) -> bool {
    let Some(mut run) = slot.radar.take() else { return false };
    if !slot.is_open() {
        return false; // the run is dropped with its surface: the workers go with it
    }
    run.now_ms = now_ms;
    if now_ms - run.last_input_ms >= IDLE_MS {
        slot.close();
        return true;
    }
    // OT7 (P4): the deferred neighbour preload fills the TILE CACHE only — no layer changes, so
    // nothing repaints and the shown frame is byte-identical before and after it fires.
    if run.prefetch_at > 0 && now_ms >= run.prefetch_at {
        run.prefetch_at = 0;
        run.base_prefetch();
    }
    // OT7 (P5): a tile the budget refused is retried once the window it named frees.
    if run.throttled_until > 0 && now_ms >= run.throttled_until {
        run.throttled_until = 0;
        run.base_retry();
    }
    let was_busy = run.busy;
    let moved = run.base_tick(now_ms);
    run.busy = !run.has_picture() && run.error.is_empty();
    if !moved && run.busy == was_busy {
        slot.radar = Some(run);
        return false;
    }
    let vp = run.vp;
    paint(&mut run, slot, vp, rp);
    slot.radar = Some(run);
    true
}
