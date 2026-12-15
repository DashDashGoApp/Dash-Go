//! F22i — the Messages page's shared WIDGETS, measured from the frozen CSS of
//! `control/{messages-osk,message-forms,message-scroll-feed}.css`. Every number is a quote:
//!
//! * `#ctrlpage-content .ctrlstate{padding:10px 12px}` + `.ctrlstate-title{font-size:14px;
//!   line-height:1.15}` + `.ctrlstate-detail{font-size:12px;line-height:1.25;margin-top:3px}`
//!   (`message-scroll-feed.css:108-124`), so a one-line card is `2 + 20 + 16 + 3 + 15` = **56**;
//! * `#ctrlpage-content .comprow` — `display:grid;grid-template-columns:minmax(0,1fr) auto auto;
//!   grid-template-areas:"text edit del" "meta edit del";gap:3px 8px;padding:8px 9px;
//!   border:1px solid var(--ctrl-line-soft)` (`:168-185`), `.ct{14px;line-height:1.25}` clamped to
//!   two lines, `.cm{12.0px;line-height:1.2}` (`:187-218`), `.cbtn{min-width:58px;padding:4px 8px;
//!   font-size:12px;min-height:48px}` (`messages-osk.css:20-26`, `tokens.css:12`);
//! * lists (`#complist`, `.builtinlist`, `.templist`, `.schedlist`, `.specialdatelist`,
//!   `.feeditemlist`) — `display:grid;gap:8px;border:1px solid var(--ctrl-line-soft);
//!   border-radius:14px;background:rgba(0,0,0,0.08);padding:8px` (`:146-159`);
//! * `.msgactiongrid` — `repeat(auto-fit,minmax(150px,1fr));gap:8px;align-items:stretch;width:100%`
//!   (`:125-132`); `.singleaction{grid-template-columns:minmax(150px,260px);justify-content:start}`
//!   (`:307-313`); its `.cbtn{width:100%;justify-content:center}` and `min-height:48` (`tokens.css:12`);
//! * `.msgsearchbar{display:grid;grid-template-columns:minmax(0,1fr) minmax(132px,auto);gap:8px}`
//!   with `.cbtn{height:42px}` (`:137-145`);
//! * `.msgfield{display:flex;flex-direction:column;gap:5px}`, `-label{12px;uppercase;.08em;850;dim}`,
//!   `-detail{12px/1.25;dimmer}` (`message-forms.css:10-30`), `.msgfieldgrid{4 columns;gap:10px}`;
//! * `.msgweight`/`.recurrencebox` — `border:1px solid var(--ctrl-line-soft);border-radius:14px;
//!   padding:10px;background:rgba(255,255,255,0.028)`, grids at 3 / 4 columns, gap 8, `margin-top:8`
//!   (`message-forms.css:40-74`, last three-column rule `message-scroll-feed.css:232-241`), option
//!   buttons `min-height:48;padding:7px 9px` with `.bd{display:none}` (`:235-241`);
//! * `.daygrid{7 columns;gap:7px;margin-top:8px}`, `.weekgrid` 2, `.monthgrid` 5 (`:69-75,242-247,304`);
//! * every `input` on the page is `width:100%;box-sizing:border-box` (`message-forms.css:36-39`) with
//!   the Control input appearance (`consistency.css`), painted as a 44 px box.
pub(crate) use super::control_content_list::{list_h, list_panel};
use super::control::{font, style, Painter};
use super::control_overview::wrap_text;
use super::keys::seg;

/// The row-meta helper was split into `control_content_osk` (400-line guard) and is re-exported
/// here so the page module keeps one import. FX67-1: the page's keyboard is the console's own
/// `#osk` panel (`kiosk::control_route_osk`), not a page-local painter.
pub(crate) use super::control_content_osk::comp_meta;

pub(crate) const TAP_MIN: f64 = 48.0;
/// `--ctrl-action-min:64px` (`control/tokens.css:15`) — every `#ctrl .cbtn.actionbtn` is 64 px tall
/// (`layout.css:132`), which the Messages picker grids inherit.
pub(crate) const ACTION_MIN: f64 = 64.0;

pub(crate) fn gh(p: &mut Painter, text: &str, family: &str, weight: u32, px: f64, ls: f64) -> f64 {
    let m = p.rp.measure_cached(text, family, weight, px as f32, ls as f32);
    (m.ascent + m.descent) as f64
}

