//! F22e — the shared WIDGETS of the Display page's feature cards (Weather & alerts, Event maps &
//! cache, Screen controls), measured from the three OPENED-card captures
//! (`fixtures/visual/scenes/controldisplay{w,m,s}_1920x1080.json`).
//!
//! Every control on these cards is one of three 1.5.26 widgets:
//! * `actionGroup(title, detail, cls)` (`control-ui.js:180-194`) → `div.actiongroup.displaygroup.<cls>`
//!   with `div.actiongroup-head` (title + detail), `div.actiongroup-grid` and a hidden
//!   `div.ctrl-action-feedback` (display:none — no box);
//! * `caction(label, desc, cls, fn)` → `button.cbtn.actionbtn`, `span.bt` + `span.bd`;
//! * `cbtn(label, cls, fn)` → a plain `button.cbtn` whose label is a text node.
//!
//! Geometry, all quoted from the frozen CSS and confirmed by the captures:
//! * group: `border:1px solid var(--ctrl-line-soft);background:var(--ctrl-fill-quiet);
//!   padding:var(--ctrl-space-3)` (`layout.css:179-183`), radius 14 (`:174-177`);
//! * head: `display:flex;gap:var(--ctrl-gap);margin:0 0 var(--ctrl-gap-compact)`
//!   (`layout.css:184`); title `14px/850;uppercase;.075em` (`:185`); detail `13px/1.32;dim` (`:186`);
//! * grid: `display:grid;gap:var(--ctrl-gap);align-items:stretch` (`:187`) with the column rule of
//!   the group's class — and `layout.css:216-227` (LAST in the bundle) re-declares every
//!   `#ctrl .ctrlpage .actiongroup-grid` to `repeat(auto-fit,minmax(min(100%,220px),1fr))`, which
//!   out-specifies `.grid-3-screen`'s `repeat(3,…)`; only `#ctrl #ctrlpage-display
//!   .grid-1-feature .actiongroup-grid` (2 ids) still forces ONE track (`:227`);
//! * action button: `min-height:var(--ctrl-action-min)` = 64, `padding:var(--ctrl-space-3)` = 12,
//!   `.bt{16px;1.15;850}` + `.bd{13px;1.3;dim;margin-top:4px}` (`:188-192`), width `100%` capped at
//!   `--ctrl-action-button-max` = 420 and centred (`:231-233`).
//!
//! MEASURED (not derivable from the sheet): an action button's `.bt` line box is **26** px (the
//! `17px` button strut's normal line height, which beats the span's own `1.15`) while each `.bd`
//! line is **16** (its `13px × 1.3` floored), so a one-line button is `12+26+4+16+12 = 70` and a
//! two-line one is 86 — the captures' own numbers (`controldisplays`: 70 for "Touch wakes it.",
//! 86 for the wrapped "Dim dashboard background after sunset.").
use super::control::{font, fr_tracks, lh_normal, style, Painter};
use super::control_overview::wrap_text;
use super::keys::seg;
use super::Rect;

/// `--ctrl-action-button-max` (`display-profile.css:6`).
pub(crate) const BTN_MAX: f64 = 420.0;
/// `--ctrl-gap` (`tokens.css:10`).
pub(crate) const GAP: f64 = 12.0;
/// `--ctrl-space-3` (`tokens.css:5`).
pub(crate) const PAD: f64 = 12.0;
/// `.bd`'s used line box: `floor(13 * 1.3)`.
pub(crate) const BD_LH: f64 = 16.0;
/// `.bd`'s first line, measured from the button's top (12 padding + 26 `.bt` box + 4 margin - 1).
pub(crate) const BD_TOP: f64 = 41.0;

/// The column rule a group's class carries in the frozen cascade.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cols {
    /// `#ctrl #ctrlpage-display .grid-1-feature .actiongroup-grid{grid-template-columns:minmax(0,1fr)}`.
    One,
    /// The inherited `repeat(auto-fit,minmax(min(100%,220px),1fr))`.
    Auto,
}

