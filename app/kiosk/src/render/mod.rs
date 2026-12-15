// render — paints a parsed display list (`Scene`: boxes, glyph runs, inline SVG, images) with tiny-skia + swash + resvg.
// Seeded from the R0b paint-parity spike (plan §9.3); layout positions come from the list (T3 replaces the source).
use std::collections::HashMap;
use std::sync::Arc;

use swash::scale::ScaleContext;
use swash::FontRef;
use tiny_skia::*;

mod backdrop;
mod border;
mod boxes;
pub mod boxstat;
mod cache;
mod inset_blur;
pub mod damage;mod fast;pub mod round;pub mod radar_compose;
pub mod halo;
pub mod blend;
pub mod fc_rules;
pub mod fontreg;
pub mod fontstate;
pub mod fontpresets;
mod fonts;
pub(crate) mod glyphneon;
pub(crate) mod grad;
mod group;
mod media;
mod pcount;
mod pickcache;
pub mod itemview;
pub mod measure;
mod prefix_widths;
mod sampler;
pub mod scene;
mod scene_edit;
mod text; mod vrun; pub mod fadeink; // FX101: vrun = value-item placements, computed once; FX103: fadeink = the fade's ink map
mod textrun;
pub(crate) mod util;

use cache::{BudgetCache, ClipKey, MaskEntry};
pub use cache::CacheBudgets;
pub use damage::diff_damage;
pub use fonts::load_faces;
pub use grad::{Axis, Grad};
pub use measure::{grapheme_boundaries, hit_test, TextMetrics};
pub use pcount::{paint_stats_on, PaintCounts, KINDS, N_KINDS};
use group::{group_hits, GroupKey, Layer};
pub use scene::{Item, Scene, mapped_bbox};
use scene::Kind;
use textrun::TextRun;

#[derive(Clone, Copy)]
pub struct Face { pub name: &'static str, pub weight: u32, pub font: FontRef<'static> }

/// rasterized glyph: (left, top, width, height, alpha coverage)
pub(crate) type GlyphImg = (i32, i32, i32, i32, Vec<u8>);

fn usage<K: Eq + std::hash::Hash + Clone, V: cache::Cost>(c: &BudgetCache<K, V>) -> (&'static str, usize, usize, usize) {
    (c.name, c.bytes(), c.map.len(), c.evictions)
}

