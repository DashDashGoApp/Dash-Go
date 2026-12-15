//! F22f — the System page's shared widgets: the metric grid, the state notice, the miniature line,
//! the action row (and its action groups), and the bounded output console.
//!
//! Every value is quoted from the frozen CSS at tag v1.5.26 and cross-checked against the committed
//! captures (`fixtures/visual/scenes/controlsys*_1920x1080.json`):
//! * `.ctrlgrid` — `#ctrl .ctrlpage .ctrlgrid{grid-template-columns:repeat(auto-fit,
//!   minmax(min(100%,220px),1fr))}` (`layout.css:216-226`), `gap:var(--ctrl-gap)` = 12 (`:129`);
//!   its `.stat` is `border-radius:11px;padding:10px 12px;background:var(--ctrl-fill-quiet)`
//!   (`control-status-maintenance.css:20`) over the base `1px solid var(--line-soft)`
//!   (`control-overlay.css:44-46`), `.k{13px;dimmer;uppercase;.06em;display:block;min-height:2.4em;
//!   line-height:1.2}` (`consistency.css:147-152`), `.v{mono 16px;margin-top:2px;1.25}`.
//!   MEASURED: a one-line tile is `2+20+31.2+2+20 = 75.2` (`div.stat.quiet[0]` = 75.19).
//! * `.maintnotice` (`control-status-maintenance.css:62-67`), `.ctrlsubhead` (`:74`),
//!   `.ctrlmini` (`:21`, `margin:8px 0 10px`).
//! * `#ctrl .ctrlpage .cbtn.actionbtn{min-height:64px;padding:12px;justify-content:flex-start;
//!   text-align:left}` with `.bt{16px;1.15;850}` and `.bd{13px;1.3;margin-top:4px}`
//!   (`layout.css:188-190`). MEASURED: the `.bt` GLYPH rides the button's content top (+12) and the
//!   `.bd`'s the +41 line (`controlsyslog`: `.bt` 542.38 = 530.38+12, `.bd` 571.38 = +41).
//! * `.ctrloutputconsole` (`console-shell-tabs.css:3-63`). MEASURED on `controlsyslog`: the wrap is
//!   the card BODY's own 2nd child (`div#ctrlupdatelogwrap[1]`, 1336 px wide at the body's content
//!   box), its head is **65** px (`min-height:48` + `padding:8px` + the 48 px close pill +
//!   `border-bottom:1px`), the title glyph sits at head+16, the close pill is 73x48 at the right
//!   inset, and the `pre` starts head+1 and pads `13px 14px 15px`.
use super::control::{font, fr_tracks, lh_explicit, lh_normal, style, Painter};
use super::control_overview::wrap_text;
use super::keys::seg;
use super::Rect;

/// The metric tile's inner text column: `padding:10px 12px` + 1 px border each side.
pub(crate) const TILE_X: f64 = 13.0;

/// One `div.stat` in a `.ctrlgrid`: `.k` (min-height 2.4em) over `.v` (mono 16/1.25).
pub(crate) fn tile_h(p: &mut Painter, label: &str, value: &str, w: f64) -> f64 {
    let k_lines = wrap_text(p, label, "Libre Franklin", 400, 13.0, w - 24.0).len().max(1) as f64;
    let k = (k_lines * lh_explicit(13.0, 1.2)).max(2.4 * 13.0);
    let v_lines = wrap_text(p, value, "DM Mono", 500, 16.0, w - 24.0).len().max(1) as f64;
    2.0 + 20.0 + k + 2.0 + v_lines * lh_explicit(16.0, 1.25)
}

