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
use super::control::{font, lh_explicit, lh_normal, style, Painter};
use super::control_overview::wrap_text;
use super::keys::seg;
use super::Rect;

/// One run placed by its GLYPH box (`ascent+descent`), so its first glyph lands exactly at `y`:
/// the reference reports the glyph box, and this is how the measured lines of the Location and
/// People cards are placed (the CSS line-height chain lands within a pixel of these).
pub(crate) fn run_at(p: &mut Painter, x: f64, y: f64, w: f64, text: &str, st: &crate::visual::styles::PaintStyle, key: &str) {
    let weight = st.font.weight.parse::<u32>().unwrap_or(400);
    let m = p.rp.measure_cached(text, &st.font.family, weight, st.font.size as f32, st.font.letter_spacing as f32);
    let gh = (m.ascent + m.descent) as f64;
    p.run([x, y, w, gh], text, st, key);
}

/// One `div.ctrlstate.<kind>` block; returns its bottom (`y + height`).
pub(crate) fn state_card(p: &mut Painter, parent: &str, idx: usize, kind: &str, title: &str, detail: &str, x: f64, w: f64, y: f64) -> f64 {
    state_card_x(p, parent, idx, &["ctrlstate", kind], title, detail, x, w, y)
}

/// One `div.ctrlstate` with the caller's FULL class list (`ctrlStateCard`'s own extra classes, e.g.
/// `.profile-reset-note`, `control-profile-editor.js:74`).
pub(crate) fn state_card_x(p: &mut Painter, parent: &str, idx: usize, classes: &[&str], title: &str, detail: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let kind = classes.get(1).copied().unwrap_or("info");
    let key = format!("{parent}>{}", seg("div", classes, None, idx));
    let iw = w - 30.0;
    // MEASURED (1920 capture): a two-line `.ctrlstate` is 84 px = 2 border + 26 padding + an 18 px
    // title line + 4 + 2 x 17 px detail lines.
    let t_lh = 18.0;
    let d_lh = 17.0;
    let dl = if detail.is_empty() { 0 } else { wrap_text(p, detail, "Libre Franklin", 400, 13.0, iw).len().max(1) };
    let h = 2.0 + 26.0 + t_lh + if dl > 0 { 4.0 + dl as f64 * d_lh } else { 0.0 };
    let (bg, bc) = state_colors(&p.t, kind);
    p.boxy([x, y, w, h], &style(bg, "", 1.0, bc, 14.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "800", 0.0)), &key);
    let tkey = format!("{key}>{}", seg("div", &["ctrlstate-title"], None, 0));
    p.run([x + 15.0, y + 14.0, iw, t_lh], title, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "800", 0.0)), &format!("{tkey}~t0"));
    if dl > 0 {
        let dkey = format!("{key}>{}", seg("div", &["ctrlstate-detail"], None, 1));
        for (i, line) in wrap_text(p, detail, "Libre Franklin", 400, 13.0, iw).iter().enumerate() {
            p.run([x + 15.0, y + 14.0 + t_lh + 4.0 + i as f64 * d_lh, iw, d_lh], line,
                &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{dkey}~t0"));
        }
    }
    y + h
}

/// The state card's own fill/border per kind (`tokens.css:41-46` + `theme-weather.css:27-40`).
fn state_colors<'a>(tok: &'a super::control_shell_tokens::ShellTokens, kind: &str) -> (&'a str, &'a str) {
    // `#ctrl .ctrlstate` in the `consistency.css:77-88` card group re-sets
    // `border-color:var(--ctrl-line-soft)` — the capture's border is `rgb(48, 50, 57)` even on a
    // `.ctrlstate.good`, so only the FILL is per-kind (`theme-weather.css:26-37` gives the base
    // `--ctrl-fill`; the tone fills below are `.ctrlstate.<kind>`'s own).
    let bg = match kind {
        "good" | "ok" => "rgba(143, 196, 166, 0.10)",
        "warn" => "rgba(255, 213, 138, 0.08)",
        "bad" => "rgba(255, 138, 138, 0.08)",
        _ => tok.fill_quiet.as_str(),
    };
    (bg, tok.line_soft.as_str())
}

/// A plain `cbtn` whose label is a TEXT NODE, centred in its own box; returns the box.
pub(crate) fn pill(p: &mut Painter, parent: &str, idx: usize, tag: &str, label: &str, extra: &[&'static str], x: f64, y: f64, w: f64, h: f64) -> Rect {
    let tok = p.t.clone();
    let mut classes = vec!["cbtn"];
    classes.extend(extra.iter().copied());
    let key = format!("{parent}>{}", seg("button", &classes, None, idx));
    let danger = extra.contains(&"danger");
    let on = extra.contains(&"on");
    let (bg, bc) = if danger {
        ("rgba(96, 84, 74, 0.18)", "rgba(255, 138, 138, 0.42)")
    } else if on {
        ("rgba(143, 196, 166, 0.18)", "rgba(143, 196, 166, 0.68)")
    } else {
        (tok.fill_quiet.as_str(), tok.line_soft.as_str())
    };
    let r = [x, y, w, h];
    p.boxy(r, &style(bg, "", 1.0, bc, 10.0, "", tok.fg.as_str(), font("Libre Franklin", 15.0, "800", 0.0)), &key);
    let lh = lh_normal(p.rp, "Libre Franklin", 800, 15.0, 0.0);
    p.centred(x + 12.0, (w - 24.0).max(1.0), y + (h - lh) / 2.0, label, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 15.0, "800", 0.0)), &format!("{key}~t0"), lh);
    p.hit(r, tag);
    r
}

