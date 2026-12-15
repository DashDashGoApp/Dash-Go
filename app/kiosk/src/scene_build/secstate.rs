//! The sectioned dashboard's per-section STATE: the streaming input fingerprint ([`Fp`]) and one
//! section's remembered run ([`Section`]). Split out of `sections.rs` (FX68) for the 400-line guard
//! — a verbatim move; the fingerprint CONTRACT is `sections.rs`'s module header.
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use std::sync::Arc;

use serde_json::Value;

use crate::data::caltype::CalType;
use crate::data::geomtype::GeomType;
use crate::data::typography::{ClockType, WxType};
use crate::render::Item;

/// Fingerprint accumulator: cheap (streaming), total over the exact field list above.
pub struct Fp(DefaultHasher);
impl Fp {
    pub fn new() -> Fp { Fp(DefaultHasher::new()) }
    pub fn s(&mut self, v: &str) { v.hash(&mut self.0); }
    pub fn i(&mut self, v: i64) { v.hash(&mut self.0); }
    pub fn b(&mut self, v: bool) { v.hash(&mut self.0); }
    pub fn f(&mut self, v: f64) { v.to_bits().hash(&mut self.0); } pub fn r(&mut self, r: &[f64]) { for x in r { self.f(*x) } }
    pub fn v(&mut self, v: &Value) { v.hash(&mut self.0); }
    pub fn list(&mut self, xs: &[Value]) { for x in xs { self.v(x) } }
    /// F3b-1: the clock typography (`data::typography::ClockType`) — every field can move an item.
    pub fn cty(&mut self, c: &ClockType) { self.f(c.date_fs); self.f(c.time_fs_cap); self.f(c.suffix_fs); self.i(c.weight as i64); self.s(c.stack); }
    /// F3b-2: the weather typography (`WxType`) — the `.big` clamp triple reaches `SbSizes::big_fs`.
    /// F3b-4a: the event-chip typography (`CalType`) — chip heights + every `.etitle` run.
    /// F3b-4c: the geometry preferences (`GeomType`), folded where each moves boxes: `grow` (row
    /// height — Q61: the TIER-SIZED value, `cal_geom::row_height`, so two raw preferences the clamp
    /// makes equal are one fingerprint) and `gside` (sidebar width: the column, the clock, the
    /// agenda list/rows, the weather). Fold only what moves.
    pub fn grow(&mut self, tier: &str, g: &GeomType) { let t = crate::layout::calendar::cal_geom::tier_tokens(tier); self.f(crate::layout::calendar::cal_geom::row_height(&t, g.row_height_px)); }
    pub fn gside(&mut self, g: &GeomType) { self.f(g.sidebar_width_px); }
    pub fn calty(&mut self, c: &CalType) { self.f(c.size_offset); self.i(c.weight as i64); self.s(c.stack); }
    pub fn wty(&mut self, w: &WxType) { self.f(w.big.0); self.f(w.big.1); self.f(w.big.2); self.f(w.meta_fs); self.f(w.sub_fs); self.f(w.day_fs); self.f(w.desc_fs); self.f(w.temp_fs); self.i(w.primary_w as i64); self.i(w.meta_w as i64); self.i(w.emph_w as i64); self.i(w.secondary_w as i64); self.s(w.stack_sans); self.s(w.stack_display); }
    pub fn done(&self) -> u64 { self.0.finish() }
}

/// Mix a RESOLVED-value tag into a finished fingerprint. Some of a section's inputs are not read
/// from the data at all: F23-2's `#app` dock/stack classes are the OUTPUT of the sidebar geometry
/// pass (`dashboardFitState`, `dashboard-fit.js:143-156`), which needs the weather box — so they can
/// only be folded AFTER that pass has run, not streamed into [`Fp`] beside the data. `fold` keeps
/// that late input in the same contract: a moved tag is a moved fingerprint.
pub fn fold(fp: u64, tag: u64) -> u64 {
    let mut h = DefaultHasher::new();
    fp.hash(&mut h);
    tag.hash(&mut h);
    h.finish()
}

/// The resolved class set as a fingerprint tag — `dashboardFitDockClassSignature`'s three bits
/// (`dashboard-fit.js:67-71`), i.e. exactly the classes `dashboardFitApplyDockClasses` writes.
pub fn cls_tag(c: crate::layout::sidebar_geom::Classes) -> u64 {
    (c.dock_weather as u64) | (c.dock_sidebar as u64) << 1 | (c.stack as u64) << 2
}

/// One section's remembered state: last fingerprint, last item run (reused whole when the fp is
/// unchanged), its painted bounds, and its report contributions.
pub struct Section {
    pub name: &'static str,
    pub fp: u64,
    pub items: Vec<Arc<Item>>,
    pub rect: [f32; 4],
    pub unsupported: Vec<&'static str>,
    pub missing: Vec<String>,
    pub fades: Vec<Arc<Item>>,
}

impl Section {
    pub fn new(name: &'static str) -> Section { Section { name, fp: u64::MIN, items: Vec::new(), rect: [0.0; 4], unsupported: Vec::new(), missing: Vec::new(), fades: Vec::new() } }
}
