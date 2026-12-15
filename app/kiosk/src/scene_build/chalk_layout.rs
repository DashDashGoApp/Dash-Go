//! F17 — the CHALKBOARD's head/foot geometry, 1:1 with `chalkboard.css` at tag v1.5.26.
//!
//! Every number is read off the frozen sheet (line numbers are the tag's `app/ui/chalkboard.css`)
//! and pinned against the committed WebKit unit (`fixtures/visual/scenes/chalk_<WxH>.json`, whose
//! `chalkProbe` records the head/tools/colors/board/foot boxes this module reproduces):
//!
//! * `#chalkboard{position:fixed;inset:0;padding:18px}` (`:2`); `@media(max-width:1600px){padding:10px}`
//!   (`:11`); `@media(max-width:720px){padding:7px}` (`:12`). The panel is `flex:1` inside that pad
//!   (`:3`), so `panel = [pad, pad, vw-2pad, vh-2pad]` with a 1 px border (`:3`).
//! * `.cb-head{display:flex;gap:12px;align-items:center;padding:12px 14px;
//!   border-bottom:1px solid var(--line)}` (`:4`). Its content height is the tallest item: the
//!   close button, whose `font:24px` line box FLOORS to `floor(24*1.15)=27` plus `9px` padding and
//!   `1px` border on each side = 47 px — that is why the 1.5.26 head is 72 px, not the 67 the
//!   42 px tool pill would give (`chalkProbe.head` = `[19,19,1882,72]`).
//! * `.cb-title{margin-right:auto;min-width:220px;font:850 22px/1.1}` (`:4`): the title absorbs the
//!   free space, so everything after it is RIGHT-aligned (`chalkProbe.tools` starts at x=879.578125
//!   of a 1882 px head). `.cb-tools,.cb-colors{display:flex;gap:8px}` (`:6`); `.cb-btn` =
//!   `padding:9px 12px;font:800 15px/1.15;min-height:42px` (`:6`) so a tool's width is its run plus
//!   24+2; `.cb-color{width:44px;height:44px}` (`:6`); `.cb-small{padding:8px 10px;font-size:14px}`
//!   (`:6`); `.cb-close{font-size:24px;min-width:46px}` (`:6`).
//! * `@media(max-width:1600px)` reflows the head to THREE rows (`:11`): `flex-wrap:wrap;gap:8px;
//!   padding:10px`; the title takes `flex:1 1 260px` and the close/undo/redo ride its row by order,
//!   `.cb-tools` becomes a `repeat(6,minmax(72px,1fr))` grid at 100% (gap 7), and `.cb-colors`
//!   `flex:1 0 100%;justify-content:center;gap:9px;padding-top:1px` with 38 px swatches. `.cb-btn`
//!   drops to `padding:8px 9px` (so every button is 2 px narrower than the wide tier's).
//! * `.cb-foot{display:flex;gap:10px;align-items:center;flex-wrap:wrap;padding:10px 14px;
//!   border-top:1px solid var(--line);font-size:14px}` (`:8`); `.cb-label{color:var(--dim);
//!   font-weight:800}`; `.cb-board-pick{display:inline-flex;gap:4px;padding:3px;border-radius:14px;
//!   border:1px solid var(--line)}` and `.cb-board-choice{padding:8px 13px;font:850 14px/1.1}`
//!   (`:8`); `.cb-status{margin-left:auto;min-width:220px;text-align:right;color:var(--dim)}` (`:8`).
//!   The foot's 1 px border-top and 10 px padding put the content at `foot.y+11` (`chalkProbe.foot`
//!   = `[19,998,1882,63]`, first button at y=1009).
//!
//! The `fr` track sizing is WebKit's loop, not a division: `frShare = F + leftover;
//! t = trunc(frShare*64); leftover = frShare - t/64`, which is what makes the 1024 unit's six tool
//! tracks `157.828125` with the leftover landing on tracks 3 and 6 (`chalkProbe.tools`).
//!
//! Tiers <=720 / <=430 are ported from `:12-13` (declared, not captured: the two committed units are
//! 1920 and 1024); they are gated only by `chalk_layout::tests`.
use crate::render::Replay;

