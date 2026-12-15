// Damage (plan T1 `frame`): what changed between two scenes, and repainting only that.
// Correctness bar (gate T1(b) + oracle): full(old) → repaint(new, diff_damage(old, new)) is byte-identical
// to full(new). A partial repaint paints into a region-sized pixmap at an integer origin (Replay::org).
// All diffing runs on the items' precomputed content hashes — nothing is serialized in the frame loop.
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Arc;

use tiny_skia::*;

use super::scene::{Item, Scene, H, W};
use super::{backdrop, Replay};

pub(crate) const PAD: i32 = 8;

/// The keys are already 64-bit content hashes: use them as-is.
#[derive(Default)]
pub(crate) struct IdHasher(u64);
impl Hasher for IdHasher {
    fn finish(&self) -> u64 { self.0 }
    fn write(&mut self, b: &[u8]) { for &x in b { self.0 = self.0.rotate_left(8) ^ x as u64; } }
    fn write_u64(&mut self, v: u64) { self.0 = v; }
}
type ByHash<V> = HashMap<u64, V, BuildHasherDefault<IdHasher>>;

/// item hash → multiplicity
fn counts(sc: &Scene) -> ByHash<i32> {
    let mut m = ByHash::with_capacity_and_hasher(sc.items.len(), Default::default());
    for it in &sc.items { *m.entry(it.hash).or_default() += 1; }
    m
}

pub(crate) fn int_rect(b: [f32; 4]) -> Option<[i32; 4]> {
    let r = [b[0].floor() as i32, b[1].floor() as i32, b[2].ceil() as i32, b[3].ceil() as i32];
    (r[2] > r[0] && r[3] > r[1]).then_some(r)
}

/// Merge rects that overlap or sit within `gap` px; fewer, larger presents beat many slivers.
pub(crate) fn merge(v: Vec<[i32; 4]>, gap: i32) -> Vec<[i32; 4]> { merge_gap(v, gap) }

/// The one merge in the crate (FX41/F7). `gap` px of tolerance: `a` and `b` join when their boxes
/// are within `gap` of each other on BOTH axes, so `gap = 0` is "touch or overlap" (`kiosk::fgeom`,
/// the fade steps) and `gap = -1` is strict overlap (`kiosk::layers`' region damage).
///
/// Result: a set with NO two rects related, each input rect inside some output rect, and — because a
/// merged bounding box can reach a rect that neither member reached — closed under that absorption
/// too (`components` repeated until a pass merges nothing). The base form was the same closure by
/// brute force: it restarted an O(n²) pairwise scan after every single merge, so a list collapsing
/// to one rect walked the list n times, and `diff_damage`/`present_set` merge on every frame. The
/// partition can differ from the base's (which pairs get merged first is order luck); the coverage
/// contract cannot — every input rect still lands inside an output rect, and the pixel gates
/// (`damage`, `fx23`, `fx27`, `prewarm`) hold the frames byte-identical.
pub(crate) fn merge_gap(mut v: Vec<[i32; 4]>, gap: i32) -> Vec<[i32; 4]> {
    loop {
        let n = v.len();
        let next = components(&v, gap);
        if next.len() == n { return next; } // nothing merged this pass: no two rects relate
        v = next;
    }
}

