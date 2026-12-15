//! F8-appshell — the shared MODAL APP SHELL every household app (and the Control console) mounts
//! into: the scrim, the centred panel, the head (title + optional status line + close button) and
//! the BODY SCROLL PORT the app's own content paints into.
//!
//! 1.5.26 does not have one shell class either: each app ships its own root + panel names, and the
//! five household apps are the SAME container copy-pasted with a different prefix. The common
//! contract, quoted from the frozen CSS (all five agree, so one builder serves them all):
//!
//! * root — `#maintenance{position:fixed;inset:0;z-index:97;display:none;align-items:center;
//!   justify-content:center;padding:clamp(10px,2vw,24px);box-sizing:border-box;
//!   background:rgba(0,0,0,.55);color:var(--fg)}` + `.show{display:flex}` (`maintenance.css:3-4`;
//!   `family-board.css:2-4`, `routines.css:2`, `lists.css:1-2`, `chore-wheel.css:2` all match).
//! * panel — `.mt-panel{width:min(980px,96vw);height:min(820px,94vh);max-height:94vh;min-height:0;
//!   display:grid;grid-template-rows:auto auto minmax(0,1fr);overflow:hidden;
//!   background:linear-gradient(var(--panel),var(--panel)),var(--bg);border:1px solid var(--line);
//!   border-radius:24px;box-shadow:0 22px 80px rgba(0,0,0,.45)}` (`maintenance.css:5`; the chore
//!   wheel overrides the SIZE only — `1080px`/`860px`, `chore-wheel.css:3`).
//! * head — `.mt-head{display:grid;grid-template-columns:minmax(0,1fr) auto;gap:14px;
//!   align-items:start;padding:18px 18px 12px}`; `.mt-head h2{margin:0;
//!   font:850 clamp(24px,2.5vw,34px)/1.08 var(--sans)}`; `#maintenance-status{margin:5px 0 0;
//!   color:var(--dim);font-size:15px;line-height:1.35}`; `.mt-close{min-width:52px;
//!   min-height:52px;border:1px solid var(--line);border-radius:16px;background:var(--card);
//!   color:var(--fg);font:800 28px/1 var(--sans)}` (`maintenance.css:6-7`).
//! * body — `.mt-body{position:relative;min-height:0;overflow:auto;padding:0 18px 18px;
//!   overscroll-behavior:contain}` (`maintenance.css:9`) — the PANEL is fixed, the BODY scrolls
//!   (`kiosk::popscroll`), which is why the port rect is part of this build.
//! * compact tier — `@media(max-width:760px){.mt-panel{width:100%;height:98vh;max-height:98vh;
//!   border-radius:18px}.mt-head{padding:14px}.mt-body{padding:0 14px 14px}}`
//!   (`maintenance.css:19`).
//!
//! Witness: `fixtures/visual/scenes/appshell_<WxH>.json` — the REAL 1.5.26 Maintenance app opened to
//! its EMPTY initial state through the app's own launch path (`wk_scenes.py` unit `appshell`), i.e.
//! exactly this container with a household of zero tasks. `tests/appshell_surface.rs` matches the
//! shell items (root, panel, close box, title run) against it: every box edge <= 1 px, every glyph
//! within 1.5 px.
//!
//! Tiers. The nine launcher apps are not one geometry; the registry picks the tier and this module
//! resolves it (each constant cited):
//! * [`Tier::Card`] — 980x820, radius 24, close 52/16: To Do, Grocery, Family Board, Maintenance,
//!   Routines (`lists.css:3`, `family-board.css:6`, `maintenance.css:5`, `routines.css:3`).
//! * [`Tier::Wide`] — 1080x860, same chrome: Chore Wheel (`chore-wheel.css:3`).
//! * [`Tier::Full`] — opaque `var(--bg)`, `padding:18px`, panel `flex:1` (radius 24): Chalkboard
//!   (`chalkboard.css:2-3`).
//! * [`Tier::Map`] — opaque full-bleed column, no centred panel: Weather Radar
//!   (`touch-radar.css` `#radarfull{position:fixed;inset:0;z-index:125;display:none;
//!   background:var(--bg)}`, `#radarbar{…padding:10px 14px;border-bottom:1px solid var(--line)}`).
//! * [`Tier::Console`] — `min(740px,92vw)` x `88vh`, radius 14, scrim `rgba(0,0,0,.6)`:
//!   Dashboard Control (`control-overlay.css:4-13`). Its inner padding comes from the control
//!   token sheet, so this tier is a CONTAINER approximation until the Control chunk ports its
//!   tokens — recorded in `Dash-Go_2.0.0_Quirks.md`.
//!
//! Only `Tier::Card` is gated against a WebKit capture today (that is the witness unit); the other
//! tiers carry their CSS citations and are re-pinned by the chunk that first mounts into them.
use std::sync::Arc;

