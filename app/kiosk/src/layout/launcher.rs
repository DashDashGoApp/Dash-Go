//! App-launcher overlay geometry — native layout of `css/dashboard/app-launcher.css` + the static
//! shell in `index.html`, reproduced the way WebKitGTK 2.52.6 lays it out. All rects are WebKit
//! `LayoutUnit`s: 1/64 CSS px integers (`LPU = 64`). Validated integer-exact for every painted
//! launcher box at six viewports (1920x1080, 2560x1440, 1280x720, 1024x600, 900x540, 800x480)
//! against live WebKitGTK 2.52.6 display-list captures (`fixtures/layout/webkit_launcher_*.json`,
//! sanitized geometry only); see tests/layout_launcher.rs.
//!
//! Model (each rule cited to CSS/observed boxes):
//! - `#applauncher` scrim: `position:fixed;inset:0` → viewport box; `place-items:center` centers
//!   the panel inside its content box (`padding:clamp(8px,1.8vw,18px)`, border-box).
//! - Panel: `width:min(820px,100%)`, `height:min(760px,calc(100vh - 16px))`, `padding:clamp(12px,
//!   2vw,18px)`, 1px border; `@media(max-height:660px)`/`(max-width:600px)` overrides (the width
//!   rule is written last and wins where both match).
//! - Panel grid rows `auto minmax(0,1fr) auto` = head / grid / status; auto tracks take the item's
//!   margin-box height (head `margin-bottom:12px`, status `margin-top:4px`).
//! - Head content height = max(close 48px, h2 line box + 4px + p line box). Line boxes snap to
//!   whole CSS px **floor** (observed: `floor(32*1.08)=34`, `floor(15*1.25)=18`, head = 56, grid
//!   top = 179+56+12 = 247, exact in the display list). The status `min-height:1.25em` is a block
//!   constraint, not a line box → stays fractional (22.75px track at 1920).
//! - Grid/tile tracks: `repeat(3,minmax(0,1fr))` with `gap:clamp(7px,1.35vw,14px)`; fr sizes come
//!   from WebKit's double-precision flex loop (see `fr_tracks`) — integer-exact at all six
//!   captures, including where the last track carries a +1/64 f64 rounding artifact.
//! - Centering of an oversized panel (1280x720: 704px panel in a 684px scrim content box)
//!   safe-overflows to the start edge: centering offset clamps at 0 (observed panel.y = 18px).
//! - vw → LayoutUnit converts with 1/64 truncation (`vw64`); only reachable for `gap` in a narrow
//!   viewport dead-band (1024–1037 wide at height > 660) where no capture exists yet.
//! - `dpr` is 1 (R0b harness); CSS px == device px there.
use serde_json::Value;

