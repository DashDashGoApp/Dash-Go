// Budgeted render caches (plan T1 memory ceiling). Every Replay raster cache — glyph coverage, shaped
// placed runs, blurred shadow layers, SVG rasters, clip masks — carries a hard byte budget with
// deterministic LRU eviction (a global sequence clock, so eviction order never depends on hash order).
// Eviction is only a cost, never a look: every entry is a deterministic function of item content and
// placement settings, so an evicted entry rebuilds byte-identically on next use.
//
// Budgets (bytes), defaults: glyph 6 MiB + run 3 MiB + shadow 10 MiB + svg 1 MiB + mask 1 MiB +
// group 2 MiB + measure 2 MiB = 25 MiB worst case, keeping all render caches well under the plan's
// 25 MiB ceiling order (the kiosk's kill criterion is RSS > 80 MB; a full frame is 8.3 MB, so pm +
// base snapshot + budgets must leave real headroom).
//
// FX78: the shadow budget came down 12 -> 10 MiB. FX73 measured the whole shadow working set at
// 5 entries / 8 703 448 B (day popup 419 800 B, then the launcher's and the keyboard's three big
// layers), so 12 MiB was pure headroom. `tests/shadow_cache_occupancy.rs` sweeps the budget over the
// full surface set (three overlays + three Control pages, twice) and measures a per-build eviction
// count: 12 and 10 MiB hold every surface with ZERO evictions, 9 MiB and below evict the keyboard's
// own layers on every build (3 per build, 3.06 MB held of 8.70 MB wanted) — that is a re-blur per
// frame, not a one-off. 10 MiB (trim point 8.75 MiB) is the smallest swept budget that does not
// thrash; it saves 2 MiB of residency over the old value.
//
// FX54: the measurement budget was 0.5 MiB and the dashboard + popup + Control manager union did not
// fit it — `tests/measure_cache_occupancy.rs` measured 2583 evictions over one full rotation, with
// dashboard rebuilds evicting ~20-30 entries EVERY rebuild (the cache was thrashing on its own
// steady-state working set, and every eviction is a re-shape). At 1 MiB (owner approved +512 KiB)
// the same rotation evicts 414 times, all of them in the Control manager's open-Calendars steps, and
// every STEADY-STATE rebuild (dashboard, each Control page, each manager-open state) is eviction-free.
// The union itself is ~1.07 MiB (measured at an unconstrained 4 MiB budget: peak 1 123 648 B, zero
// evictions), so it still overshoots this budget's 7/8 trim point (896 KiB) when the manager opens —
// reported, not forced; 1 MiB is what the owner approved.
// Typical fixture usage is a small fraction of the budgets; the `prewarm_memory_footprint` bench test
// prints per-cache bytes. The only way `total` exceeds a budget is a single entry larger than it, and
// only transiently: an entry just inserted is immune to eviction until a newer insert replaces it
// (callers blit/index it immediately), and a lone oversized entry caps cache growth at itself.
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;

use tiny_skia::{Mask, Pixmap};

use super::measure::TextMetrics;
use super::textrun::{Placed, TextRun};
use super::GlyphImg;

/// Heap footprint of a cache value (raster bytes + a per-entry allocation allowance).
pub(crate) trait Cost {
    fn cost(&self) -> usize;
}
impl Cost for GlyphImg {
    fn cost(&self) -> usize { (self.2.max(0) as usize) * (self.3.max(0) as usize) + 64 }
}
impl Cost for Arc<TextRun> {
    fn cost(&self) -> usize { self.glyphs.len() * std::mem::size_of::<Placed>() + 128 }
}
impl Cost for Arc<TextMetrics> {
    fn cost(&self) -> usize { (self.caret.len() + self.boundaries.len()) * 8 + 96 }
}
impl Cost for Pixmap {
    fn cost(&self) -> usize { self.data().len() }
}
impl Cost for Option<Pixmap> {
    fn cost(&self) -> usize { match self { Some(p) => p.cost(), None => 64 } }
}

