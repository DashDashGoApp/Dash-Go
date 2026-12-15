//! OT7 (P1) — the base radar's STAGE PICTURE, composed ONCE per source frame off the frame loop.
//!
//! # The measured problem (OT4, on the device)
//! Every Play tick rebuilt the whole overlay scene and rastered nine 960 px bilinear stretches:
//! **313 ms of a 481 ms frame, 96 % of the 500 ms cadence**, plus 104 ms of `compose_tile` and 43 ms
//! of PNG decode inside `open_at`/`tick`. p95 missed the cadence (567 ms > 500 ms) and the loop had
//! no core left for the clock, the ticker, the message lane or input.
//!
//! # What replaces it
//! [`Builder`] runs [`WORKERS`] tile workers per picture. Each takes one slot of the 3×3 plan, reads
//! its base tile (`osm` budget class) and its radar tile (the provider's class) through
//! `kiosk::radar_pool` (cache + budget, P5), composes the pair (`render::blend::compose_tile`) and
//! upscales it into its own `tilePx²` bitmap (`render::radar_compose::upscale`). The loop blits each
//! finished tile into the frame's stage-sized picture at 1:1 (`radar_compose::blit`) — so the pixels
//! are the ones the old path rastered per paint, byte for byte, and the tile work happens on the
//! other three cores.
//!
//! A tick is then ONE 1:1 blit of the picture (plus, mid-transition, the incoming picture at
//! `render::radar_blend`'s opacity): the same 1.78 Mp copy the overlay's chrome-only repaint already
//! cost, with no resampling at all.
//!
//! # Buffers, and why there are two
//! Exactly two pictures exist at any moment: the one on the glass ([`Pic`]) and the one being
//! assembled ([`Build`]). They swap roles after every transition, so a Play loop allocates nothing
//! and the radar's retained memory is `2 x stage` — 14.5 MB at 1920x1080 — against the old path's
//! 9.2 MB of decoded tiles plus 2.3 MB of composites rebuilt every paint. The cross-fade holds both
//! for its 180 ms, which is the only time two pictures are *needed*; no decoded tile survives the
//! picture that used it.
//!
//! # Cadence
//! The NEXT frame's picture is assembled as soon as the previous transition settles, so the cadence
//! is held by the presentation clock (`interval_ms`, 1.5.26's 500 ms) rather than by the build: a
//! tick shows a finished picture when its interval is up, and holds the old one when the build is
//! late. `p95 frame <= cadence` then measures the loop's own work, which is the point.
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError};
use std::sync::Arc;

use tiny_skia::Pixmap;

use crate::kiosk::radar_pool;
use super::Run;
use crate::data::radar::{self, Frame};
use crate::render::radar_compose;
use crate::scene_build::radar as paint;

/// `touch-radar.css:25` — `transition:opacity .18s ease` on `.radar-frame-layer`.
pub const FADE_MS: i64 = 180;
/// Fade paints inside those 180 ms (one every `FADE_MS / FADE_STEPS`). Device (Pi Zero 2 W,
/// 1920x1080): a fade step costs the loop ~45 ms of its 210 ms frame (two 1.8 Mp blits + present),
/// so 4 steps keep the whole dissolve inside 180 ms without pushing the frame past the cadence
/// (duty 42 % of 500 ms measured).
pub const FADE_STEPS: i64 = 4;
/// How often the loop wakes while a picture is being assembled (it drains finished tiles). Device:
/// the workers produce a strip every ~75 ms, so 20 ms polls keep the queue at 0-1 of the 2-slot
/// channel and the loop's own work per poll below 1 ms.
pub const BUILD_POLL_MS: u64 = 20;
/// Tile workers per picture. Device (Pi Zero 2 W): the first picture is **165 ms** to its first
/// strip and **386-745 ms** to the whole frame with 3 workers on 4 cores; the loop itself needs
/// ~0.09 core, so the build has the rest. Below 3 the advance (476 ms) stops fitting 500 ms.
pub const WORKERS: usize = 3;
/// How many finished tiles may wait for the loop. A tile is a `tilePx²` bitmap (3.7 MB at 1920), so
/// the channel is a small rendezvous and the workers BLOCK instead of piling bitmaps up.
pub const IN_FLIGHT: usize = 2;
/// `RADAR_TILE_GRID` (`radar-overlay.js:4`): the 3×3 window.
pub const SLOTS: usize = 9;

