//! T5 — the optional dashboard Lists dock (`#listsdock`), ported from 1.5.26
//! `app/ui/css/dashboard/lists-dock.css` + `app/ui/js/lists-dock.js`.
//!
//! The dock is an **in-flow third grid row**, never an overlay (`lists-dock.css:1-2`):
//! ```css
//! #app.lists-dock-visible{grid-template-rows:minmax(0,1fr) var(--compliment-height) var(--listsdock-compact-h);
//!   grid-template-areas:"calendar sidebar" "compliment sidebar" "listsdock listsdock";}
//! ```
//! `#app`'s default grid is `minmax(0,1fr) var(--compliment-height)` with a 3 px gap
//! (`base.css:116-124`), so turning the dock on leaves the calendar column with one whole row
//! (`64px`) and one more grid gap LESS, and the sidebar column (which spans rows 1-2) with the
//! same `64+3` less. Everything else is unchanged: the compliment lane's height, the sidebar
//! width, the calendar header. That is the entire layout impact — [`DockFrame`] carries it, and
//! the composition hooks (`dash::build_dashboard_docked`, `sections::DashboardBuilder::set_dock`)
//! pass the trimmed height into `sidebar_geom` and the trimmed `#calwrap` into `build_calendar`.
//!
//! **Capture-only facts** (all witnessed by `fixtures/visual/scenes/dock_1920x1080.json`):
//! the section is the `#app` grid's `listsdock` area (full viewport width, `border-top:1px
//! var(--line)`); the head is a `auto minmax(0,1fr) auto` grid with `padding:8px 16px`, `gap:10px`
//! and `min-height:64px` (so it overflows the 63 px content box by 1 px, exactly as captured);
//! the summary column is a baseline-aligned flex (`gap:8px`) holding the 17px/850 title and the
//! 14px/750 dim count; the ticker is a 999 px-radius pill with `min-height:44px`, its TWO
//! aria-hidden copies laid out by `padding:0 48px 0 14px` and `line-height:42px`; the toggle is
//! `min-height:46px`, `padding:0 14px`, `radius:14px`, `font:800 15px/1`.
//!
//! Paint styles are built INLINE, not read from the S2 table: the style fixtures were captured
//! with the dock hidden (`#listsdock{display:none}`, `lists-dock.css:21`), so no `listsdock`
//! owner exists in them — the same reason `scene_build::launcher`'s overlay carries inline styles.
//! Values are the stock theme's tokens (`base.css:29-39`); a themed dashboard does not retint the
//! dock yet (recorded follow-up).
//!
//! The marquee is a CSS keyframes transform (`listsdock-ticker-crawl`, 0 -> -50 % of the TRACK)
//! whose duration the JS stamps from the measured overflow (`lists_ticker::measure_ticker`). The
//! pure position function lives in [`super::listsdock_ticker`]; painting the static resting frame
//! (t = 0) needs no loop hook. At 1920x1080 the joined text does not overflow, so `is-moving` is
//! not even set at the owner's viewport.
use serde_json::Value;

use crate::render::Replay;
use crate::visual::styles::{FontStyle, Outline, PaintStyle};
use crate::visual::theme_ink::DockInk;

use super::keys::seg;
use super::listsdock_bp::{self, Bp};
use super::paint::paint_run_style;
use super::{Builder, Rect};

/// `#app`'s grid gap (`base.css:123`; `layout::sidebar_geom::APP_GRID_GAP`).
pub const DOCK_GAP: f64 = 3.0;
/// `.listsdock-ticker-copy{padding:0 48px 0 14px}` — the LEFT inset is not in any media block.
const TICKER_COPY_PAD_L: f64 = 14.0;
/// `.listsdock-head{min-height:64px}` at the wide branch (`lists-dock.css:35`); the breakpoint
/// table owns the 58 px compact value ([`Bp::compact_h`]).
pub const HEAD_H: f64 = 64.0;
/// `--listsdock-compact-h` (`lists-dock.css:4`), the wide branch of [`Bp::compact_h`].
pub const DOCK_COMPACT_H: f64 = 64.0;

// F25-5: the dock's colours are the ACTIVE THEME's (`visual::theme_ink::DockInk`), resolved once
// per build from the style table's theme and passed in. Each rule is cited where it is used; the
// `basic` ink reproduces the stock tokens the committed `dock`/`dockexp` captures were painted
// with (`base.css:27-43`).

/// `--sans` (`base.css:20`) exactly as the S2 table computes it.
pub const SANS_STACK: &str = "\"Libre Franklin\", \"Libre Franklin Fallback\", system-ui, \"Noto Sans\", \"DejaVu Sans\", sans-serif";