pub struct Replay {
    pub pm: Pixmap,
    pub(crate) faces: Vec<Face>,
    /// rasterized glyph coverage, byte-budgeted LRU (cache.rs)
    pub(crate) gc: BudgetCache<(usize, u32, u16, u8, u8), GlyphImg>,
    pub(crate) scl: ScaleContext,
    /// clip masks in canvas coordinates sized to their clip rect, byte-budgeted LRU (cache.rs)
    pub(crate) masks: BudgetCache<[i32; 4], MaskEntry>,
    pub embolden_div: f32,  // synthetic bold strength = size / embolden_div (FreeType default 24)
    pub gamma: f32,         // coverage gamma (1.0 = linear)
    pub hint: bool,
    pub subpx: bool,
    /// C-1 knob: subpixel raster-phase quantisation of a glyph pen (the phase the swash
    /// rasterizer is offset by, `sub`/4 px in `Replay::glyph`). 0 = quarter px (native default:
    /// fractional pens raster at their true 1/4-px phase), 1 = half px, 2 = whole px (phase
    /// always 0, pen rounded — the grid a FreeType-bytecode integer-advance engine lands on;
    /// measured against WebKitGTK 2.52.6 in tests/text_sheet_fit.rs, fixtures/ink/).
    pub subquant: u8,
    pub xoff: f32,
    pub reflow: bool,
    pub reflow_tol: f32,
    /// synthetic-bold EXTRA advance per character, px. T2d: 0.0 — WebKitGTK 2.52.6 synthesizes the
    /// fake-bold OUTLINE (Skia-style stroke) but does NOT widen the advance: pixel evidence on all
    /// 20 raw captures with reflow snap disabled (pure shaped advances) shows `bold_adv = 0` closer
    /// to the WebKit frame on every bold scene (main full-frame MAD 2.735 vs 3.253 at +1.0), and
    /// T2c's caret parity agrees (≤1 px on 99.81 % of the corpus at 0, worst 2.22 px at +1.0).
    pub bold_adv: f32,
    /// painted pen positions use the ligature-split advance attribution (every character of a
    /// multi-character cluster pays its share, as measurement does) instead of the R0b
    /// first-character rule, which charged a ligature twice. T2d: true — pixel evidence with snap
    /// disabled: grocery txtMAD 2.024 vs 2.476 at 15 px `ffi` text, no scene worse by > 0.004.
    /// The knob exists only for the inkparity evidence harness (tests/inkparity.rs).
    pub lig_fix: bool,
    /// exact fast compositing (fast.rs) instead of tiny-skia's pipelines; same bytes, false = reference path
    pub exact_fast: bool,
    /// fast.rs: highp source-over table for black shadow pixels (built on first use)
    pub(crate) over_lut: Vec<u8>,
    pub(crate) shp: swash::shape::ShapeContext,
    pub yoff: f32,
    pub(crate) lut: [u8; 256],
    pub stats: HashMap<&'static str, usize>,
    /// FX41 (R6): the paint-path counters (per kind, per glyph, per blit) — plain adds, no hashing
    /// and no clock reads on the paint path.
    pub(crate) pc: PaintCounts,
    /// FX41 (R14): memoised face picks (stack parse + per-(stack, weight, char) answer); flushed on
    /// a face swap. `RefCell` so `pick` can stay `&self`.
    pub(crate) picks: std::cell::RefCell<pickcache::PickCache>,
    /// FX41 (R6): the µs `stats` map is only written while armed (benches, FX27/FX22 gates).
    pub(crate) stats_on: bool,
    /// blurred shadow layers, outer and inset, keyed by the bits of (w, h, offset/blur/spread, radii, colour, opacity) + an inset marker; byte-budgeted LRU (cache.rs)
    pub(crate) shadow_cache: BudgetCache<[u32; 16], Pixmap>,
    /// placed glyph runs per text item hash (shaping, reflow and face pick happen once per distinct item);
    /// tagged with the placement settings they were built under; byte-budgeted LRU (cache.rs)
    pub(crate) runs: BudgetCache<u64, Arc<TextRun>>,
    pub(crate) runs_key: [u32; 8],
    /// measured text runs keyed by (text hash, stack hash, weight|px, ls) — `Measure(text, face, px)`
    /// as a first-class cached result (plan T2c, measure.rs); byte-budgeted LRU (cache.rs)
    pub(crate) measures: BudgetCache<[u64; 4], Arc<TextMetrics>>,
    /// `bold_adv` bits the measurement cache was built under (the only placement setting that
    /// changes advances: a different value invalidates every measurement, same rule as `runs_key`)
    pub(crate) measures_key: u64,
    /// rasterized inline SVGs keyed by (svg hash, width bits, height bits); None = parse error;
    /// byte-budgeted LRU (cache.rs)
    pub(crate) svgs: BudgetCache<(u64, u32, u32), Option<Pixmap>>,
    /// FX27: a step served by a TEXTURE SHIFT — `(keep, damage)`. `keep` is the set of row windows in
/// `pm` that were memmoved by an integer dy because the open surface's content only TRANSLATED:
/// their pixels are already the new picture. Everything else the step touches (the vacated band, the
/// port's fixed chrome, the screen-pinned fades/snapback) is `damage`, which
/// `overpaint::repaint_over` paints from the COMPOSED scene. `layers::paint_damage` must not
/// base-paint or blit inside `keep` (it would overwrite the moved pixels) and must still present it.
    pub shift: Option<(Vec<[i32; 4]>, Vec<[i32; 4]>)>,
    /// screen position of `pm`'s top-left: (0,0) for a full frame, the damage rect origin during a partial repaint
    pub(crate) org: (i32, i32),
    /// instrument the clips are rasterized against, in canvas coordinates. The frame is the
    /// 1920x1080 page; an offscreen region CONTENT layer (kiosk/layers.rs) is taller and sets this
    /// to its own extent while it paints, so content below the viewport is not clipped away.
    pub canvas: [f32; 4],
    /// frame under the current overlay (popup/scrim): (scene, pixels) — restored on close
    pub(crate) base: Option<(Scene, Pixmap)>,
    /// group transform layers keyed by content (never by the transform; see group.rs);
    /// byte-budgeted LRU (cache.rs)
    pub(crate) groups: BudgetCache<GroupKey, Layer>,
    /// cached static prefix (bg + items[0..from]) for backdrop-accelerated repaints while a
    /// transformed group animates (backdrop.rs); None = plain region paints
    pub(crate) backdrop: Option<backdrop::Backdrop>,
    /// reusable region-sized target for the backdrop fast path (damage.rs repaint): a spin
    /// repaints ~30 times a second at near-identical dims, so the per-frame
    /// Pixmap::new + zero-fill + free (and its page-fault outliers) is pure waste. Dims equal
    /// the padded rect p exactly, so the paint target's geometry — and every raster path
    /// through it — is byte-identical to a fresh target.
    pub(crate) scratch: Pixmap,
    /// FX41 (R11): scratch for the fast gradient fill's per-row source table and the 1-px column it
    /// is rendered in — a 2-stop ramp re-allocated both on every fill (and every repaint of a
    /// gradient panel re-fills it). Reused, never cached: the table is a pure function of the paint.
    pub(crate) grad_rows: Vec<[u32; 4]>,
    pub(crate) grad_strip: Pixmap,
    /// FX27d: the DAMAGE BAND this pass is limited to, in frame coordinates — `Some(d)` while
    /// `overpaint::window_paint` paints a window that will only be copied back inside `d`, `None`
    /// for every pass whose every pixel can reach the frame (a full paint, a layers blit, a
    /// `render::damage` region repaint, prewarm). Glyphs whose covering box misses the band cannot
    /// write a pixel that survives, so `paint_text` skips them instead of blitting them into a
    /// target that clips them away (FX27d: 42.8 ms of a 63-row weather step was exactly that).
    pub(crate) band: Option<[i32; 4]>,
    /// FX27d attribution, plain counters (no hash lookup on the per-glyph path): glyph blits
    /// performed and glyphs skipped by the band cull, for the gate's non-vacuity assert.
    pub glyph_blits: u64, pub glyph_culled: u64,
    pub(crate) vruns: vrun::VRuns, // FX101: placed value runs (vrun.rs)
    /// FX27d: the subset of `glyph_blits` performed on a BAND-LIMITED pass (the surface pass's
    /// windows), so "how much of the port repaint is the surface" is a number, not a guess.
    pub glyph_blits_band: u64,
    /// FX27d: `overpaint::window_paint` calls (the surface pass's per-rect windows), so "the pass
    /// costs N windows of this area" is measurable.
    pub windows: u64,
}