/// ONE pass: the bounding box of every connected component of the pairwise relation, in
/// first-member input order. One sweep over the rects sorted by left edge — a pair whose left edges
/// are further apart than `gap` can never relate, so the inner loop stops there.
fn components(v: &[[i32; 4]], gap: i32) -> Vec<[i32; 4]> {
    let n = v.len();
    if n < 2 { return v.to_vec(); }
    // union-find over the pairwise relation (paths are compressed on the way out)
    fn find(p: &mut [u32], mut x: u32) -> u32 {
        while p[x as usize] != x { p[x as usize] = p[p[x as usize] as usize]; x = p[x as usize]; }
        x
    }
    let mut parent: Vec<u32> = (0..n as u32).collect();
    let mut order: Vec<u32> = (0..n as u32).collect();
    order.sort_by_key(|&i| (v[i as usize][0], v[i as usize][1]));
    for a in 0..n {
        let ra = v[order[a] as usize];
        for b in a + 1..n {
            let rb = v[order[b] as usize];
            if rb[0] > ra[2].saturating_add(gap) { break; }
            if rb[1] > ra[3].saturating_add(gap) || rb[3] < ra[1].saturating_sub(gap) { continue; }
            // parent is indexed by INPUT position, the sweep walks `order`
            let (x, y) = (find(&mut parent, order[a]), find(&mut parent, order[b]));
            if x != y { parent[y as usize] = x; }
        }
    }
    // one bounding box per component, emitted in first-member input order
    let (mut out, mut slot): (Vec<[i32; 4]>, Vec<Option<usize>>) = (vec![], vec![None; n]);
    for i in 0..n {
        let root = find(&mut parent, i as u32) as usize;
        match slot[root] {
            Some(s) => {
                let r = v[i];
                let o = &mut out[s];
                o[0] = o[0].min(r[0]); o[1] = o[1].min(r[1]); o[2] = o[2].max(r[2]); o[3] = o[3].max(r[3]);
            }
            None => { slot[root] = Some(out.len()); out.push(v[i]); }
        }
    }
    out
}

/// Damage rects between two scenes: bounds of every item present in one but not the other (multiset diff
/// on the item hash), merged. A page background change damages the whole frame.
pub fn diff_damage(old: &Scene, new: &Scene) -> Vec<[i32; 4]> {
    if old.bg_raw != new.bg_raw { return vec![[0, 0, W as i32, H as i32]]; }
    let mut count: ByHash<(i32, [f32; 4])> = ByHash::with_capacity_and_hasher(old.items.len() + 16, Default::default());
    for it in &old.items { count.entry(it.hash).or_insert((0, it.bbox)).0 += 1; }
    for it in &new.items { count.entry(it.hash).or_insert((0, it.bbox)).0 -= 1; }
    let rects: Vec<[i32; 4]> = count.values().filter(|(n, _)| *n != 0).filter_map(|(_, b)| int_rect(*b)).collect();
    merge(rects, 8)
}

impl Replay {
    /// The message fade's cached lane: paint `rect`'s padded region of `sc` with the item indices
    /// in `skip` held back, into a region-sized pixmap whose screen origin is the padded rect.
    /// The pixels are exactly what `repaint(sc_without_skip, &[rect])` leaves inside `rect`.
    ///
    /// `None` when the cache cannot be byte-identical: a skipped item carries a group transform,
    /// or an item that paints AFTER the last skipped one touches the region (painting it under the
    /// cached text instead of over it would change pixels). The caller then keeps `repaint`.
    pub fn region_layer(&mut self, sc: &Scene, rect: [i32; 4], skip: &[usize]) -> Option<([i32; 4], Pixmap)> {
        let last = *skip.last()?;
        if skip.iter().any(|&i| !sc.items[i].xf.is_identity()) { return None; }
        let r = [rect[0].max(0), rect[1].max(0), rect[2].min(W as i32), rect[3].min(H as i32)];
        if r[2] <= r[0] || r[3] <= r[1] { return None; }
        let p = [(r[0] - PAD).max(0), (r[1] - PAD).max(0), (r[2] + PAD).min(W as i32), (r[3] + PAD).min(H as i32)];
        let hits = |b: [f32; 4]| !(b[2] <= p[0] as f32 || b[0] >= p[2] as f32 || b[3] <= p[1] as f32 || b[1] >= p[3] as f32);
        if sc.items[last + 1..].iter().any(|it| hits(it.bbox)) { return None; }
        let (pw, ph) = ((p[2] - p[0]) as u32, (p[3] - p[1]) as u32);
        let mut region = Pixmap::new(pw, ph)?;
        let bg = sc.bg;
        region.fill(Color::from_rgba8(bg[0] as u8, bg[1] as u8, bg[2] as u8, 255));
        let full = std::mem::replace(&mut self.pm, region);
        self.org = (p[0], p[1]);
        self.paint_items_range_skip(sc, Some(p), 0, sc.items.len(), skip);
        self.org = (0, 0);
        region = std::mem::replace(&mut self.pm, full);
        Some((p, region))
    }

