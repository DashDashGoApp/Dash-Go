//! F3g — the calendar's SEASONAL DECOR paint: the `seasonalDecor` setting (`off` / `subtle` /
//! `standard`) resolved ONCE per build and consulted by `build_calendar`.
//!
//! The DECISION is the T3 port in `layout::calendar::cal_decor` (app/ui/js/
//! calendar-seasonal-decor.js:9-103): theme -> kind, settings -> mode, the enable/signature gate,
//! the eligible-cell filter (events win over the decal zone), the djb2 month rotation, the
//! density counts and the cellIndex placement
//! + dedupe. This module only (a) builds the `DecorCell` facts the JS filter reads from the
//! calendar the builder actually painted, (b) calls `apply_seasonal_decor` for the placements, and
//! (c) paints each placed decal as an SVG item at the CSS box the JS gives it.
//!
//! What the JS DRAWs (established from the 1.5.26 source, not guessed):
//! * `applySeasonalDecor` (:66-91) appends, into each selected `.daycell`, one
//!   `<div class="seasonal-decor decor-<kind>[ decor-subtle]" aria-hidden="true">` whose ONLY
//!   content is `svgs[(rotation+index)%svgs.length]` — one inline `<svg viewBox="0 0 48 48">` from
//!   `SEASONAL_DECOR_SVGS` (`calendar-decor-art-seasons.js`, `-seasonal.js`, `-observances.js`;
//!   27 kinds x exactly 8). The markup uses `currentColor` plus `var(--pay)`, `var(--bg)`,
//!   `var(--accent)`, `var(--dim)`, `var(--sun)` and no filters/masks/gradients/animation —
//!   the art IS available to the native renderer (inline SVG strings, ported verbatim into
//!   `decor_art.rs`), so it is painted for real, not faked.
//! * `control-visual-style.css:12-19` places it: `position:absolute` in the `.daycell` (which is
//!   `position:relative`, calendar.css:59-66, with a 1px right border), `right:9px;bottom:8px`,
//!   `44x44`, `color:var(--accent)` overridden by the per-kind `.decor-<kind>{color:…}` table
//!   (:35-62), `opacity:.46`. `.decor-subtle` = `36x36` at `opacity:.30` (:18). The lite classes
//!   and `@media(max-width:760px)` shrink it to `34x34;right:6px;bottom:6px` at `.30`
//!   (`.26` when subtle) — the count is NOT reduced on lite (:20-33).
//! * The GATE is `seasonalDecorSignature()` returning `"off"` unless the ACTIVE THEME maps to a
//!   kind (calendar-seasonal-decor.js:31-37). The shipped `basic` theme is not in
//!   `THEME_DECOR_MAP`, so `subtle`/`standard` paint nothing there — exactly the browser's
//!   behaviour — while a mapped theme (e.g. `thanksgiving`) paints 5 or 10 decals.
//!
//! Off is the default and the plan carries no item, so the default frame is byte-identical.
use serde_json::Value;

use crate::data::decortype::{DecorMode, DecorType};
use crate::layout::calendar::cal_decor::{
    apply_seasonal_decor, seasonal_decor_kind, seasonal_decor_signature, DecorCell,
};
use crate::layout::calendar::cal_fit::{CellFit, RowMeasure};
use crate::visual::styles::StyleTable;

use super::keys::seg;
use super::Builder;