/// A clip mask over the canvas-clipped bounds (`bounds`) of its clip rect. Contents are
/// org-independent, so one entry serves full-frame paints and partial repaints alike (users map
/// target-local to screen coords). `fill_path(..., anti_alias=false)` on a rect path is a binary
/// span rasterizer, so the coverage is always an exact solid rectangle: `solid` holds it (16 bytes,
/// the raster is scanned once to derive and verify it). Only if verification ever failed is the
/// bitmap kept (`mask`).
///
/// `canvas` is the ANCHOR the entry was built against (`Replay::canvas` — the page for a frame or a
/// window paint, the target box for a region layer, `layers::build`). The entry is clipped to it, so
/// one entry is only valid for the canvas it was built for: the key is the clip rect alone, and a
/// page-sized clip inside a layer's short canvas would otherwise cache a mask that paints a fraction
/// of the frame (measured: the whole dashboard at `x >= 672`, a silent +6/channel wash anywhere the
/// frame kept the previous pixels instead). Consumers read `canvas` and rebuild on a mismatch.
pub(crate) struct MaskEntry {
    pub bounds: [i32; 4],
    pub solid: Option<[i32; 4]>,
    pub mask: Option<Mask>,
    pub canvas: [f32; 4],
}
impl Cost for MaskEntry {
    fn cost(&self) -> usize { match &self.mask { Some(m) => m.data().len() + 64, None => 64 } }
}

/// FX41 (R9): the three answers a clip-mask lookup has — `None` (the paint needs no mask: its clip
/// covers the whole canvas), `Key` (a cached mask for that clip rect), or `Refused` (the mask could
/// not be allocated). `Refused` is a SKIP, never an unwrap and never an unclipped paint: painting
/// without the mask bleeds outside an `overflow:hidden` box, and a panic kills the kiosk mid-frame.
pub(crate) enum ClipKey {
    None,
    Key([i32; 4]),
    Refused,
}

/// Measured working set on the fixtures (main + all three overlays prewarmed): glyphs 0.3 MiB,
/// runs 0.3 MiB, shadows ~6 MiB (the keyboard's big blur layers dominate), SVGs 0.2 MiB, masks ~0
/// (solid rects), measurements 0.6-0.7 MiB for the dashboard + popup + Control manager union (a
/// measured run costs its caret table: ~12 bytes per grapheme, and the union is ~1500 runs; the
/// FX26-era "~0" was the Calendars page alone).
/// The shadow budget is sized so prewarming day+launcher+keyboard never evicts a layer a first open
/// would need; masks are solid rects and cost nothing.
/// Per-cache byte budgets. Values below 1 are clamped; a budget smaller than a single entry means
/// that entry is rebuilt on every use (identical bytes, more time).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CacheBudgets {
    pub glyph_bytes: usize,
    pub run_bytes: usize,
    pub shadow_bytes: usize,
    pub svg_bytes: usize,
    pub mask_bytes: usize,
    /// group transform layers (render/group.rs): one layer per animated group
    pub group_bytes: usize,
    /// measured text runs (render/measure.rs): one entry per (text, stack, weight, px, ls).
    /// FX54: 1 MiB — at 0.5 MiB the dashboard's own steady-state rebuild evicted every build.
    /// FX74 (owner, Q74): 2 MiB — the Control Calendars manager's union (~1.07 MiB) fits too.
    pub measure_bytes: usize,
}
impl Default for CacheBudgets {
    fn default() -> Self {
        CacheBudgets { glyph_bytes: 6 << 20, run_bytes: 3 << 20, shadow_bytes: 10 << 20, svg_bytes: 1 << 20, mask_bytes: 1 << 20, group_bytes: 2 << 20, measure_bytes: 2 << 20 }
    }
}

pub(crate) struct Entry<V> {
    pub(crate) v: V,
    cost: usize,
    seq: u64,
}

/// FX100: the paint caches' key hasher. Every glyph of every frame probes the glyph cache, and every
/// text run probes the run cache — through std's SipHash-1-3, a DoS-resistant hash keyed per process
/// that the A53 pays ~20 cycles a word for. The keys here are the kiosk's own (glyph ids, sizes,
/// content hashes), never attacker-chosen, so the multiply-rotate Fx hash (rustc's own) is enough.
/// Output cannot change: a map's hasher decides bucket placement only, and eviction is by `seq`
/// (`trim`), never by iteration order — std already randomised that order per process.
#[derive(Default, Clone, Copy)]
pub(crate) struct FxHasher(u64);

const FX_SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;

impl FxHasher {
    #[inline]
    fn add(&mut self, w: u64) { self.0 = (self.0.rotate_left(5) ^ w).wrapping_mul(FX_SEED); }
}