/// What the dock does to the app grid, in CSS px. `cal_trim` shortens the calendar column
/// (`#calwrap`), `side_vh` is the sidebar column's height (it spans rows 1-2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DockFrame {
    /// The dock row's height (`--listsdock-compact-h`, or the expanded clamp).
    pub row_h: f64,
    /// Calendar column trim: the dock row plus the grid gap it introduces.
    pub cal_trim: f64,
    /// Sidebar column height.
    pub side_vh: f64,
}

/// `#app.lists-dock-visible{grid-template-rows:... var(--listsdock-expanded-h)}` with
/// `--listsdock-expanded-h:clamp(142px,28vh,238px)` (`lists-dock.css:5,14-15`) — the wide branch;
/// `clamp(128px,27vh,174px)` below 900 px (`:148`).
pub fn expanded_row_h(vh: f64) -> f64 { expanded_row_h_at(1920.0, vh) }

/// [`expanded_row_h`] at viewport width `vw` (`@media(max-width:900px)`).
pub fn expanded_row_h_at(vw: f64, vh: f64) -> f64 { lu(listsdock_bp::of(vw).expanded_h(vh)) }

/// The dock row's height for this (annotated) summary: `--listsdock-expanded-h` while
/// `#app.lists-dock-expanded` is set, else the compact `--listsdock-compact-h`. The 2-arg form is
/// the >900 px branch (kept for callers that have no viewport, e.g. the expanded-row tests).
pub fn row_h(dock: &Value, vh: f64) -> f64 { row_h_at(dock, 1920.0, vh) }

/// [`row_h`] at viewport width `vw`: `--listsdock-compact-h` is 64 px, or 58 px at <=900
/// (`lists-dock.css:4,148`).
pub fn row_h_at(dock: &Value, vw: f64, vh: f64) -> f64 {
    let bp = listsdock_bp::of(vw);
    match dock.get("expanded").and_then(Value::as_bool) {
        Some(true) => lu(bp.expanded_h(vh)),
        _ => bp.compact_h,
    }
}

/// `expanded ? "Collapse" : "View items"` (`lists-dock.js:340`).
pub fn toggle_label(expanded: bool) -> &'static str {
    if expanded { "Collapse" } else { TOGGLE }
}

/// The grid consequence of a dock row of `row_h` in a `vh`-tall app.
pub fn frame(vh: f64, row_h: f64) -> DockFrame {
    DockFrame { row_h, cal_trim: row_h + DOCK_GAP, side_vh: (vh - row_h - DOCK_GAP).max(0.0) }
}

/// `dashboardListsDockHasOpenItems` (`lists-dock.js:41-46`): a FINITE `totalOpenCount` decides,
/// else any slot's `openCount` > 0. The dock paints only when this is true.
pub fn has_open_items(summary: &Value) -> bool {
    if let Some(t) = summary.get("totalOpenCount") {
        let n = match t {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => s.trim().parse::<f64>().ok(),
            Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            Value::Null => Some(0.0),
            _ => None,
        };
        if let Some(n) = n.filter(|n| n.is_finite()) {
            return n > 0.0;
        }
    }
    super::super::layout::lists_ticker::summary_slots(summary)
        .iter()
        .any(|s| s.get("openCount").map(|v| js_num(v) > 0.0).unwrap_or(false))
}

fn js_num(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
        Value::Bool(b) => if *b { 1.0 } else { 0.0 },
        Value::Null => 0.0,
        _ => f64::NAN,
    }
}

pub(crate) fn lu(v: f64) -> f64 { (v * 64.0).floor() / 64.0 }

/// `dashboardListsDockRender`'s count run: `Number(summary.totalOpenCount)||0` + " open".
pub fn count_text(summary: &Value) -> String {
    let n = js_num(summary.get("totalOpenCount").unwrap_or(&Value::Null));
    let n = if n.is_nan() { 0.0 } else { n };
    // `${count} open` — JS number formatting (integers print without a fraction).
    format!("{} open", crate::layout::radar::js_num_string(n))
}

/// The head's `.listsdock-title` string (`lists-dock.js:337`).
pub const TITLE: &str = "Lists";
/// The collapsed toggle's label (`:340`: `expanded?"Collapse":"View items"`).
pub const TOGGLE: &str = "View items";

pub(crate) fn font(size: f64, weight: &str, lh: &str) -> FontStyle {
    FontStyle {
        family: SANS_STACK.to_string(),
        size,
        weight: weight.to_string(),
        style: "normal".into(),
        letter_spacing: 0.0,
        line_height: lh.to_string().into(),
        text_transform: "none".into(),
        text_align: "start".into(),
        white_space: "nowrap".into(),
        text_overflow: "clip".into(),
    }
}