use super::Rect;

/// The breakpoint tiers (`@media` blocks at `:11,12,13`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier { Wide, Medium, Small, Tiny }

impl Tier {
    pub fn of(vw: f64) -> Tier {
        if vw <= 430.0 { Tier::Tiny } else if vw <= 720.0 { Tier::Small } else if vw <= 1600.0 { Tier::Medium } else { Tier::Wide }
    }
}

#[derive(Clone)]
pub struct ChalkGeom {
    pub tier: Tier,
    pub root: Rect,
    pub panel: Rect,
    pub head: Rect,
    /// `.cb-title` box (the h2) — the run sits inside it, vertically centred.
    pub title: Rect,
    pub title_fs: f64,
    pub title_lh: f64,
    /// `.cb-board-state` pill, its 16 px dot and its `<b>` run box.
    pub pill: Rect,
    pub pill_dot: Rect,
    pub pill_text: Rect,
    pub pill_fs: f64,
    pub tools: Rect,
    pub tool: [Rect; 6],
    pub colors: Rect,
    pub swatch: [Rect; 6],
    pub undo: Rect,
    pub redo: Rect,
    pub close: Rect,
    pub board: Rect,
    pub foot: Rect,
    /// The foot's content row (below its border + padding).
    pub foot_content: Rect,
    pub label: Rect,
    pub pick: Rect,
    pub pick_btn: [Rect; 2],
    pub clear_temp: Rect,
    pub clear_all: Rect,
    /// `.cb-actions.show` — the clear-all confirm (`showClearAllConfirm`, `chalkboard.js:144-153`).
    /// `[0.0; 4]` while the confirm is closed: the box is `display:none` then, and 1.5.26's foot
    /// does not reserve any room for it.
    pub actions: Rect,
    /// `.cb-action-label`'s inline box — the `span` inside `.cb-actions`, `padding:0 3px`
    /// (`chalkboard.css:9`), so its BORDER box is `3` px wider than the run on each side.
    pub action_label: Rect,
    /// `button.cb-action` boxes: `Keep board`, then `Clear all` (`.cb-danger`).
    pub action_btn: Vec<Rect>,
    /// `.cb-status` — right-aligned in the foot, `min-width:220px`.
    pub status: Rect,
}

/// The clear-all confirm's box model (`chalkboard.css:9`, `chalkboard.js:144-153`): `.cb-actions`
/// is `padding:4px 6px` + a 1 px border with a 6 px gap between its three children; `.cb-action` is
/// `padding:7px 9px`, `min-height:36px`, `font:850 13px/1.1`; `.cb-action-label` is the foot's own
/// 14 px face (`font-size:14px` on `.cb-foot`, `:8`) with `padding:0 3px`.
pub const ACT_PAD_X: f64 = 6.0;
pub const ACT_GAP: f64 = 6.0;
pub const ACT_FS: f64 = 13.0;
pub const ACT_PAD_X_BTN: f64 = 9.0;
pub const ACT_BTN_H: f64 = 36.0;
pub const ACT_H: f64 = ACT_BTN_H + 2.0 * 4.0 + 2.0;
pub const ACT_LABEL_PAD: f64 = 3.0;
/// `.cb-foot`'s 14 px line box, the same one `.cb-label` sits in (17 px).
pub const ACT_LABEL_LH: f64 = 17.0;