/// One `div.stat.<state>` tile.
pub(crate) fn tile(p: &mut Painter, parent: &str, idx: usize, item: &(String, String, &'static str), x: f64, y: f64, w: f64, h: f64) {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("div", &["stat", item.2], None, idx));
    // `.updategrid .stat.unknown{opacity:0.78}` (`control-theme-actions-lite.css:64`) and
    // `.maintenancegrid .stat.unknown{opacity:0.78}` (`control-status-maintenance.css:72`): a CSS
    // GROUP opacity over the tile's fill, its 1 px ring AND both runs, so FX26s enters it once and
    // every item the tile pushes COMPOSES it (`opgroup.rs`) — the capture records the tile and its
    // two runs at .78 (`controlsysupdate`/`controlsyspkg`/`controlsyslog`).
    let group = if item.2 == "unknown" && (parent.contains("updategrid") || parent.contains("maintenancegrid")) { 0.78 } else { 1.0 };
    let prev = p.op_enter(group);
    // `#ctrl .ctrlgrid .stat` (`consistency.css:77-88`) sets `--ctrl-radius-md` (14) — it out-specifies
    // `control-overlay.css:102`'s 8 px (id + two classes), and the capture paints 14.
    let st = style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0));
    p.boxy([x, y, w, h], &st, &key);
    let k_lines = wrap_text(p, &item.0, "Libre Franklin", 400, 13.0, w - 24.0);
    let k_box = (k_lines.len().max(1) as f64 * lh_explicit(13.0, 1.2)).max(2.4 * 13.0);
    let klh = lh_normal(p.rp, "Libre Franklin", 400, 13.0, 0.0);
    let mut kst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 13.0, "400", 0.0));
    kst.font.text_transform = "uppercase".into();
    let kk = format!("{key}>{}", seg("div", &["k"], None, 0));
    for (i, line) in k_lines.iter().enumerate() {
        p.run([x + TILE_X, y + 11.0 + i as f64 * lh_explicit(13.0, 1.2), w - 24.0, klh], line, &kst, &format!("{kk}~t0"));
    }
    let vlh = lh_explicit(16.0, 1.25);
    let vst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("DM Mono", 16.0, "500", 0.0));
    let vk = format!("{key}>{}", seg("div", &["v"], None, 1));
    for (i, line) in wrap_text(p, &item.1, "DM Mono", 500, 16.0, w - 24.0).iter().enumerate() {
        p.run([x + TILE_X, y + 11.0 + k_box + 2.0 + i as f64 * vlh, w - 24.0, vlh], line, &vst, &format!("{vk}~t0"));
    }
    p.op_restore(prev);
}