/// One `caction` button. The strings are OWNED: the cards build their labels with `format!`
/// (`Off 22:30`, `Alert monitoring: On`), so a borrowed form would only add lifetimes.
pub(crate) struct Act {
    pub tag: String,
    pub bt: String,
    pub bd: String,
    /// `.on` — the pressed state uses the accent fill (`consistency.css:9-19`).
    pub on: bool,
}

impl Act {
    pub fn new(tag: &str, bt: &str, bd: &str) -> Act {
        Act { tag: tag.to_string(), bt: bt.to_string(), bd: bd.to_string(), on: false }
    }
    pub fn on(mut self, on: bool) -> Act {
        self.on = on;
        self
    }
}

/// A single-line run's glyph height at (`size`, `weight`), the rect height that makes
/// `Painter::run` place the glyph exactly on the rect's top (the captures' convention).
fn gh(p: &mut Painter, size: f64, weight: u32) -> f64 {
    let m = p.rp.measure_cached("Hxg", "Libre Franklin", weight, size as f32, 0.0);
    (m.ascent + m.descent) as f64
}

/// The `.bt` line box: **26 px**, measured on every action button of the three opened cards
/// (the `17px` `.cbtn` strut's used line height — `lh_normal` at 16 px would give 24 and at 17 px
/// 32, so the reference's own number is pinned here rather than derived).
fn bt_lh(_p: &mut Painter) -> f64 {
    26.0
}

/// MEASURED advance correction: WebKit's hinted pen at 13-17 px on Libre Franklin is ~2.7 %
/// wider than `Replay::measure`'s shaped advance (the summary head's `Refresh weather` pill is
/// 167.625 px against a measured 163.07), so a line of text that the shaped metric just fits can
/// still break in the reference. Line COUNT is what moves boxes, so the wrap box is narrowed by
/// that ratio and the painted lines follow the same break.
pub(crate) const ADV: f64 = 0.973;

fn lines(p: &mut Painter, text: &str, w: f64) -> usize {
    wrap_text(p, text, "Libre Franklin", 400, 13.0, w * ADV).len().max(1)
}

/// One action button's height for its track width.
pub(crate) fn act_h(p: &mut Painter, a: &Act, w: f64) -> f64 {
    (PAD + bt_lh(p) + 4.0 + lines(p, &a.bd, w - 26.0) as f64 * BD_LH + PAD).max(64.0)
}

/// The `auto-fit, minmax(min(100%,220px),1fr)` track list (`layout.css:222`).
pub(crate) fn tracks(w: f64, n: usize, vw: f64) -> Vec<f64> {
    // FX83: the track minimum is the TIER's (`layout.css:264-267`: 190 px at <=1100, one column at
    // <=760), never a constant 220 — measured off `getComputedStyle().gridTemplateColumns` at
    // 1024x600, where a 798 px grid holds FOUR 190.5 px tracks.
    let cols = crate::scene_build::control_tier::auto_fit(w, n, crate::scene_build::control_tier::grid_min(vw), GAP);
    fr_tracks(w - GAP * (cols - 1) as f64, cols)
}

/// The same auto-fit at an EXPLICIT track minimum — for the grids `layout.css:216-226` puts on the
/// generic 220 px rule that `layout.css:264-267` does NOT re-minimum (`.mapcacheprimarygrid`,
/// `.weatherhealthgrid`, `.mapmaintenance`, `.profilegrid`, `.calmanager-*`). MEASURED at 1024x600:
/// the Event-maps card's metric grid reports three 266.67 px tracks of 824 px — the 220 minimum.
pub(crate) fn tracks_at(w: f64, n: usize, min: f64) -> Vec<f64> {
    let cols = crate::scene_build::control_tier::auto_fit(w, n, min, GAP);
    fr_tracks(w - GAP * (cols - 1) as f64, cols)
}

