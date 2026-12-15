//! FX31c/FX31d — the sidebar GEOMETRY's weather projection: the memo keys the column's two halves
//! are gated on.
//!
//! FX31 memoised the shared sidebar geometry pass on a key that folded the WHOLE `weather` section
//! fingerprint (`sections_wx::sig` = every painted weather field), so ANY weather arrival re-ran
//! the pass — FX31b measured it at 3.43 ms rig / ~50 ms device, ~50 % of the `wx+minute` refresh —
//! and the calendar was no longer the stall. Nearly every arrival moves something PAINTED (an
//! icon GLYPH, a pill colour, a digit) while the column's boxes are a function of MEASURED TEXT
//! WIDTHS: same-digit temperature and humidity swaps repaint and move nothing, the `#wx14` temp
//! track floors at 64 px, and the icon boxes are viewport/typography derived.
//!
//! The projection is therefore the two weather LAYOUT FUNCTIONS themselves — `sidebar_wx::wxnow_box`
//! and `sidebar_wx::wx14_rows`, called with the same `SbSizes` and `SbFaces` the layout pass uses —
//! collected as [`WxBoxes`] (`layout::sidebar_layout_split`) and folded into [`wx_key`]. That is
//! "what the weather can do to the column", exactly:
//! * nothing the weather tree does can move a sidebar box except through one of those two rects
//!   (`SbAbove::boxes` reads the boxes nowhere else);
//! * a change that measures differently but lands on the same boxes ("58%" -> "59%" is 0.045 px
//!   wider in Libre Franklin and still the same `max-content` column and the same one wrapped
//!   line) is a HIT — the case a width fold gets wrong;
//! * a change that moves a box ("100%" adds a digit, a 3-digit `#wx14` temp, a new WMO description,
//!   one more/less day row) changes a rect, hence the key.
//!
//! FX31d made the boxes a SINGLE-COMPUTE unit: this module measures them once per pass
//! ([`wx_boxes`]) and the result feeds the key, the box model and the paints. FX31c measured them
//! 3-5x per pass (the key, `sidebar_layout`'s base pass, its class pass, `sidebar.rs`), which is
//! why its projection cost +3.5 % on a day rotation; the key is now free.
//!
//! Dropped on purpose — none of them can move a box: the icon KEY (`#wxnow .ico` is a `sz.ico*64`
//! square, `#wx14 .ic` is `1.18*row_icon`, `sidebar_wx.rs:200,262`), a pill's colour CLASS (`pill
//! uv-3`... — paint only), the `ds`/`idx` delegation bookkeeping, the observation stamps the tree
//! never carries, and every raw `wx` field outside the tree (hourly blocks, pressure, dew point,
//! alerts). The weather SECTION still rebuilds its item run on any of those (`sections_wx::sig`
//! carries the text); this key only decides whether the COLUMN is re-laid-out.
use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::atomic::Ordering;

use serde_json::Value;

use crate::data::geomtype::GeomType;
use crate::data::typography::ClockType;
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::layout::calendar::cal_wx_geom::FaceAt;
use crate::layout::sidebar_geom::{sb_sizes, Rect, SbFaces, SbSizes, WxBoxes};
use crate::layout::sidebar_wx::{Wx14Row, WxnowOut};
use crate::render::Replay;

use super::sidebar::SideIn;

/// Fold one rect. `run` = a TEXT-RUN box, whose only layout effect is where the next token's pen
/// starts, so its `x`/`w` are folded at the painter's own pen quantum (quarter px, `render::textrun
/// ::snap_pen` with the shipped `subquant 0`): two runs in the same quarter-px bucket rasterize to
/// bit-identical glyphs, and an eighth-of-a-pixel measure difference ("68°" -> "69°" is 0.045 px in
/// Libre Franklin) is not a layout move. Block rects (tracks, the meta column, box heights) are
/// folded EXACTLY — a box edge lands on the pixel grid, so there a sub-pixel difference is a pixel.
fn rect(h: &mut DefaultHasher, tag: u8, r: &Rect, run: bool) {
    tag.hash(h);
    for v in [r.x, r.w] {
        (if run { (v * 4.0).round().to_bits() } else { v.to_bits() }).hash(h);
    }
    for v in [r.y, r.h] {
        v.to_bits().hash(h);
    }
}

