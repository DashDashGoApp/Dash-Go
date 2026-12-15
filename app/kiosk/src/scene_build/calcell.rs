//! FX31b — the calendar cell ITEM-RUN cache, keyed by the cell's data identity.
//!
//! FX31a measured the calendar section's rebuild on the dirty set
//! `[calendar,clock,agenda,weather,chrome]` and rejected the obvious per-CHIP HEIGHT memo (no gain,
//! +7–10 % on a full rebuild). This module is the shape FX31a proposed instead: the whole item run
//! of one day cell (`Box`/`Text`/`Svg` items, in paint order) remembered under a key that is a
//! TOTAL function of what that run is made of:
//!
//! * the cell's PLAN entry (`rows[ri].cells[ci]`, hashed whole — the day number, the week number,
//!   the weather chip's `<b>{hi}°</b>/{lo}°` text, every candidate event's classes/kids/colour),
//!   so any change of text inside the cell — including one that keeps the event count equal — is a
//!   different key;
//! * the cell's date and the pinned "today" (the uid mark and `today` chrome ride them);
//! * its geometry: the cell box, the `evlist` box relative to the cell, the row height, the tier's
//!   `cell_head`/`lane_step`, the viewport width (the `max-width:1500px` block layout);
//! * its resolved typography (`CalType`) and the STYLE TABLE identity (a theme swap substitutes the
//!   table's paint values without moving any data fingerprint);
//! * the clamp/fit ANSWERS (`cal_clamp` heights, `cal_fit`'s `vis`/`more_text`) — they are inputs to
//!   the run's geometry, so folding them in makes a measurement change (fonts!) a miss, never a
//!   stale run;
//! * the seasonal-decor resolution for this cell (mode + the art index the plan placed), since the
//!   decal is an item inside the cell;
//! * the week row's own owner key and the cell's column: the row's paint and the style remap
//!   (`rowkeys`) are row-kind/index sensitive, and the cell's paint style resolves through the
//!   built DOM path.
//!
//! What the key deliberately does NOT cover is the item's POSITION-independence: a cached run is
//! only ever served for the SAME cell of the SAME week row, and served VERBATIM (same `Arc`s, same
//! owner keys, same absolute clip). That is what makes the reuse provably pixel-identical: on a hit
//! every field of every item — rects, clip, text, owner, content hash — is the value a cold build
//! would produce, because nothing about them depends on anything outside the key. Translation-based
//! reuse (a day cell that MOVED to another column) is therefore NOT attempted: CSS fractional
//! tracks make the translated rect differ from the cold build's by up to an ulp, which can flip an
//! anti-aliased edge, and this chunk's gate is a painted-frame hash. The measured cost of that
//! choice is in the FINAL ANSWER (the day-rollover arm).
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use serde_json::Value;

use crate::data::caltype::CalType;
use crate::layout::calendar::cal_fit::CellFit;
use crate::render::Item;
use crate::visual::styles::StyleTable;

use super::{calprof, Builder};

/// One cell's remembered run: the items exactly as the pass that built them produced them.
struct Entry {
    items: Vec<Arc<Item>>,
}

/// Everything one cell's run is a function of (see the module header). Borrowed, built per cell.
pub struct KeyIn<'a> {
    /// The plan's cell value (`rows[ri].cells[ci]`).
    pub cell: &'a Value,
    /// The cell's own date (ms) and the pinned "today" (ms) — the uid mark and `today` chrome.
    pub cell_day: i64,
    pub today: i64,
    /// The week row's owner key (row kind/id move the row's paint and the style remap) and the
    /// cell's column index inside it.
    pub row_key: &'a str,
    pub ci: usize,
    /// The cell box and the `evlist` box relative to it, plus the row/tier geometry.
    pub cell_rect: [f64; 4],
    pub evlist_rel: [f64; 4],
    pub rh: f64,
    pub row_w: f64,
    pub tier: &'a str,
    pub vw: f64,
    /// The pass's resolved chip typography and the style table's identity.
    pub cal: &'a CalType,
    pub table_fp: u64,
    /// The seasonal decor: the resolved mode key and the art index placed in THIS cell (if any).
    pub decor_mode: &'a str,
    pub decor_art: Option<u32>,
    /// The clamp/fit answers the run's geometry consumes.
    pub heights: &'a [f64],
    pub fit: &'a CellFit,
    /// The clip every item of the run was built under (the scroll port's box, in screen px).
    pub outer_clip: [f32; 4],
}

/// A fingerprint of the paint table a pass resolves from. A theme switch substitutes the table
/// (same data, different paint), and `DashboardBuilder::invalidate` also clears this cache — this
/// is the belt to that brace.
pub fn table_fp(t: &StyleTable) -> u64 {
    let mut h = DefaultHasher::new();
    t.profile.hash(&mut h);
    t.theme.hash(&mut h);
    t.engine.hash(&mut h);
    t.viewport.hash(&mut h);
    t.elements.len().hash(&mut h);
    t.vars.len().hash(&mut h);
    h.finish()
}