/// `.seasonal-decor` box + inset (`control-visual-style.css:12-17`).
pub const SIZE: f64 = 44.0;
pub const INSET_R: f64 = 9.0;
pub const INSET_B: f64 = 8.0;
pub const OPACITY: f32 = 0.46;
/// `.seasonal-decor.decor-subtle` (:18).
pub const SIZE_SUBTLE: f64 = 36.0;
pub const OPACITY_SUBTLE: f32 = 0.30;
/// `@media(max-width:760px)` (:68-72): the compact footprint, which the query changes WITHOUT
/// touching the opacity (so a narrow window keeps `.46` / subtle `.30`).
pub const SIZE_COMPACT: f64 = 34.0;
pub const INSET_COMPACT: f64 = 6.0;
pub const COMPACT_MAX_W: f64 = 760.0;
/// calendar.css pins `.daycell .evlist` at `bottom:4px`: the evlist bottom sits 4px above the
/// cell padding-box bottom, which is where the FX107 decal-zone overlap check is measured from.
const EVLIST_BOTTOM_INSET: f64 = 4.0;

/// The theme custom properties the art references (`base.css:28-47` are the `basic` literals the
/// base style table does not carry; `StyleTable::vars` wins when a theme is applied).
pub struct Palette {
    pub accent: String,
    pub pay: String,
    pub bg: String,
    pub dim: String,
    pub sun: String,
}

impl Palette {
    pub fn from_table(t: &StyleTable) -> Palette {
        let g = |k: &str, d: &str| t.vars.get(k).cloned().unwrap_or_else(|| d.to_string());
        Palette {
            accent: g("--accent", "#8fc4a6"),
            pay: g("--pay", "#cda76a"),
            bg: g("--bg", "#0a0a0d"),
            dim: g("--dim", "#8a8a93"),
            sun: g("--sun", "#d99a9a"),
        }
    }

    /// Resolve the art's `currentColor` (the decal's `color`) and custom properties to concrete
    /// colours: usvg has no cascade, so every `var(…)` must be gone before the painter sees it.
    fn colour(&self, svg: &str, color: &str) -> String {
        svg.replace("currentColor", color)
            .replace("var(--accent)", &self.accent)
            .replace("var(--pay)", &self.pay)
            .replace("var(--bg)", &self.bg)
            .replace("var(--dim)", &self.dim)
            .replace("var(--sun)", &self.sun)
    }
}

/// The per-kind `.decor-<kind>{color:…}` table (`control-visual-style.css:35-62`), which overrides
/// the base `color:var(--accent)` for every mapped kind. `""` keeps the accent.
fn kind_color(kind: &str) -> &'static str {
    match kind {
        "christmas" => "#d8ba5f",
        "halloween" => "#df8a45",
        "thanksgiving" => "#c38e5d",
        "winter" => "#b9d9f7",
        "spring" => "#8fcf9e",
        "autumn" => "#cda76a",
        "summer" => "#e3c85f",
        "valentine" => "#e98ca6",
        "stpatricks" => "#7fd6a8",
        "easter" => "#d6b5f2",
        "newyear" => "#d9c074",
        "america" => "#8bb4d4",
        "pride" => "#d99bea",
        "mardigras" => "#b993e8",
        "lunar" => "#d89a72",
        "oktoberfest" => "#d7a25c",
        "earthday" => "#77c5a1",
        "cincodemayo" => "#e0b75f",
        "juneteenth" => "#d69a63",
        "muertos" => "#e6a241",
        "memorialday" => "#d99494",
        "laborday" => "#e0a760",
        "veterans" => "#8eaee6",
        "mothersday" => "#e69cb4",
        "fathersday" => "#86b5d9",
        "hanukkah" => "#9dc9ee",
        "kwanzaa" => "#d79d5d",
        _ => "",
    }
}

/// The box/opacity the active mode, profile and viewport resolve to (CSS above).
fn decal_box(mode: DecorMode, vw: f64) -> (f64, f64, f64, f32) {
    // D52: the `34 px / .30 / .26` block was the `html.profile-lite` override
    // (`control-visual-style.css:20-33`) and is gone with the tier. Only the narrow-viewport query
    // (`:68-72`) still shrinks the box, and it does not touch the opacity.
    let compact = vw < COMPACT_MAX_W;
    let subtle = mode == DecorMode::Subtle;
    let (size, inset) = if compact {
        (SIZE_COMPACT, INSET_COMPACT)
    } else if subtle {
        (SIZE_SUBTLE, INSET_R)
    } else {
        (SIZE, INSET_R)
    };
    let op = if subtle { OPACITY_SUBTLE } else { OPACITY };
    let inset_b = if compact { INSET_COMPACT } else { INSET_B };
    (size, inset, inset_b, op)
}