impl Replay {
    pub fn new(faces: Vec<Face>) -> Self { Replay::with_budgets(faces, CacheBudgets::default()) }
    pub fn with_budgets(faces: Vec<Face>, b: CacheBudgets) -> Self {
        let mut r = Replay { pm: Pixmap::new(1920, 1080).unwrap(), faces,
            gc: BudgetCache::new(b.glyph_bytes, "glyph"), scl: ScaleContext::new(),
            masks: BudgetCache::new(b.mask_bytes, "mask"),
            embolden_div: -0.35, gamma: 1.0, hint: true, subpx: true, subquant: 2, xoff: 0.0, yoff: 0.0, reflow: true, reflow_tol: 0.6, bold_adv: 0.0, lig_fix: true, exact_fast: true, over_lut: vec![],
            shp: swash::shape::ShapeContext::new(), lut: [0; 256], stats: HashMap::new(),
            pc: PaintCounts::default(), stats_on: paint_stats_on(), picks: Default::default(),
            shadow_cache: BudgetCache::new(b.shadow_bytes, "shadow"),
            runs: BudgetCache::new(b.run_bytes, "run"), runs_key: [0; 8],
            measures: BudgetCache::new(b.measure_bytes, "measure"), measures_key: 0,
            svgs: BudgetCache::new(b.svg_bytes, "svg"), shift: None, org: (0, 0), canvas: [0.0, 0.0, scene::W, scene::H], base: None,
            groups: BudgetCache::new(b.group_bytes, "group"), backdrop: None, scratch: Pixmap::new(1, 1).unwrap(),
            grad_rows: Vec::new(), grad_strip: Pixmap::new(1, 1).unwrap(),
            band: None, vruns: Default::default(), glyph_blits: 0, glyph_culled: 0, glyph_blits_band: 0, windows: 0 };
        r.set_gamma(DEFAULT_GAMMA);
        r
    }
    /// Set the per-cache byte budgets (cache.rs). Eviction changes cost only, never output bytes.
    pub fn set_cache_budgets(&mut self, b: CacheBudgets) {
        self.gc.set_budget(b.glyph_bytes); self.runs.set_budget(b.run_bytes);
        self.shadow_cache.set_budget(b.shadow_bytes); self.svgs.set_budget(b.svg_bytes);
        self.masks.set_budget(b.mask_bytes); self.groups.set_budget(b.group_bytes);
        self.measures.set_budget(b.measure_bytes);
    }
    /// Resize only the SVG raster budget (a full-board ink layer needs ~7 MB while it is open).
    pub fn set_svg_budget(&mut self, bytes: usize) { self.svgs.set_budget(bytes); }
    /// Per-cache usage: (name, bytes held, entries, evictions so far).
    pub fn cache_usage(&self) -> Vec<(&'static str, usize, usize, usize)> {
        vec![usage(&self.gc), usage(&self.runs), usage(&self.shadow_cache), usage(&self.svgs), usage(&self.masks), usage(&self.groups), usage(&self.measures)]
    }
    pub fn set_gamma(&mut self, g: f32) {
        self.gamma = g;
        for i in 0..256 { self.lut[i] = ((i as f32 / 255.0).powf(1.0 / g) * 255.0).round() as u8; }
    }