/// The state card (`ctrlStateCard`), messages' own compact variant.
pub(crate) fn state_card(p: &mut Painter, parent: &str, idx: usize, kind: &str, title: &str, detail: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("div", &["ctrlstate", kind], None, idx));
    let dw = w - 2.0 - 24.0;
    let lines = if detail.is_empty() { 0 } else { wrap_text(p, detail, "Libre Franklin", 400, 12.0, dw).len().clamp(1, 2) };
    let h = if lines == 0 { 2.0 + 20.0 + 16.0 } else { 2.0 + 20.0 + 16.0 + 3.0 + 15.0 * lines as f64 };
    // `.ctrlstate` is a card in this cascade: `--ctrl-fill` (`theme-weather.css:27`), not the
    // quiet fill `lite-performance.css:42-50` names; the captures record `--ctrl-fill`.
    p.boxy([x, y, w, h], &style(tok.fill.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "800", 0.0)), &key);
    let x2 = x + 1.0 + 12.0;
    let tk = format!("{key}>{}", seg("div", &["ctrlstate-title"], None, 0));
    p.run([x2, y + 10.0, dw, 16.0], title, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "800", 0.0)), &format!("{tk}~t0"));
    if lines > 0 {
        let dk = format!("{key}>{}", seg("div", &["ctrlstate-detail"], None, 1));
        let mut ly = y + 10.0 + 16.0 + 3.0;
        let d_gh = gh(p, "Hxg", "Libre Franklin", 400, 12.0, 0.0);
        for line in wrap_text(p, detail, "Libre Franklin", 400, 12.0, dw).into_iter().take(2) {
            p.run([x2, ly, dw, d_gh], &line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 12.0, "400", 0.0)), &format!("{dk}~t0"));
            ly += 15.0;
        }
    }
    y + h
}

/// The same button with an explicit label size: `#ctrlpage-content .ctrlsecbody .cbtn`
/// `{font-size:13px}` (`message-scroll-feed.css:15-19`) — the search bar's `Add new` pill.
#[allow(clippy::too_many_arguments)]
pub(crate) fn button_fs(p: &mut Painter, parent: &str, idx: usize, label: &str, on: bool, danger: bool, tag: &str, r: [f64; 4], fs: f64) {
    classed(p, parent, idx, label, &btn_cls("cbtn", on, danger, &[]), on, danger, tag, r, fs);
}