use crate::render::scene::Item;
use crate::render::Replay;
use crate::visual::styles::{FontStyle, Outline, PaintStyle};

use super::keys::seg;
use super::paint::paint_run_style;
use super::app_theme::Colors;
use super::{Builder, Rect};

// F25-4: every colour below is the ACTIVE theme's (see `app_theme::Colors`); the panel's
// background stack is `linear-gradient(var(--panel),var(--panel)),var(--bg)`, built per theme.
/// `box-shadow:0 22px 80px rgba(0,0,0,.45)` — identical in all five app sheets.
const PANEL_SHADOW: &str = "rgba(0, 0, 0, 0.45) 0px 22px 80px 0px";
/// The card-tier scrim (`rgba(0,0,0,.55)`); the Control console uses `.6` (`control-overlay.css:5`).
const SCRIM: &str = "rgba(0, 0, 0, 0.55)";
const SCRIM_CTRL: &str = "rgba(0, 0, 0, 0.6)";

/// The container geometry family a launcher app mounts in. See the module docs for the citations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// Centred 980x820 card with the shared head/tabs/body grid.
    Card,
    /// The same card at 1080x860 (Chore Wheel).
    Wide,
    /// Full-bleed opaque sheet with an 18 px inset (Chalkboard).
    Full,
    /// Full-bleed opaque column with a top bar (Weather Radar).
    Map,
    /// The Control console: 740x88vh, radius 14, darker scrim.
    Console,
}

impl Tier {
    /// `(width, height)` before the viewport clamp (`min(Wpx,96vw)` / `min(Hpx,94vh)`).
    pub fn size(self) -> (f64, f64) {
        match self {
            Tier::Card => (980.0, 820.0),
            Tier::Wide => (1080.0, 860.0),
            Tier::Full | Tier::Map => (0.0, 0.0), // fills the padded root
            Tier::Console => (740.0, 0.0),        // height is 88vh
        }
    }
}

/// One app's shell: identity (owner-key segments) + the copy the shell paints.
pub struct AppShellSpec<'a> {
    /// `#<id>` root id (`maintenance`, `listsapp`, …).
    pub id: &'a str,
    /// The root's class list, INCLUDING the state class the capture shows (`show`).
    pub root_classes: &'a [&'a str],
    /// The root div's index among body's div children (`#maintenance[15]`).
    pub root_idx: usize,
    /// Tag + class of the panel (`section`/`mt-panel`; the Control console is `div`/`ctrlpanel`).
    pub panel_tag: &'a str,
    pub panel_class: &'a str,
    pub head_tag: &'a str,
    pub head_class: &'a str,
    pub close_tag: &'a str,
    pub close_classes: &'a [&'a str],
    pub close_id: &'a str,
    pub body_tag: &'a str,
    pub body_class: &'a str,
    /// `h2` id (`maintenance-title`), part of the title run's owner key.
    pub title_id: &'a str,
    /// The status line's `p` id (`maintenance-status`).
    pub status_id: Option<&'a str>,
    /// `h2` text — the app's real title.
    pub title: &'a str,
    /// The status line under the title (`#maintenance-status`); `None` = the shell paints none.
    pub status: Option<&'a str>,
    /// The body's first line (the placeholder notice, or nothing for a real app body builder).
    pub body_line: Option<&'a str>,
    /// Height of the panel's second grid row when the app paints its TAB STRIP above the port
    /// (`maintenance.css:5` / `routines.css:3` `grid-template-rows:auto auto minmax(0,1fr)`);
    /// 0 for apps whose tabs live inside the body (lists, family, chore wheel).
    pub tabs_h: f64,
    pub tier: Tier,
}

/// The shell's display list plus the rects the caller needs: the panel (tap-outside), the close
/// control (tap-inside dismiss) and the body port (the scroller, `kiosk::popscroll`).
pub struct AppShellBuild {
    pub items: Vec<Arc<Item>>,
    pub panel: [f64; 4],
    pub close: [f64; 4],
    pub body: [f64; 4],
    /// Owner path of the scrolled content (`<body_key>`); items the app appends below it translate
    /// with `ScrollBox::offset` and clip to `body`.
    pub body_key: String,
    /// `scrollHeight` of the placeholder body: the port plus the lines it paints, so an app that
    /// appends more rows can hand its own content height to the same `ScrollBox`.
    pub content_h: f64,
    /// Owner keys the shell painted (the capture gate matches by these).
    pub keys: Vec<String>,
    /// Every text run as `(owner key, first glyph x, first glyph y)` — the captured display list
    /// records the same two numbers per run, so the gate compares placement, not just the box.
    pub runs: Vec<(String, f64, f64)>,
}