    /// Forget cached text placement (shaping/reflow); glyph rasters stay cached. Benches use it to time
    /// the cold path of a text change (a real clock tick is always a new run).
    pub fn drop_text_runs(&mut self) { self.runs.clear(); }
    /// Build every cache the scene's items need — glyph rasters, shaped placed runs, blurred shadow
    /// layers, SVG rasters, clip masks, the shadow-over LUT — so a later paint of the same items only
    /// blits. Changes no observable state: `pm`, the overlay base, `stats`, the FX41 paint counters
    /// and placement settings are left byte-identical. The scene is painted into a 1x1 scratch
    /// target: no cache depends on the target's size or pixels, so every cache is built and every
    /// blit is culled. Intended use: after
    /// the first frame, prewarm the known overlays (day popup, launcher, keyboard) in idle time, which
    /// takes glyph rasterization, shaping, blurred-shadow layers and clip masks off the first-open path.
    pub fn prewarm(&mut self, sc: &Scene) {
        let stats = std::mem::take(&mut self.stats);
        // FX41 (R6): the paint counters are observable state too — prewarm restores them exactly.
        let pc = std::mem::take(&mut self.pc);
        let pm = std::mem::replace(&mut self.pm, Pixmap::new(1, 1).unwrap());
        self.paint_items(sc, None);
        self.pm = pm;
        self.stats = stats;
        self.pc = pc;
    }
    pub(crate) fn clip_mask(&mut self, clip: [f32; 4]) -> ClipKey {
        let k = [clip[0].floor() as i32, clip[1].floor() as i32, clip[2].ceil() as i32, clip[3].ceil() as i32];
        // same decision as a full frame regardless of `org`, so partial repaints use identical raster paths
        let cv = self.canvas;
        if (k[0] as f32) <= cv[0] && (k[1] as f32) <= cv[1] && (k[2] as f32) >= cv[2] && (k[3] as f32) >= cv[3] { return ClipKey::None; }
        // A hit is only a hit for the canvas the entry was clipped to: the key is the clip rect, but
        // the contents are `clip ∩ canvas`, and `canvas` changes with the target (`layers::build`
        // paints a region layer anchored in its own box). Reusing a page-clipped entry inside a
        // layer canvas, or the reverse, made a page-sized fill paint only the part of the frame the
        // other canvas covered — the frame silently kept its old pixels there (FX27f: the +6/channel
        // wash inside the carried scroll window). Rebuild instead; the insert replaces the stale one.
        let mut hit = false;
        if let Some(e) = self.masks.map.get(&k)
            && e.v.canvas == cv { hit = self.masks.touch(&k); }
        if hit { return ClipKey::Key(k); }
        // masks cost their clip, not the frame: rasterized in canvas coordinates over the canvas-clipped
        // bounds (contents are org-independent; users map target-local coords to screen, see fast.rs),
        // then reduced to the exact solid 255-coverage rectangle that a binary rect fill always is
        let b = [k[0].max(cv[0] as i32), k[1].max(cv[1] as i32), k[2].min(cv[2] as i32), k[3].min(cv[3] as i32)];
        let (bw, bh) = ((b[2] - b[0]).max(1) as usize, (b[3] - b[1]).max(1) as usize);
        // FX41 (R9): a page-sized mask is ~2 MB on the device; refusal is a skipped paint, not a panic.
        let Some(mut m) = Mask::new(bw as u32, bh as u32) else {
            fast::log_skip("clip mask");
            return ClipKey::Refused;
        };
        if let Some(r) = Rect::from_ltrb(clip[0].max(cv[0]), clip[1].max(cv[1]), clip[2].min(cv[2]), clip[3].min(cv[3])) {
            m.fill_path(&PathBuilder::from_rect(r), FillRule::Winding, false, Transform::from_translate(-b[0] as f32, -b[1] as f32));
        }
        let solid = Self::derive_solid_rect(m.data(), bw, bh, b);
        let entry = MaskEntry { bounds: b, solid, mask: solid.is_none().then_some(m), canvas: cv };
        self.masks.insert(k, entry);
        ClipKey::Key(k)
    }

