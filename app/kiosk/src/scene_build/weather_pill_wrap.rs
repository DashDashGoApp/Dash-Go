//! FX13 — the UV/AQI `.pill` line wrap, on the budget the pill's BOX was measured with.
//!
//! `layout::sidebar_wx::wxnow_box` sizes a pill with `run_w(MONO_VAR_STACK, meta_w, WX_PILL_FS)`,
//! which for a mono stack is `cal_wrap::quantized_width` — WebKit's per-glyph HINTED advance (DM
//! Mono at 14 px advances 8 px per character, not the seam's shaped 8.4). `scene_build::weather`
//! used to wrap the painted text with the SHAPED advance, so a pill whose box held one line got
//! two 18 px line boxes painted: the second one had no background of its own and landed on the
//! pill 3 px below (owner: "the UV and AQI pills overlap and make them difficult to read").
//! `UV 1 Low` / `UV 6 High` / `AQI 30 Good` at the live column width are exactly that case
//! (hinted 64 px == the 64 px content box, shaped 67.2 px > 64).
//!
//! The width is additive on a uniform-pitch face, so one `quantized_width("0")` gives the whole
//! budget model: `chars × advance`. Re-shaping every word-wrap candidate with `quantized_width`
//! produced the same lines but cost ~0.6 ms of the 17 ms dashboard build (bench_dashboard p50),
//! which this chunk may not spend.
use crate::layout::sidebar_geom::WX_PILL_FS;
use crate::render::Replay;
use crate::visual::styles::PaintStyle;

/// Greedy word wrap of one pill's text at `avail` CSS px, on the hinted mono pen.
///
/// Same greedy rule as `paint::wrap_lines` (a word that does not fit starts a new line; a single
/// word wider than the line still gets a line of its own), so the break points — and therefore the
/// line count `sidebar_wx` reserved in `pill_h` — are identical for every pill text.
pub(super) fn pill_lines(rp: &mut Replay, st: &PaintStyle, text: &str, avail: f64) -> Vec<String> {
    use crate::layout::calendar::cal_wrap::{quantized_width, MONO_VAR_STACK};
    let weight = st.font.weight.parse::<u32>().unwrap_or(400);
    let mut m = |t: &str, stack: &str, w: u32, px: f32, ls: f32| rp.measure_cached(t, stack, w, px, ls).width as f64;
    let adv = quantized_width("0", MONO_VAR_STACK, weight, WX_PILL_FS as f32, 0.0, &mut m);
    let w = |s: &str| s.chars().count() as f64 * adv;
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for wd in text.split(' ').filter(|w| !w.is_empty()) {
        if cur.is_empty() {
            cur = wd.to_string();
            continue;
        }
        let cand = format!("{cur} {wd}");
        if w(&cand) <= avail {
            cur = cand;
        } else {
            out.push(std::mem::take(&mut cur));
            cur = wd.to_string();
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}