/// Intrinsic run widths the capture PINS. WebKit's 15 px advances are hinted (P/e/n paint
/// 10/9/9.484 = 28.484 px where a shaped measure gives 10.34/8.82/9.0 = 28.155), and the `↶`/`↷`
/// arrows resolve through a fallback face (51.0 px, not the 57.6 a shaped measure returns), so every
/// width the layout CONSUMES is a measurement from the committed unit — the seams-are-inputs rule.
/// One row per `(text, px, weight)`; an unknown string falls back to the per-glyph hinted measure.
const PINNED: &[(&str, u32, u32, f64)] = &[
    ("Chalkboard", 22, 850, 123.578), ("Chalkboard", 20, 850, 111.609), ("Dark board", 13, 900, 74.641),
    ("Pen", 15, 800, 28.484), ("Marker", 15, 800, 54.297), ("Highlighter", 15, 800, 83.422),
    ("Fill", 15, 800, 22.0), ("Edit", 15, 800, 29.828), ("Eraser", 15, 800, 49.734),
    ("\u{21b6} Undo", 14, 800, 51.0), ("\u{21b7} Redo", 14, 800, 50.563), ("\u{00d7}", 24, 800, 14.0),
    ("Board", 14, 800, 40.719), ("Dark", 14, 850, 34.0), ("Light", 14, 850, 35.719),
    ("Clear temp", 14, 800, 74.719), ("Clear all", 14, 800, 55.0),
];

pub fn run_w(rp: &mut Replay, text: &str, weight: u32, size: f64) -> f64 {
    if let Some((_, _, _, w)) = PINNED.iter().find(|(t, px, fw, _)| *t == text && *px as f64 == size && *fw == weight) {
        return *w
    }
    // Fallback: snap every glyph advance to a whole px but the last (WebKit's inline-box width).
    let m = rp.measure_cached(text, "Libre Franklin", weight, size as f32, 0.0);
    let n = m.caret.len();
    if n < 2 { return m.width as f64 }
    let mut w = 0.0;
    for i in 0..(n - 1) {
        let adv = (m.caret[i + 1] - m.caret[i]) as f64;
        w += if i + 1 == n - 1 { adv } else { (adv + 0.5).floor() };
    }
    w
}

/// `line-height:normal` glyph height at a size (the run box `paint_run_style` centres in its line).
fn gh(rp: &mut Replay, weight: u32, size: f64) -> f64 {
    let m = rp.measure_cached("H", "Libre Franklin", weight, size as f32, 0.0);
    (m.ascent + m.descent) as f64
}

/// WebKit's fr track sizing with a carried leftover (see the module doc).
pub fn fr_tracks(free: f64, n: usize) -> Vec<f64> {
    let mut out = Vec::with_capacity(n);
    let mut leftover = 0.0f64;
    for _ in 0..n {
        let share = free / n as f64 + leftover;
        let t = (share * 64.0).trunc() / 64.0;
        leftover = (share - t).max(0.0);
        out.push(t);
    }
    out
}

pub fn geom(vw: f64, vh: f64, confirm: bool, rp: &mut Replay) -> ChalkGeom {
    if confirm { geom_row(vw, vh, Some(("Clear the entire chalkboard?", &["Keep board", "Clear all"])), rp) } else { geom_row(vw, vh, None, rp) }
}

