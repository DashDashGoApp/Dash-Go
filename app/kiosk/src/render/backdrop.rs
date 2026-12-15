// Backdrop cache (T1 chunk 4b, perf): while a transformed group animates (the chore-wheel spin),
// a region repaint re-rasterizes every STATIC item under the damage region every frame — the modal
// box's gradient, blurred shadow, text — although none of those pixels change. The backdrop caches
// exactly the pixels a region repaint produces from the items that paint BEFORE the first animated
// group in stacking order (page bg + items[0..from]), painted once through the same origin/PAD path
// as damage.rs's repaint, so the bytes match a full-frame paint.
//
// Byte-exactness: painting is sequential SourceOver in stacking order, so over a damage rect r
// (padded rect p) the result is paint(groups + items[from..]; backdrop|p) — identical to the full
// sequence, because (a) backdrop(B) equals the full prefix state at every pixel strictly inside B
// (raster clipping only nudges coverage on the target's own boundary columns, and an item whose
// bbox misses B never paints inside it), (b) p ⊆ B and r ⊆ interior(p) — the same PAD property
// the existing partial repaint is pinned on, and (c) everything from items[from..] blends per
// destination pixel exactly as the full sequence does.
//
// Invalidation: the key covers the page background and the pixel-affecting state of every prefix
// item (content hash + op/colour/xf/gop/bbox/clip bits — the fields with_op/with_color/with_xf/
// with_gop change without touching the hash, same field set as group.rs's group_keys). A key
// mismatch rebuilds the backdrop in place (the frame pays one slow paint, stays byte-exact). A
// rect outside the stored region grows the region to cover it and rebuilds (self-healing):
// callers should size the region to the animation's full worst-case extent up front (see
// anim::chorewheel::spin_backdrop_rect) so no rebuild lands in a timed window. The owner clears
// the cache when the animation ends (or just leaves it: it stays correct, only memory).
use tiny_skia::*;

use super::damage::PAD;
use super::scene::{Scene, H, W};
use super::Replay;

pub(crate) struct Backdrop {
    /// Canvas rect (clamped to the canvas, PAD-padded at build) the prefix was painted into.
    pub(crate) region: [i32; 4],
    /// The prefix state at `region`: bg fill + items[0..from] in stacking order, org = region origin.
    pub(crate) pm: Pixmap,
    pub(crate) key: u64,
    /// items[0..from] live in the backdrop; items[from..] paint over it every frame.
    pub(crate) from: usize,
}

fn clamp_region(r: [i32; 4]) -> [i32; 4] {
    [r[0].max(0), r[1].max(0), r[2].min(W as i32), r[3].min(H as i32)]
}

pub(crate) fn contains(b: [i32; 4], p: [i32; 4]) -> bool {
    p[0] >= b[0] && p[1] >= b[1] && p[2] <= b[2] && p[3] <= b[3]
}

/// Pixel-affecting state of the page background and items[0..from] — the backdrop's identity.
pub(crate) fn prefix_key(sc: &Scene, from: usize) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    match &sc.bg_raw {
        Some(s) => { 1u8.hash(&mut h); s.hash(&mut h) }
        None => 0u8.hash(&mut h),
    }
    for it in sc.items.iter().take(from) {
        it.hash.hash(&mut h);
        for v in it.bbox { v.to_bits().hash(&mut h); }
        for v in it.clip { v.to_bits().hash(&mut h); }
        it.op.to_bits().hash(&mut h);
        it.gop.to_bits().hash(&mut h);
        for v in [it.xf.sx, it.xf.ky, it.xf.kx, it.xf.sy, it.xf.tx, it.xf.ty] { v.to_bits().hash(&mut h); }
        if let Some(c) = it.color() { for v in c { v.to_bits().hash(&mut h); } }
    }
    h.finish()
}

impl Replay {
    /// Enable the backdrop fast path for `repaint`: paint `sc`'s bg + items[0..from] over `rect`
    /// grown by PAD (the same margin `repaint` uses, so every frame's padded rect p ⊆ region hits)
    /// and cache it. Call once when the animation starts, with `from` at a group-run boundary
    /// (no group straddles it) and `rect` covering the animation's worst-case damage extents.
    /// Idempotent while the prefix is unchanged (no rebuild).
    pub fn set_backdrop(&mut self, sc: &Scene, rect: [i32; 4], from: usize) {
        let region = clamp_region([rect[0] - PAD, rect[1] - PAD, rect[2] + PAD, rect[3] + PAD]);
        let key = prefix_key(sc, from);
        if self.backdrop.as_ref().is_some_and(|b| b.key == key && b.from == from && b.region == region) { return; }
        match self.paint_prefix(sc, region, from) {
            Some(pm) => {
                *self.stats.entry("backdrop_build").or_default() += 1;
                self.backdrop = Some(Backdrop { region, pm, key, from });
            }
            None => self.backdrop = None,
        }
    }

    /// Disable the fast path (the animation ended, or the scene changed underneath it).
    pub fn clear_backdrop(&mut self) { self.backdrop = None; }

    /// The backdrop target state for `region`: a fresh pixmap at org = region origin filled with
    /// the page background, then items[0..from] painted in stacking order (identical raster paths
    /// to a full frame — see damage.rs's org/PAD argument). None on a degenerate region.
    pub(crate) fn paint_prefix(&mut self, sc: &Scene, region: [i32; 4], from: usize) -> Option<Pixmap> {
        let (w, h) = ((region[2] - region[0]) as u32, (region[3] - region[1]) as u32);
        if w == 0 || h == 0 { return None; }
        let mut pm = Pixmap::new(w, h)?;
        let bg = sc.bg;
        pm.fill(Color::from_rgba8(bg[0] as u8, bg[1] as u8, bg[2] as u8, 255));
        let outer = std::mem::replace(&mut self.pm, pm);
        let outer_org = self.org;
        self.org = (region[0], region[1]);
        // FX27d: the prefix pixmap is CACHED — it must be the whole prefix wherever it is later
        // composited, never the part a band-limited pass happened to need.
        let outer_band = self.band.take();
        self.paint_items_range(sc, Some(region), 0, from.min(sc.items.len()));
        self.band = outer_band;
        self.org = outer_org;
        pm = std::mem::replace(&mut self.pm, outer);
        Some(pm)
    }

    /// Grow the stored region to cover `p` and repaint the prefix from `sc`. The frame that
    /// triggered it stays byte-exact either way (on failure the caller falls back to a plain
    /// region paint of the same scene).
    pub(crate) fn backdrop_grow(&mut self, sc: &Scene, b: &mut Backdrop, p: [i32; 4]) -> bool {
        let region = clamp_region([
            b.region[0].min(p[0]), b.region[1].min(p[1]),
            b.region[2].max(p[2]), b.region[3].max(p[3]),
        ]);
        let from = b.from;
        let key = prefix_key(sc, from);
        match self.paint_prefix(sc, region, from) {
            Some(pm) => {
                *self.stats.entry("backdrop_rebuild").or_default() += 1;
                *b = Backdrop { region, pm, key, from };
                true
            }
            None => false,
        }
    }
}