fn font(family: &str, size: f64, weight: &str) -> FontStyle {
    FontStyle {
        family: family.to_string(),
        size,
        weight: weight.to_string(),
        style: "normal".into(),
        letter_spacing: 0.0,
        line_height: "normal".into(),
        text_transform: "none".into(),
        text_align: "start".into(),
        white_space: "normal".into(),
        text_overflow: "clip".into(),
    }
}

fn style(bg: &str, bgi: &str, bw: f64, border: &str, rad: f64, sh: &str, color: &str, f: FontStyle) -> PaintStyle {
    PaintStyle {
        sig: String::new(),
        tag: String::new(),
        classes: Vec::new(),
        background_color: bg.to_string(),
        background_image: bgi.to_string(),
        color: color.to_string(),
        opacity: 1.0,
        border_width: [bw; 4],
        border_style: [(); 4].map(|_| if bw > 0.0 { "solid".into() } else { "none".into() }),
        border_color: [(); 4].map(|_| border.to_string()),
        border_radius: [rad; 4],
        box_shadow: sh.to_string(),
        outline: Outline { width: 0.0, style: "none".into(), color: String::new(), offset: 0.0 },
        font: f,
        padding: [0.0; 4],
        visibility: "visible".into(),
        display: "block".into(),
    }
}

/// Paint one run and RECORD the first glyph's position (`paint_run_style`'s half-leading maths,
/// the same numbers the captured display list carries per glyph).
#[allow(clippy::too_many_arguments)]
fn put(b: &mut Builder, runs: &mut Vec<(String, f64, f64)>, rp: &mut Replay, s: &PaintStyle, key: &str, r: [f64; 4], line_h: f64, text: &str) {
    let w = s.font.weight.parse::<u32>().unwrap_or(400);
    let m = rp.measure_cached(text, &s.font.family, w, s.font.size as f32, s.font.letter_spacing as f32);
    let gh = (m.ascent + m.descent) as f64;
    runs.push((key.to_string(), r[0], r[1] + (line_h - gh) / 2.0));
    paint_run_style(b, s, key, r, line_h, text, rp);
}

fn clamp(lo: f64, vw_pct: f64, hi: f64, vw: f64) -> f64 { (vw * vw_pct / 100.0).clamp(lo, hi) }
/// A line box: an explicit `line-height` FLOORS to whole CSS px (`34*1.08 -> 36`, `15*1.35 -> 20`).
fn line_box(lh: f64) -> f64 { lh.floor() }
fn rect(r: [f64; 4]) -> Rect { r }

/// The panel rect for a tier at `(vw, vh)`; `(panel, pad_root)`.
pub fn panel_rect(tier: Tier, vw: f64, vh: f64) -> ([f64; 4], f64) {
    match tier {
        Tier::Card | Tier::Wide | Tier::Console => {
            let root_pad = clamp(10.0, 2.0, 24.0, vw);
            let (w, h) = tier.size();
            let pw = if w > 0.0 { w.min(vw * 0.96) } else { vw * 0.92 };
            let ph = if h > 0.0 { h.min(vh * 0.94) } else { vh * 0.88 };
            ([(vw - pw) / 2.0, (vh - ph) / 2.0, pw, ph], root_pad)
        }
        Tier::Full => {
            // `#chalkboard{padding:18px}` / `@media(max-width:1600px){padding:10px}` /
            // `@media(max-width:720px){padding:7px}`; the panel is `flex:1` inside that padding.
            let pad = if vw <= 720.0 { 7.0 } else if vw <= 1600.0 { 10.0 } else { 18.0 };
            ([pad, pad, vw - 2.0 * pad, vh - 2.0 * pad], pad)
        }
        Tier::Map => ([0.0, 0.0, vw, vh], 0.0),
    }
}

/// Build one app's shell for `vp`. `profile` selects the document class of the owner key
/// (`html.profile-lite[0]` on the lite tier), exactly as `build_launcher_overlay` does. Pure: the
/// registry supplies the identity, this module the geometry, and the caller decides whether the
/// body is the placeholder notice or a real app body.
pub fn build(spec: &AppShellSpec, vp: (f64, f64), profile: &str, rp: &mut Replay) -> AppShellBuild {
    build_themed(spec, vp, profile, "basic", rp)
}

