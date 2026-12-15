//! FX83 — the To Do card's GRID tracks, split out of `control_set_todo.rs` for the 400-line guard.
//!
//! `todo.css:1-5`'s own `.ctrl-todo-*` column rules are DEAD in 1.5.26: the console bundle's LAST
//! file re-declares every `#ctrl .ctrlpage .actiongroup-grid` to the generic auto-fit
//! (`layout.css:216-226`, then `:266` at <=1100), and an id-qualified selector always out-specifies
//! a class-only one. MEASURED at 1024x600: the card's two-item groups report FOUR tracks
//! (`393 393 0 0`) and its four-item group FOUR 190.5 px tracks, i.e. the compact minimum.
use super::control_disp_ui::GAP;

/// `repeat(auto-fit,minmax(min(100%,<tier>px),1fr))` at the console's tier (`layout.css:264-267`).
pub(super) fn tracks(w: f64, n: usize, vw: f64) -> Vec<f64> {
    let cols = crate::scene_build::control_tier::auto_fit(w, n, crate::scene_build::control_tier::grid_min(vw), GAP);
    let t = (w - GAP * (cols - 1) as f64) / cols as f64;
    vec![t; cols]
}

/// FX96 item 14 — the To Do card's OPTION groups: 2 tracks below 1100, the rule the lock-timing
/// grids already carry.
///
/// `layout.css:264-267` re-minimums every generic grid to 190 px at <=1100, so the card's
/// four-option "dashboard dock" group ran FOUR 190.5 x 70 tracks holding 13 px text and a wrapped
/// `.bd` — the narrowest text block in the console — while the same card's local groups were 2-up.
/// At <=760 it is one column, as everywhere else.
pub(super) fn option_tracks(w: f64, n: usize, vw: f64) -> Vec<f64> {
    use crate::scene_build::control_tier::{compact, narrow};
    if !compact(vw) {
        return tracks(w, n, vw);
    }
    let cols = if narrow(vw) { 1 } else { 2.min(n.max(1)) };
    let t = (w - GAP * (cols - 1) as f64) / cols as f64;
    vec![t; cols]
}

/// A row whose tracks are addressed POSITIONALLY (a field, then one button per track). `auto-fit`
/// may hold FEWER tracks than the row needs — the narrow tier's `1fr` collapse (`layout.css:268-278`)
/// always does, and the compact tier does on a narrow enough body — and indexing past the track
/// vector was a panic, not a paint. Below `need` the row falls back to its own even split.
pub(super) fn tracks_floor(w: f64, n: usize, vw: f64, need: usize) -> Vec<f64> {
    let tr = tracks(w, n, vw);
    if tr.len() >= need {
        return tr;
    }
    super::control::fr_tracks(w - GAP * (need - 1) as f64, need)
}