/// The cell's data identity (see the module header for the field-by-field contract).
pub fn key(k: &KeyIn<'_>) -> u64 {
    let mut h = DefaultHasher::new();
    k.cell.hash(&mut h);
    k.cell_day.hash(&mut h);
    k.today.hash(&mut h);
    k.row_key.hash(&mut h);
    k.ci.hash(&mut h);
    k.cell_rect.iter().for_each(|x| x.to_bits().hash(&mut h));
    k.evlist_rel.iter().for_each(|x| x.to_bits().hash(&mut h));
    k.rh.to_bits().hash(&mut h);
    k.row_w.to_bits().hash(&mut h);
    k.tier.hash(&mut h);
    k.vw.to_bits().hash(&mut h);
    k.cal.size_offset.to_bits().hash(&mut h);
    (k.cal.weight as i64).hash(&mut h);
    k.cal.stack.hash(&mut h);
    k.table_fp.hash(&mut h);
    k.decor_mode.hash(&mut h);
    k.decor_art.hash(&mut h);
    k.heights.iter().for_each(|x| x.to_bits().hash(&mut h));
    k.fit.vis.hash(&mut h);
    k.fit.more_text.hash(&mut h);
    k.fit.more_hidden.hash(&mut h);
    k.fit.offset.to_bits().hash(&mut h);
    k.outer_clip.iter().for_each(|x| x.to_bits().hash(&mut h));
    h.finish()
}

/// How many cell runs to keep. The dashboard shows 35 cells (5–7 week rows × 7); a day rollover and
/// a week scroll each present a fresh set, so the working set is 2–3 grids wide.
const CAP: usize = 288;

/// The per-cell item-run cache. One per `DashboardBuilder`, so it survives a refresh and dies with
/// the builder (the whole-page `build_dashboard` path never uses it: a cold builder starts empty).
pub struct CellCache {
    /// FX31c: the per-cell PLAN cache that feeds this one (a plan hit hands the item key
    /// byte-identical input, so both levels hit together). It lives here so the two levels share
    /// one lifetime: `clear` (a theme switch) and the builder's death drop both.
    pub plans: crate::layout::calendar::cal_plan::PlanCache,
    map: HashMap<u64, Entry>,
    /// Insertion order, for the FIFO eviction (a refresh re-inserts every cell it rebuilds, so the
    /// live grid is always the newest `cap` entries).
    ring: VecDeque<u64>,
}

impl Default for CellCache {
    fn default() -> Self {
        CellCache { plans: crate::layout::calendar::cal_plan::PlanCache::new(), map: HashMap::new(), ring: VecDeque::new() }
    }
}

impl CellCache {
    pub fn new() -> CellCache {
        CellCache::default()
    }

    /// Forget every run (the theme changed, or the caller wants a cold pass).
    pub fn clear(&mut self) {
        self.map.clear();
        self.ring.clear();
        self.plans.clear();
    }

    /// Serve the run remembered under `key` into `b`, verbatim. `false` = no entry: rebuild.
    pub fn serve(&mut self, key: u64, b: &mut Builder) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        LOOKUPS.fetch_add(1, Relaxed);
        if !enabled() {
            return false;
        }
        let Some(e) = self.map.get(&key) else { return false };
        HITS.fetch_add(1, Relaxed);
        for it in &e.items {
            b.push_raw(it.clone());
        }
        true
    }

    /// Remember the run `items` just produced under `key`.
    pub fn store(&mut self, key: u64, items: &[Arc<Item>]) {
        if items.is_empty() || !enabled() {
            return;
        }
        if self.map.insert(key, Entry { items: items.to_vec() }).is_none() {
            self.ring.push_back(key);
            while self.ring.len() > CAP {
                if let Some(old) = self.ring.pop_front() {
                    self.map.remove(&old);
                }
            }
        }
    }

    /// Diagnostic: how many cell runs are remembered.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// Process-wide cache counters (`serve` calls, hits) — the gate's non-vacuity evidence: a gate that
/// passes because nothing was ever served proves nothing.
static LOOKUPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static HITS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// `false` turns the cache into the base path (every cell rebuilt): the bench's A/B switch, so the
/// before/after numbers come from ONE binary in one process rather than two builds.
static OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Enable/disable the cache for this thread's process (bench A/B; ships enabled).
pub fn set_enabled(on: bool) {
    OFF.store(!on, std::sync::atomic::Ordering::Relaxed);
}

fn enabled() -> bool {
    !OFF.load(std::sync::atomic::Ordering::Relaxed)
}

/// `(lookups, hits)` since the process started.
pub fn stats() -> (u64, u64) {
    use std::sync::atomic::Ordering::Relaxed;
    (LOOKUPS.load(Relaxed), HITS.load(Relaxed))
}

/// Mark a cache outcome for [`calprof`] (one per cell, hit or miss).
pub fn note(hit: bool) {
    calprof::cell(hit);
}