/// `[cbtn][on][danger][extras…]` — the class list `classed` keys the owner segment from.
fn btn_cls<'a>(base: &'a str, on: bool, danger: bool, extra: &[&'a str]) -> Vec<&'a str> {
    let mut v = vec![base];
    if on { v.push("on"); }
    if danger { v.push("danger"); }
    v.extend(extra.iter().copied().filter(|e| !e.is_empty()));
    v
}
pub(crate) use super::control_content_opt::opt_button;

#[allow(clippy::too_many_arguments)]
fn classed(p: &mut Painter, parent: &str, idx: usize, label: &str, cls: &[&str], on: bool, danger: bool, tag: &str, r: [f64; 4], fs: f64) {
    classed_at(p, parent, idx, label, cls, on, danger, tag, r, fs, true);
}

/// A `.cbtn` whose label size AND weight come from the caller:
/// `#ctrl .ctrlrow.compact .cbtn:not(.actionbtn){font-size:15px;font-weight:800}`
/// (`consistency.css:117-121`) vs the Messages body's own 13 px/400.
pub(crate) fn button_ww(p: &mut Painter, parent: &str, idx: usize, label: &str, on: bool, danger: bool, tag: &str, r: [f64; 4], fs: f64, fw: &str) {
    let tok = p.t.clone();
    let (on, danger, fs) = (on, danger, fs);
    let cls = btn_cls("cbtn", on, danger, &[]);
    let key = format!("{parent}>{}", seg("button", &cls, None, idx));
    // A plain `.cbtn` takes `--ctrl-fill` and the accent pair when `.on` (`consistency.css:2-19`);
    // an `.actionbtn` keeps lite's quiet fill in both states (`lite-performance.css:42-50`) and
    // only its BORDER turns accent.
    let act = cls.contains(&"actionbtn");
    let (bg, bc) = if act {
        (tok.fill_quiet.as_str(), if on { tok.accent_border.as_str() } else { tok.line_soft.as_str() })
    } else if on {
        (tok.accent_bg.as_str(), tok.accent_border.as_str())
    } else {
        (tok.fill.as_str(), tok.line_soft.as_str())
    };
    let col = if danger { tok.danger_fg.as_str() } else { tok.fg.as_str() };
    p.boxy(r, &style(bg, "", 1.0, bc, 9.0, "", col, font("Libre Franklin", fs, fw, 0.0)), &key);
    let m = p.rp.measure_cached(label, "Libre Franklin", fw.parse().unwrap_or(400), fs as f32, 0.0);
    let tw = m.width as f64;
    let lh = fs * 1.2;
    let x = r[0] + 1.0 + ((r[2] - 2.0 - tw) / 2.0).max(0.0);
    let y = r[1] + 1.0 + ((r[3] - 2.0 - lh) / 2.0).max(0.0);
    let g = gh(p, "Hxg", "Libre Franklin", fw.parse().unwrap_or(400), fs, 0.0);
    p.run([x, y, tw + 1.0, g], label, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", col, font("Libre Franklin", fs, fw, 0.0)), &format!("{key}~t0"));
    p.hit(r, tag);
}

/// `classed` with the centred run switchable off: an option button paints its label as the
/// `span.bt` child instead of as the button's own text node.
#[allow(clippy::too_many_arguments)]
pub(crate) fn classed_at(p: &mut Painter, parent: &str, idx: usize, label: &str, cls: &[&str], on: bool, danger: bool, tag: &str, r: [f64; 4], fs: f64, centred: bool) {
    let tok = p.t.clone();
    let mut cls: Vec<&str> = cls.to_vec();
    let key = format!("{parent}>{}", seg("button", &cls, None, idx));
    // A plain `.cbtn` takes `--ctrl-fill` and the accent pair when `.on` (`consistency.css:2-19`);
    // an `.actionbtn` keeps lite's quiet fill in both states (`lite-performance.css:42-50`) and
    // only its BORDER turns accent.
    let act = cls.contains(&"actionbtn");
    let (bg, bc) = if act {
        (tok.fill_quiet.as_str(), if on { tok.accent_border.as_str() } else { tok.line_soft.as_str() })
    } else if on {
        (tok.accent_bg.as_str(), tok.accent_border.as_str())
    } else {
        (tok.fill.as_str(), tok.line_soft.as_str())
    };
    let col = if danger { tok.danger_fg.as_str() } else { tok.fg.as_str() };
    p.boxy(r, &style(bg, "", 1.0, bc, 9.0, "", col, font("Libre Franklin", fs, "400", 0.0)), &key);
    // A `<button>`'s UA style is `text-align:center`: the label is centred in the content box
    // (`.cbtn` sets no `justify-content`; `layout.css:188`'s `justify-content:flex-start` is inert
    // because no rule makes `.cbtn` a flex container). Measured on `controlmsg`: the 132 px
    // `Add new` pill carries its 13 px run at x=1462.3, i.e. centred, not at the 10 px padding edge.
    if !centred {
        p.hit(r, tag);
        return;
    }
    let m = p.rp.measure_cached(label, "Libre Franklin", 400, fs as f32, 0.0);
    let tw = m.width as f64;
    let lh = fs * 1.2;
    let x = r[0] + 1.0 + ((r[2] - 2.0 - tw) / 2.0).max(0.0);
    let y = r[1] + 1.0 + ((r[3] - 2.0 - lh) / 2.0).max(0.0);
    let g = gh(p, "Hxg", "Libre Franklin", 400, fs, 0.0);
    p.run([x, y, tw + 1.0, g],
        label, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", col, font("Libre Franklin", fs, "400", 0.0)), &format!("{key}~t0"));
    p.hit(r, tag);
    cls.clear();
}

/// A `.comprow`'s HEIGHT, without painting: the `row()` body's own formula. A caller that must know
/// the height before it paints the frame the rows sit in needs this (the Default-messages drawer
/// grows its own box to hold every row, FX67-2); `row()` calls it, so the two can never drift.
pub(crate) fn row_h(p: &mut Painter, cls: &str, text: &str, meta: &str, nb: usize, w: f64) -> f64 {
    // The trailing column is `auto` but floored: `minmax(88px,auto)` for `.tempmsgrow` and
    // `.builtinrow` (`message-scroll-feed.css:314-317`), `minmax(78px,auto)` with a 12 px column
    // gap for `.specialdaterow` (`:356-364`), otherwise the buttons' own `min-width:58px`.
    let (bw, bgap) = match cls.split(' ').next().unwrap_or(cls) {
        "specialdaterow" => (78.0, 12.0),
        "tempmsgrow" | "builtinrow" => (88.0, 8.0),
        _ => (58.0, 8.0),
    };
    let btot = bw * nb as f64 + bgap * (nb.saturating_sub(1)) as f64;
    let tw = w - 18.0 - btot - 8.0;
    let tlines = wrap_text(p, text, "Libre Franklin", 400, 14.0, tw).len().clamp(1, 2) as f64;
    let ml = if meta.is_empty() { 0.0 } else { 13.0 };
    let inner = 17.5 * tlines + if ml > 0.0 { 3.0 + ml } else { 0.0 };
    (2.0 + 16.0 + inner).max(2.0 + 16.0 + TAP_MIN)
}

/// One `.comprow`. `badge` is the CSS `::before` pill (`Temporary`/`Scheduled`/`Default`/`Pulled`),
/// `edit`/`del` the two trailing buttons' `(tag, label)`. Returns the row's bottom.
///
/// The row is a grid — `grid-template-columns:minmax(0,1fr) auto auto`, `align-items:center`,
/// `gap:3px 8px`, `padding:8px 9px` (`message-scroll-feed.css:168-185`) — with the text in `text`,
/// the meta in `meta` and the buttons in the `edit`/`del` columns. `.specialdaterow` differs:
/// `minmax(78px,auto)` tracks and a 12 px column gap, `min-width:78px; padding:0 12px` on the
/// buttons (`:356-364`). The buttons are `min-height:48px` (`tokens.css:12`) and vertically centred
/// (`align-self:center`), so a 66 px row puts them at +9; the text block starts at the content edge
/// and a second (meta) line sits 26.4 px below the first — WebKit stretches the two auto rows to
/// fit the 48 px spanning buttons (measured on `controlmsg`: row 511 → text 523.8, meta 550.2).
#[allow(clippy::too_many_arguments)]
pub(crate) fn row(p: &mut Painter, parent: &str, idx: usize, cls: &str, badge: &str, text: &str, meta: &str, edit: Option<(&str, &str)>, del: Option<(&str, &str)>, tog: (&str, bool), x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    // `cls` may carry extra tokens (`builtinrow removed`, `control-content-osk.js:246`).
    let (bw, bgap) = match cls.split(' ').next().unwrap_or(cls) {
        "specialdaterow" => (78.0, 12.0),
        "tempmsgrow" | "builtinrow" => (88.0, 8.0),
        _ => (58.0, 8.0),
    };
    let nb = edit.is_some() as usize + del.is_some() as usize;
    let btot = bw * nb as f64 + bgap * (nb.saturating_sub(1)) as f64;
    let tw = w - 18.0 - btot - 8.0;
    let ml = if meta.is_empty() { 0.0 } else { 13.0 };
    let h = row_h(p, cls, text, meta, nb, w);
    let mut c = vec!["comprow"];
    c.extend(cls.split_whitespace());
    let key = format!("{parent}>{}", seg("div", &c, None, idx));
    p.boxy([x, y, w, h], &style("rgba(255, 255, 255, 0.022)", "", 1.0, tok.line_soft.as_str(), 10.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "400", 0.0)), &key);
    let x2 = x + 1.0 + 9.0;
    let mut tx = x2;
    let tk = format!("{key}>{}", seg("span", &["ct"], None, 0));
    // Text line: 14px/1.25 (`.ct`, `message-scroll-feed.css:201-202`); its ink starts at the row's
    // content edge, and 3.8 px lower once a meta line shares the grid (measured above).
    let ty = y + 9.0 + if ml > 0.0 { 3.8 } else { 0.0 };
    if !badge.is_empty() {
        // `padding:2px 6px` + 1 px border each side (`message-forms.css:84-96`).
        let bm = p.rp.measure_cached(&badge.to_uppercase(), "Libre Franklin", 400, 10.0, 0.08 * 10.0);
        // The shaped advance of the tracked 10 px run measures 2 px wider than WebKit's painted
        // pill (`padding:2px 6px` + 1 px border = 14): measured on `controlsched`, the text after
        // the pill starts 1.97 px left of native's value at +16, so the run's own advance carries
        // a 2 px over-measure here.
        let tw2 = bm.width as f64 + 12.0;
        let bk = format!("{tk}::before");
        p.boxy([tx, y + 9.0, tw2, 18.0], &style(tok.accent_bg.as_str(), "", 1.0, tok.accent_border.as_str(), 999.0, "", tok.fg.as_str(), font("Libre Franklin", 10.0, "400", 0.08 * 10.0)), &bk);
        p.run([tx + 6.0, y + 11.0, tw2 - 8.0, 12.0], &badge.to_uppercase(), &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 10.0, "400", 0.08 * 10.0)), &format!("{bk}~t0"));
        tx += tw2 + 8.0;
    }
    let c_gh = gh(p, "Hxg", "Libre Franklin", 400, 14.0, 0.0);
    p.run([tx, ty, x2 + tw - tx, c_gh], text, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "400", 0.0)), &format!("{tk}~t0"));
    if ml > 0.0 {
        let mk = format!("{key}>{}", seg("span", &["cm"], None, 1));
        // `.cm{font-size:12.0px;line-height:1.2}` (`:209-214`) — 26.4 px below the text line.
        let m_gh = gh(p, "Hxg", "Libre Franklin", 400, 12.0, 0.0);
        p.run([x2, y + 39.2, tw, m_gh], meta, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 12.0, "400", 0.0)), &format!("{mk}~t0"));
    }
    let mut bx = x + w - 10.0 - btot;
    if let Some((tag, label)) = edit {
        // `.comprow .cbtn{padding:4px 8px;font-size:12px}` (`message-scroll-feed.css:20-26`).
        classed(p, &key, 0, label, &btn_cls("cbtn", tog.1, false, &[tog.0]), tog.1, false, tag, [bx, y + (h - TAP_MIN) / 2.0, bw, TAP_MIN], 12.0);
        bx += bw + bgap;
    }
    if let Some((tag, label)) = del {
        let bi = if edit.is_some() { 1 } else { 0 };
        classed(p, &key, bi, label, &btn_cls("cbtn", false, true, &[tog.0]), false, true, tag, [bx, y + (h - TAP_MIN) / 2.0, bw, TAP_MIN], 12.0);
    }
    y + h
}