/// One `.ctrlgrid` of metric tiles (`extra` may hold SEVERAL extra classes, space separated);
/// returns its bottom.
pub(crate) fn tile_grid(p: &mut Painter, parent: &str, idx: usize, extra: &str, items: &[(String, String, &'static str)], x: f64, w: f64, y: f64) -> f64 {
    let mut classes = vec!["ctrlgrid"];
    classes.extend(extra.split_whitespace());
    let key = format!("{parent}>{}", seg("div", &classes, None, idx));
    // FX83: `repeat(auto-fit,minmax(min(100%,220px),1fr))` with the TIER's minimum (190 px at
    // <=1100, one column at <=760) — `layout.css:264-267`; measured 4 x 197 px tracks for the
    // 824 px `updategrid` at 1024x600.
    let cols = crate::scene_build::control_tier::auto_fit(w, items.len(), crate::scene_build::control_tier::grid_min(p.vw()), 12.0);
    let tracks = fr_tracks(w - 12.0 * (cols - 1) as f64, cols);
    let rows = items.len().div_ceil(cols).max(1);
    let mut hs = vec![0.0f64; rows];
    for (i, it) in items.iter().enumerate() {
        let tw = tracks[i % cols];
        hs[i / cols] = hs[i / cols].max(tile_h(p, &it.0, &it.1, tw));
    }
    let h = hs.iter().sum::<f64>() + 12.0 * (rows - 1) as f64;
    let mut ty = y;
    for (r, rh) in hs.iter().enumerate() {
        for (c, tw) in tracks.iter().enumerate() {
            let i = r * cols + c;
            let Some(it) = items.get(i) else { continue };
            let tx = x + tracks[..c].iter().sum::<f64>() + 12.0 * c as f64;
            tile(p, &key, i, it, tx, ty, *tw, *rh);
        }
        ty += rh + 12.0;
    }
    y + h
}

/// `.maintnotice.<cls>`: `mtitle` + `mdetail`; returns its bottom.
pub(crate) fn notice(p: &mut Painter, parent: &str, idx: usize, cls: &str, title: &str, detail: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("div", &["maintnotice", cls], None, idx));
    let tlh = lh_explicit(17.0, 1.15);
    let dlh = lh_explicit(13.0, 1.35);
    let dw = w - 30.0;
    let dl = if detail.is_empty() { 0 } else { wrap_text(p, detail, "Libre Franklin", 400, 13.0, dw).len().max(1) };
    let h = 2.0 + 24.0 + tlh + 3.0 + dl as f64 * dlh;
    let (bc, bg) = match cls {
        "ok" => ("rgba(127, 214, 168, 0.34)", "rgba(127, 214, 168, 0.08)"),
        "warn" => ("rgba(255, 213, 138, 0.38)", "rgba(255, 213, 138, 0.08)"),
        "bad" => ("rgba(255, 138, 138, 0.42)", "rgba(255, 138, 138, 0.08)"),
        _ => (tok.line_soft.as_str(), tok.fill_quiet.as_str()),
    };
    p.boxy([x, y, w, h], &style(bg, "", 1.0, bc, 13.0, "", tok.fg.as_str(), font("Libre Franklin", 17.0, "800", 0.0)), &key);
    let tk = format!("{key}>{}", seg("div", &["mtitle"], None, 0));
    p.run([x + 15.0, y + 13.0, dw, tlh], title, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 17.0, "800", 0.0)), &format!("{tk}~t0"));
    if dl > 0 {
        let dk = format!("{key}>{}", seg("div", &["mdetail"], None, 1));
        for (i, line) in wrap_text(p, detail, "Libre Franklin", 400, 13.0, dw).iter().enumerate() {
            p.run([x + 15.0, y + 13.0 + tlh + 3.0 + i as f64 * dlh, dw, dlh], line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{dk}~t0"));
        }
    }
    y + h
}

/// `.ctrlmini` — `margin:8px 0 10px`, `14px/1.35`, dimmer; `y` is the MARGIN-box top.
pub(crate) fn mini(p: &mut Painter, parent: &str, idx: usize, extra: &str, text: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let lh = lh_explicit(14.0, 1.35);
    let mut classes = vec!["ctrlmini"];
    classes.extend(extra.split_whitespace());
    let key = format!("{parent}>{}", seg("div", &classes, None, idx));
    let mut ly = y + 8.0;
    for line in wrap_text(p, text, "Libre Franklin", 400, 14.0, w) {
        p.run([x, ly, w, lh], &line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 14.0, "400", 0.0)), &format!("{key}~t0"));
        ly += lh;
    }
    ly + 10.0
}

/// `.ctrlsubhead` — mono 12/`.12em` uppercase dimmer, `margin:3px 2px 0`; `y` is the margin-box top
/// and the GLYPH sits on the box's own line top (`controlsyslog`: `BACKUP & RESTORE` at +3).
pub(crate) fn subhead(p: &mut Painter, parent: &str, idx: usize, text: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("div", &["ctrlsubhead"], None, idx));
    let lh = lh_normal(p.rp, "DM Mono", 500, 12.0, 0.12 * 12.0);
    let mut st = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("DM Mono", 12.0, "500", 0.12 * 12.0));
    st.font.text_transform = "uppercase".into();
    let top = y + 3.0;
    p.run([x + 2.0, top, w - 4.0, lh], text, &st, &format!("{key}~t0"));
    top + lh
}

