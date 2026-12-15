//! P2.1 — the message fade's per-step painter: the lane's static background is rasterized ONCE
//! per fade, so a step is a region memcpy plus the live text items instead of a whole-region
//! repaint (region alloc + background fill + every item in the scene walked and rejected).
//!
//! Why a cache is byte-identical: [`Replay::paint_layer`] restores the previous step's dirty band
//! from the cached region (the full rect on a cold step) and then paints the animated variants
//! through the SAME raster path (`paint_one`) on the SAME background pixels, in paint order, as
//! the `Replay::repaint` it replaces. The only items it does not repaint are the ones that cannot
//! have changed, and [`Replay::region_layer`] refuses (falls back to `repaint`) when an item that
//! paints AFTER the lane's text touches the region, so paint order can never differ.
//! `tests/message_fade_pixels.rs` pins the presented pixels of every step of every mode against
//! the uncached path.
//!
//! Two more levers live here, both pixel-neutral:
//! * a step whose animated values repeat the previous step's is not painted or presented at all
//!   (`steps(6, jump-none)` over a 33 ms grid repeats its value 3-4 times);
//! * the driver is reaped when a fade finishes. `MessageFade` queues two `Fill::Forwards` tweens per
//!   lane line per rotation and nothing dropped them, so every later fade frame re-evaluated and
//!   re-cloned the whole history (hours of rotations = thousands of item clones per frame). The
//!   end-of-fade adopt below is the one the loop always intended (`if !anim.active()` could never
//!   fire); it paints the same pixels because the pending items ARE the ones the tweens show.
//!
//! Knobs (env, evidence only): `DASHGO_KIOSK_FADE_LEGACY=1` forces the pre-P2.1 path,
//! `DASHGO_KIOSK_FADE_PROF=1` prints one `FADEPROF` line per fade (eval / paint / present p50/p95).
use std::sync::Arc;
use std::time::Instant;

use tiny_skia::Pixmap;

use crate::anim::clock::AnimDriver;
use crate::render::fadeink::InkSlot;
use crate::render::{Item, Replay, Scene};

use super::fgeom::merge;
use super::msglane::Lane;

/// The cache's identity: the lane's presented rect, the animated item indices and the fade's start
/// time (a new rotation is a new fade, so a stale background can never be reused across messages).
#[derive(Clone, PartialEq)]
struct Key {
    rect: [i32; 4],
    idxs: Vec<usize>,
    start: i64,
}

struct Cache {
    key: Key,
    /// the padded paint region (screen coords) and the region pixmap with that origin
    p: [i32; 4],
    bg: Pixmap,
    /// the band the previous step painted (None right after the cache was built — that step
    /// restores the full rect), so a step restores and re-blits only what it can have dirtied
    prev: Option<[i32; 4]>,
    /// animated-value signature of the last painted step (None = nothing painted yet)
    last: Option<u64>,
    /// FX103: the leg's ink map over `bg` (`render::fadeink`), dropped with the cache
    ink: InkSlot,
}

impl Cache {
    fn build(r: &mut Replay, cur: &Scene, rect: [i32; 4], idxs: &[usize], start: i64, ink_off: bool) -> Option<Cache> {
        let (p, bg) = r.region_layer(cur, rect, idxs)?;
        Some(Cache {
            key: Key { rect, idxs: idxs.to_vec(), start },
            p,
            bg,
            prev: None,
            last: None,
            ink: InkSlot::with_off(ink_off),
        })
    }

    fn paint(&mut self, r: &mut Replay, rect: [i32; 4], items: &[&Arc<Item>]) {
        self.prev = Some(r.paint_layer(self.p, rect, &self.bg, self.prev, items, Some(&mut self.ink)));
    }
}

/// The animated item indices, ascending and unique (the driver keeps `tweens` sorted by item).
fn tween_idxs(anim: &AnimDriver) -> Vec<usize> {
    let mut v: Vec<usize> = anim.tweens().iter().map(|t| t.item).collect();
    v.dedup();
    v
}

/// What a step paints: the animated items' opacity and colour. Equal signatures are equal pixels.
fn sig(items: &[&Arc<Item>]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |x: u64| { h ^= x; h = h.wrapping_mul(0x1000_0000_01b3); };
    for it in items {
        mix(it.hash);
        mix(it.opacity().to_bits() as u64);
        match it.color() {
            Some(c) => for v in c { mix(v.to_bits() as u64); },
            None => mix(0xdead_beef),
        }
    }
    h
}

/// Per-step milliseconds of one fade (printed on `forget` when the profiler is on).
#[derive(Default)]
struct Prof {
    eval: Vec<f64>,
    paint: Vec<f64>,
    present: Vec<f64>,
    dmg: u64,
    skipped: usize,
    cache: bool,
}