pub const LPU: i64 = 64; // WebKit LayoutUnit: 1/64 CSS px

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RectL {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

impl RectL {
    /// Rect as whole-pixel integers; panics if any edge is fractional (used for the boxes whose
    /// WebKit rects are integer-exact).
    pub fn ints(self) -> [i64; 4] {
        [self.x, self.y, self.w, self.h]
            .map(|v| assert_int(v, "fractional LayoutUnit where an integer rect was expected"))
    }
    pub fn has_frac(self) -> bool {
        [self.x, self.y, self.w, self.h].iter().any(|v| v % LPU != 0)
    }
    pub fn right(self) -> i64 { self.x + self.w }
    pub fn bottom(self) -> i64 { self.y + self.h }
}

fn assert_int(v: i64, msg: &str) -> i64 {
    assert_eq!(v % LPU, 0, "{msg}: {v}/64");
    v / LPU
}

fn px(p: i64) -> i64 { p * LPU }

/// CSS `vw` at layout-viewport width `w_px` (CSS px) → LayoutUnit, truncated toward zero.
fn vw64(w_px: i64, num: i64, den: i64) -> i64 {
    w_px * num * LPU / (den * 100)
}

fn clamp64(lo: i64, v: i64, hi: i64) -> i64 { v.max(lo).min(hi) }

/// Snap a line box height to whole CSS px, floor — WebKit line placement snaps line bottoms to
/// device pixels (dpr 1); validated against the menu display list (head = 56px at 1920).
fn line_box(lh64: i64) -> i64 { lh64 / LPU * LPU }

/// Static launcher registry (`app/ui/js/app-launcher.js` DASHBOARD_APPS) in grid order:
/// `availableDashboardApps()` = sort by `order`. Replayed against fixtures/layout/app_order.json.
pub const APP_TILES: [(&str, i32); 9] = [
    ("chalkboard", 10),
    ("radar", 20),
    ("todo", 30),
    ("grocery", 40),
    ("family-board", 45),
    ("chore-wheel", 50),
    ("maintenance", 60),
    ("routines", 70),
    ("dashboard-control", 80),
];

/// Registry order: sort by `order` ascending — mirrors `availableDashboardApps()`.
pub fn app_grid_order() -> [(&'static str, i32); 9] {
    let mut t = APP_TILES;
    t.sort_by_key(|(_, o)| *o);
    t
}

#[derive(Debug, Clone, Copy)]
pub struct LauncherGeom {
    pub scrim: RectL,   // #applauncher (viewport)
    pub panel: RectL,   // .app-launcher-panel border box
    pub head: RectL,    // .app-launcher-head (grid row 1)
    pub close: RectL,   // #applauncherclose
    pub grid: RectL,    // #applaunchergrid (grid row 2, content box = tiles + gaps)
    pub status: RectL,  // #applauncherstatus (grid row 3; zero rect under max-height:660)
    pub tiles: [RectL; 9], // .app-launcher-tile ×9, row-major in registry order
    pub outer_pad: i64, // #applauncher padding (LayoutUnit)
    pub pad: i64,       // panel padding (LayoutUnit)
    pub gap: i64,       // grid gap (LayoutUnit)
}

/// Compute the launcher geometry for a viewport in CSS px (integers, as the tier grid uses).
pub fn layout_launcher(view_w: i64, view_h: i64) -> LauncherGeom {
    let (w, h) = (px(view_w), px(view_h));
    let short_h = view_h <= 660; // @media(max-height:660px)
    let short_w = view_w <= 600; // @media(max-width:600px) — later in the file, wins over the above

    // #applauncher scrim: fixed inset:0, padding clamp(8px,1.8vw,18px) → 7px under max-height:660.
    let outer_pad = if short_h { px(7) } else { clamp64(px(8), vw64(view_w, 18, 10), px(18)) };
    let (inner_w, inner_h) = (w - 2 * outer_pad, h - 2 * outer_pad);

    // Panel: min(820px,100%) × min(760px,calc(100vh-16px)); media overrides as ordered in CSS.
    let panel_w = if short_w { inner_w } else { px(820).min(inner_w) };
    let panel_h = if short_w {
        h - px(12)
    } else if short_h {
        h - px(14)
    } else {
        px(760).min(h - px(16))
    };
    // place-items:center → free space /2 in LayoutUnit arithmetic (trunc toward zero); on
    // overflow (taller panel than the scrim content box, e.g. 1280x720) WebKit safe-overflows
    // to the start edge — offset clamps to 0 (verified vs capture: panel.y = padding edge).
    let panel = RectL {
        x: outer_pad + ((inner_w - panel_w) / 2).max(0),
        y: outer_pad + ((inner_h - panel_h) / 2).max(0),
        w: panel_w,
        h: panel_h,
    };

    // Panel content box: border-box, 1px border, padding clamp(12px,2vw,18px) → 10px under either media.
    let pad = if short_h || short_w { px(10) } else { clamp64(px(12), vw64(view_w, 20, 10), px(18)) };
    let border = px(1);
    let (cx, cy) = (panel.x + border + pad, panel.y + border + pad);
    let (cw, ch) = (panel_w - 2 * (border + pad), panel_h - 2 * (border + pad));

    // Row 1: .app-launcher-head, margin-bottom 12px (8px under max-height:660); head is itself
    // grid `minmax(0,1fr) auto` gap 10px, align-items:start.
    let mb = if short_h { px(8) } else { px(12) };
    let close_sz = if short_h { px(46) } else { px(48) }; // min-width/height 48px (46px ≤660)
    let h2_fs = clamp64(px(22), vw64(view_w, 24, 10), px(32)); // font: 800 clamp(22px,2.4vw,32px)/1.08
    let p_fs = clamp64(px(12), vw64(view_w, 15, 10), px(15)); // clamp(12px,1.5vw,15px); line-height 1.25
    let h2_line = line_box(h2_fs * 108 / 100);
    let p_block = if short_h { 0 } else { px(4) + line_box(p_fs * 125 / 100) }; // p margin-top 4; hidden ≤660
    let head_h = close_sz.max(h2_line + p_block);
    let head = RectL { x: cx, y: cy, w: cw, h: head_h };
    let close = RectL { x: cx + cw - close_sz, y: cy, w: close_sz, h: close_sz };

    // Row 3: .app-launcher-status margin-top 4px, min-height 1.25em, display:none ≤660.
    let status_track = if short_h { 0 } else { px(4) + p_fs * 125 / 100 };

    // Row 2: #applaunchergrid fills the remainder.
    let grid = RectL { x: cx, y: cy + head_h + mb, w: cw, h: ch - head_h - mb - status_track };
    let status = if short_h {
        RectL { x: cx, y: grid.bottom(), w: cw, h: 0 }
    } else {
        RectL { x: cx, y: grid.bottom() + px(4), w: cw, h: status_track - px(4) }
    };

    // 3×3 fr tracks: WebKit's fractional-track loop (see fr_tracks) over the gap-reduced box.
    let gap = if short_h || short_w { px(7) } else { clamp64(px(7), vw64(view_w, 135, 100), px(14)) };
    let (col_w, row_h) = (fr_tracks(grid.w - 2 * gap), fr_tracks(grid.h - 2 * gap));
    let mut tiles = [RectL { x: 0, y: 0, w: 0, h: 0 }; 9];
    let mut ty = grid.y;
    for r in 0..3 {
        let mut tx = grid.x;
        for c in 0..3 {
            tiles[r * 3 + c] = RectL { x: tx, y: ty, w: col_w[c], h: row_h[r] };
            tx += col_w[c] + gap;
        }
        ty += row_h[r] + gap;
    }

    LauncherGeom { scrim: RectL { x: 0, y: 0, w, h }, panel, head, close, grid, status, tiles, outer_pad, pad, gap }
}

/// Sizes for three `minmax(0,1fr)` tracks sharing `usable` LayoutUnits (gaps subtracted).
/// Replicates WebKit 2.52.6 `GridTrackSizingAlgorithm::computeFlexFactorUnitSize` +
/// `computeFlexSizedTracksGrowth` operation-for-operation:
///   flexFraction = usable.toDouble()/64 / max(1.0, 3.0)              // f64 CSS px
///   per track:   frShare   = flexFraction * 1.0 + leftOverSize       // f64 CSS px
///                stretched = LayoutUnit(frShare) → (frShare*64) as int  // static_cast trunc
///                base      = max(min-size 0, stretched)
///                leftover  = max(frShare - stretched/64, 0.0)
/// Rust f64 is IEEE-754 (same as the C++ doubles), so this reproduces WebKit's sub-1/64
/// distribution noise bit-for-bit: whether the last track lands 1/64 above floor(usable/3)
/// depends on floating-point rounding at the truncation boundary (observed: +1/64 at
/// 1920x1080 rows+cols, 1024x600/900x540 rows; no +1/64 at 1024x600/900x540 cols), which pure
/// integer "give the remainder to the last track" rules get wrong. Do not simplify to ints.
fn fr_tracks(usable_raw: i64) -> [i64; 3] {
    let flex_fraction = (usable_raw as f64 / LPU as f64) / 3.0f64.max(1.0);
    let mut leftover = 0.0f64;
    let mut out = [0i64; 3];
    for slot in out.iter_mut() {
        let fr_share = flex_fraction * 1.0 + leftover;
        let stretched = (fr_share * LPU as f64) as i64; // static_cast<int>: trunc toward zero
        *slot = stretched.max(0); // max(minmax min-size 0, stretchedSize)
        leftover = (fr_share - stretched as f64 / LPU as f64).max(0.0);
    }
    out
}

/// LayoutUnit rect from a recorded display-list `r` (float CSS px, always exact multiples of 1/64).
pub fn rect_from_display_list(r: &Value) -> RectL {
    let c = r.as_array().expect("display-list rect must be an array");
    let u = |i: usize| -> i64 {
        let v = c[i].as_f64().expect("display-list rect numbers");
        (v * LPU as f64).round() as i64
    };
    RectL { x: u(0), y: u(1), w: u(2), h: u(3) }
}