/// One `button.cbtn.actionbtn`: the box, `.bt`, every `.bd` line and the hit target.
pub(crate) fn act_button(p: &mut Painter, parent: &str, idx: usize, a: &Act, r: Rect) {
    let tok = p.t.clone();
    let classes: &[&str] = if a.on { &["cbtn", "actionbtn", "on"] } else { &["cbtn", "actionbtn"] };
    let key = format!("{parent}>{}", seg("button", classes, None, idx));
    let (bg, bc) = if a.on { (tok.fill_quiet.as_str(), tok.accent_border.as_str()) } else { (tok.fill_quiet.as_str(), tok.line_soft.as_str()) };
    let st = style(bg, "", 1.0, bc, 10.0, "", tok.fg.as_str(), font("Libre Franklin", 17.0, "400", 0.0));
    p.boxy(r, &st, &key);
    let bt_gh = gh(p, 16.0, 850);
    let bk = format!("{key}>{}", seg("span", &["bt"], None, 0));
    // MEASURED: the `.bt` glyph rides the button's content top (+12) and the `.bd`'s the +41 line.
    p.run([r[0] + 13.0, r[1] + PAD, r[2] - 26.0, bt_gh], &a.bt, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "850", 0.0)), &format!("{bk}~t0"));
    let bd_gh = gh(p, 13.0, 400);
    let dk = format!("{key}>{}", seg("span", &["bd"], None, 1));
    let mut ly = r[1] + BD_TOP;
    for line in wrap_text(p, &a.bd, "Libre Franklin", 400, 13.0, (r[2] - 26.0) * ADV) {
        p.run([r[0] + 13.0, ly, r[2] - 26.0, bd_gh], &line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{dk}~t0"));
        ly += BD_LH;
    }
    p.hit(r, &a.tag);
}

/// One `div.actiongroup.displaygroup.<cls>` with its head and grid; returns its bottom.
///
/// `parent` is the card's own element key, `idx` the group's index among the card's `div` children
/// (the captures' `[0..3]`, `[1]`, `[2]`), `cls` the class list that decides the columns.
#[allow(clippy::too_many_arguments)]
pub(crate) fn group(p: &mut Painter, parent: &str, idx: usize, cls: &str, title: &str, detail: &str, cols: Cols, acts: &[Act], x: f64, w: f64, y: f64) -> f64 {
    // The Display cards' action buttons are capped at `--ctrl-action-button-max` and centred
    // (`layout.css:231-233`); every OTHER page's `actiongroup` fills its track.
    group_w(p, parent, idx, cls, title, detail, cols, acts, x, w, y, BTN_MAX)
}