pub(crate) fn style(bg: &str, color: &str, border: &str, bw: [f64; 4], rad: f64, f: FontStyle) -> PaintStyle {
    PaintStyle {
        sig: String::new(),
        tag: String::new(),
        classes: Vec::new(),
        background_color: bg.to_string(),
        background_image: String::new(),
        color: color.to_string(),
        opacity: 1.0,
        border_width: bw,
        border_style: [(); 4].map(|_| "none".into()),
        border_color: [(); 4].map(|_| border.to_string()),
        border_radius: [rad; 4],
        box_shadow: String::new(),
        outline: Outline { width: 0.0, style: "none".into(), color: String::new(), offset: 0.0 },
        font: f,
        padding: [0.0; 4],
        visibility: "visible".into(),
        display: "block".into(),
    }
}

/// A box style with only the sides that actually paint (the border shorthand's `0` sides stay
/// `none`, so the painter never draws a phantom edge).
pub(crate) fn bordered(bg: &str, color: &str, border: &str, sides: [bool; 4], width: [f64; 4], rad: f64, f: FontStyle) -> PaintStyle {
    let mut s = style(bg, color, border, width, rad, f);
    s.border_style = [0, 1, 2, 3].map(|i| if sides[i] && width[i] > 0.0 { "solid".into() } else { "none".into() });
    s
}

/// The resolved dock head geometry at `(vw, vh)`, all rects in CSS px.
#[derive(Clone, Debug, PartialEq)]
pub struct DockGeom {
    pub section: Rect,
    pub head: Rect,
    pub title: Rect,
    pub count: Rect,
    pub ticker: Rect,
    pub copy0: Rect,
    pub copy1: Rect,
    pub toggle: Rect,
    pub toggle_text: Rect,
    /// `#app.lists-dock-expanded` — the row height and the toggle label follow it.
    pub expanded: bool,
    /// The expanded body (None while compact: `#app.lists-dock-visible:not(.lists-dock-expanded)
    /// .listsdock-body{display:none}`, `lists-dock.css:89`).
    pub body: Option<super::listsdock_body::BodyGeom>,
    /// The breakpoint branch these rects were resolved in (paint reads the same table).
    pub bp: Bp,
}

/// One line's glyph-box height from a `line-height` string (`1.1` -> floor(px*1.1); `normal`
/// -> round(ascent)+round(descent)+round(line-gap), the skill's `line-height:normal` rule).
pub(crate) fn line_h(lh: &str, px: f64, m: &crate::render::TextMetrics) -> f64 {
    if lh == "normal" {
        m.ascent.round() as f64 + m.descent.round() as f64 + m.line_gap.round() as f64
    } else {
        let n: f64 = lh.trim_end_matches("px").parse().unwrap_or(1.0);
        (px * n).floor()
    }
}

/// Half-leading: distance from a line box's top to its glyph box's top.
pub(crate) fn lead(lh_box: f64, m: &crate::render::TextMetrics) -> f64 {
    (lh_box - (m.ascent + m.descent) as f64) / 2.0
}