/// The pass's weather boxes, measured ONCE (FX31d): the two layout calls at `(vw, vh)` with this
/// pass's resolved typography, on the SAME `weathered` document the section fingerprint and the
/// layout read (FX26g: one render per pass), so the projection cannot drift from either.
///
/// `measure_cached` is the memoised probe (`sidebar_wx` measures each run once per pass at most,
/// but the agenda's title clamp already warmed some faces); it returns the very `TextMetrics`
/// `measure` builds, so the boxes are byte-identical either way.
pub fn wx_boxes(vw: f64, vh: f64, inp: &SideIn, tree: &Value, rp: &mut Replay) -> WxBoxes {
    let mut sz: SbSizes = sb_sizes(vw, vh, inp.geom.sidebar_width_px);
    // The same prologue `sidebar_above` runs: the settings-resolved clock and weather typography
    // feed `SbSizes`, which is where every size and both stacks below come from.
    sz.ct = inp.ct;
    sz.set_wx(vw, inp.wt);
    let rpc = RefCell::new(rp);
    let m = &mut |t: &str, s: &str, w: u32, p: f32, l: f32| -> f64 { rpc.borrow_mut().measure_cached(t, s, w, p, l).width as f64 };
    // The face probe `wx14_rows` reads its line boxes from (`sidebar.rs:285-288`), same inputs.
    let face = |stack: &str, weight: u32, px: f64| -> FaceAt {
        let f = rpc.borrow_mut().measure_cached("X", stack, weight, px as f32, 0.0);
        FaceAt { adv: f.width, ascent: f.ascent, descent: f.descent, line_gap: f.line_gap }
    };
    let faces = SbFaces { face: &face, stack_sans: inp.wt.stack_sans, stack_display: inp.wt.stack_display, stack_mono: MONO_VAR_STACK, stack_clock: inp.ct.stack };
    WxBoxes::of(&sz, &tree["now"], &tree["strip"], &faces, m)
}

/// The projection: the folded output rects of [`WxBoxes`] (the module header's contract).
pub fn wx_key(wx: &WxBoxes) -> u64 {
    let WxnowOut { rect: now_rect, kids } = &wx.now;
    let mut h = DefaultHasher::new();
    rect(&mut h, 0, now_rect, false);
    kids.len().hash(&mut h);
    for (name, r) in kids {
        // `#wxnow`'s text runs: `.big`'s measure sets the meta column's x, the three metric tokens
        // position each other (`sidebar_wx.rs:186-190`). Everything else is a block/track.
        name.hash(&mut h);
        rect(&mut h, 1, r, matches!(name.as_str(), "big" | "feels" | "wind" | "sep"));
    }
    let rows: &Vec<Wx14Row> = &wx.rows;
    rows.len().hash(&mut h);
    for row in rows {
        rect(&mut h, 2, &row.rect, false);
        row.kids.len().hash(&mut h);
        for (name, r) in &row.kids {
            // `.hi`/`.lo` are the row's only measured runs (`.dd`/`.desc`/`.temps` are fixed tracks).
            name.hash(&mut h);
            rect(&mut h, 3, r, matches!(name.as_str(), "hi" | "lo"));
        }
    }
    h.finish()
}

/// The weather boxes and their projection, for callers that need both.
pub fn sig(vw: f64, vh: f64, inp: &SideIn, tree: &Value, rp: &mut Replay) -> u64 {
    wx_key(&wx_boxes(vw, vh, inp, tree, rp))
}