/// The same group with an explicit `--ctrl-action-button-max` (`f64::INFINITY` = fill the track).
#[allow(clippy::too_many_arguments)]
pub(crate) fn group_w(p: &mut Painter, parent: &str, idx: usize, cls: &str, title: &str, detail: &str, cols: Cols, acts: &[Act], x: f64, w: f64, y: f64, max_w: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("div", &["actiongroup", "displaygroup", cls], None, idx));
    let x2 = x + 1.0 + PAD;
    let w2 = w - 2.0 - 2.0 * PAD;
    let title_lh = lh_normal(p.rp, "Libre Franklin", 850, 14.0, 0.07 * 14.0);
    let detail_lh = 17.0; // `13px × 1.32` floored
    let tm = p.rp.measure_cached(&title.to_uppercase(), "Libre Franklin", 850, 14.0, 0.07 * 14.0);
    let tw = tm.caret.last().copied().unwrap_or(0.0) as f64;
    let dx = x2 + tw + GAP;
    let dw = w2 - tw - GAP;
    let dlines = if detail.is_empty() { 0 } else { wrap_text(p, detail, "Libre Franklin", 400, 13.0, dw).len().max(1) };
    let head_h = title_lh.max(detail_lh * dlines as f64);
    let tracks = match cols {
        Cols::One => vec![w2],
        Cols::Auto => tracks(w2, acts.len(), p.vw()),
    };
    let rows = acts.len().div_ceil(tracks.len()).max(1);
    let mut row_h = vec![64.0f64; rows];
    for (i, a) in acts.iter().enumerate() {
        let ci = i % tracks.len();
        row_h[i / tracks.len()] = row_h[i / tracks.len()].max(act_h(p, a, tracks[ci]));
    }
    let grid_h = row_h.iter().sum::<f64>() + GAP * (rows - 1) as f64;
    let h = 1.0 + PAD + head_h + 8.0 + grid_h + PAD + 1.0;
    p.boxy([x, y, w, h], &style(tok.fill.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "850", 0.0)), &key);
    let hk = format!("{key}>{}", seg("div", &["actiongroup-head"], None, 0));
    let tk = format!("{hk}>{}", seg("div", &["actiongroup-title"], None, 0));
    let mut tst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "750", 0.07 * 14.0));
    tst.font.text_transform = "uppercase".into();
    let t_gh = gh(p, 14.0, 850);
    p.run([x2, y + 1.0 + PAD, tw.max(1.0), t_gh], title, &tst, &format!("{tk}~t0"));
    if dlines > 0 {
        let dk = format!("{hk}>{}", seg("div", &["actiongroup-detail"], None, 1));
        let mut ly = y + 1.0 + PAD;
        let d_gh = gh(p, 13.0, 400);
        for line in wrap_text(p, detail, "Libre Franklin", 400, 13.0, dw) {
            p.run([dx, ly, dw, d_gh], &line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{dk}~t0"));
            ly += detail_lh;
        }
    }
    let gk = format!("{key}>{}", seg("div", &["actiongroup-grid"], None, 1));
    let gy = y + 1.0 + PAD + head_h + 8.0;
    let mut ry = gy;
    for (ri, rh) in row_h.iter().enumerate() {
        for (ci, tw) in tracks.iter().enumerate() {
            let i = ri * tracks.len() + ci;
            let Some(a) = acts.get(i) else { continue };
            let bw = tw.min(max_w);
            let bx = x2 + tracks[..ci].iter().sum::<f64>() + GAP * ci as f64 + (tw - bw) / 2.0;
            act_button(p, &gk, i, a, [bx, ry, bw, *rh]);
        }
        ry += rh + GAP;
    }
    y + h
}

/// A `ctrlStateCard(kind, title, detail)` (`control-ui.js:34-39`): `div.ctrlstate.<kind>` with
/// `.ctrlstate-title` (16px/800) and `.ctrlstate-detail` (14px/1.35), `padding:13px 14px`
/// (`control-theme-actions-lite.css:37-43`). Returns its bottom.
pub(crate) fn state_card(p: &mut Painter, parent: &str, idx: usize, kind: &str, title: &str, detail: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("div", &["ctrlstate", kind], None, idx));
    let dlh = 19.0; // `14px × 1.35` floored
    let dw = w - 2.0 - 28.0;
    let dlines = if detail.is_empty() { 0 } else { wrap_text(p, detail, "Libre Franklin", 400, 14.0, dw).len().max(1) };
    // MEASURED: 67 px for a one-line detail — title glyph at +12, detail glyph at +36.
    let h = 48.0 + 19.0 * dlines as f64;
    p.boxy([x, y, w, h], &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "800", 0.0)), &key);
    let x2 = x + 1.0 + 14.0;
    let tk = format!("{key}>{}", seg("div", &["ctrlstate-title"], None, 0));
    let t_gh = {
        let m = p.rp.measure_cached("Hxg", "Libre Franklin", 800, 16.0, 0.0);
        (m.ascent + m.descent) as f64
    };
    p.run([x2, y + 12.0, dw, t_gh], title, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "800", 0.0)), &format!("{tk}~t0"));
    if dlines > 0 {
        let dk = format!("{key}>{}", seg("div", &["ctrlstate-detail"], None, 1));
        let mut ly = y + 36.0;
        let d_gh = {
            let m = p.rp.measure_cached("Hxg", "Libre Franklin", 400, 14.0, 0.0);
            (m.ascent + m.descent) as f64
        };
        for line in wrap_text(p, detail, "Libre Franklin", 400, 14.0, dw) {
            p.run([x2, ly, dw, d_gh], &line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 14.0, "400", 0.0)), &format!("{dk}~t0"));
            ly += dlh;
        }
    }
    y + h
}