/// One build's decor resolution: the signature the build consults, the eight resolved decal
/// markups for the kind, and the placements the ported decision returns.
pub struct DecorPlan {
    sig: String,
    mode: DecorMode,
    kind: String,
    size: f64,
    inset_r: f64,
    inset_b: f64,
    op: f32,
    svg: Vec<String>,
    /// `(cell index in the 7xN row-major grid, art index)` in JS placement order.
    placements: Vec<(usize, u32)>,
}

impl DecorPlan {
    /// Resolve the setting against the ACTIVE table + the calendar this build painted.
    #[allow(clippy::too_many_arguments)]
    pub fn resolve(
        ty: &DecorType,
        table: &StyleTable,
        _profile: &str,
        vw: f64,
        rows: &[Value],
        fits: &[Vec<CellFit>],
        meas: &[RowMeasure],
        pin: &Value,
    ) -> DecorPlan {
        // `seasonalDecorRotationOffset(kind, svgs.length, new Date())` (:50-55) reads the scene's
        // pinned instant (`payload.pin = [y, month0, d, …]`), never the host clock.
        let (year, month0) = (
            pin[0].as_i64().unwrap_or(0),
            pin[1].as_u64().unwrap_or(0) as u32,
        );
        let mode = ty.mode;
        let kind = seasonal_decor_kind(&table.theme, "");
        let sig = seasonal_decor_signature(&kind, mode.key());
        let (size, inset_r, inset_b, op) = decal_box(mode, vw);
        let mut plan = DecorPlan {
            sig,
            mode,
            kind: kind.clone(),
            size,
            inset_r,
            inset_b,
            op,
            svg: Vec::new(),
            placements: Vec::new(),
        };
        if plan.sig == "off" {
            return plan;
        }
        let cells = cell_facts(rows, fits, meas, inset_b, size);
        let out = apply_seasonal_decor(
            &table.theme,
            "",
            Some(mode.key()),
            None,
            year,
            month0,
            &cells,
            true,
        );
        for d in out["decels"]
            .as_array()
            .map(|a| a.as_slice())
            .unwrap_or(&[])
        {
            let (c, i) = (d["c"].as_u64(), d["i"].as_u64());
            if let (Some(c), Some(i)) = (c, i) {
                plan.placements.push((c as usize, i as u32));
            }
        }
        if plan.placements.is_empty() {
            return plan;
        }
        let pal = Palette::from_table(table);
        let color = if kind_color(&kind).is_empty() {
            pal.accent.clone()
        } else {
            kind_color(&kind).to_string()
        };
        match super::decor_art::art(&kind) {
            Some(art) => plan.svg = art.iter().map(|s| pal.colour(s, &color)).collect(),
            // No art for this kind: the decision still reaches the build (sig/placements) but
            // nothing is painted rather than inventing a decal.
            None => plan.placements.clear(),
        }
        plan
    }

    /// The signature the JS reconciles on (`off` or `<mode>:<kind>`) — what the build consults.
    pub fn signature(&self) -> &str {
        &self.sig
    }

    pub fn mode(&self) -> DecorMode {
        self.mode
    }

    pub fn kind(&self) -> &str {
        &self.kind
    }

    pub fn placed(&self) -> usize {
        self.placements.len()
    }

    /// FX31b: the art index this cell earned, `None` when nothing is placed in it. The per-cell
    /// item-run cache folds it into its key: the decal is an ITEM inside the cell.
    pub fn cell_art(&self, cell_index: usize) -> Option<u32> {
        self.placements.iter().find(|(c, _)| *c == cell_index).map(|(_, a)| *a)
    }