/// Lay the dock out. `vh` is the app height; the dock row occupies its bottom `row_h` px. `dock` is
/// the annotated summary (`data::todo_dock_ui::annotate`): its `expanded` flag decides the toggle's
/// label and whether the body lays out.
pub fn geom(vw: f64, vh: f64, row_h: f64, dock: &Value, ticker_text: &str, rp: &mut Replay) -> DockGeom {
    let top = vh - row_h;
    let expanded = dock.get("expanded").and_then(Value::as_bool) == Some(true);
    let title = TITLE;
    let count = count_text(dock);
    let toggle = toggle_label(expanded);
    let bp = listsdock_bp::of(vw);
    let section = [0.0, top, vw, row_h];
    // `border-top:1px` (`lists-dock.css:22`) sits inside the border box, so the head starts 1 px down.
    // `.listsdock-head{min-height:64px}` (58 below 900, `:35,148`) — the body takes the rest of an
    // expanded row and 0 px of the compact one (`grid-template-rows:auto minmax(0,1fr)`).
    let head = [0.0, top + 1.0, vw, bp.compact_h];
    let content_y = top + 1.0 + bp.head_pad_y;
    let content_h = bp.compact_h - 2.0 * bp.head_pad_y;
    let left = bp.head_pad_x;
    let right = vw - bp.head_pad_x;

    // --- summary: `.listsdock-summary{display:flex;align-items:baseline;gap:8px}` -----------
    let mt = rp.measure_cached(title, SANS_STACK, 850, bp.title_fs as f32, 0.0);
    let mc = rp.measure_cached(&count, SANS_STACK, 750, bp.count_fs as f32, 0.0);
    let lh_t = line_h("1.1", bp.title_fs, &mt);
    let lh_c = line_h("normal", bp.count_fs, &mc);
    // baseline offsets inside each item's own line box, then the shared flex baseline
    let (dt, dc) = (lead(lh_t, &mt) + mt.ascent as f64, lead(lh_c, &mc) + mc.ascent as f64);
    let base = dt.max(dc);
    let sum_h = base + (lh_t - dt).max(lh_c - dc);
    let sum_top = content_y + lu(((content_h - sum_h) / 2.0).max(0.0));
    let title_r = [left, sum_top + (base - dt), mt.width as f64, lh_t];
    let count_r = [left + mt.width as f64 + bp.summary_gap, sum_top + (base - dc), mc.width as f64, lh_c];

    // --- toggle: `auto` column, `.listsdock-action{min-height:46px;padding:0 14px;border:1px}` --
    let mo = rp.measure_cached(toggle, SANS_STACK, 800, bp.action_fs as f32, 0.0);
    let tog_w = lu(mo.width as f64 + 2.0 * bp.action_pad + 2.0);
    let tog_x = right - tog_w;
    let tog_y = content_y + lu((content_h - bp.action_h) / 2.0);
    let toggle_r = [tog_x, tog_y, tog_w, bp.action_h];
    let tog_lh = line_h("1", bp.action_fs, &mo);
    // A button centres its inline content in the content box (border 1, padding 0 vertically).
    let tog_line = tog_y + 1.0 + (((bp.action_h - 2.0) - tog_lh) / 2.0).max(0.0);
    let toggle_text = [tog_x + 1.0 + bp.action_pad, tog_line, mo.width as f64, tog_lh];

    // --- ticker: the `1fr` column between the summary and the toggle -----------------------
    let sum_w = mt.width as f64 + bp.summary_gap + mc.width as f64;
    let tick_x = left + sum_w + bp.head_gap;
    let tick_w = (tog_x - bp.head_gap - tick_x).max(1.0);
    let tick_y = content_y + lu((content_h - bp.ticker_h) / 2.0);
    let ticker = [tick_x, tick_y, tick_w, bp.ticker_h];
    let copy_w = lu(copy_advance_at(ticker_text, bp.ticker_fs, rp) + TICKER_COPY_PAD_L + bp.copy_pad_r);
    let copy_x = tick_x + 1.0 + TICKER_COPY_PAD_L;
    let copy_y = tick_y + 1.0;
    let body = expanded.then(|| super::listsdock_body::geom(vw, (row_h - 1.0 - bp.compact_h).max(0.0), top + 1.0 + bp.compact_h, dock, rp));
    DockGeom {
        section,
        head,
        title: title_r,
        count: count_r,
        ticker,
        copy0: [copy_x, copy_y, copy_w, bp.copy_line],
        copy1: [copy_x + copy_w, copy_y, copy_w, bp.copy_line],
        toggle: toggle_r,
        toggle_text,
        expanded,
        body,
        bp,
    }
}

/// The line the ticker's copy is laid out at: WebKit sizes `.listsdock-ticker-copy` to the text's
/// **hinted** width (every glyph advance snapped to a whole device px at dashboard sizes,
/// `layout::calendar::cal_wrap::quantized_width`), and copy[1] starts at copy[0] + that width. The
/// raw T2 sum differs by ~0.04 px/char over a 166-char run, which is exactly the 7.1 px the
/// second copy used to sit left of the capture — measured, not assumed: `tests/listsdock_capture`
/// joins copy[1] on this width and prints both numbers.
pub fn copy_advance(text: &str, rp: &mut Replay) -> f64 { copy_advance_at(text, 15.0, rp) }

/// [`copy_advance`] at the branch's `.listsdock-ticker` font size (15 px wide, 14 px at <=900).
pub fn copy_advance_at(text: &str, fs: f64, rp: &mut Replay) -> f64 {
    crate::layout::calendar::cal_wrap::quantized_width(text, SANS_STACK, 750, fs as f32, 0.0, &mut |t, st, w, px, ls| {
        rp.measure_cached(t, st, w, px, ls).width as f64
    })
}