/// `.msgactiongrid`: `auto-fit,minmax(150px,1fr)` (or the single-action 260 px track).
pub(crate) fn action_grid(p: &mut Painter, parent: &str, idx: usize, single: bool, items: &[(String, bool, bool)], x: f64, w: f64, y: f64) -> f64 {
    let cls: &[&str] = if single { &["ctrlrow", "compact", "msgactiongrid", "singleaction"] } else { &["ctrlrow", "compact", "msgactiongrid"] };
    action_grid_cls(p, parent, idx, cls, items, x, w, y)
}

/// The same grid with the caller's own class list: the Messages editors' saved single-action row is
/// `div.crow.msgactiongrid.singleaction` (`control-message-schedules.js:18,55`), while the builtins
/// and Birthdays/Celebrations rows are `div.ctrlrow.compact.msgactiongrid` (`control-content-osk.js:220`).
pub(crate) fn action_grid_cls(p: &mut Painter, parent: &str, idx: usize, cls: &[&str], items: &[(String, bool, bool)], x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let single = cls.contains(&"singleaction");
    let key = format!("{parent}>{}", seg("div", cls, None, idx));
    let h = TAP_MIN;
    p.boxy([x, y, w, h], &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &key);
    if single {
        let bw = w.min(260.0);
        if let Some((tag, on, danger)) = items.first() {
            let (tag, label) = tag.split_once('|').unwrap_or((tag.as_str(), ""));
            // `.ctrlrow.compact` buttons are 15px/800 (`consistency.css:117-121`); the editors'
            // `div.crow` rows keep the Messages body's 13 px, and both read a hair wider than the
            // 400-weight measure — 800 is the Control house weight.
            let (fs, fw) = if cls.contains(&"compact") { (15.0, "800") } else { (13.0, "800") };
            button_ww(p, &key, 0, label, *on, *danger, tag, [x, y, bw, h], fs, fw);
        }
        return y + h;
    }
    let cols = (((w + 8.0) / (150.0 + 8.0)).floor() as usize).clamp(1, items.len().max(1));
    let tracks = super::control::fr_tracks(w - 8.0 * (cols - 1) as f64, cols);
    let rows = items.len().div_ceil(cols).max(1);
    for (i, (tag, on, danger)) in items.iter().enumerate() {
        let ci = i % cols;
        let ri = i / cols;
        let tx = x + tracks[..ci].iter().sum::<f64>() + 8.0 * ci as f64;
        let (tag, label) = tag.split_once('|').unwrap_or((tag.as_str(), ""));
        // `.ctrlrow.compact .cbtn` is 15px/800 here too (measured on `controlbuiltins` /
        // `controlsrcs`: both multi-column rows carry 15/800 runs).
        let (fs, fw) = if cls.contains(&"compact") { (15.0, "800") } else { (13.0, "400") };
        button_ww(p, &key, i, label, *on, *danger, tag, [tx, y + ri as f64 * (h + 8.0), tracks[ci], h], fs, fw);
    }
    y + rows as f64 * h + (rows as f64 - 1.0) * 8.0
}

