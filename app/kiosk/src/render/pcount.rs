// FX41 (R6): paint-path counters. Every per-item / per-glyph attribution used to be a
// `HashMap<&'static str>` probe (SipHash-1-3, called three times per GLYPH per frame) and, for the
// per-kind timing, an `Instant::now()` clock read per item. That is instrumentation, not painting:
// on the target A53 a clock read is ~20-40 ns and a SipHash of a &'static str is comparable, paid
// per glyph on a 150-item frame. The counts now live in this fixed struct (an add each) and the µs
// attribution is collected only while stats are armed (`Replay::set_paint_stats`, or the
// `DASHGO_PAINT_STATS` env var read once per process) — benches and the FX27/FX22 gates.

/// Item-kind counter slots, in `PaintCounts::kinds` order.
pub const KINDS: [&str; 6] = ["box", "text", "svg", "img", "value", "skip"];
pub const N_KINDS: usize = KINDS.len();

/// The paint-path counters one `Replay` accumulates. `PartialEq` so a gate can assert that a
/// supposed no-paint path (measure, prewarm) left them untouched.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct PaintCounts {
    /// items painted per kind, `KINDS` order: box, text, svg, img, value, skip
    pub kinds: [u64; N_KINDS],
    /// glyph raster cache hits / misses (`render::text::glyph`)
    pub glyph_hits: u64,
    pub glyph_misses: u64,
    /// placed-run cache hits / misses (`render::text::paint_text`)
    pub run_hits: u64,
    pub run_misses: u64,
    /// glyphs blitted, synthetic-bold glyphs, glyphs no face covered, runs re-anchored
    pub glyphs: u64,
    pub synthetic_bold: u64,
    pub missing_glyph: u64,
    pub reanchor: u64,
    /// inline SVG rasters served / rejected (resvg parse or allocation refused)
    pub svg: u64,
    pub svg_err: u64,
    /// bitmap blits / absent payloads / undecodable payloads / `fromRef` canvas blits
    pub img: u64,
    pub img_nodata: u64,
    pub img_decode_err: u64,
    pub canvas_from_ref: u64,
    /// form-value glyphs
    pub input_glyphs: u64,
    /// bitmap/SVG blits served by the INTEGER copy path (FX41/R16) instead of tiny-skia's pattern
    /// pipeline — the gate that proves the routing actually engaged
    pub blits_fast: u64,
}

impl PaintCounts {
    /// Items painted — every kind but the skip slot ("did this pass paint anything?").
    pub fn painted(&self) -> u64 { self.kinds[..N_KINDS - 1].iter().sum() }
    /// Every item the item walk saw, skips included.
    pub fn items(&self) -> u64 { self.kinds.iter().sum() }
    /// Text runs rastered (glyphs + synthetic-bold glyphs + re-anchored runs): the FX23 cost witness.
    pub fn text_runs(&self) -> u64 { self.glyphs + self.synthetic_bold + self.reanchor }
}

use super::Replay;

impl Replay {
    /// FX41 (R6): the paint-path counters (see [`PaintCounts`]) — the hashing-free replacement for
    /// the per-item/per-glyph `stats` probes.
    pub fn counts(&self) -> PaintCounts { self.pc }
    pub fn clear_counts(&mut self) { self.pc = PaintCounts::default(); }
    /// FX41 (R6): collect the µs attribution map (`stats`) again — benches and the FX27/FX22 gates.
    /// Off by default: a `HashMap` probe and a clock read per item is instrumentation, and it sat on
    /// the production paint path.
    pub fn set_paint_stats(&mut self, on: bool) { self.stats_on = on; super::boxstat::set_on(on); }
}

/// FX41 (R6): is the µs `stats` attribution map armed for this process? `DASHGO_PAINT_STATS=1`
/// (the same read-once `OnceLock` shape as `overpaint::glyph_cull_enabled`), or
/// `Replay::set_paint_stats` for one instance. Off in the kiosk.
pub fn paint_stats_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("DASHGO_PAINT_STATS").is_ok_and(|v| !matches!(v.as_str(), "0" | "off" | "false" | "")))
}