/// [`geom`] with an arbitrary `.cb-actions` row in the foot: the clear-all confirm, or FX38c's
/// Edit row (`showActions`, `chalkboard.js:154-159`) — `(label, button labels)`.
pub fn geom_row(vw: f64, vh: f64, row: Option<(&str, &[&str])>, rp: &mut Replay) -> ChalkGeom {
    let confirm = row.is_some();
    let tier = Tier::of(vw);
    let pad = match tier { Tier::Wide => 18.0, Tier::Medium => 10.0, _ => 7.0 };
    let panel: Rect = [pad, pad, vw - 2.0 * pad, vh - 2.0 * pad];
    let root: Rect = [0.0, 0.0, vw, vh];

    // Tier constants (`:4,6,11,12,13`).
    let (hpad_x, hpad_y, hgap) = match tier {
        Tier::Wide => (14.0, 12.0, 12.0),
        Tier::Medium => (10.0, 10.0, 8.0),
        _ => (8.0, 8.0, 6.0),
    };
    // `.cb-btn{padding:9px 12px}` (`:6`); `@media(max-width:1600px){.cb-btn{padding:8px 9px}}` (`:11`)
    // and `.cb-small{padding:8px 10px}` (`:6`, whose horizontal padding the media rule overrides).
    let btn_pad = match tier { Tier::Wide => 12.0, _ => 9.0 };
    let (btn_pad_y, btn_pad_y_small) = match tier { Tier::Wide => (9.0, 8.0), _ => (8.0, 8.0) };
    // `.cb-small{padding:8px 10px}` keeps its 10 px horizontal at the wide tier; below 1600 the later
    // `@media .cb-btn{padding:8px 9px}` wins for the small buttons too.
    let small_pad = if tier == Tier::Wide { 10.0 } else { btn_pad };
    let (btn_fs, btn_min_h, small_min_h): (f64, f64, f64) = match tier {
        Tier::Wide => (15.0, 42.0, 42.0),
        Tier::Medium => (15.0, 42.0, 40.0),
        _ => (14.0, 40.0, 40.0),
    };
    let small_fs: f64 = if tier == Tier::Tiny { 13.0 } else { 14.0 };
    let sw_sz: f64 = match tier { Tier::Wide => 44.0, Tier::Medium => 38.0, Tier::Small => 34.0, Tier::Tiny => 32.0 };
    let sw_gap = match tier { Tier::Wide => 8.0, Tier::Medium => 9.0, _ => 7.0 };
    let title_fs: f64 = match tier { Tier::Wide => 22.0, Tier::Medium => 20.0, _ => 18.0 };
    let title_lh = (title_fs * 1.1).floor();
    let close_fs: f64 = if tier == Tier::Wide || tier == Tier::Medium { 24.0 } else { 22.0 };
    let close_min_w = if matches!(tier, Tier::Wide | Tier::Medium) { 46.0 } else { 42.0 };
    let close_lh = (close_fs * 1.15).floor();

    // ---- head: one row on the wide tier, three wrapped rows at <=1600 ---------------------------
    let head_top = panel[1] + 1.0;
    let inner_x = panel[0] + 1.0 + hpad_x;
    let inner_w = panel[2] - 2.0 - 2.0 * hpad_x;
    let close_w = (run_w(rp, "\u{00d7}", 800, close_fs) + 2.0 * btn_pad + 2.0).max(close_min_w);
    let close_h = (close_lh + 2.0 * btn_pad_y + 2.0).max(btn_min_h);
    let undo_w = run_w(rp, "\u{21b6} Undo", 800, small_fs) + 2.0 * small_pad + 2.0;
    let redo_w = run_w(rp, "\u{21b7} Redo", 800, small_fs) + 2.0 * small_pad + 2.0;
    let undo_h = (small_fs * 1.15).floor() + 2.0 * btn_pad_y_small + 2.0;
    let undo_h = undo_h.max(small_min_h);
    let tool_w: Vec<f64> = ["Pen", "Marker", "Highlighter", "Fill", "Edit", "Eraser"].iter()
        .map(|t| run_w(rp, t, 800, btn_fs) + 2.0 * btn_pad + 2.0).collect();
    // `#cbboardstate`: 1 px border, 5px 9px padding (4px 7px at <=720), 7 px gap (5 at <=720).
    let (pill_px, pill_py, pill_gap) = if matches!(tier, Tier::Wide | Tier::Medium) { (9.0, 5.0, 7.0) } else { (7.0, 4.0, 5.0) };
    let dot = if matches!(tier, Tier::Wide | Tier::Medium) { 16.0 } else { 13.0 };
    let pill_fs = 13.0;
    let pill_lh = gh(rp, 900, pill_fs);
    let pill_txt_w = run_w(rp, "Dark board", 900, pill_fs);

    let (head_h, title, pill, pill_dot, pill_text, tools, tool, colors, swatch, undo, redo, close);
    if tier == Tier::Wide {
        let row_h = close_h.max(44.0).max(btn_min_h); // the close button is the tallest item
        let cy = head_top + hpad_y;
        let right = inner_x + inner_w;
        close = [right - close_w, cy + (row_h - close_h) / 2.0, close_w, close_h];
        redo = [close[0] - hgap - redo_w, cy + (row_h - undo_h) / 2.0, redo_w, undo_h];
        undo = [redo[0] - hgap - undo_w, cy + (row_h - undo_h) / 2.0, undo_w, undo_h];
        let colors_w = 6.0 * sw_sz + 5.0 * sw_gap;
        let cx = undo[0] - hgap - colors_w;
        colors = [cx, cy + (row_h - sw_sz) / 2.0, colors_w, sw_sz];
        let tools_w = tool_w.iter().sum::<f64>() + 5.0 * 8.0;
        let tx = colors[0] - hgap - tools_w;
        tools = [tx, cy + (row_h - btn_min_h) / 2.0, tools_w, btn_min_h];
        let mut acc = tx;
        tool = std::array::from_fn(|i| { let r = [acc, tools[1], tool_w[i], btn_min_h]; acc += tool_w[i] + 8.0; r });
        swatch = std::array::from_fn(|i| [cx + i as f64 * (sw_sz + sw_gap), colors[1], sw_sz, sw_sz]);
        // The title takes every px left of the tools; its run is centred in the row and the pill
        // (28 px) rides inside it.
        title = [inner_x, cy, tx - hgap - inner_x, row_h];
        let pill_w = 2.0 + 2.0 * pill_px + dot + pill_gap + pill_txt_w;
        let pill_h = 2.0 + 2.0 * pill_py + dot.max(pill_lh);
        let px = inner_x + run_w(rp, "Chalkboard", 850, title_fs) + 13.0;
        pill = [px, cy + (row_h - pill_h) / 2.0, pill_w, pill_h];
        pill_dot = [px + 1.0 + pill_px, pill[1] + 1.0 + pill_py + (pill_h - 2.0 - 2.0 * pill_py - dot) / 2.0, dot, dot];
        pill_text = [pill_dot[0] + dot + pill_gap, pill[1] + 1.0 + pill_py, pill_txt_w, pill_lh];
        head_h = 2.0 * hpad_y + row_h + 1.0;
    } else {
        // `@media(max-width:1600px)`: row 1 = title/undo/redo/close, row 2 = tools grid, row 3 = colors.
        let row1 = close_h.max(undo_h).max(title_lh);
        let y0 = head_top + hpad_y;
        close = [inner_x + inner_w - close_w, y0 + (row1 - close_h) / 2.0, close_w, close_h];
        redo = [close[0] - hgap - redo_w, y0 + (row1 - undo_h) / 2.0, redo_w, undo_h];
        undo = [redo[0] - hgap - undo_w, y0 + (row1 - undo_h) / 2.0, undo_w, undo_h];
        title = [inner_x, y0, undo[0] - hgap - inner_x, row1];
        let pill_w = 2.0 + 2.0 * pill_px + dot + pill_gap + pill_txt_w;
        let pill_h = 2.0 + 2.0 * pill_py + dot.max(pill_lh);
        let px = inner_x + run_w(rp, "Chalkboard", 850, title_fs) + 13.0;
        pill = [px, y0 + (row1 - pill_h) / 2.0, pill_w, pill_h];
        pill_dot = [px + 1.0 + pill_px, pill[1] + 1.0 + pill_py + (pill_h - 2.0 - 2.0 * pill_py - dot) / 2.0, dot, dot];
        pill_text = [pill_dot[0] + dot + pill_gap, pill[1] + 1.0 + pill_py, pill_txt_w, pill_lh];
        let ty = y0 + row1 + hgap;
        tools = [inner_x, ty, inner_w, btn_min_h];
        let cols = match tier { Tier::Medium => 6, Tier::Small => 3, Tier::Tiny => 2, Tier::Wide => 6 };
        let g = match tier { Tier::Medium => 7.0, _ => 6.0 };
        let tracks = fr_tracks(inner_w - g * (cols - 1) as f64, cols);
        let mut xs = Vec::new();
        let mut acc = inner_x;
        for t in &tracks { xs.push(acc); acc += t + g; }
        tool = std::array::from_fn(|i| [xs[i % cols], ty, tracks[i % cols], btn_min_h]);
        let cy = ty + btn_min_h + hgap + if tier == Tier::Medium { 1.0 } else { 0.0 };
        let total = 6.0 * sw_sz + 5.0 * sw_gap;
        let cx = inner_x + (inner_w - total) / 2.0;
        colors = [cx, cy, total, sw_sz];
        swatch = std::array::from_fn(|i| [cx + i as f64 * (sw_sz + sw_gap), cy, sw_sz, sw_sz]);
        head_h = 2.0 * hpad_y + row1 + hgap + btn_min_h + hgap + sw_sz + if tier == Tier::Medium { 1.0 } else { 0.0 } + 1.0;
    }
    let head: Rect = [panel[0] + 1.0, head_top, panel[2] - 2.0, head_h];

    // ---- foot ----------------------------------------------------------------------------------
    let (fpad_x, fpad_y, fgap) = match tier { Tier::Wide | Tier::Medium => (14.0, 10.0, 10.0), _ => (8.0, 8.0, 7.0) };
    let foot_bottom = panel[1] + panel[3] - 1.0;
    let pick_pad = 3.0;
    let (ch_px, ch_py) = if matches!(tier, Tier::Wide | Tier::Medium) { (13.0, 8.0) } else { (10.0, 7.0) };
    let ch_lh = (14.0f64 * 1.1).floor();
    let ch_h = 2.0 + 2.0 * ch_py + ch_lh;
    let dark_w = run_w(rp, "Dark", 850, 14.0) + 2.0 * ch_px + 2.0;
    let light_w = run_w(rp, "Light", 850, 14.0) + 2.0 * ch_px + 2.0;
    let pick: Rect = [0.0, 0.0, 2.0 + 2.0 * pick_pad + dark_w + 4.0 + light_w, 2.0 + 2.0 * pick_pad + ch_h];
    let ct_w = run_w(rp, "Clear temp", 800, small_fs) + 2.0 * small_pad + 2.0;
    let ca_w = run_w(rp, "Clear all", 800, small_fs) + 2.0 * small_pad + 2.0;
    let label_w = run_w(rp, "Board", 800, 14.0);
    // FX15 (3): `.cb-actions.show` is a FLEX ITEM of the foot (`chalkboard.css:8-9`), so while the
    // clear-all confirm is up it sets the row's CROSS size (46 px) and every other item re-centres
    // in it — the foot grows by 4 px, and `.cb-board{flex:1}` hands those 4 px to the board. That
    // is exactly what the DOM does when `showClearAllConfirm` appends the box.
    let (act_label_w, btn_w): (f64, Vec<f64>) = match row {
        Some((label, btns)) => (
            run_w(rp, label, 900, 14.0) + 2.0 * ACT_LABEL_PAD,
            btns.iter().map(|b| run_w(rp, b, 850, ACT_FS) + 2.0 * ACT_PAD_X_BTN + 2.0).collect(),
        ),
        None => (0.0, Vec::new()),
    };
    // `.cb-actions{display:inline-flex;gap:6px;padding:4px 6px;border:1px solid}` (`:9`).
    let actions_w = act_label_w + 2.0 * ACT_PAD_X + 2.0 + btn_w.len() as f64 * ACT_GAP + btn_w.iter().sum::<f64>();
    let actions_h = ACT_H;
    let foot_content_h = pick[3].max(undo_h).max(if confirm { actions_h } else { 0.0 });
    let foot_h = 1.0 + 2.0 * fpad_y + foot_content_h;
    let foot: Rect = [panel[0] + 1.0, foot_bottom - foot_h, panel[2] - 2.0, foot_h];
    let fc_y = foot[1] + 1.0 + fpad_y;
    let mut fx = foot[0] + fpad_x;
    let label: Rect = [fx, fc_y + (foot_content_h - 17.0) / 2.0, label_w, 17.0];
    fx += label_w + fgap;
    let pick_box: Rect = [fx, fc_y + (foot_content_h - pick[3]) / 2.0, pick[2], pick[3]];
    let pick_btn = [
        [pick_box[0] + 1.0 + pick_pad, pick_box[1] + 1.0 + pick_pad, dark_w, ch_h],
        [pick_box[0] + 1.0 + pick_pad + dark_w + 4.0, pick_box[1] + 1.0 + pick_pad, light_w, ch_h],
    ];
    fx = pick_box[0] + pick_box[2] + fgap;
    let clear_temp: Rect = [fx, fc_y + (foot_content_h - undo_h) / 2.0, ct_w, undo_h];
    fx += ct_w + fgap;
    let clear_all: Rect = [fx, fc_y + (foot_content_h - undo_h) / 2.0, ca_w, undo_h];
    // `#cbactions` (`showClearAllConfirm`, `chalkboard.js:144-153`): the foot's NEXT flex item, one
    // `gap` after `Clear all`, centred in the row. Its own box: `padding:4px 6px`, a 1 px border
    // and the 6 px gap between its three children (`chalkboard.css:9`), so its content box starts
    // at `+7` / `+5` and is 36 px tall (`.cb-action`'s `min-height`).
    let actions: Rect = if confirm {
        [clear_all[0] + ca_w + fgap, fc_y + (foot_content_h - actions_h) / 2.0, actions_w, actions_h]
    } else { [0.0; 4] };
    let (acx, acy) = (actions[0] + ACT_PAD_X + 1.0, actions[1] + 4.0 + 1.0);
    // `.cb-action-label{padding:0 3px}` — an inline box, so its LINE box is centred in the 36 px
    // content row exactly like every `.cb-action` label is inside its button.
    let action_label: Rect = if confirm {
        [acx + ACT_LABEL_PAD, acy + (ACT_BTN_H - ACT_LABEL_LH) / 2.0, act_label_w - 2.0 * ACT_LABEL_PAD, ACT_LABEL_LH]
    } else { [0.0; 4] };
    let mut bx = acx + act_label_w;
    let action_btn: Vec<Rect> = btn_w.iter().map(|w| { bx += ACT_GAP; let r = [bx, acy, *w, ACT_BTN_H]; bx += w; r }).collect();
    let status_w = 220.0f64;
    let status: Rect = [foot[0] + foot[2] - fpad_x - status_w, fc_y + (foot_content_h - 20.0) / 2.0, status_w, 20.0];

    let board: Rect = [panel[0] + 1.0, head[1] + head[3], panel[2] - 2.0, foot[1] - (head[1] + head[3])];
    ChalkGeom {
        tier, root, panel, head, title, title_fs, title_lh,
        pill, pill_dot, pill_text, pill_fs,
        tools, tool, colors, swatch, undo, redo, close,
        board, foot, foot_content: [foot[0] + fpad_x, fc_y, foot[2] - 2.0 * fpad_x, foot_content_h],
        label, pick: pick_box, pick_btn, clear_temp, clear_all, actions, action_label, action_btn, status,
    }
}

#[cfg(test)]
#[path = "chalk_layout_tests.rs"]
mod tests;