impl std::hash::Hasher for FxHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut c = bytes.chunks_exact(8);
        for w in &mut c { self.add(u64::from_le_bytes(w.try_into().unwrap_or([0; 8]))); }
        let rest = c.remainder();
        if !rest.is_empty() {
            let mut b = [0u8; 8];
            b[..rest.len()].copy_from_slice(rest);
            self.add(u64::from_le_bytes(b) ^ ((rest.len() as u64) << 56));
        }
    }
    #[inline] fn write_u8(&mut self, i: u8) { self.add(i as u64); }
    #[inline] fn write_u16(&mut self, i: u16) { self.add(i as u64); }
    #[inline] fn write_u32(&mut self, i: u32) { self.add(i as u64); }
    #[inline] fn write_u64(&mut self, i: u64) { self.add(i); }
    #[inline] fn write_usize(&mut self, i: usize) { self.add(i as u64); }
    #[inline] fn finish(&self) -> u64 { self.0 }
}

pub(crate) type FxBuild = std::hash::BuildHasherDefault<FxHasher>;

/// FX102: one LRU candidate — `(sequence, key)`, ordered by the sequence ALONE (sequences are
/// unique, so the key never needs an order of its own).
pub(crate) struct Cand<K>(u64, K);
impl<K> PartialEq for Cand<K> { fn eq(&self, o: &Self) -> bool { self.0 == o.0 } }
impl<K> Eq for Cand<K> {}
impl<K> PartialOrd for Cand<K> { fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> { Some(self.cmp(o)) } }
impl<K> Ord for Cand<K> { fn cmp(&self, o: &Self) -> std::cmp::Ordering { o.0.cmp(&self.0) } } // min-heap

/// LRU by last-touch sequence number. Evicting to 7/8 of budget amortises the victim scans.
pub(crate) struct BudgetCache<K, V> {
    pub map: HashMap<K, Entry<V>, FxBuild>,
    /// FX102: lazy LRU order — every live key has at least one candidate whose sequence is <= its
    /// entry's current one (a hit only bumps the entry; `trim` re-files a stale candidate when it
    /// surfaces). See `trim`.
    lru: std::collections::BinaryHeap<Cand<K>>,
    pub budget: usize,
    pub evictions: usize,
    pub name: &'static str,
    total: usize,
    seq: u64,
    /// FX41 (R6): the entry the last `touch_or_build` inserted — `trim_after_use` protects it, the
    /// same exemption `insert` gives its own key.
    fresh: Option<K>,
}

impl<K: Eq + Hash + Clone, V: Cost> BudgetCache<K, V> {
    pub fn new(budget: usize, name: &'static str) -> Self {
        BudgetCache { map: HashMap::default(), lru: Default::default(), budget: budget.max(1), evictions: 0, name, total: 0, seq: 0, fresh: None }
    }
    pub fn set_budget(&mut self, b: usize) {
        self.budget = b.max(1);
        self.trim(None);
    }
    pub fn bytes(&self) -> usize { self.total }
    /// record a hit as most-recently-used; false = miss
    pub fn touch(&mut self, k: &K) -> bool {
        match self.map.get_mut(k) {
            Some(e) => { self.seq += 1; e.seq = self.seq; true }
            None => false,
        }
    }
    /// FX47: lookup-and-mark-most-recently-used with ONE map probe, handing back a CLONE of the
    /// value (the measurement cache holds `Arc`s, so a hit is a refcount bump).
    ///
    /// `touch` followed by `map[&key]` hashes the key twice per hit, and `measure_cached` is on the
    /// path of every text run of every build. Same LRU effect as `touch` on a hit (one seq bump,
    /// none on a miss, exactly like `touch`), same eviction order.
    pub fn get_touched(&mut self, k: &K) -> Option<V>
    where
        V: Clone,
    {
        let e = self.map.get_mut(k)?;
        self.seq += 1;
        e.seq = self.seq;
        Some(e.v.clone())
    }
    /// Insert and make the entry most-recently-used. The new entry is exempt from eviction (its caller
    /// blits/indexes it immediately after building); the rest is trimmed to 7/8 of budget around it.
    pub fn insert(&mut self, k: K, v: V) {
        if let Some(old) = self.map.remove(&k) { self.total -= old.cost; }
        let cost = v.cost();
        self.seq += 1;
        self.total += cost;
        self.map.insert(k.clone(), Entry { v, cost, seq: self.seq });
        self.file(self.seq, k.clone());
        self.trim(Some(&k));
    }
    /// Look up-and-maybe-build with ONE map probe: a hit is touched (MRU) and returned, a miss runs
    /// `build`, inserts the result and returns it. FX41 (R6): the glyph path used to probe the same
    /// key twice per glyph per frame (`touch` for hit/miss, then `map[&key]` for the pixels).
    ///
    /// The borrower holds `&V`, so the trim cannot run inside: call [`trim_after_use`] once the
    /// value is consumed. It evicts to 7/8 of budget protecting the entry just built — exactly the
    /// exemption `insert` gives its own key (the caller is about to use it).
    pub fn touch_or_build<F: FnOnce() -> V>(&mut self, k: K, build: F) -> (&V, bool) {
        self.seq += 1;
        let seq = self.seq;
        use std::collections::hash_map::Entry as E;
        let (e, hit) = match self.map.entry(k.clone()) {
            E::Occupied(mut o) => { o.get_mut().seq = seq; (o.into_mut(), true) }
            E::Vacant(slot) => {
                let v = build();
                let cost = v.cost();
                self.total += cost;
                self.fresh = Some(k.clone());
                self.lru.push(Cand(seq, k)); // `file`'s push; the compaction waits for the trim
                (slot.insert(Entry { v, cost, seq }), false)
            }
        };
        (&e.v, hit)
    }