/// One `caction`/`cbtn` button. `classes` is the FULL class list after `cbtn`, in attribute order:
/// `confirmBtn` adds `danger` first and `actionbtn` after, `confirmAction` appends
/// `requiresconfirm`, and the backup controls append `backupcreatebtn`/`backupprunebtn`/
/// `backupbtn restore|delete` (`control-ui.js:155-203`, `control-backups.js:69-78`,
/// `control-status-health.js:243-257`).
pub(crate) struct Btn {
    pub tag: String,
    pub bt: String,
    pub bd: String,
    pub classes: Vec<&'static str>,
    /// A bare `cbtn`/`confirmBtn` whose label is a TEXT NODE (`control-terminal-profile.js:10-23`),
    /// centred on the flex line box instead of the `.bt`/`.bd` pair.
    pub text: bool,
    /// `confirmBtn`'s `renderArmed` label pair (`control-terminal-profile.js:14-18`): set only while
    /// this button IS the page's armed confirm, so the painter adds `.armed` (`tap.js:239`) and
    /// swaps both lines. Without it the first press paints nothing and the press looks inert.
    pub armed: Option<(String, String)>,
}

impl Btn {
    /// `caction(label, desc)` → `cbtn actionbtn`.
    pub fn new(tag: &str, bt: &str, bd: &str) -> Btn {
        Btn { tag: tag.into(), bt: bt.into(), bd: bd.into(), classes: vec!["actionbtn"], text: false, armed: None }
    }
    /// A plain `cbtn`/`confirmBtn` label (`cbtn label` → a text node, `min-height:48`,
    /// `padding:12px 16px`, `font-size:17px`, `consistency.css:262` + `control-overlay.css:48-53`).
    pub fn text(tag: &str, label: &str) -> Btn {
        Btn { tag: tag.into(), bt: label.into(), bd: String::new(), classes: Vec::new(), text: true, armed: None }
    }
    /// The armed variant `renderArmed` swaps in (`control-terminal-profile.js:15-18`).
    pub fn armed_prompt(mut self, bt: &str, bd: &str) -> Btn {
        self.armed = Some((bt.into(), bd.into()));
        self
    }
    /// The exact class list after `cbtn`, in attribute order.
    pub fn classes(mut self, c: &[&'static str]) -> Btn {
        self.classes = c.to_vec();
        self
    }
}

pub(crate) const BTN_PAD: f64 = 12.0;
/// The `.bt` line box (the 17 px strut's used line height) — the button's HEIGHT chain.
pub(crate) const BT_LH: f64 = 26.0;
/// `.bd`'s used line box: `floor(13 * 1.3)`.
pub(crate) const BD_LH: f64 = 16.0;
/// `.bd`'s first glyph, measured from the BUTTON's top (`controlsyslog`: 571.38 - 530.38).
pub(crate) const BD_TOP: f64 = 41.0;
/// WebKit's hinted pen runs ~2.7 % wider than the shaped measure at these sizes.
pub(crate) const ADV: f64 = 0.973;

/// An INTRINSIC control width as WebKit's hinted pen measures it. The factors are calibrated on the
/// committed captures — `Restore` 49.02 px against 47.619 shaped (`controlsysupdate`), `Delete`
/// 40.69/39.858, `Refresh history` (15 px/800) 113.69/112.335 (`controlsyshist`), the 11 px DM Mono
/// badges `DONE` 29.77/28.160, `IN PROGRESS` 81.84/77.440, `CHECK SOON` 74.41/70.400, `FAILED`
/// 44.64/42.240, and the 14 px `× Close` label 47.0/47.502.
pub(crate) fn hinted(p: &mut Painter, text: &str, family: &str, weight: u32, size: f64, ls: f64) -> f64 {
    let tok = p.t.clone();
    let st = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font(family, size, &weight.to_string(), ls));
    let shaped = super::control_disp_util::run_width(p, text, &st);
    let f = match (family, weight, size as i32) {
        ("DM Mono", _, 11) => 1.0568,
        ("Libre Franklin", 400, 13) => 1.029,
        ("Libre Franklin", 800, 15) => 1.012,
        ("Libre Franklin", 400, 14) => 0.989,
        _ => 1.0,
    };
    shaped * f
}