    /// Paint the decal this cell earned, if any: `[x,y,w,h]` = the cell's border box as painted,
    /// `border_r`/`border_b` its border widths (the decal is absolute in the cell's PADDING box).
    /// The owner key mirrors the JS DOM in the V2 key grammar (sorted class tokens):
    /// `…>div.daycell…>div.decor-<kind>[.decor-subtle].seasonal-decor[2]>svg[0]`.
    pub fn paint_cell(
        &self,
        b: &mut Builder,
        cell_index: usize,
        r: [f64; 4],
        border_r: f64,
        border_b: f64,
        cell_key: &str,
    ) {
        let Some(&(_, art)) = self.placements.iter().find(|(c, _)| *c == cell_index) else {
            return;
        };
        let Some(svg) = self.svg.get(art as usize) else {
            return;
        };
        let x = r[0] + r[2] - border_r - self.inset_r - self.size;
        let y = r[1] + r[3] - border_b - self.inset_b - self.size;
        let mut cls = vec![
            "seasonal-decor",
            if self.mode == DecorMode::Subtle {
                "decor-subtle"
            } else {
                ""
            },
        ];
        let color_key = format!("decor-{}", self.kind);
        cls.push(&color_key);
        cls.retain(|c| !c.is_empty());
        cls.sort_unstable();
        let decor_key = format!("{cell_key}>{}", seg("div", &cls, None, 2));
        let key = format!("{decor_key}>{}", seg("svg", &[], None, 0));
        b.push_svg_op([x, y, self.size, self.size], svg, self.op, &key);
    }
}

/// `DecorCell` facts for the painted calendar (`seasonalDecorCells`): the cell's `today`/
/// `other` classes, `dataset.cellLanes` (`cell["cl"]`), whether the `.evlist` holds a visible
/// `.ev`/`.more` after the autofit pass — `.more` only exists when something is hidden
/// (`cal_fit` writes empty text otherwise), so an empty `more_text` counts as absent — and
/// FX107's `ev_overlap`: the visible content bottom (`CellFit::content_bottom`) reaching the
/// decal zone (evlist height + 4px bottom inset - the mode/profile decal box).
fn cell_facts(rows: &[Value], fits: &[Vec<CellFit>], meas: &[RowMeasure], inset_b: f64, size: f64) -> Vec<DecorCell> {
    let mut out = Vec::with_capacity(rows.len() * 7);
    for (ri, row) in rows.iter().enumerate() {
        for ci in 0..7 {
            let cell = &row["cells"][ci];
            let cls = cell["cls"].as_str().unwrap_or("daycell");
            let f = fits.get(ri).and_then(|r| r.get(ci));
            let vis = f.map(|f| f.vis.iter().any(|v| *v)).unwrap_or(false);
            let more = f
                .map(|f| !f.more_hidden && !f.more_text.is_empty())
                .unwrap_or(false);
            let lanes = cell["cl"]
                .as_str()
                .filter(|s| !s.is_empty() && *s != "0")
                .map(str::to_string);
            let visible = vis || more;
            // FX107 owner rule: the decal zone top (offset-0 evlist-top coords) is
            // evlist_h0 + 4 (calendar.css bottom:4px) - inset_b - size; a visible chip or
            // "+N more" row reaching it hides the decal.
            let ev_overlap = visible
                && match (f, meas.get(ri).and_then(|r| r.cells.get(ci))) {
                    (Some(f), Some(m)) => f.content_bottom > m.evlist_h0 + EVLIST_BOTTOM_INSET - inset_b - size,
                    _ => false,
                };
            out.push(DecorCell {
                today: cls.split(' ').any(|c| c == "today"),
                other: cls.split(' ').any(|c| c == "other"),
                lanes,
                has_evlist: true,
                visible_event: visible,
                ev_overlap,
            });
        }
    }
    out
}
