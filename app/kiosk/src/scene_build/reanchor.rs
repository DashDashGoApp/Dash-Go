//! FX26t — `push_text`'s line-box re-anchor, as a rule both the BUILD and the SHIFT can ask.
//!
//! WebKit puts a run on its line-box baseline: line top + half the leading + the face's *unrounded*
//! ascent, rounded once. The painter centres the run in its rect using the ROUNDED ascent/descent,
//! so a rect of exactly those metrics (or the CSS line box) can land 1 px off. `push_text` picks the
//! run-rect height whose centring reproduces WebKit's baseline — from a list of candidates, at the
//! run's ABSOLUTE y.
//!
//! That last word is why the console's scroll shift could not be byte-exact: moving a built run by
//! a fractional `dy` keeps the height the OLD offset chose, while a rebuild at the new offset asks
//! the question again with another y and can choose another height (a 3 px taller glyph box: 165 px
//! differing at 1920x1080 for a 17.6 px notch). The rule lives here so both callers run the SAME
//! code — `TextItem` carries `lh`/`asc`/`desc` for the shift to re-ask it.

/// The run-rect height (`rh`) a line-box run at `y` paints at, given its source line-box height
/// `lh` and the face's unrounded ascent/descent. A rect that is really a box height (the `today`
/// day pill) is not re-anchored and keeps `lh`.
pub(crate) fn line_h(y: f64, lh: f64, asc: f32, desc: f32) -> f32 {
    let rs = asc.round() + desc.round();
    let rh = lh as f32;
    // Only a LINE-BOX-height rect (`lh` ~ face metrics + leading) is re-anchored on WebKit's
    // baseline; a rect that is really a box height keeps its own box.
    if rh >= rs - 3.0 && rh <= rs - 1.0 {
        let y = y as f32;
        let want = (y + (rh - (asc + desc)) / 2.0 + asc).floor();
        for cand in [rh, rs, rs + 1.0, rs - 1.0, rs + 2.0, rs - 2.0] {
            if (y + (cand - rs) / 2.0 + asc.round()).round() == want { return cand; }
        }
        return rs;
    }
    rh
}