    /// The single solid (all-255) rectangle a binary clip-mask raster always is, in canvas coords
    /// (empty `Some([0,0,0,0])` = nothing covered); None if the raster is not exactly such a rectangle.
    fn derive_solid_rect(d: &[u8], bw: usize, _bh: usize, b: [i32; 4]) -> Option<[i32; 4]> {
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
        for (i, &v) in d.iter().enumerate() {
            if v != 0 {
                let (x, y) = (i % bw, i / bw);
                if x < x0 { x0 = x; }
                if x + 1 > x1 { x1 = x + 1; }
                if y < y0 { y0 = y; }
                if y + 1 > y1 { y1 = y + 1; }
            }
        }
        if x0 > x1 && y0 > y1 { return Some([0, 0, 0, 0]); } // fully empty clip
        let rect = [b[0] + x0 as i32, b[1] + y0 as i32, b[0] + x1 as i32, b[1] + y1 as i32];
        let ok = d.chunks_exact(bw).enumerate().all(|(y, row)| {
            let inrow = y0 <= y && y < y1;
            row.iter().enumerate().all(|(x, &v)| v == if inrow && x0 <= x && x < x1 { 255 } else { 0 })
        });
        ok.then_some(rect)
    }
    pub(crate) fn fill(&mut self, p: &Path, paint: &Paint, ck: Option<[i32; 4]>) {
        self.fill_exact(p, paint, FillRule::EvenOdd, ck, false);
    }

    /// Paint a whole frame.
    pub fn paint(&mut self, sc: &Scene) {
        let bg = sc.bg;
        self.pm.fill(Color::from_rgba8(bg[0] as u8, bg[1] as u8, bg[2] as u8, 255));
        self.paint_items(sc, None);
    }

    /// screen → target transform (integer translate during a partial repaint)
    pub(crate) fn tf(&self) -> Transform { Transform::from_translate(-self.org.0 as f32, -self.org.1 as f32) }

    /// paint every item in stacking order; with `cull`, skip items whose bbox misses it.
    /// Items with a group transform are composited as group layers: a maximal run of consecutive
    /// items sharing one `xf` + `gop` is ONE group (culled by its transformed bounds, never split
    /// — the layer contents are the members' untransformed paints, so culling never reshapes them).
    pub(crate) fn paint_items(&mut self, sc: &Scene, cull: Option<[i32; 4]>) {
        self.paint_items_range(sc, cull, 0, sc.items.len());
    }

    /// items[lo..hi] of the same walk (backdrop.rs: [0..from) paints into the cached backdrop,
    /// [from..) composites over it). Caller contract: `lo`/`hi` sit on group-run boundaries —
    /// no group's members straddle the split (animated groups start at `from`; static items
    /// carry identity `xf`, so runs never cross it in the spin use).
    pub(crate) fn paint_items_range(&mut self, sc: &Scene, cull: Option<[i32; 4]>, lo: usize, hi: usize) {
        self.paint_items_range_skip(sc, cull, lo, hi, &[]);
    }

    /// [`paint_items_range`](Self::paint_items_range) with a sorted, ascending set of item indices
    /// held back (the message fade's cache build paints the lane region with its own live text
    /// items omitted, so the cached pixels are the lane's static background).
    pub(crate) fn paint_items_range_skip(&mut self, sc: &Scene, cull: Option<[i32; 4]>, lo: usize, hi: usize, skip: &[usize]) {
        self.paint_slice_skip(&sc.items, cull, lo, hi, skip);
    }