/// One picture on the glass: the stage-sized composite, the frame it belongs to, and which slots it
/// really carries (a refused or unservable slot stays a hole, as 1.5.26 leaves a failed `<img>`).
pub struct Pic {
    pub idx: usize,
    pub px: Arc<Pixmap>,
    pub got: u16,
}

/// One picture being assembled: the loop's own buffer, the slots it has, and the plan it fills.
pub struct Build {
    pub idx: usize,
    pub px: Pixmap,
    pub got: u16,
    /// The strips that have landed, kept ONLY while there is no picture yet: the first frame paints
    /// as it fills (`radar-overlay.js` shows the base layer, then the frame's tiles), which is what
    /// keeps the open's latency the first TILE's, not the whole frame's. Dropped at completion.
    pub strips: Vec<([f64; 4], Arc<Pixmap>)>,
}

/// `radarSetLayerVisible`'s cross-fade state (`radar-overlay.js:136-139`).
pub struct Fade {
    pub from: Arc<Pixmap>,
    pub to: Arc<Pixmap>,
    pub start_ms: i64,
    pub last_step: i64,
}

/// One tile worker's job: everything a slot's pixels need, resolved by the loop before it starts.
#[derive(Clone)]
pub struct Job {
    pub token: u64,
    pub idx: usize,
    pub provider: String,
    pub frame: Frame,
    pub port: u16,
    pub lat: f64,
    pub lon: f64,
    pub zoom: i64,
    pub stage: [f64; 4],
    pub rects: Vec<(usize, [f64; 4])>,
    /// The `visible_tile` snap step (a quarter tile = 64 source pixels).
    pub step: f64,
}

/// One finished tile (or one slot with nothing to paint), plus what its requests cost.
pub enum Msg {
    /// One slot's visible strip, upscaled: `rect` is where it goes in SCREEN coordinates.
    Tile { token: u64, idx: usize, slot: usize, rect: [f64; 4], px: Option<Arc<Pixmap>>, paths: Vec<String>, throttled: i64 },
    Fail { token: u64, err: String },
}

impl Msg {
    fn token(&self) -> u64 {
        match self {
            Msg::Tile { token, .. } | Msg::Fail { token, .. } => *token,
        }
    }
}

/// The owner of one picture build: its workers, the channel their tiles arrive on, and the cancel
/// flag a superseded build sets (`radarBeginLiteRebuild`'s generation rule, applied to pictures).
pub struct Builder {
    tx: SyncSender<Msg>,
    rx: Receiver<Msg>,
    cancel: Arc<AtomicBool>,
    workers: Vec<std::thread::JoinHandle<()>>,
    building: bool,
}

impl Builder {
    pub fn idle() -> Builder {
        let (tx, rx) = sync_channel(IN_FLIGHT);
        Builder { tx, rx, cancel: Arc::new(AtomicBool::new(false)), workers: Vec::new(), building: false }
    }

    /// Start one build. Any build in flight is cancelled (its late tiles are dropped by token).
    pub fn start(&mut self, job: Job) {
        self.stop();
        let cancel = Arc::new(AtomicBool::new(false));
        let next = Arc::new(AtomicUsize::new(0));
        let mut spawned = 0;
        for _ in 0..WORKERS {
            let (tx, flag, cursor, j) = (self.tx.clone(), cancel.clone(), next.clone(), job.clone());
            match std::thread::Builder::new().name("radar-frames".into()).spawn(move || worker(&j, &tx, &flag, &cursor)) {
                Ok(h) => {
                    self.workers.push(h);
                    spawned += 1;
                }
                // A thread the OS refuses is a build that finishes with what it has: the loop paints
                // the slots it got and the stage colour elsewhere, never a panic mid-frame.
                Err(_) => break,
            }
        }
        self.building = spawned > 0;
        self.cancel = cancel;
    }

    /// Cancel the build in flight (`radarCancelLiteRequests`' rule for a superseded picture).
    pub fn stop(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
        self.workers.clear();
        self.building = false;
    }

    pub fn building(&self) -> bool {
        self.building
    }