    /// The message fade's per-step paint: restore the PREVIOUS step's dirty band of the lane
    /// region from the cached `bg`, then paint `items` (the animated variants, in paint order)
    /// straight into the frame. Byte-identical to `repaint` of the scene the variants belong to:
    /// same background pixels, same items, same order — only the untouched band is no longer
    /// memcpied twice. `prev` (screen coords, None right after the cache was built — that step
    /// restores the full `rect`) is what the previous step painted; the return is this step's
    /// dirty band (item bboxes ∩ `rect` ∩ `p`) to restore next step. No scratch target is needed:
    /// item runs clip to the lane rect, so a direct paint cannot touch the padded margin either.
    /// FX103: `ink` (the fade cache's slot) paints the items from per-step tables when it can
    /// (`render::fadeink`); `None`, or any precondition miss, blits them exactly as before.
    pub fn paint_layer(&mut self, p: [i32; 4], rect: [i32; 4], bg: &Pixmap, prev: Option<[i32; 4]>, items: &[&Arc<Item>], ink: Option<&mut super::fadeink::InkSlot>) -> [i32; 4] {
        // FX12 attribution probe (counters accumulate only when FX12_ARM is set).
        let fx12 = FX12_ARM.load(std::sync::atomic::Ordering::Relaxed);
        let t0 = std::time::Instant::now();
        let stride = self.pm.width() as usize;
        let pw = (p[2] - p[0]) as usize;
        let rs = |r: [i32; 4]| [r[0].max(p[0]).max(0), r[1].max(p[1]).max(0), r[2].min(p[2]).min(W as i32), r[3].min(p[3]).min(H as i32)];
        let mut d = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        for it in items {
            let b = rs([it.bbox[0].floor() as i32, it.bbox[1].floor() as i32, it.bbox[2].ceil() as i32, it.bbox[3].ceil() as i32]);
            if b[2] <= b[0] || b[3] <= b[1] { continue; }
            d = [d[0].min(b[0]), d[1].min(b[1]), d[2].max(b[2]), d[3].max(b[3])];
        }
        let dirty = rs(d);
        let dirty = if dirty[2] > dirty[0] && dirty[3] > dirty[1] { Some(dirty) } else { None };
        // restore the previous band (or the full rect on a cold step) from bg
        let restore = prev.filter(|r| r[2] > r[0] && r[3] > r[1]).unwrap_or(rs(rect));
        {
            let (dst, src) = (self.pm.data_mut(), bg.data());
            let w4 = (restore[2] - restore[0]) as usize * 4;
            for y in restore[1]..restore[3] {
                let o = (y as usize * stride + restore[0] as usize) * 4;
                let so = ((y - p[1]) as usize * pw + (restore[0] - p[0]) as usize) * 4;
                dst[o..o + w4].copy_from_slice(&src[so..so + w4]);
            }
        }
        let t1 = std::time::Instant::now();
        if !ink.is_some_and(|s| self.fade_ink(s, p, restore, bg, items)) { for it in items { self.paint_one(it); } } // org is (0,0): a frame-direct paint
        let t2 = std::time::Instant::now();
        if fx12 {
            FX12_RESTORE.fetch_add(t1.duration_since(t0).as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
            FX12_ITEMS.fetch_add(t2.duration_since(t1).as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
            FX12_STEPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        dirty.unwrap_or([0, 0, 0, 0])
    }

    /// Repaint only `rects` of the current frame from `sc` (background + every item touching each rect).
    /// With a backdrop armed (backdrop.rs) the static prefix (bg + items[0..from]) is copied from the
    /// cache instead of re-painted — byte-identical; the animated groups and everything stacking
    /// after them still paint per frame, in order.
    ///
    /// CULL CONTRACT (FX27c): an item is skipped only when `it.bbox` misses the PADDED rect, and a
    /// bbox is a SUPERSET of the ink it describes — `scene::compute_bbox` pads a text run by its
    /// glyph pad and a box/svg/img by 1 px (plus a shadow's reach), and `popscroll::shift` keeps
    /// that true for a translated item. Every cull here (and in `overpaint::window_paint`,
    /// `diff_damage`) is sound ONLY under that contract: a bbox that lies above its ink silently
    /// drops ink the full paint shows — that was FX27's last 98 px, where a shifted icon's bbox
    /// bottom sat 5 px above the band being repaired.
    pub fn repaint(&mut self, sc: &Scene, rects: &[[i32; 4]]) {
        let bg = sc.bg;
        // FX64: the rects an OPEN SURFACE replaces opaquely after this pass (see
        // `kiosk::overpaint::occluded`) cannot reach a pixel from the base raster — dropped here, and
        // only here: the damage list the caller keeps presenting and blitting is untouched.
        let cut = super::boxstat::cut_rects(rects);
        let rects: &[[i32; 4]] = cut.as_deref().unwrap_or(rects);
        let mut bd = self.backdrop.take();
        // FX41 (R5): the prefix identity is one O(items) hash over the scene — compute it ONCE per
        // repaint, never once per damage rect (a 20-rect step paid 20 full prefix hashes). The scene
        // and `from` cannot change inside the loop, so a rebuild by `backdrop_grow` keeps this key.
        let bd_key = bd.as_ref().map(|b| backdrop::prefix_key(sc, b.from));
        for &r in rects {
            let r = [r[0].max(0), r[1].max(0), r[2].min(W as i32), r[3].min(H as i32)];
            if r[2] <= r[0] || r[3] <= r[1] { continue; }
            // paint with a margin: the rasterizer clips paths at the target edge, which nudges AA on the
            // boundary column — only the interior is copied back. (Group layer blits are org-stable by
            // construction: see group.rs blit_layer.)
            let p = [(r[0] - PAD).max(0), (r[1] - PAD).max(0), (r[2] + PAD).min(W as i32), (r[3] + PAD).min(H as i32)];
            let (pw, ph) = ((p[2] - p[0]) as u32, (p[3] - p[1]) as u32);
            let stride = self.pm.width() as usize * 4;
            let mut fast = false;
            let mut stale = false;
            if let Some(b) = bd.as_mut() {
                let hit = bd_key == Some(b.key) && backdrop::contains(b.region, p);
                if hit || self.backdrop_grow(sc, b, p) {
                    // copy the cached prefix window over the whole padded rect into the REUSED
                    // scratch target (bytes inside r are equal to a direct region paint — see
                    // backdrop.rs); then composite items[from..] over it. The scratch is exactly
                    // p-sized, so every raster path through the target matches the fresh-alloc one.
                    if self.scratch.width() != pw || self.scratch.height() != ph {
                        // FX41 (R9): a region target the frame cannot allocate skips this rect
                        // (logged once); the frame keeps its last pixels there.
                        let Some(pm) = Pixmap::new(pw, ph) else { super::fast::log_skip("repaint region"); continue };
                        self.scratch = pm;
                    }
                    let (bs, rs) = (b.pm.width() as usize * 4, pw as usize * 4);
                    let (sx, sy) = ((p[0] - b.region[0]) as usize, (p[1] - b.region[1]) as usize);
                    let c0 = self.stats_on.then(std::time::Instant::now);
                    {
                        let (src, dst) = (b.pm.data(), self.scratch.data_mut());
                        for y in 0..ph as usize {
                            let (so, dp) = ((sy + y) * bs + sx * 4, y * rs);
                            dst[dp..dp + rs].copy_from_slice(&src[so..so + rs]);
                        }
                    }
                    if let Some(c0) = c0 { *self.stats.entry("bd_copy").or_default() += c0.elapsed().as_micros() as usize; }
                    let from = b.from;
                    std::mem::swap(&mut self.pm, &mut self.scratch); // self.pm = the region target
                    self.org = (p[0], p[1]);
                    let c1 = self.stats_on.then(std::time::Instant::now);
                    self.paint_items_range(sc, Some(p), from, sc.items.len());
                    if let Some(c1) = c1 { *self.stats.entry("bd_after").or_default() += c1.elapsed().as_micros() as usize; }
                    self.org = (0, 0);
                    std::mem::swap(&mut self.pm, &mut self.scratch); // scratch holds the painted region
                    let (src, dst) = (self.scratch.data(), self.pm.data_mut());
                    let w = (r[2] - r[0]) as usize * 4;
                    for y in r[1]..r[3] {
                        let o = y as usize * stride + r[0] as usize * 4;
                        let so = (y - p[1]) as usize * rs + (r[0] - p[0]) as usize * 4;
                        dst[o..o + w].copy_from_slice(&src[so..so + w]);
                    }
                    *self.stats.entry("backdrop_hit").or_default() += 1;
                    fast = true;
                } else { stale = true; } // degenerate rebuild target: drop the cache, paint plain
            }
            if stale { bd = None; }
            if !fast {
                // FX41 (R1): the region target is the REUSED `scratch` — damage-driven repaints run
                // at near-identical dims, so the per-rect Pixmap::new + zero-fill + free was pure
                // waste. Dims equal the padded rect p exactly, so every raster path through the
                // target (and therefore every byte inside r) matches a fresh one; the background
                // fill below writes every pixel the zero-fill used to.
                if self.scratch.width() != pw || self.scratch.height() != ph {
                    let Some(pm) = Pixmap::new(pw, ph) else { super::fast::log_skip("repaint region"); continue };
                    self.scratch = pm;
                }
                self.scratch.fill(Color::from_rgba8(bg[0] as u8, bg[1] as u8, bg[2] as u8, 255));
                // paint into the region at an integer origin: no scissor mask, so raster paths match a full frame
                // (clip masks are cached in canvas coordinates, so they need no origin handling here)
                std::mem::swap(&mut self.pm, &mut self.scratch);
                self.org = (p[0], p[1]);
                self.paint_items(sc, Some(p));
                self.org = (0, 0);
                std::mem::swap(&mut self.pm, &mut self.scratch); // scratch holds the painted region
                let (src, dst) = (self.scratch.data(), self.pm.data_mut());
                let (w, rs) = ((r[2] - r[0]) as usize * 4, pw as usize * 4);
                for y in r[1]..r[3] {
                    let o = y as usize * stride + r[0] as usize * 4;
                    let so = (y - p[1]) as usize * rs + (r[0] - p[0]) as usize * 4;
                    dst[o..o + w].copy_from_slice(&src[so..so + w]);
                }
            }
        }
        self.backdrop = bd; // keep the (possibly grown/rebuilt, possibly dropped) cache armed
    }

    /// Move the current frame from `old` to `new`, painting as little as possible; returns the rects to present.
    /// Paths (all byte-identical to a full repaint of `new`):
    ///  1. `new` is the cached base (a popup closed) → restore the base snapshot;
    ///  2. `new` = `old` + items that all stack above every kept item (a popup/scrim opened) → snapshot `old`
    ///     as the base, paint only the added items over the frame;
    ///  3. otherwise → diff damage + partial repaint.
    pub fn update(&mut self, old: &Scene, new: &Scene) -> Vec<[i32; 4]> {
        // scenes with group transforms skip the overlay fast paths: added items of an overlay
        // suffix are painted individually there, without group compositing
        if !old.has_transform() && !new.has_transform() {
            if self.base.as_ref().is_some_and(|(base, _)| same_items(base, new)) {
                let (_, pm) = self.base.take().unwrap();
                let rects = damage_of_overlay(old, new);
                self.pm = pm;
                return rects;
            }
            if let Some(added) = overlay_suffix(old, new) {
                // keep an existing base if the overlay merely grew (e.g. keyboard over a popup)
                if self.base.is_none() { self.base = Some((old.clone(), self.pm.clone())); }
                let mut rects = vec![];
                for it in added {
                    self.paint_one(it);
                    if let Some(r) = int_rect(it.bbox) { rects.push(r); }
                }
                return merge(rects, 8);
            }
        }
        self.sync_base(new);
        let rects = diff_damage(old, new);
        self.repaint(new, &rects);
        rects
    }

    /// While an overlay is open, keep the base frame equal to "`new` without the overlay" (the clock keeps
    /// ticking under a popup). Drops the base if `new` no longer reads as base' + overlay-on-top.
    fn sync_base(&mut self, new: &Scene) {
        let Some((base_sc, _)) = &self.base else { return };
        if overlay_suffix(base_sc, new).is_some() { return; } // base unchanged; only the overlay moved
        // new base = everything up to the last item that already belonged to the base; what follows
        // (items absent from the base, stacked last) is the overlay
        let base_keys = counts(base_sc);
        let cut = new.items.iter().rposition(|it| base_keys.contains_key(&it.hash)).map_or(0, |i| i + 1);
        if cut == 0 || cut == new.items.len() { self.base = None; return; } // no recognisable base, or no overlay left
        let nb = new.with_items(new.items[..cut].to_vec());
        let (old_base, mut pm) = self.base.take().unwrap();
        let rects = diff_damage(&old_base, &nb);
        std::mem::swap(&mut self.pm, &mut pm);
        self.repaint(&nb, &rects);
        std::mem::swap(&mut self.pm, &mut pm);
        self.base = Some((nb, pm));
    }
}

/// If `new` equals `old` plus items that all paint after every item of `old`, return those items in paint order.
fn overlay_suffix<'a>(old: &Scene, new: &'a Scene) -> Option<Vec<&'a Arc<Item>>> {
    if old.bg_raw != new.bg_raw || new.items.len() <= old.items.len() { return None; }
    let mut have = counts(old);
    let mut added = vec![];
    for it in &new.items {
        match have.get_mut(&it.hash) {
            Some(n) if *n > 0 => { if !added.is_empty() { return None; } *n -= 1; }
            _ => added.push(it),
        }
    }
    (have.values().all(|n| *n == 0) && !added.is_empty()).then_some(added)
}

/// Present rects when leaving an overlay: the bounds of items in `old` that `new` lacks.
fn damage_of_overlay(old: &Scene, new: &Scene) -> Vec<[i32; 4]> {
    let rects = diff_damage(old, new);
    if rects.is_empty() { vec![[0, 0, W as i32, H as i32]] } else { rects }
}

/// Same page background and the same multiset of items (order-insensitive; paint order is derived).
fn same_items(a: &Scene, b: &Scene) -> bool {
    if a.bg_raw != b.bg_raw || a.items.len() != b.items.len() { return false; }
    if a.same_as(b) { return true; }
    let mut m = counts(a);
    for it in &b.items { *m.entry(it.hash).or_default() -= 1; }
    m.values().all(|n| *n == 0)
}

// FX12 attribution counters (µs summed over steps; FX12_ARM is set by the fade profiler).
pub static FX12_ARM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub static FX12_RESTORE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static FX12_ITEMS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static FX12_STEPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(test)]
#[path = "merge_tests.rs"]
mod merge_tests;