/// The WEATHER-FREE half's key: the two section fingerprints whose BOXES the above pass lays out
/// (`side`, `agenda`), the profile and the dock-trimmed viewport, the clock TYPOGRAPHY (never its
/// text — a minute tick must reuse the pass), the sidebar-width preference.
///
/// FX31d: nothing weather-derived is folded here — the weather half has its own key ([`wx_key`]),
/// so a weather-IN arrival re-places `#weather`/`#wxnow`/`#wx14` and keeps this memo. With the
/// projection switched off ([`set_enabled`]) the FX31b behaviour comes back: the whole weather
/// section signature rides this key, so any weather arrival re-lays-out the column.
pub fn geo_key(profile: &str, vw: f64, side_vh: f64, fps_side: u64, fps_agenda: u64, ct: &ClockType, geom: &GeomType, dock_sig: &str, inp: &SideIn) -> u64 {
    let mut h = DefaultHasher::new();
    profile.hash(&mut h);
    vw.to_bits().hash(&mut h);
    side_vh.to_bits().hash(&mut h);
    fps_side.hash(&mut h);
    fps_agenda.hash(&mut h);
    for x in [ct.date_fs, ct.time_fs_cap, ct.suffix_fs] {
        x.to_bits().hash(&mut h);
    }
    (ct.weight as i64).hash(&mut h);
    ct.stack.hash(&mut h);
    geom.sidebar_width_px.to_bits().hash(&mut h);
    dock_sig.hash(&mut h);
    // FX31d: the weather TYPOGRAPHY rides this key after all — not because it can move a box above
    // `#weather` (it cannot: `SbSizes::set_wx` writes only `wt`/`big_fs`, which the box model never
    // reads), but because the memoised half CARRIES the pass's `SbSizes` and the weather paints take
    // their sizes from it (`build_side_weather` -> `sz.wt`/`sz.big_fs`). A settings change (never an
    // arrival) therefore re-derives the pass; an arrival cannot move it.
    for x in [inp.wt.big.0, inp.wt.big.1, inp.wt.big.2, inp.wt.meta_fs, inp.wt.sub_fs, inp.wt.day_fs, inp.wt.desc_fs, inp.wt.temp_fs] {
        x.to_bits().hash(&mut h);
    }
    for w in [inp.wt.primary_w, inp.wt.meta_w, inp.wt.emph_w, inp.wt.secondary_w] {
        (w as i64).hash(&mut h);
    }
    inp.wt.stack_sans.hash(&mut h);
    inp.wt.stack_display.hash(&mut h);
    if !enabled() { super::sections_wx::sig(inp).hash(&mut h); }
    h.finish()
}

/// `false` restores FX31b's geometry key (the whole weather section signature): the bench's A/B
/// switch, so the before/after numbers come from ONE binary in one process rather than two builds.
static OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Enable/disable the projection for this process (bench A/B; ships enabled).
pub fn set_enabled(on: bool) {
    OFF.store(!on, Ordering::Relaxed);
}

fn enabled() -> bool {
    !OFF.load(Ordering::Relaxed)
}

// How many times the weather-FREE half has actually RUN on this thread (the gate's non-vacuity
// counter: a weather-IN arrival must leave this untouched, an event/viewport change must bump it).
// Thread-local, not process-wide: the gates run one tour per thread (a tier each) and a shared
// counter would report the other tour's passes.
thread_local! {
    static RUNS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static WX_RUNS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Note one weather-free pass (called by the section builder when the above memo missed).
pub fn note_run() {
    RUNS.with(|r| r.set(r.get() + 1));
}

/// This thread's weather-free pass count.
pub fn runs() -> u64 {
    RUNS.with(|r| r.get())
}

/// Note one WEATHER-HALF re-placement: the projection moved while the above half was memoised.
/// A full pass places the weather too, so it does not bump this (see `runs`).
pub fn note_wx_run() {
    WX_RUNS.with(|r| r.set(r.get() + 1));
}

/// This thread's weather-half re-placement count.
pub fn wx_runs() -> u64 {
    WX_RUNS.with(|r| r.get())
}