    /// Non-blocking drain of this generation's finished tiles.
    pub fn poll(&mut self, token: u64) -> Vec<Msg> {
        let mut out = Vec::new();
        loop {
            match self.rx.try_recv() {
                Ok(m) => {
                    if m.token() != token {
                        continue; // a superseded build's tile (`radarBeginLiteRebuild`)
                    }
                    out.push(m);
                }
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
            }
        }
        if self.building && self.workers.iter().all(|h| h.is_finished()) {
            self.building = false;
        }
        out
    }
}

impl Default for Builder {
    fn default() -> Builder {
        Builder::idle()
    }
}

impl Drop for Builder {
    fn drop(&mut self) {
        self.stop();
    }
}

/// One worker: claim slots from the shared counter until the plan is done or the build is cancelled.
fn worker(job: &Job, tx: &SyncSender<Msg>, cancel: &AtomicBool, next: &AtomicUsize) {
    loop {
        let n = next.fetch_add(1, Ordering::SeqCst);
        if n >= job.rects.len() || cancel.load(Ordering::SeqCst) {
            return;
        }
        let (slot, rect) = job.rects[n];
        let mut paths: Vec<String> = Vec::new();
        let mut throttled = 0i64;
        // Only the part of the slot the stage can SHOW is rendered (the 3x3 plan is two `tilePx`
        // wide, so 4.7x of a full-tile upscale was thrown away by the clip — 104 ms/tile on the
        // device against ~20 ms for the visible strip).
        let Some(vis) = radar_compose::visible_tile(rect, job.stage, job.step) else {
            if tx.send(Msg::Tile { token: job.token, idx: job.idx, slot, rect, px: None, paths, throttled }).is_err() {
                return;
            }
            continue;
        };
        let (z, x, y) = paint::slot_coords(job.lat, job.lon, job.zoom, slot);
        let base_path = radar::base_tile_path(z, x, y);
        let over_path = radar::tile_path(&job.provider, &job.frame, z, x, y);
        let base = radar_pool::fetch_one(job.port, radar_pool::OSM_CLASS, &base_path, &mut throttled);
        paths.push(base_path);
        let over = radar_pool::fetch_one(job.port, &job.provider, &over_path, &mut throttled);
        paths.push(over_path);
        let px = if base.is_none() && over.is_none() {
            None
        } else {
            let composed = crate::render::blend::compose_tile(base.as_deref(), over.as_deref());
            let local = (vis[0] - rect[0], vis[1] - rect[1]);
            let size = (vis[2] as u32, vis[3] as u32);
            radar_compose::upscale_part(local, size, rect, &composed).map(Arc::new)
        };
        if tx.send(Msg::Tile { token: job.token, idx: job.idx, slot, rect: vis, px, paths, throttled }).is_err() {
            return; // the run is gone: nothing is listening for this picture any more
        }
    }
}

impl Run {
    /// Ask the workers for `idx`'s picture, replacing whatever was being built.
    pub fn base_build(&mut self, idx: usize) {
        self.build = None;
        self.pic_gen += 1;
        let Some(port) = radar::port() else { return };
        let Some(frame) = self.frames.get(idx).cloned() else { return };
        let (rects, tile_px) = paint::tile_rects(self.lat, self.lon, self.zoom, self.stage);
        if rects.is_empty() {
            return;
        }
        let (_, (w, h)) = radar_compose::picture_box(self.stage);
        // OT7-7: refill the buffer the previous frame retired instead of asking the allocator for a
        // new 6.9 MB one — a fresh allocation per frame is what made glibc/musl keep the heap's
        // high-water mark after the overlay closed (measured: +24 MB retained on the device).
        let px = match self.spare.take() {
            Some(p) if p.width() == w && p.height() == h => radar_compose::refill(p),
            _ => match radar_compose::blank(w, h) {
                Some(p) => {
                    self.pic_allocs += 1;
                    p
                }
                None => return,
            },
        };
        self.build = Some(Build { idx, px, got: 0, strips: Vec::new() });
        let job = Job {
            token: self.pic_gen,
            idx,
            provider: self.provider.clone(),
            frame,
            port,
            lat: self.lat,
            lon: self.lon,
            zoom: self.zoom,
            stage: self.stage,
            rects,
            step: radar_compose::tile_step(tile_px),
        };
        self.builder.start(job);
    }