/// A `cbtn` in the browser's DISABLED state (`.disabled=true`, `control-people.js:173`): the same
/// box and label, painted with the label faded (WebKit dims a disabled control) and with NO hit —
/// a disabled button cannot be clicked, so the port must not route a press to it.
pub(crate) fn pill_off(p: &mut Painter, parent: &str, idx: usize, label: &str, x: f64, y: f64, w: f64, h: f64) -> Rect {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("button", &["cbtn", "disabled"], None, idx));
    let r = [x, y, w, h];
    p.boxy(r, &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 10.0, "", tok.dim.as_str(), font("Libre Franklin", 15.0, "800", 0.0)), &key);
    let lh = lh_normal(p.rp, "Libre Franklin", 800, 15.0, 0.0);
    p.centred(x + 12.0, (w - 24.0).max(1.0), y + (h - lh) / 2.0, label, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 15.0, "800", 0.0)), &format!("{key}~t0"), lh);
    r
}

/// The INTRINSIC width of a `cbtn` label: `padding:7px 12px` + 1 px border each side over the
/// hinted advance (`.ctrlrow.compact .cbtn` keeps `white-space:nowrap` via `inline-flex`).
pub(crate) fn pill_w(p: &mut Painter, label: &str, size: f64, weight: u32) -> f64 {
    let tok = p.t.clone();
    let st = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", size, &weight.to_string(), 0.0));
    // `.ctrlrow.compact .cbtn{padding:7px 12px}` + 1 px border each side; WebKit sizes the button to
    // its own label's advance (`Change PIN` measures 112.46875 px in `controlsetsec`) — the shaped
    // measure is within 2.5 % of the hinted pen at 15 px, so no correction is applied here.
    super::control_disp_util::run_width(p, label, &st) + 26.0
}

/// FX96 item 5 — one row's button width: `flex:1 1 0; max-width:320px`.
///
/// The console sized every `.cbtn` row to its labels (`.ctrlrow.compact` is a wrapping
/// `display:flex`), so a 1190 px card painted `Change PIN` 113.0 / `Remove PIN` 115.4 / `Lock now`
/// 94.2 and then left 844 px of the row EMPTY — and the destructive button was the widest in one
/// row and the narrowest in the next. Equal tracks (capped at 320, the widest a control-label button
/// should read) give every row one rhythm and stop it trailing off at 30 % width.
pub(crate) fn row_btn_w(w: f64, n: usize, gap: f64) -> f64 {
    if n == 0 { return 0.0; }
    ((w - gap * (n - 1) as f64) / n as f64).clamp(1.0, 320.0)
}


/// A wrapped body-copy run (`div.profilechange-value`, `.people-editor-note`, …): returns its bottom.
#[allow(clippy::too_many_arguments)]
pub(crate) fn copy(p: &mut Painter, key: &str, text: &str, px: f64, lh_mult: f64, color: &str, weight: u32, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let lh = lh_explicit(px, lh_mult);
    let lines = wrap_text(p, text, "Libre Franklin", weight, px, w);
    for (i, line) in lines.iter().enumerate() {
        p.run([x, y + i as f64 * lh, w, lh], line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", color, font("Libre Franklin", px, &weight.to_string(), 0.0)), &format!("{key}~t0"));
    }
    y + lines.len().max(1) as f64 * lh
}

/// F22m — one FOCUSED `input.oskfield`: its live value (or the placeholder while empty) and the
/// browser's caret bar. 1.5.26's `.oskfield{font:700 17px/1.2;padding:0 14px;caret-color:var(--fg)}`
/// (`control/consistency.css:50-65`) and `.oskfield.oskfocus{border-color:var(--accent)}` (`:69-72`);
/// the 2 px accent `outline` sits OUTSIDE the border box in WebKit (it moves no layout), so the port
/// paints the accent BORDER only — the same focus read the other OSK surfaces use
/// (`kiosk::textfield_paint`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn osk_value(p: &mut Painter, field: &str, rect: Rect, placeholder: &str, value: &str, caret: usize, size: f64, weight: u32) {
    let tok = p.t.clone();
    let lh = lh_explicit(size, 1.2);
    let x = rect[0] + 1.0 + 14.0;
    let w = rect[2] - 2.0 - 28.0;
    let top = rect[1] + (rect[3] - lh) / 2.0;
    let (shown, color) = if value.is_empty() { (placeholder, tok.dimmer.as_str()) } else { (value, tok.fg.as_str()) };
    if !shown.is_empty() {
        p.run([x, top, w, lh], shown, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", color, font("Libre Franklin", size, &weight.to_string(), 0.0)), &format!("{field}~t0"));
    }
    // The caret: the caret tok.line.as_str()'s prefix advance (a shaped measure, the same pen the run used).
    let prefix: String = value.chars().take(caret).collect();
    let m = p.rp.measure_cached(&prefix, "Libre Franklin", weight, size as f32, 0.0);
    let cx = x + m.caret.last().copied().unwrap_or(0.0) as f64;
    p.boxy([cx, top, 2.0, lh], &style(tok.fg.as_str(), "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{field}~caret"));
}

/// The `.oskfield` border colour while the field is focused (`:69-72`).
pub(crate) fn field_border<'a>(tok: &'a super::control_shell_tokens::ShellTokens, focused: bool) -> &'a str {
    if focused { "rgb(143, 196, 166)" } else { tok.line.as_str() }
}

/// The To Do page's `actiongroup-title` / `actiongroup-detail` runs (`layout.css:184-187`).
pub(crate) fn title_style(tok: &super::control_shell_tokens::ShellTokens) -> crate::visual::styles::PaintStyle {
    let mut st = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "750", 0.07 * 14.0));
    st.font.text_transform = "uppercase".into();
    st
}

pub(crate) fn detail_style(tok: &super::control_shell_tokens::ShellTokens) -> crate::visual::styles::PaintStyle {
    style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0))
}
