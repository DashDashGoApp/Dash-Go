//! F22d — the Display page's **Visual style** card body (`#ctrlvisualstyle`), 1:1 with
//! `control-visual-style.js` + `dashboard/control-visual-style.css`.
//!
//! The body is three children in one `flex-direction:column;gap:10px` stack
//! (`control-visual-style.css:2`): the `ctrlStateCard("info", …)` explainer (`:10`) and two
//! `actionGroup`s of choice buttons (`:12-46`), each finished with `ctrlApplyBalancedGridCount`
//! (`control-ui.js:172-178`) so the icon grid is a 3+2 of `repeat(6,minmax(0,1fr))` with items 4/5
//! at columns 2/4 (`layout.css:249-252`) and the décor grid a plain 3-up (`:247`). A choice is
//! `cbtn(label,"visualchoice"+(current?" on":""))` (`:1-6`) holding a `.visualiconpreview` swatch
//! (icons only), a `.visualchoice-title` and a `.visualchoice-sub`; both grids use the card's LOCAL
//! 8 px gap, not the shared 12 (`control-visual-style.css:3`).
use crate::visual::styles::{FontStyle, PaintStyle};

use super::control::{font, lh_explicit, lh_normal, style, Painter};
use super::control_overview::wrap_text;
use super::keys::seg;

/// `WEATHER_ICON_STYLES` in `control-visual-style.js:14` order (`settings-runtime.js:43-49`).
pub(crate) const ICONS: [(&str, &str, &str); 5] = [
    ("soft", "Soft", "Current softened dashboard SVGs."),
    ("bold", "Bold", "Thicker shapes for distance."),
    ("outline", "Outline", "Line-art weather symbols."),
    ("contrast", "High contrast", "Brighter sun/cloud/rain colors."),
    ("playful", "Playful", "Rounder, more colorful icons."),
];
/// `SEASONAL_DECOR_MODES` in `control-visual-style.js:36` order (`settings-runtime.js:50-54`).
pub(crate) const DECOR: [(&str, &str, &str); 3] = [
    ("off", "Off", "No holiday decoration layer."),
    ("subtle", "Subtle", "About every fourth eligible day: empty days and event days with enough clear space."),
    ("standard", "Standard", "About every other eligible day: empty days and event days with enough clear space."),
];

/// `#ctrlvisualstyle`'s body: `(icon style, décor mode)` are the two selected choice keys.
pub(crate) fn body(p: &mut Painter, key: &str, x: f64, w: f64, top: f64, icon: &str, decor: &str) -> f64 {
    let tok = p.t.clone();
    let host = format!("{key}>{}>{}", seg("div", &["ctrlsecbody"], None, 0), seg("div", &[], Some("ctrlvisualstyle"), 0));
    let mut y = top;

    // `.ctrlstate.info` — `ctrlStateCard("info", …, …)` (`control-ui.js:34-41`), padding 13px 14px
    // and `line-height:1.35` from `dashboard/control-theme-actions-lite.css:61`.
    let card = format!("{host}>{}", seg("div", &["ctrlstate", "info"], None, 0));
    let title = "Weather icons & seasonal décor";
    let detail = "Choose local SVG icon and seasonal decoration styling. Dashboard text typography is customized in Display → Dashboard display.";
    let t_lh = lh_explicit(16.0, 1.15);
    let d_lh = lh_explicit(13.0, 1.35);
    let d_lines = wrap_text(p, detail, "Libre Franklin", 400, 13.0, w - 30.0);
    let h = 2.0 + 26.0 + t_lh + 4.0 + d_lh * d_lines.len() as f64;
    p.boxy([x, y, w, h], &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "800", 0.0)), &card);
    let tk = format!("{card}>{}", seg("div", &["ctrlstate-title"], None, 0));
    super::control_disp_util::run_rect(p, [x + 15.0, y + 14.0, w - 30.0, t_lh], title, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "800", 0.0)), &format!("{tk}~t0"));
    let dk = format!("{card}>{}", seg("div", &["ctrlstate-detail"], None, 1));
    let dst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 13.0, "400", 0.0));
    let mut ly = y + 14.0 + t_lh + 4.0;
    for line in &d_lines {
        super::control_disp_util::run_rect(p, [x + 15.0, ly, w - 30.0, d_lh], line, &dst, &format!("{dk}~t0"));
        ly += d_lh;
    }
    y += h + 10.0; // `#ctrlvisualstyle{gap:10px}` (`:2`).

    y = group(p, &host, 1, "Weather SVG style", "Affects the large current icon, forecast rows, and weather popups.", &ICONS, Some(icon), "vis:icon:", x, w, y);
    // FX90 — the LAST child carries no trailing gap: a flex `gap` is paid BETWEEN children only, so
    // the card that used to add the 10 px after the décor group ended stood 10 px taller than the
    // capture (the four closed cards below it rode the same 10). The group helper still returns its
    // own `y + h + GAP` for the next sibling, hence the subtraction here.
    group(p, &host, 2, "Seasonal décor", "Eight reviewed SVGs per active occasion; static accents use empty days and event days with enough clear space — events always win.", &DECOR, Some(decor), "vis:decor:", x, w, y) - top - 10.0
}