    /// Drain the workers into the build buffer. True = the picture on the glass moved. (A FIRST
    /// picture is not painted half-built: the stage shows `#radarbusy` until its frame is whole,
    /// which is what 1.5.26 shows too — see `has_picture`.)
    pub fn base_adopt(&mut self) -> bool {
        let token = self.pic_gen;
        let mut moved = false;
        for m in self.builder.poll(token) {
            match m {
                Msg::Tile { idx, slot, rect, px, paths, throttled, .. } => {
                    self.requests.extend(paths);
                    if throttled > 0 {
                        self.throttled_until = self.throttled_until.max(throttled);
                    }
                    let ((ox, oy), _) = radar_compose::picture_box(self.stage);
                    let first = self.pic.is_none();
                    if let Some(b) = self.build.as_mut() && b.idx == idx {
                        if let Some(px) = px {
                            radar_compose::blit(&mut b.px, (ox, oy), rect, &px);
                            if self.pic.is_none() {
                                b.strips.push((rect, px));
                            }
                        }
                        b.got |= 1 << slot;
                        moved |= first;
                    }
                }
                Msg::Fail { err, .. } => {
                    if self.pic.is_none() && self.error.is_empty() {
                        self.error = format!("Radar unavailable \u{2014} {err}");
                    }
                    moved = true;
                }
            }
        }
        moved
    }

    /// Is a whole picture ready to be shown? (Every slot answered — with a tile or with nothing.
    /// A worker that was cancelled answers nothing, so this also ends the build.)
    pub(crate) fn build_ready(&self) -> bool {
        self.build.as_ref().is_some_and(|b| b.got == (1u16 << SLOTS) - 1) || self.build_ended()
    }

    fn build_ended(&self) -> bool {
        self.build.is_some() && !self.builder.building()
    }

    /// Show the assembled picture: cross-fade from the old one, or adopt it directly when it is the
    /// first (`radarSetLayerVisible(ls, next, fade)` — no fade for the very first layer).
    fn show_built(&mut self, now_ms: i64) {
        let Some(b) = self.build.take() else { return };
        let new = Arc::new(b.px);
        let _ = &b.strips; // dropped with the build: the picture is whole from here on
        let old = self.pic.replace(Pic { idx: b.idx, px: new.clone(), got: b.got });
        self.frame = b.idx;
        if let Some(old) = old
            && old.idx != b.idx
        {
            self.fade = Some(Fade { from: old.px, to: new, start_ms: now_ms, last_step: 0 });
        }
    }

    /// One tick of the base radar: adopt tiles, step the cross-fade, show a finished picture on the
    /// cadence, and keep the next one building. True = the stage must be repainted.
    pub fn base_tick(&mut self, now_ms: i64) -> bool {
        let mut moved = self.base_adopt();
        if let Some(f) = self.fade.as_ref() {
            let elapsed = now_ms - f.start_ms;
            if elapsed >= FADE_MS {
                // The outgoing picture is no longer shown: park its allocation for the next build.
                if let Some(f) = self.fade.take() {
                    self.retiring = Some(f.from);
                }
                moved = true;
            } else {
                let step = elapsed * FADE_STEPS / FADE_MS;
                if step > f.last_step {
                    if let Some(f) = self.fade.as_mut() {
                        f.last_step = step;
                    }
                    moved = true;
                }
            }
        }
        if self.build_ready() && self.fade.is_none() {
            let due = self.pic.is_none() || self.due_now || !self.playing
                || now_ms - self.last_advance_ms >= self.interval_ms;
            if due {
                self.show_built(now_ms);
                if self.playing {
                    self.last_advance_ms = now_ms;
                }
                self.due_now = false;
                moved = true;
            }
        }
        // Keep the NEXT frame building while nothing else owns the second buffer: that is what makes
        // the presentation clock (not the build) the cadence.
        // `retiring` must ride one paint: a build started while the surface still references the
        // outgoing picture could not reuse its allocation and would allocate a third buffer.
        if self.build.is_none() && self.fade.is_none() && self.retiring.is_none()
            && self.pic.is_some() && self.playing && self.can_animate()
        {
            let n = self.frames.len();
            self.base_build((self.frame + 1) % n);
        }
        moved
    }
}