fn pct(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() { return 0.0; }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    v[((v.len() as f64 - 1.0) * p).round() as usize]
}

impl Prof {
    fn print(&mut self) {
        let (mut e, mut p, mut r) = (self.eval.clone(), self.paint.clone(), self.present.clone());
        let n = crate::render::damage::FX12_STEPS.swap(0, std::sync::atomic::Ordering::Relaxed).max(1);
        let us = |c: &std::sync::atomic::AtomicU64| c.swap(0, std::sync::atomic::Ordering::Relaxed) as f64 / n as f64 / 1000.0;
        let (rest, itm) = (us(&crate::render::damage::FX12_RESTORE), us(&crate::render::damage::FX12_ITEMS));
        println!("FX12PHASE steps={n} restore {rest:.2}ms | items {itm:.2}ms (mean/step)");
        println!(
            "FADEPROF steps={} skipped={} cache={} eval p50 {:.2} p95 {:.2} | paint p50 {:.2} p95 {:.2} | present p50 {:.2} p95 {:.2} | damage {} px total",
            self.eval.len(), self.skipped, self.cache as u8,
            pct(&mut e, 0.5), pct(&mut e, 0.95),
            pct(&mut p, 0.5), pct(&mut p, 0.95),
            pct(&mut r, 0.5), pct(&mut r, 0.95), self.dmg);
        *self = Prof::default();
    }
}

/// A step's animated scene: the full variant (`paint_variant`'s callers) or the base plus the
/// driver's per-index variants (`AnimDriver::paint_overlay`) — the same items, no ~1100-entry clone.
enum Variant<'a> {
    Full(&'a Scene),
    Over(&'a Scene, &'a [(usize, Arc<Item>)]),
}

impl Variant<'_> {
    fn len(&self) -> usize {
        match self { Variant::Full(v) => v.items.len(), Variant::Over(b, _) => b.items.len() }
    }
    fn item(&self, i: usize) -> &Arc<Item> {
        match self {
            Variant::Full(v) => &v.items[i],
            Variant::Over(b, ov) => ov.iter().rfind(|e| e.0 == i).map_or(&b.items[i], |e| &e.1),
        }
    }
    /// The uncached path: `repaint` of the materialised variant (exactly `paint_frame`'s scene).
    fn repaint(&self, r: &mut Replay, dmg: &[[i32; 4]]) {
        match self {
            Variant::Full(v) => r.repaint(v, dmg),
            Variant::Over(b, ov) => {
                let mut s = (*b).clone();
                for (i, it) in ov.iter() { s.set_item(*i, it.clone()); }
                r.repaint(&s, dmg);
            }
        }
    }
}

/// The frame loop's message-fade painter (one instance for the life of the loop).
pub struct FadePainter {
    cache: Option<Cache>,
    legacy: bool,
    /// FX103 lever: `DASHGO_KIOSK_FADE_INK=0` keeps every step on the glyph-blit path
    ink_off: bool,
    /// steps painted from an ink map, over the painter's life (tests assert the lever engaged)
    ink_hits: u64,
    prof: Option<Prof>,
}

impl Default for FadePainter {
    fn default() -> FadePainter { FadePainter::new() }
}

impl FadePainter {
    pub fn new() -> FadePainter {
        if std::env::var("DASHGO_KIOSK_FADE_PROF").is_ok_and(|v| v == "1") { crate::render::damage::FX12_ARM.store(true, std::sync::atomic::Ordering::Relaxed); }
        FadePainter {
            cache: None,
            legacy: std::env::var("DASHGO_KIOSK_FADE_LEGACY").is_ok_and(|v| v == "1"),
            ink_off: InkSlot::env_off(),
            ink_hits: 0,
            prof: std::env::var("DASHGO_KIOSK_FADE_PROF").is_ok_and(|v| v == "1").then(Prof::default),
        }
    }

    /// FX103: the same painter with the ink map on (`true`) or forced off — both A/B arms in one process.
    pub fn with_ink(mut self, on: bool) -> FadePainter { self.ink_off = !on; self }

    /// Steps painted from an ink map so far (the live cache's count is folded in on `forget`).
    pub fn ink_hits(&self) -> u64 { self.ink_hits + self.cache.as_ref().map_or(0, |c| c.ink.hits) }