/// The ticker band on its own: the pill, its viewport/track and the TWO aria-hidden copies, the
/// whole track translated by `dx` (CSS px). `dx = 0` is the resting frame the static build paints;
/// the marquee driver re-paints the SAME band with the animated offset, so a frame can damage the
/// ticker rect alone. `head` is the head's owner key (the keys match the static capture when the
/// real key is passed).
pub fn build_band(b: &mut Builder, head: &str, g: &DockGeom, dx: f64, ticker_text: &str, ink: &DockInk, rp: &mut Replay) {
    let tick_key = format!("{head}>{}", seg("button", &["listsdock-ticker"], None, 0));
    // `.listsdock-ticker{background:var(--panel);border:1px solid var(--line-soft);color:var(--fg)}`
    // (`lists-dock.css:48-59`).
    let tick_st = g.bp.ticker_style(ink);
    b.push_box(g.ticker, &tick_st, &tick_key);
    let vp = format!("{tick_key}>{}", seg("span", &["listsdock-ticker-viewport"], None, 0));
    let tr = format!("{vp}>{}", seg("span", &["listsdock-ticker-track"], None, 0));
    // `.listsdock-ticker{overflow:hidden}` clips the track; `#listsdock` clips the head, so a copy's
    // right overflow is clipped exactly as the capture paints it.
    b.push_clip(g.ticker);
    let copy_st = g.bp.copy_style(ink);
    for (i, r) in [g.copy0, g.copy1].iter().enumerate() {
        let key = format!("{tr}>{}~t0", seg("span", &["listsdock-ticker-copy"], None, i));
        paint_run_style(b, &copy_st, &key, [r[0] + dx, r[1], r[2], g.bp.copy_line], g.bp.copy_line, ticker_text, rp);
    }
    b.pop_clip();
}

/// Paint the dock. `app` is the `#app` owner key; the dock's owner paths hang off it exactly as
/// the capture's do (`section#listsdock[2]` — the third child of `#app`).
pub fn build_dock(b: &mut Builder, g: &DockGeom, app: &str, summary: &Value, ticker_text: &str, ink: &DockInk, rp: &mut Replay) {
    let sec = format!("{app}>{}", seg("section", &[], Some("listsdock"), 2));
    let head = format!("{sec}>{}", seg("header", &["listsdock-head"], Some("listsdock-head"), 0));
    // `#listsdock{border-top:1px solid var(--line);background:var(--bg);color:var(--fg)}`
    // (`lists-dock.css:21-31`).
    let sec_st = bordered(&ink.bg, &ink.fg, &ink.line, [true, false, false, false], [1.0, 0.0, 0.0, 0.0], 0.0, font(14.0, "400", "normal"));
    b.push_box(g.section, &sec_st, &sec);
    // `.listsdock-head{background:var(--bg)}` (`:41`).
    let head_st = style(&ink.bg, &ink.fg, &ink.line, [0.0; 4], 0.0, font(14.0, "400", "normal"));
    b.push_box(g.head, &head_st, &head);

    let sum = format!("{head}>{}", seg("div", &["listsdock-summary"], None, 0));
    let title_key = format!("{sum}>{}~t0", seg("div", &["listsdock-title"], None, 0));
    // `.listsdock-title` inherits `color:var(--fg)` from `#listsdock` (`:29,44`).
    let title_st = g.bp.title_style(ink);
    paint_run_style(b, &title_st, &title_key, g.title, g.title[3], TITLE, rp);
    let count_key = format!("{sum}>{}~t0", seg("div", &["listsdock-count"], None, 1));
    // `.listsdock-count{color:var(--dim)}` (`:45`).
    let count_st = g.bp.count_style(ink);
    let count = count_text(summary);
    paint_run_style(b, &count_st, &count_key, g.count, g.count[3], &count, rp);

    // --- ticker pill + copies ----------------------------------------------------------------
    build_band(b, &head, g, 0.0, ticker_text, ink, rp);

    // --- toggle ---------------------------------------------------------------------------
    let tog_key = format!("{head}>{}", seg("button", &["listsdock-action", "primary"], None, 1));
    // `.listsdock-action{background:var(--card);border:1px solid var(--line)}` + `.primary`
    // `{border-color:var(--accent);color:var(--accent)}` (`:67-77`).
    let tog_st = g.bp.toggle_style(ink);
    b.push_box(g.toggle, &tog_st, &tog_key);
    let tt_key = format!("{tog_key}~t0");
    let tt_st = g.bp.toggle_text_style(ink);
    paint_run_style(b, &tt_st, &tt_key, g.toggle_text, g.toggle_text[3], toggle_label(g.expanded), rp);

    // --- the expanded body (tabs, toolbar, task rows) ---------------------------------------
    if let Some(body) = &g.body {
        super::listsdock_body::build_body(b, &sec, body, ink, rp);
    }
}
