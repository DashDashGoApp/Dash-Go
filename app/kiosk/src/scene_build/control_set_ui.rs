//! F22j — the Settings page's shared widgets, each quoted from the frozen CSS (tag v1.5.26) and
//! calibrated against the committed captures (`fixtures/visual/scenes/controlsec*_1920x1080.json`).
//!
//! * `div.ctrlstate` — `.ctrlstate{border:1px solid var(--line-soft);border-radius:14px;
//!   padding:13px 14px;background:var(--ctrl-fill-quiet);color:var(--fg);line-height:1.35}`
//!   (`dashboard/control-theme-actions-lite.css:37`), title `.ctrlstate-title{font-weight:800;
//!   font-size:16px;line-height:1.15}` (`:42`) and `.ctrlstate-detail{font-size:13px;
//!   color:var(--dimmer);margin-top:4px}` (`:43`).
//! * `button.cbtn` — `min-height:48`, `padding:7px 12px`, `font-size:15px`, `font-weight:800`
//!   (`consistency.css:117-122`), its label a TEXT NODE centred on the flex line
//!   (`control-ui.js:155-163`).
//! * `caction` — `span.bt{font-size:16px;line-height:1.15;font-weight:850}` +
//!   `span.bd{font-size:13px;line-height:1.3;color:var(--dim);margin-top:4px}`
//!   (`layout.css:188-190`; `.profileoption`/`#ctrlloc` re-declare their own sizes).
//! * `.ctrlrow.compact` — flex row, `gap:12` (`control-overlay.css:47`).
use super::control::Painter;

/// One run placed by its GLYPH box (`ascent+descent`), so its first glyph lands exactly at `y`:
/// the reference reports the glyph box, and this is how the measured lines of the Location and
/// People cards are placed (the CSS line-height chain lands within a pixel of these).
pub(crate) fn run_at(p: &mut Painter, x: f64, y: f64, w: f64, text: &str, st: &crate::visual::styles::PaintStyle, key: &str) {
    let weight = st.font.weight.parse::<u32>().unwrap_or(400);
    let m = p.rp.measure_cached(text, &st.font.family, weight, st.font.size as f32, st.font.letter_spacing as f32);
    let gh = (m.ascent + m.descent) as f64;
    p.run([x, y, w, gh], text, st, key);
}