    /// Trim after [`touch_or_build`](Self::touch_or_build) — a hit changes nothing (no call needed,
    /// but it is harmless), an insert evicts to 7/8 of budget around the entry just built.
    pub fn trim_after_use(&mut self) {
        if let Some(k) = self.fresh.take() { self.trim(Some(&k)); }
        self.compact();
    }
    pub fn remove(&mut self, k: &K) -> Option<V> {
        let e = self.map.remove(k)?;
        self.total -= e.cost;
        self.compact();
        Some(e.v)
    }
    pub fn clear(&mut self) { self.map.clear(); self.lru.clear(); self.total = 0; }

    /// FX102: file a candidate, compacting the heap when dead candidates (removed keys, superseded
    /// sequences) outnumber the live entries — a cache that never trims must not grow its heap
    /// forever. Compaction re-files every live key at its CURRENT sequence: the invariant holds.
    fn file(&mut self, seq: u64, k: K) {
        self.lru.push(Cand(seq, k));
        self.compact();
    }
    fn compact(&mut self) {
        if self.lru.len() > 2 * self.map.len() + 64 {
            self.lru = self.map.iter().map(|(k, e)| Cand(e.seq, k.clone())).collect();
        }
    }

    /// Evict to 7/8 of budget, LOWEST sequence first (deterministic LRU) — the same victims in the
    /// same order as FX41's sort and the original scan (`cache_tests` holds both as oracles).
    ///
    /// FX102: the victims come off a lazy min-heap instead of a sort of the WHOLE map. Once a cache
    /// sits at its budget every insert trims (the trigger and the target are both 7/8), and FX41's
    /// pass collected, cloned and sorted every key to evict one or two — 3.5x the cost of the fit
    /// search itself on a full measure cache (`bench_msg_rotation::pool_wide_warm_gate`). Popping the
    /// smallest candidate is exact: every live key keeps a candidate at or below its current
    /// sequence, so a candidate that still MATCHES its entry is the global minimum (sequences are
    /// unique); one that does not is re-filed at the entry's current sequence; one whose key is gone
    /// is dropped. The protected key is set aside and re-filed after.
    fn trim(&mut self, protect: Option<&K>) {
        let target = self.budget - self.budget / 8;
        if self.total <= target { return; }
        let mut held = None;
        while self.total > target {
            let Some(Cand(s, k)) = self.lru.pop() else { break };
            let Some(e) = self.map.get(&k) else { continue };
            if e.seq != s {
                self.lru.push(Cand(e.seq, k));
                continue;
            }
            if protect.is_some_and(|p| *p == k) { held = Some(Cand(s, k)); continue; }
            if let Some(e) = self.map.remove(&k) { self.total -= e.cost; self.evictions += 1; }
        }
        if let Some(c) = held { self.lru.push(c); }
    }
}

#[cfg(test)]
#[path = "cache_tests.rs"]
mod cache_tests;