/// One `.actiongroup.visualstylegroup`: the flex head, then the choice grid. The icon grid paints
/// its 27 px `.visualiconpreview` swatch; the décor grid has none (so its title is child 0).
#[allow(clippy::too_many_arguments)]
fn group(p: &mut Painter, host: &str, idx: usize, title: &str, detail: &str, items: &[(&str, &str, &str)], selected: Option<&str>, tag: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{host}>{}", seg("div", &["actiongroup", "visualstylegroup"], None, idx));
    let count = format!("ctrl-grid-count-{}", items.len());
    let gk = format!("{key}>{}", seg("div", &["actiongroup-grid", "ctrl-balanced-grid", &count], None, 1));
    let (pad, gap) = (12.0, 8.0);
    let gx = x + 1.0 + pad;
    let gw = w - 2.0 - 2.0 * pad;

    // `.actiongroup-title{font-size:14px;font-weight:850;text-transform:uppercase;letter-spacing:
    // .075em}` (`layout.css:185`): its flex box is the UPPERCASE max-content width, so measure the
    // transformed string (the run itself keeps the raw text; `text_transform` is the style sig).
    let mut tf = font("Libre Franklin", 14.0, "750", 0.07 * 14.0);
    tf.text_transform = "uppercase".into();
    let title_st = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), tf.clone());
    let tw = run_width(p, &title.to_uppercase(), &title_st);
    // The head's one flex line: the measured line box is 17 px (the 14 px title and the 13 px/1.32
    // detail resolve to the same box; `lh_normal` at weight 850 measures 22 on this face).
    let _ = lh_normal(p.rp, "Libre Franklin", 850, 14.0, 0.07 * 14.0);
    let head_h = 17.0;

    let (cols, span) = if items.len() == 3 { (3usize, 1usize) } else { (6, 2) };
    let colw = (gw - gap * (cols - 1) as f64) / cols as f64;
    let bw = span as f64 * colw + (span - 1) as f64 * gap;
    let t_lh = lh_explicit(14.0, 1.08);
    let s_lh = lh_explicit(12.0, 1.22);
    let swatch = selected.is_some() && items.len() == 5;
    let mut heights = Vec::new();
    let mut row_h = 0.0f64;
    for (_, _, sub) in items {
        let n = wrap_text(p, sub, "Libre Franklin", 600, 12.0, bw - 24.0).len() as f64;
        let content = if swatch { 27.0 + 2.0 + 4.0 } else { 0.0 } + t_lh + 4.0 + n * s_lh;
        // `.visualchoice{min-height:74px;padding:10px 11px;gap:4px}` (`:5-9`).
        heights.push((content + 22.0).max(74.0));
        row_h = row_h.max(content + 22.0);
    }
    let _ = heights;
    let rows = if items.len() == 5 { 2 } else { 1 };
    let grid_h = row_h * rows as f64 + gap * (rows - 1) as f64;
    let h = 2.0 + 2.0 * pad + head_h + 8.0 + grid_h;
    p.boxy([x, y, w, h], &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "850", 0.0)), &key);
    let hk = format!("{key}>{}", seg("div", &["actiongroup-head"], None, 0));
    let tk = format!("{hk}>{}", seg("div", &["actiongroup-title"], None, 0));
    super::control_disp_util::run_rect(p, [gx, y + 1.0 + pad, tw.max(1.0), head_h], title, &title_st, &format!("{tk}~t0"));
    let dk = format!("{hk}>{}", seg("div", &["actiongroup-detail"], None, 1));
    super::control_disp_util::run_rect(p, [gx + tw + 12.0, y + 1.0 + pad, gw - tw - 12.0, head_h], detail, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{dk}~t0"));

    let gy = y + 1.0 + pad + head_h + 8.0;
    for (i, (name, label, sub)) in items.iter().enumerate() {
        let col = match (items.len(), i) {
            (5, 3) => 1,
            (5, 4) => 3,
            (_, n) => n * span,
        };
        // Items 4/5 are the count-5 grid's SECOND row (`layout.css:251-252`).
        let row = if items.len() == 5 && i >= 3 { 1.0 } else { 0.0 };
        let gy = gy + row * (row_h + gap);
        let _ = row;
        let bx = gx + col as f64 * (colw + gap);
        let on = selected == Some(*name);
        let bkey = if on {
            format!("{gk}>{}", seg("button", &["cbtn", "visualchoice", "on"], None, i))
        } else {
            format!("{gk}>{}", seg("button", &["cbtn", "visualchoice"], None, i))
        };
        // `#ctrlvisualstyle .visualchoice.on{outline:2px solid var(--accent);outline-offset:1px;
        // background:rgba(127,214,168,.12)}` (`:9-10`) — painted as the inline outline shadow.
        // RADIUS: `control-visual-style.css:4-7` declares no radius; the button is a `.cbtn`, so
        // `layout.css:178` applies `--ctrl-radius-sm` (`tokens.css:18` = 10 px) — the capture's 10.
        let st = if on {
            style("rgba(127, 214, 168, 0.12)", "", 1.0, tok.line_soft.as_str(), 10.0, "rgb(143, 196, 166) 0px 0px 0px 2px", tok.fg.as_str(), font("Libre Franklin", 14.0, "750", 0.0))
        } else {
            style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 10.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "750", 0.0))
        };
        p.boxy([bx, gy, bw, row_h], &st, &bkey);
        // FX90 — `.visualchoice{justify-content:center}`: the content block is CENTRED in the row, so
        // a one-line choice's title sits half the slack lower than a two-line sibling's (the capture's
        // `Off` title is at +17 where `Subtle`'s is at +10 in the same 69 px row).
        let sub_n = wrap_text(p, sub, "Libre Franklin", 600, 12.0, bw - 24.0).len() as f64;
        let content = if swatch { 27.0 + 2.0 + 4.0 } else { 0.0 } + t_lh + 4.0 + sub_n * s_lh;
        let mut ty = gy + ((row_h - (content + 22.0)) / 2.0).max(0.0) + 1.0 + 10.0;
        let title_idx = if swatch { 1 } else { 0 };
        if swatch {
            // `.visualiconpreview{font-size:27px;line-height:1;margin-bottom:2px}` (`:11`) wraps the
            // weather SVG; the swatch box is the SVG's 27x27 replaced-element box.
            let svg = format!("{bkey}>{}>{}", seg("span", &["visualiconpreview"], None, 0), seg("svg", &[], None, 0));
            let mut f = font("Libre Franklin", 27.0, "400", 0.0);
            f.line_height = "1".into();
            p.boxy([bx + 12.0, ty, 27.0, 27.0], &style("rgba(0, 0, 0, 0)", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), f), &svg);
            ty += 27.0 + 2.0 + 4.0;
        }
        let tkey = format!("{bkey}>{}", seg("span", &["visualchoice-title"], None, title_idx));
        super::control_disp_util::run_rect(p, [bx + 12.0, ty, bw - 24.0, t_lh], label, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "750", 0.0)), &format!("{tkey}~t0"));
        let skey = format!("{bkey}>{}", seg("span", &["visualchoice-sub"], None, title_idx + 1));
        let sst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 12.0, "600", 0.0));
        let mut ly = ty + t_lh + 4.0;
        for line in wrap_text(p, sub, "Libre Franklin", 600, 12.0, bw - 24.0) {
            super::control_disp_util::run_rect(p, [bx + 12.0, ly, bw - 24.0, s_lh], &line, &sst, &format!("{skey}~t0"));
            ly += s_lh;
        }
        p.hit([bx, gy, bw, row_h], &format!("{tag}{name}"));
    }
    y + h + 10.0
}

/// The shaped width of one run's text (caret end), the flex head's max-content box.
pub(crate) fn run_width(p: &mut Painter, text: &str, st: &PaintStyle) -> f64 {
    let weight = st.font.weight.parse::<u32>().unwrap_or(400);
    let m: FontStyle = st.font.clone();
    let _ = m;
    let shaped = p.rp.measure_cached(text, &st.font.family, weight, st.font.size as f32, st.font.letter_spacing as f32);
    shaped.caret.last().copied().unwrap_or(0.0) as f64
}