    /// The same walk over a BARE item slice — `overpaint::window_paint` paints a filtered list and
    /// used to build a throwaway `Scene` (`with_items`, a String + Vec clone) per window (FX41/R12).
    pub(crate) fn paint_slice(&mut self, items: &[Arc<Item>], cull: Option<[i32; 4]>) {
        self.paint_slice_skip(items, cull, 0, items.len(), &[]);
    }

    fn paint_slice_skip(&mut self, items: &[Arc<Item>], cull: Option<[i32; 4]>, lo: usize, hi: usize, skip: &[usize]) {
        let hi = hi.min(items.len());
        let mut i = lo.min(hi);
        while i < hi {
            if skip.binary_search(&i).is_ok() { i += 1; continue; }
            let it = &items[i];
            if !it.xf.is_identity() {
                let mut j = i + 1;
                while j < hi && !items[j].xf.is_identity()
                    && items[j].xf == it.xf && items[j].gop == it.gop { j += 1; }
                if group_hits(&[it.as_ref()], cull) {
                    let run: Vec<_> = items[i..j].iter().map(std::sync::Arc::clone).collect();
                    self.paint_group(&run, it.gop, it.xf);
                }
                i = j;
                continue;
            }
            if let Some(c) = cull {
                let b = it.bbox;
                if b[2] <= c[0] as f32 || b[0] >= c[2] as f32 || b[3] <= c[1] as f32 || b[1] >= c[3] as f32 { i += 1; continue; }
            }
            self.paint_one(it);
            i += 1;
        }
    }

    /// FX41 (R6): µs attribution names, in `KINDS` slot order (a skipped item used to be timed as
    /// an image blit — kept, so an armed run's `stats` reads exactly as it always did).
    const US: [&'static str; 6] = ["us_box", "us_text", "us_svg", "us_img", "us_value", "us_img"];

    pub(crate) fn paint_one(&mut self, it: &Item) {
        let (op, clip) = (it.op, it.clip);
        // FX41 (R6): one array add for the count; the clock read + HashMap probe behind `us_*` only
        // when stats are armed.
        let t0 = self.stats_on.then(std::time::Instant::now);
        let k = match &it.kind {
            Kind::Box(b) => { self.paint_box(b, op, clip); 0 }
            Kind::Text(t) => { self.paint_text(it.hash, t, op, clip); 1 }
            Kind::Svg(s) => { self.paint_svg(s, op, clip); 2 }
            Kind::Img(i) => { self.paint_img(i, op, clip); 3 }
            Kind::Value(v) => { self.paint_value(v, op, clip); 4 }
            Kind::Other => 5,
        };
        self.pc.kinds[k] += 1;
        if let Some(t0) = t0 {
            *self.stats.entry(Self::US[k]).or_default() += t0.elapsed().as_micros() as usize;
        }
    }
}

/// C-1 (G8) fitted gamma-LUT exponent: coverage is raised to pow(1/DEFAULT_GAMMA). Fitted on the
/// WebKitGTK 2.52.6 text-ink sheet (tests/text_sheet_fit.rs, fixtures/ink/) — WebKit's grayscale
/// AA lands lighter than swash/tiny-skia coverage at the dashboard's 12-36 px sizes; 1.5 cuts the
/// LF/DM sheet residual by ~10% and keeps every DejaVu face better than the old identity LUT.
pub const DEFAULT_GAMMA: f32 = 1.0;

/// C-1 (G8 fit knob), the free form of [`Replay::snap_pen`]: pen x → (blit x, raster subpixel
/// phase /4 px) under `subquant` (0 = quarter px — native default; 1 = half px; 2 = whole px —
/// pen rounded, phase 0). `subpx = false` ignores `subquant` and rounds. Public so the C-1 fit
/// test (tests/text_sheet_fit.rs) can assert the quantiser itself, not just its pixels.
pub fn snap_pen(subpx: bool, subquant: u8, x: f32) -> (i32, u8) {
    if !subpx { return (x.round() as i32, 0); }
    match subquant {
        2 => (x.round() as i32, 0),
        1 => { let xi = x.floor(); match ((x - xi) * 2.0).round() as u8 { 2 => (xi as i32 + 1, 0), s => (xi as i32, s * 2) } }
        _ => { let xi = x.floor(); match ((x - xi) * 4.0).round() as u8 { 4 => (xi as i32 + 1, 0), s => (xi as i32, s) } }
    }
}