/// [`build`] painting the ACTIVE theme. Every app sheet shares these five rules — the scrim literal,
/// `.x-panel`'s `var(--bg)` + `var(--line)` frame with the `var(--panel)` gradient, the head's text in
/// `var(--fg)`, the status/tab strip in `var(--dim)`, the close pill `var(--card)` — so one themed
/// pass covers every launcher app (`maintenance.css`, `routines.css`, `chore-wheel.css`,
/// `family-board.css`, `chalkboard.css`).
pub fn build_themed(spec: &AppShellSpec, vp: (f64, f64), profile: &str, theme: &str, rp: &mut Replay) -> AppShellBuild {
    let c = Colors::of(theme);
    let C = c.strs();
    let panel_image = format!("linear-gradient({0}, {0}), none", C.panel);
    let (vw, vh) = vp;
    let mut b = Builder::new(vw, vh);
    // `@media(max-width:760px)`: the panel goes full-bleed (`.x-panel{width:100%;height:98vh;
    // max-height:98vh;border-radius:18px}` — `family-board.css:16`, `maintenance.css:12`,
    // `routines.css:2`, `chore-wheel.css:14`; `lists.css` has no 760 rule — its panel changes at
    // 640 — so `#listsapp` keeps the 94vh clamp), head/body padding 14, radius 18.
    let narrow = vw <= 760.0;
    let full_bleed = narrow && spec.id != "listsapp" && matches!(spec.tier, Tier::Card | Tier::Wide);
    let (panel, _pad) = if full_bleed {
        let pad = clamp(10.0, 2.0, 24.0, vw);
        ([pad, (vh - vh * 0.98) / 2.0, vw - 2.0 * pad, vh * 0.98], pad)
    } else {
        panel_rect(spec.tier, vw, vh)
    };
    let head_pad = if narrow { 14.0 } else { 18.0 };
    let panel_rad = if narrow { 18.0 } else { match spec.tier { Tier::Console => 14.0, _ => 24.0 } };

    let html = crate::tier::root_class(profile);
    let root_key = format!("{html}>body[0]>{}", seg("div", spec.root_classes, Some(spec.id), spec.root_idx));
    let panel_key = format!("{root_key}>{}", seg(spec.panel_tag, &[spec.panel_class], None, 0));
    let head_key = format!("{panel_key}>{}", seg(spec.head_tag, &[spec.head_class], None, 0));
    let copy_key = format!("{head_key}>{}", seg("div", &[], None, 0));
    let close_key = format!("{head_key}>{}", seg(spec.close_tag, spec.close_classes, Some(spec.close_id), 0));
    let body_key = format!("{panel_key}>{}", seg(spec.body_tag, &[spec.body_class], None, 0));

    let mut keys = vec![root_key.clone(), panel_key.clone(), close_key.clone(), body_key.clone()];
    let mut runs: Vec<(String, f64, f64)> = Vec::new();

    // Scrim: inset 0, the tier's own wash. `Tier::Full`/`Map` are opaque sheets, not scrims.
    // `Tier::Full`/`Map` are opaque sheets (`background:var(--bg)`), not scrims over the dashboard.
    let scrim_bg = match spec.tier {
        Tier::Card | Tier::Wide => SCRIM,
        Tier::Console => SCRIM_CTRL,
        Tier::Full | Tier::Map => C.bg,
    };
    let scrim = style(scrim_bg, "", 0.0, C.line, 0.0, "", C.fg, font("Libre Franklin", 16.0, "400"));
    b.push_box(rect([0.0, 0.0, vw, vh]), &scrim, &root_key);

    // `Tier::Map` has no panel: the root IS the surface (`#radarfull` fills the screen) and the
    // head bar is `#radarbar` across the top, so no second box is painted under it.
    if spec.tier != Tier::Map {
        let panel_st = style(C.bg, &panel_image, 1.0, C.line, panel_rad, PANEL_SHADOW, C.fg, font("Libre Franklin", 16.0, "400"));
        b.push_box(rect(panel), &panel_st, &panel_key);
    }
    b.push_clip(rect(panel));

    // Head: title at the head's content origin, the status line one title line + 5 px below.
    // `#radarbar` is a full-width strip (`padding:10px 14px;border-bottom:1px solid var(--line)`).
    let (hpad_x, hpad_y) = if spec.tier == Tier::Map { (14.0, 10.0) } else { (head_pad, head_pad) };
    let fs = clamp(24.0, 2.5, 34.0, vw);
    let title_lh = line_box(fs * 1.08);
    let (hx, hy) = (panel[0] + 1.0 + hpad_x, panel[1] + 1.0 + hpad_y);
    let head_w = panel[2] - 2.0 - 2.0 * hpad_x;
    if spec.tier == Tier::Map {
        let bar = [panel[0], panel[1], panel[2], 2.0 * hpad_y + title_lh];
        let mut bar_st = style(C.panel, "", 0.0, C.line, 0.0, "", C.fg, font("Libre Franklin", 16.0, "400"));
        bar_st.border_width = [0.0, 0.0, 1.0, 0.0];
        bar_st.border_style = ["none".into(), "none".into(), "solid".into(), "none".into()];
        b.push_box(rect(bar), &bar_st, &head_key);
    }
    let title_st = style("transparent", "", 0.0, C.line, 0.0, "", C.fg, font("Libre Franklin", fs, "850"));
    let title_key = format!("{copy_key}>{}~t0", seg("h2", &[], Some(spec.title_id), 0));
    put(&mut b, &mut runs, rp, &title_st, &title_key, [hx, hy, head_w, title_lh], title_lh, spec.title);
    keys.push(title_key);

    let status_lh = line_box(15.0 * 1.35);
    let status_st = style("transparent", "", 0.0, C.line, 0.0, "", C.dim, font("Libre Franklin", 15.0, "400"));
    let mut head_h = title_lh;
    if let (Some(text), Some(id)) = (spec.status, spec.status_id) {
        let key = format!("{copy_key}>{}~t0", seg("p", &[], Some(id), 0));
        put(&mut b, &mut runs, rp, &status_st, &key, [hx, hy + title_lh + 5.0, head_w, status_lh], status_lh, text);
        keys.push(key);
        head_h += 5.0 + status_lh;
    } else if spec.status_id.is_some_and(status_always_set) {
        // An app body that writes its own status run (`status: None`) still gets the head row
        // reserved WHEN 1.5.26 always fills that element: an EMPTY block has no line box in WebKit
        // (height 0), so the row exists only for a non-empty status. `#chorewheel-status` is never
        // empty (`chore-wheel.js:192` falls back to "Local, fair chore rotations …"); the family
        // board's / lists' status starts empty, and their captures put the body right under the title.
        head_h += 5.0 + status_lh;
    }

    // Close: `min-width/min-height:52px`, radius 16, 1 px `var(--line)`, `var(--card)` fill, `×`.
    let close_sz = 52.0;
    let close_x = panel[0] + panel[2] - 1.0 - hpad_x - close_sz;
    let close = [close_x, hy, close_sz, close_sz];
    let close_st = style(C.card, "", 1.0, C.line, 16.0, "", C.fg, font("Libre Franklin", 28.0, "800"));
    b.push_box(rect(close), &close_st, &close_key);
    let close_run_key = format!("{close_key}~t0");
    put(&mut b, &mut runs, rp, &close_st, &close_run_key, [close_x, hy, close_sz, close_sz], close_sz, "\u{00d7}");
    keys.push(close_run_key);

    // Body port: the panel's third grid row — x/padding from `.mt-body`, top under the head.
    let body_x = panel[0] + 1.0 + hpad_x;
    let tab_pad = if narrow { 10.0 } else { 12.0 };
    let head_pad_bottom = if narrow { 14.0 } else { 12.0 };
    // The head's own bottom padding always applies; the tab row and its padding only when the app
    // paints one (`.mt-tabs`/`.rt-tabs` `padding:0 18px 12px`).
    let tab_extra = if spec.tabs_h > 0.0 { spec.tabs_h + tab_pad } else { 0.0 };
    let body_top = hy + head_h + head_pad_bottom + tab_extra;
    let body_bottom = panel[1] + panel[3] - 1.0 - if narrow { 14.0 } else { 18.0 };
    let body = [body_x, body_top, panel[2] - 2.0 - 2.0 * hpad_x, (body_bottom - body_top).max(0.0)];
    b.push_clip(rect(body));
    let mut content_h = 0.0;
    if let Some(text) = spec.body_line {
        let lh = line_box(17.0 * 1.4);
        let st = style("transparent", "", 0.0, C.line, 0.0, "", C.dim, font("Libre Franklin", 17.0, "400"));
        let key = format!("{body_key}>{}~t0", seg("div", &["app-shell-notice"], None, 0));
        put(&mut b, &mut runs, rp, &st, &key, [body[0], body[1], body[2], lh], lh, text);
        keys.push(key);
        content_h = lh;
    }
    b.pop_clip();
    b.pop_clip();

    AppShellBuild { items: b.into_items(), panel, close, body, body_key, content_h, keys, runs }
}

/// Status elements 1.5.26 never leaves empty while the app is open (their head row always exists).
fn status_always_set(id: &str) -> bool {
    matches!(id, "chorewheel-status" | "maintenance-status" | "routines-status")
}