/// One action button's height for its track width.
pub(crate) fn btn_h(p: &mut Painter, b: &Btn, w: f64, min_h: f64) -> f64 {
    let n = if b.bd.is_empty() { 0 } else { wrap_text(p, &b.bd, "Libre Franklin", 400, 13.0, (w - 26.0) * ADV).len().max(1) };
    (BTN_PAD + BT_LH + if n > 0 { 4.0 + BD_LH * n as f64 } else { 0.0 } + BTN_PAD).max(min_h)
}

pub(crate) fn gh(p: &mut Painter, size: f64, weight: u32) -> f64 {
    let m = p.rp.measure_cached("Hxg", "Libre Franklin", weight, size as f32, 0.0);
    (m.ascent + m.descent) as f64
}

/// One `button.cbtn.<classes>` with `.bt`/`.bd`.
pub(crate) fn button(p: &mut Painter, parent: &str, idx: usize, b: &Btn, r: Rect) {
    let tok = p.t.clone();
    let mut classes = vec!["cbtn"];
    classes.extend(b.classes.iter().copied());
    // `dashConfirmTap` adds the class (`tap.js:239`); `renderArmed` swaps the two label lines
    // (`control-terminal-profile.js:15-18`). The class stays LAST, which is where the DOM puts it.
    if b.armed.is_some() {
        classes.push("armed");
    }
    let key = format!("{parent}>{}", seg("button", &classes, None, idx));
    // `.armed` is NOT a danger tone: `consistency.css:38` paints it `--fg`, and the shell's own ink
    // rule drops `danger`/`requiresconfirm` once `armed` is present (`control_painter.rs:222`).
    let danger = b.classes.contains(&"danger") && b.armed.is_none();
    let (bt, bd) = match &b.armed {
        Some((t, d)) => (t.as_str(), d.as_str()),
        None => (b.bt.as_str(), b.bd.as_str()),
    };
    // Lite's `.cbtn.actionbtn{background:var(--ctrl-fill-quiet)}` wins in both states; a danger
    // button keeps that fill and only its ring and glyph take `--ctrl-danger-*`.
    let (bg, bc, fgc) = if danger {
        (tok.danger_btn_bg.as_str(), tok.danger_border.as_str(), tok.danger_fg.as_str())
    } else {
        (tok.fill_quiet.as_str(), tok.line_soft.as_str(), tok.fg.as_str())
    };
    p.boxy(r, &style(bg, "", 1.0, bc, 10.0, "", tok.fg.as_str(), font("Libre Franklin", 17.0, "400", 0.0)), &key);
    if b.text {
        let st = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 17.0, "400", 0.0));
        let lh = lh_normal(p.rp, "Libre Franklin", 400, 17.0, 0.0);
        p.centred(r[0] + 16.0, r[2] - 32.0, r[1] + (r[3] - lh) / 2.0, bt, &st, &format!("{key}~t0"), lh);
        p.hit(r, &b.tag);
        return;
    }
    let bk = format!("{key}>{}", seg("span", &["bt"], None, 0));
    let bt_gh = gh(p, 16.0, 850);
    p.run([r[0] + BTN_PAD + 1.0, r[1] + BTN_PAD, r[2] - 26.0, bt_gh], bt, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", fgc, font("Libre Franklin", 16.0, "850", 0.0)), &format!("{bk}~t0"));
    if !bd.is_empty() {
        let dk = format!("{key}>{}", seg("span", &["bd"], None, 1));
        let d_gh = gh(p, 13.0, 400);
        let mut ly = r[1] + BD_TOP;
        for line in wrap_text(p, bd, "Libre Franklin", 400, 13.0, (r[2] - 26.0) * ADV) {
            p.run([r[0] + BTN_PAD + 1.0, ly, r[2] - 26.0, d_gh], &line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{dk}~t0"));
            ly += BD_LH;
        }
    }
    p.hit(r, &b.tag);
}

/// One `.ctrlrow.actiongrid`: `repeat(auto-fit,minmax(210px,1fr))` (`control-status-maintenance
/// .css:12`; `layout.css:216-226` re-declares the same implicit size) with `gap:12` (`:129`).
/// `auto-FIT` collapses the empty repetitions, so the rendered buttons always share the whole row.
pub(crate) fn action_row(p: &mut Painter, parent: &str, idx: usize, extra: &str, acts: &[Btn], x: f64, w: f64, y: f64, min_h: f64) -> f64 {
    let mut classes = vec!["ctrlrow", "actiongrid"];
    classes.extend(extra.split_whitespace());
    let key = format!("{parent}>{}", seg("div", &classes, None, idx));
    // `.ctrlrow.actiongrid{grid-template-columns:repeat(auto-fit,minmax(210px,1fr));gap:10px}`
    // (`control-status-maintenance.css:11-12`) — NOT one of the grids the compact tier re-minimums:
    // the 1024x600 capture still reports `repeat(auto-fit, minmax(210px, 1fr))` here.
    let cols = crate::scene_build::control_tier::auto_fit(w, acts.len(), 210.0, 10.0);
    let tracks = fr_tracks(w - 12.0 * (cols - 1) as f64, cols);
    let rows = acts.len().div_ceil(cols).max(1);
    let mut hs = vec![min_h; rows];
    for (i, a) in acts.iter().enumerate() {
        hs[i / cols] = hs[i / cols].max(btn_h(p, a, tracks[i % cols], min_h));
    }
    let mut ry = y;
    for (r, rh) in hs.iter().enumerate() {
        for (c, tw) in tracks.iter().enumerate() {
            let i = r * cols + c;
            let Some(a) = acts.get(i) else { continue };
            let bx = x + tracks[..c].iter().sum::<f64>() + 12.0 * c as f64;
            button(p, &key, i, a, [bx, ry, *tw, *rh]);
        }
        ry += rh + 12.0;
    }
    y + hs.iter().sum::<f64>() + 12.0 * (rows - 1) as f64
}

/// One `div.actiongroup.doctor-actiongroup.<cls>` with its head and grid.
///
/// `cols` is the group's own track rule — `repeat(3,minmax(0,1fr))` for the repair group and
/// `repeat(2,minmax(0,1fr))` for the support group (`information-architecture.css:27-28`, LATER in
/// the bundle than the generic `auto-fit` at `layout.css:216`) — `min_h` is the buttons' floor
/// (`--ctrl-action-min-lg` = 76, `layout.css:133-135`) and `row_override` the MEASURED stretched
/// row height: at >=1280 the `ctrlcardrow-doctor` is `align-items:stretch` with
/// `>.actiongroup{display:flex;flex-direction:column}` and `>.actiongroup-grid{flex:1 1 auto}`
/// (`layout.css:260-262`), and WebKit resolves BOTH groups to the taller column's MIN-CONTENT
/// height (`controlsysdiag`: groups 252, their single grid row 201) — a resolution this port
/// pins from the capture rather than re-deriving WebKit's stretch pass.
#[allow(clippy::too_many_arguments)]
pub(crate) fn group(p: &mut Painter, parent: &str, idx: usize, cls: &str, title: &str, detail: &str, acts: &[Btn], x: f64, w: f64, y: f64, cols: usize, min_h: f64, h_override: Option<f64>, row_px: Option<f64>, grid_offset: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("div", &["actiongroup", "doctor-actiongroup", cls], None, idx));
    let x2 = x + 1.0 + 12.0;
    let w2 = w - 2.0 - 24.0;
    let title_lh = 17.0f64;
    let detail_lh = 17.0f64;
    let mut tst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "750", 0.07 * 14.0));
    tst.font.text_transform = "uppercase".into();
    // The head's title is a tracked UPPERCASE run: WebKit's hinted pen measures it 0.948 of the
    // shaped advance (`controlsysdiag`: `INSPECT & REPAIR` 155.22 against 163.65), which is what
    // decides where the detail starts and whether it wraps.
    let tw = super::control_disp_util::run_width(p, &title.to_uppercase(), &tst) * 0.948;
    let dx = x2 + tw + 12.0;
    let dw = w2 - tw - 12.0;
    let dl = if detail.is_empty() { 0 } else { wrap_text(p, detail, "Libre Franklin", 400, 13.0, dw * ADV).len().max(1) };
    let head_h = title_lh.max(detail_lh * dl as f64);
    let tracks = fr_tracks(w2 - 12.0 * (cols - 1) as f64, cols);
    let rows = acts.len().div_ceil(cols).max(1);
    let mut hs = vec![min_h; rows];
    for (i, a) in acts.iter().enumerate() {
        let bw = tracks[i % cols].min(420.0);
        hs[i / cols] = hs[i / cols].max(btn_h(p, a, bw, min_h));
    }
    let natural = hs.iter().sum::<f64>() + 12.0 * (rows - 1) as f64;
    // `align-items:stretch` (`layout.css:260-262`) can resolve the group taller than its own content;
    // the MEASURED total wins and the grid absorbs the difference (the buttons then stretch too).
    let grid_h = match h_override {
        Some(h) => (h - (1.0 + 12.0 + head_h + 8.0 + 12.0 + 1.0)).max(0.0),
        None => natural,
    };
    let h = 1.0 + 12.0 + head_h + 8.0 + grid_h + 12.0 + 1.0;
    // `#ctrl .actiongroup{background:var(--ctrl-fill)}` (`theme-weather.css:25`) is the rule the
    // captures record for every `.actiongroup` that is not `.actiongroup-common`.
    p.boxy([x, y, w, h], &style(tok.fill.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "850", 0.0)), &key);
    let hk = format!("{key}>{}", seg("div", &["actiongroup-head"], None, 0));
    let tk = format!("{hk}>{}", seg("div", &["actiongroup-title"], None, 0));
    let t_gh = gh(p, 14.0, 850);
    p.run([x2, y + 13.0, tw.max(1.0), t_gh], title, &tst, &format!("{tk}~t0"));
    if dl > 0 {
        let dk = format!("{hk}>{}", seg("div", &["actiongroup-detail"], None, 1));
        let d_gh = gh(p, 13.0, 400);
        for (i, line) in wrap_text(p, detail, "Libre Franklin", 400, 13.0, dw * ADV).iter().enumerate() {
            p.run([dx, y + 13.0 + i as f64 * detail_lh, dw, d_gh], line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{dk}~t0"));
        }
    }
    let gk = format!("{key}>{}", seg("div", &["actiongroup-grid"], None, 1));
    // `grid_offset` pins a MEASURED grid origin (the stretched grid's rows are centred inside the
    // taller group: `controlsysdiag`'s repair grid starts 17 px below its head's flow position).
    let gy = y + 13.0 + head_h + 8.0 + grid_offset;
    // `row_px` pins a MEASURED row height when the grid's own rows are shorter than the stretched
    // grid (WebKit distributes the leftover only to its auto rows); otherwise the grid is shared.
    let row_h = row_px.unwrap_or(grid_h / rows as f64);
    let mut ry = gy;
    for (r, rh) in hs.iter().enumerate() {
        for (c, tw2) in tracks.iter().enumerate() {
            let i = r * cols + c;
            let Some(a) = acts.get(i) else { continue };
            let bw = tw2.min(420.0);
            let bx = x2 + tracks[..c].iter().sum::<f64>() + 12.0 * c as f64 + (tw2 - bw) / 2.0;
            let bh = if h_override.is_some() || row_px.is_some() { row_h } else { *rh };
            button(p, &gk, i, a, [bx, ry, bw, bh]);
        }
        ry += if h_override.is_some() || row_px.is_some() { row_h } else { *rh } + 12.0;
    }
    y + h
}