    /// Paint one fade step (if one is due) and return the rects to present, or None when this wake
    /// paints nothing (no damage, or the step repeats the previous one's pixels).
    pub fn paint(&mut self, r: &mut Replay, anim: &mut AnimDriver, cur: &Scene, lane: Option<&Lane>) -> Option<Vec<[i32; 4]>> {
        let t0 = Instant::now();
        // FX103: the variants only — the scene clone `paint_frame` makes is built below only when
        // the step falls back to `repaint`
        let (ov, d) = anim.paint_overlay(cur);
        let eval = t0.elapsed().as_secs_f64() * 1e3;
        let dmg = merge(d.into_iter().filter_map(|x| lane.and_then(|l| l.clip(x))).collect());
        if dmg.is_empty() { return None; }
        let t1 = Instant::now();
        let idxs = tween_idxs(anim);
        let start = anim.tweens().first().map_or(0, |t| t.begin());
        let out = self.paint_core(r, Variant::Over(cur, &ov), &dmg, lane, &idxs, start, cur);
        if let Some(p) = self.prof.as_mut() {
            p.eval.push(eval);
            p.paint.push(t1.elapsed().as_secs_f64() * 1e3);
        }
        out
    }

    /// The raster half of [`paint`](Self::paint) for a variant the caller already evaluated and the
    /// indices/time it belongs to (`cur` is only the scene the cache is built from). Returns the
    /// rects to present, or None when the step repeats the previous one's pixels.
    pub fn paint_variant(&mut self, r: &mut Replay, v: &Scene, dmg: &[[i32; 4]], lane: Option<&Lane>, idxs: &[usize], start: i64, cur: &Scene) -> Option<Vec<[i32; 4]>> {
        self.paint_core(r, Variant::Full(v), dmg, lane, idxs, start, cur)
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_core(&mut self, r: &mut Replay, v: Variant<'_>, dmg: &[[i32; 4]], lane: Option<&Lane>, idxs: &[usize], start: i64, cur: &Scene) -> Option<Vec<[i32; 4]>> {
        // FX7 defence (the refresh seam retargets the fade; this is the last line of it): only the
        // indices both scenes still have. `region_layer` and the item lookup below index the
        // scene directly, so a tween on an item the scene lost must fall back to `repaint`.
        let idxs: Vec<usize> = idxs.iter().copied().filter(|&i| i < v.len() && i < cur.items.len()).collect();
        let idxs = &idxs[..];
        let frame = [r.pm.width() as i32, r.pm.height() as i32];
        let rect = lane.and_then(|l| l.clip([0, 0, frame[0], frame[1]]));
        let mut skipped = false;
        let mut cached = false;
        if self.legacy || idxs.is_empty() || rect.is_none() {
            v.repaint(r, dmg);
        } else {
            let rect = rect.unwrap();
            let stale = self.cache.as_ref().is_none_or(|c| c.key.rect != rect || c.key.idxs != idxs || c.key.start != start);
            if stale { self.reap(); self.cache = Cache::build(r, cur, rect, idxs, start, self.ink_off); }
            match self.cache.as_mut() {
                Some(c) => {
                    let items: Vec<&Arc<Item>> = idxs.iter().map(|&i| v.item(i)).collect();
                    let s = sig(&items);
                    cached = true;
                    if c.last == Some(s) {
                        skipped = true; // identical pixels: nothing to paint, nothing to present
                    } else {
                        c.paint(r, rect, &items);
                        c.last = Some(s);
                    }
                }
                // no byte-identical cache exists for this lane (region_layer refused): keep repaint
                None => v.repaint(r, dmg),
            }
        }
        if let Some(p) = self.prof.as_mut() {
            p.cache = cached;
            if skipped { p.skipped += 1; }
            p.dmg += dmg.iter().map(|rc| ((rc[2] - rc[0]).max(0) * (rc[3] - rc[1]).max(0)) as u64).sum::<u64>();
        }
        if skipped { return None; }
        Some(dmg.to_vec())
    }

    /// FX7: drop the cached background. The cache is the lane region rasterized from the scene it
    /// was built for; a sectionwise refresh can change pixels INSIDE that region (a section that
    /// paints before the lane) without touching the key's rect/idxs/start, and the next fade step
    /// would blit the pre-refresh pixels back over them. The next step rebuilds it from the
    /// refreshed scene — one region paint, and only after a refresh.
    pub fn invalidate(&mut self) { self.reap(); }

    /// Drop the cache, keeping its ink-map step count.
    fn reap(&mut self) {
        if let Some(c) = self.cache.take() { self.ink_hits += c.ink.hits; }
    }

    /// True while a byte-identical lane cache backs the current fade (tests assert the fast path
    /// engaged rather than silently falling back to `repaint`).
    pub fn cached(&self) -> bool { self.cache.is_some() }

    /// The loop's present for a fade step (profiler only: cost of the X put + shift mirror).
    pub fn note_present(&mut self, ms: f64) {
        if let Some(p) = self.prof.as_mut() { p.present.push(ms); }
    }

    /// The fade finished and the loop adopted its items: reap the cache and report the fade.
    pub fn forget(&mut self) {
        self.reap();
        if let Some(p) = self.prof.as_mut() { p.print(); }
    }
}