/// The `msgField` painter moved to `control_content_field` (FX67-1: the 400-line guard) and is
/// re-exported here so every page module keeps one import.
pub(crate) use super::control_content_field::field;

/// One picker box (`msgweight` / `recurrencebox`): title, optional detail, and a grid of option
/// buttons. `opts` are `(tag, label, on)`; `cols` is the resolved track count.
#[allow(clippy::too_many_arguments)]
pub(crate) fn picker(p: &mut Painter, parent: &str, idx: usize, cls: &str, title: &str, detail: Option<&str>, opts: &[(String, String, bool)], cols: usize, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    // `cls` is the picker's own extra class (`msgpreset` for the duration presets) and decides the
    // option button's class too: a duration preset is a plain `actionbtn`, a weight is a
    // `.weightoption` (`control-content-osk.js:23-24`, `:41`).
    let preset = cls == "msgpreset";
    let mut dcls = vec!["msgweight"];
    if preset {
        dcls.push("msgpreset");
    }
    let key = format!("{parent}>{}", seg("div", &dcls, None, idx));
    let opt_cls = if preset { "" } else { "weightoption" };
    let x2 = x + 1.0 + 10.0;
    let w2 = w - 2.0 - 20.0;
    let mut body = 0.0;
    let mut tst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 12.0, "750", 0.0));
    tst.font.text_transform = "uppercase".into();
    let tk = format!("{key}>{}", seg("div", &["msgweight-title"], None, 0));
    // `.msgweight` is a 10 px padded box (`message-forms.css:40-45`); its title ink sits 11 px down
    // and its detail line 15 px below that (measured: box 642 → title 653, detail 668 — no extra
    // gap, the two 12 px lines stack).
    let t_gh = gh(p, "Hxg", "Libre Franklin", 850, 12.0, 0.0);
    p.run([x2, y + 11.0, w2, t_gh], title, &tst, &format!("{tk}~t0"));
    body += 15.0;
    if let Some(d) = detail {
        let dk = format!("{key}>{}", seg("div", &["msgweight-detail"], None, 1));
        let mut ly = y + 11.0 + body;
        let d_gh = gh(p, "Hxg", "Libre Franklin", 400, 12.0, 0.0);
        for line in wrap_text(p, d, "Libre Franklin", 400, 12.0, w2) {
            // `theme-weather.css:22` puts `.msgweight-detail` on `--dim`.
            p.run([x2, ly, w2, d_gh], &line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 12.0, "400", 0.0)), &format!("{dk}~t0"));
            ly += 15.0;
        }
        body = ly - y - 11.0;
    }
    // `.msgweight-grid{...margin-top:8px}` (`message-forms.css:46-51`).
    let gy = y + 11.0 + body + 8.0;
    let gk = format!("{key}>{}", seg("div", &["msgweight-grid"], None, 2));
    p.boxy([x2, gy, w2, 0.0], &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &gk);
    let cols = cols.max(1).min(opts.len().max(1));
    let tracks = super::control::fr_tracks(w2 - 8.0 * (cols - 1) as f64, cols);
    let rows = opts.len().div_ceil(cols).max(1);
    for (i, (tag, label, on)) in opts.iter().enumerate() {
        let ci = i % cols;
        let ri = i / cols;
        let tx = x2 + tracks[..ci].iter().sum::<f64>() + 8.0 * ci as f64;
        let ty = gy + ri as f64 * (ACTION_MIN + 8.0);
        opt_button(p, &gk, i, label, *on, opt_cls, tag, [tx, ty, tracks[ci], ACTION_MIN]);
    }
    let grid_h = rows as f64 * ACTION_MIN + (rows as f64 - 1.0) * 8.0;
    let h = (gy + grid_h + 10.0 + 1.0) - y;
    p.boxy([x, y, w, h], &style("rgba(255, 255, 255, 0.028)", "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 12.0, "750", 0.0)), &key);
    y + h
}
