//! F4 — the event map's GEOMETRY half, split out of `event_map` for the crate's 400-line guard:
//! the toolbar/stage boxes (`event-popup-compact.css:39-69`), the button hit test a live press
//! needs ([`hits`]) and the `1/64 px` snap. `event_map` re-exports every item, so no path moved.
use super::event_map::MapState;

/// The toolbar's constants, all read off `event-popup-compact.css:39-56`.
pub(super) const PAD: f64 = 8.0; // `.maptoolbar{padding:8px}`
pub(super) const GAP: f64 = 8.0; // `.maptoolbar{gap:8px}` (one column)
pub(super) const GROUP_GAP: f64 = 5.0; // `.mapcontrolgroup{gap:5px}`
pub(super) const ROW_GAP: f64 = 6.0; // `.mapcontrolrow{gap:6px}`
pub(super) const HEAD_H: f64 = 10.0; // `.mapcontrolheading{font-size:10px;line-height:1}`
pub(super) const BTN_H: f64 = 44.0; // `min-height:44px`

/// `LayoutUnit` snap (`1/64 px`).
pub(super) fn lu(v: f64) -> f64 {
    (v * 64.0).round() / 64.0
}

/// Every box the toolbar paints, relative to the block's top-left — the capture's owner-keyed boxes
/// come from exactly these numbers.
pub struct MapBlocks {
    pub toolbar_h: f64,
    pub stage_h: f64,
    pub style_buttons: Vec<[f64; 4]>,
    pub zoom_buttons: Vec<[f64; 4]>,
}

/// `aspect-ratio:26/11` above 640x700, else `height:clamp(154px,28vh,208px)`
/// (`event-popup-compact.css:60-69`).
pub fn stage_height(w: f64, vw: f64, vh: f64) -> f64 {
    if vw > 640.0 && vh > 700.0 {
        lu(w * 11.0 / 26.0)
    } else {
        (0.28 * vh).clamp(154.0, 208.0)
    }
}

/// The block's geometry for a `w`-wide slot: the toolbar (8 px padding, two stacked groups of an
/// 8 px gap, a 1 px bottom rule) and the stage.
pub fn blocks(w: f64, vw: f64, vh: f64) -> MapBlocks {
    let content = w - 2.0 - 2.0 * PAD; // inside the 1 px border + padding
    let g1 = HEAD_H + GROUP_GAP + BTN_H;
    let g2 = 1.0 + PAD + HEAD_H + GROUP_GAP + BTN_H;
    let toolbar_h = PAD + g1 + GAP + g2 + PAD + 1.0;
    let row1_top = PAD + HEAD_H + GROUP_GAP;
    let row2_top = PAD + g1 + GAP + 1.0 + PAD + HEAD_H + GROUP_GAP;
    let s_cell = (content - ROW_GAP) / 2.0;
    let z_cell = (content - 2.0 * ROW_GAP) / 3.0;
    let style_buttons = (0..2).map(|i| [PAD + i as f64 * (s_cell + ROW_GAP), row1_top, s_cell, BTN_H]).collect();
    let zoom_buttons = (0..3).map(|i| [PAD + i as f64 * (z_cell + ROW_GAP), row2_top, z_cell, BTN_H]).collect();
    MapBlocks { toolbar_h, stage_h: stage_height(w - 2.0, vw, vh), style_buttons, zoom_buttons }
}

/// Which toolbar button a press landed on (`event-maps.js:94-96`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapChoice {
    Style(usize),
    Zoom(usize),
}

/// Every toolbar button's SCREEN box for a block painted at `(ox, oy)`. The zoom row's rects are
/// re-based exactly as `paint` does (`rc[1] = r2_top - ty`), so a hit and the painted box agree.
pub fn hits(w: f64, vw: f64, vh: f64, ox: f64, oy: f64) -> Vec<(MapChoice, [f64; 4])> {
    let bl = blocks(w, vw, vh);
    // `paint` draws the block's toolbar at `(x + 1, y + 1)` — inside the 1 px border — so every
    // button box it pushes sits 1 px right/down of the block-relative table. A hit table derived
    // from the block origin alone is therefore 1 px off the painted box in BOTH axes; this adds
    // the same offset `paint` does, which is what makes a press land on what the user sees.
    let (ox, oy) = (ox + 1.0, oy + 1.0);
    let mut out = Vec::new();
    for (i, r) in bl.style_buttons.iter().enumerate() {
        out.push((MapChoice::Style(i), [ox + r[0], oy + r[1], r[2], r[3]]));
    }
    let g1 = HEAD_H + GROUP_GAP + BTN_H;
    let g2_top = PAD + g1 + GAP;
    let r2_top = g2_top + 1.0 + PAD + HEAD_H + GROUP_GAP;
    for (i, r) in bl.zoom_buttons.iter().enumerate() {
        out.push((MapChoice::Zoom(i), [ox + r[0], oy + r2_top, r[2], r[3]]));
    }
    out
}

/// The block's border-box height (0 for `Off`); the caller adds the 10 px top margin.
pub fn block_height(w: f64, vw: f64, vh: f64, state: &MapState) -> f64 {
    match state {
        MapState::Off => 0.0,
        MapState::Loading => (0.25 * vh).clamp(148.0, 228.0),
        MapState::Ready(_) => {
            let b = blocks(w, vw, vh);
            2.0 + b.toolbar_h + b.stage_h
        }
    }
}
