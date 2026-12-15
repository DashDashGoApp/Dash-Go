//! F23-3 — the FIT DOCK SHEET surface: `#fitdocksheet` / `#fitdockpanel` / `#fitdockhead` /
//! `#fitdockbody` / `#fitdockclose`, plus the dock CONTROLS that open it (`#fitdocktabs` and the two
//! `.fitdock-inline-toggle` buttons).
//!
//! 1.5.26 source (spec tag `v1.5.26`):
//! * markup — `app/index.html:33-45` (the tabs live in `#clock`, one toggle in `#agenda`, one in
//!   `#weather`) and `:65-70` (the sheet itself);
//! * CSS — `css/dashboard/responsive.css:198-236` (toggles, tabs) and `:240-257` (sheet);
//! * behaviour — `js/dashboard-fit.js:115-126` (`dashboardFitControls`: who is visible),
//!   `:216-224` (`dashboardFitSheetSource`/`SheetTitle`), `:231-251` (`openDashboardFitSheet`,
//!   whose `body.replaceChildren(source)` is a MOVE, never a clone) and `:252-279` (close puts the
//!   same node back between the same siblings).
//!
//! Geometry is the WebKit flex/grid result, read off the committed capture
//! `fixtures/visual/scenes/docksheet{fc,wx,ag}_1000x540.json` (dense): `padding:clamp(10,3vw,28)`,
//! `panel width min(760px,100%)`, `height min(92vh,860px)`, centred with the padding edge as the
//! floor (the capture's top is 28, not the 21.6 bare centring gives — the panel is taller than the
//! padded area at 540), 1 px panel border, `head = 12+46+12+1 = 71`, `body = panel - 2 - head`.
//!
//! Colours come from the THEME palette (F25): the sheet is new markup with no style-table entry,
//! so it paints from its own CSS the way `launcher.rs`/`appshell.rs` do, reading
//! `StyleTable::vars` (`--panel/--bg/--fg/--dim/--line/--line-soft/--card`).
use crate::render::Replay;
use crate::visual::styles::{FontStyle, Outline, PaintStyle, StyleTable};

use super::{keys, Builder, Rect};

/// `var(--sans)` under the shipped font preset (the capture's own `f` field).
pub const SANS: &str = "Libre Franklin";

// `#fitdocksheet{padding:clamp(10px,3vw,28px)}` (`responsive.css:243`).
pub const PAD_MIN: f64 = 10.0;
pub const PAD_VW: f64 = 3.0;
pub const PAD_MAX: f64 = 28.0;
// `#fitdockpanel{width:min(760px,100%);height:min(92vh,860px)}` (`:246`).
pub const PANEL_W: f64 = 760.0;
pub const PANEL_H_VH: f64 = 92.0;
pub const PANEL_H_MAX: f64 = 860.0;
pub const PANEL_RADIUS: f64 = 20.0;
// `#fitdockhead{min-height:62px;padding:12px 16px;gap:14px;border-bottom:1px solid var(--line)}`.
pub const HEAD_MIN: f64 = 62.0;
pub const HEAD_PAD_V: f64 = 12.0;
pub const HEAD_PAD_X: f64 = 16.0;
pub const HEAD_GAP: f64 = 14.0;
/// `#fitdockclose{width:46px;height:46px;border-radius:12px}` (`:251`).
pub const CLOSE: f64 = 46.0;
pub const CLOSE_RADIUS: f64 = 12.0;
pub const CLOSE_FS: f64 = 30.0;
/// `#fitdocktitle{font-size:clamp(20px,2vw,27px);font-weight:850}` (`:250`).
pub const TITLE_MIN: f64 = 20.0;
pub const TITLE_VW: f64 = 2.0;
pub const TITLE_MAX: f64 = 27.0;
pub const TITLE_WEIGHT: u32 = 850;
/// `.fitdock-inline-toggle{min-height:46px;padding:0 14px;gap:10px;font:800 15px/1}` (`:198-202`).
pub const TOGGLE_H: f64 = 46.0;
pub const TOGGLE_PAD_X: f64 = 14.0;
pub const TOGGLE_FS: f64 = 15.0;
pub const TOGGLE_WEIGHT: u32 = 800;
pub const TOGGLE_DETAIL_WEIGHT: u32 = 700;
/// `#fitdocktabs{padding:5px;gap:7px;border-radius:999px}` + `button{min-height:38px;padding:0 12px;
/// font:800 13px/1}` (`:228-235`).
pub const TAB_H: f64 = 38.0;
pub const TAB_PAD_X: f64 = 12.0;
pub const TAB_GAP: f64 = 7.0;
pub const TAB_PILL_PAD: f64 = 5.0;
pub const TAB_FS: f64 = 13.0;
pub const TAB_WEIGHT: u32 = 800;
/// Labels (`index.html:34-43`).
pub const TOGGLE_LABEL: &str = "Weather";
pub const TOGGLE_FC_DETAIL: &str = "Forecast ▾";
pub const TOGGLE_WX_DETAIL: &str = "Open forecast";
pub const TAB_AGENDA: &str = "Agenda";
pub const TAB_WEATHER: &str = "Weather";
/// `#fitdockclose`'s glyph (`index.html:67`).
pub const CLOSE_GLYPH: &str = "×";

/// F23-3: the node an open sheet MOVES out of the dashboard — the owner-key prefix of the moved
/// subtree and the scroll REGION (`regions::Cand`'s name) whose content layer must not be blitted
/// while the sheet holds it. 1.5.26 moves the DOM node (`body.replaceChildren(source)`), so the
/// sidebar really has no node there: the native picture must agree, or the vacated area keeps the
/// old raster (and, when a data arrival flips a dock class while the sheet is open, the rows the
/// sheet now owns are painted TWICE — once behind the backdrop).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moved {
    /// The moved node's owner-key substring (`div#wx14[`, `section#weather[`, `div#agendalist[`).
    pub owner: &'static str,
    /// The scroll region the node lived in (`regions::Cand::name`).
    pub region: &'static str,
}

/// The sheet's THREE sources, in `dashboardFitSheetSource`'s order (`dashboard-fit.js:216-221`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `"forecast"` -> `#wx14` (the 14-day list), title "Weather forecast".
    Forecast,
    /// `"weather"` -> `#weather` (`#wxnow` + the 14-day list), title "Weather".
    Weather,
    /// `"agenda"` -> `#agendalist`, title "Agenda".
    Agenda,
}

impl Kind {
    /// The source element's id — the node the sheet MOVES.
    pub fn source(self) -> &'static str {
        match self {
            Kind::Forecast => "wx14",
            Kind::Weather => "weather",
            Kind::Agenda => "agendalist",
        }
    }
    /// `dashboardFitSheetTitle` (`:222-224`).
    pub fn title(self) -> &'static str {
        match self {
            Kind::Forecast => "Weather forecast",
            Kind::Weather => "Weather",
            Kind::Agenda => "Agenda",
        }
    }
    pub fn tag(self) -> &'static str {
        match self {
            Kind::Weather => "section",
            _ => "div",
        }
    }
    /// The node this sheet moves out of the dashboard (see [`Moved`]).
    pub fn moved(self) -> Moved {
        match self {
            Kind::Forecast => Moved { owner: "div#wx14[", region: "wx14" },
            Kind::Weather => Moved { owner: "section#weather[", region: "wx14" },
            Kind::Agenda => Moved { owner: "div#agendalist[", region: "agenda" },
        }
    }
    /// The `kind` string `openDashboardFitSheet` is called with (`dashboard-fit.js:283-292`).
    pub fn arg(self) -> &'static str {
        match self {
            Kind::Forecast => "forecast",
            Kind::Weather => "weather",
            Kind::Agenda => "agenda",
        }
    }
}

/// `#fitdocksheet{padding:clamp(10px,3vw,28px)}`.
pub fn pad(vw: f64) -> f64 {
    (vw * PAD_VW / 100.0).clamp(PAD_MIN, PAD_MAX)
}

/// `#fitdocktitle{font-size:clamp(20px,2vw,27px)}`.
pub fn title_fs(vw: f64) -> f64 {
    (vw * TITLE_VW / 100.0).clamp(TITLE_MIN, TITLE_MAX)
}

/// The sheet's six boxes in screen px (`[x, y, w, h]`), in paint order.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Geom {
    pub root: Rect,
    pub panel: Rect,
    pub head: Rect,
    pub title: Rect,
    pub close: Rect,
    pub body: Rect,
}

/// The box model of `#fitdocksheet` at `vw x vh`; `title_line` is the h2's own line box (the CSS
/// clamp is a font size — the line box belongs to the face).
pub fn geom(vw: f64, vh: f64, title_line: f64) -> Geom {
    let p = pad(vw);
    let w = PANEL_W.min(vw - 2.0 * p);
    let h = (vh * PANEL_H_VH / 100.0).min(PANEL_H_MAX);
    // `place-items:center` inside a padded grid: a panel taller than the padded area keeps the
    // padding edge (the capture's top is 28 at 540; bare centring would give 21.6).
    let x = ((vw - w) / 2.0).max(0.0);
    let y = ((vh - h) / 2.0).max(p);
    let panel = [x, y, w, h];
    let (ix, iy, iw) = (x + 1.0, y + 1.0, w - 2.0);
    // The head's tallest child is the 46 px close button; `min-height:62` never wins.
    let head_h = HEAD_PAD_V * 2.0 + CLOSE + 1.0;
    let head = [ix, iy, iw, head_h];
    let close = [ix + iw - HEAD_PAD_X - CLOSE, iy + HEAD_PAD_V, CLOSE, CLOSE];
    let title_x = ix + HEAD_PAD_X;
    let title = [
        title_x,
        iy + HEAD_PAD_V + (CLOSE - title_line) / 2.0,
        (close[0] - HEAD_GAP - title_x).max(1.0),
        title_line.max(1.0),
    ];
    let body = [ix, iy + head_h, iw, (h - 2.0 - head_h).max(1.0)];
    Geom { root: [0.0, 0.0, vw, vh], panel, head, title, close, body }
}

/// The theme palette this surface paints with (`var(--…)`, F25). `--card` is not one of the 15
/// variables a 1.5.26 theme carries (`fixtures/themes/basic_palette.json`), so it falls back to the
/// value the capture serialises — 1.5.26's own `rgba(255,255,255,.04)` chrome tint.
pub struct Tokens {
    pub panel: String,
    pub bg: String,
    pub fg: String,
    pub dim: String,
    pub line: String,
    pub line_soft: String,
    pub card: String,
}

impl Tokens {
    pub fn of(t: &StyleTable) -> Tokens {
        let g = |k: &str, d: &str| t.vars.get(k).cloned().unwrap_or_else(|| d.to_string());
        Tokens {
            panel: g("--panel", "rgba(255, 255, 255, 0.024)"),
            bg: g("--bg", "rgb(10, 10, 13)"),
            fg: g("--fg", "rgb(232, 232, 234)"),
            dim: g("--dim", "rgb(138, 138, 147)"),
            line: g("--line", "rgb(67, 69, 79)"),
            line_soft: g("--line-soft", "rgb(48, 50, 57)"),
            card: g("--card", "rgba(255, 255, 255, 0.043)"),
        }
    }
}

fn font(size: f64, weight: u32, line_h: &str, align: &str) -> FontStyle {
    FontStyle {
        family: SANS.into(),
        size,
        weight: weight.to_string(),
        style: "normal".into(),
        letter_spacing: 0.0,
        line_height: line_h.to_string().into(),
        text_transform: "none".into(),
        text_align: align.to_string().into(),
        white_space: "nowrap".into(),
        text_overflow: "clip".into(),
    }
}

/// One flat box: background, uniform border, radius, shadow.
pub fn box_style(bg: &str, bw: f64, border: &str, rad: f64, shadow: &str, color: &str) -> PaintStyle {
    PaintStyle {
        sig: String::new(),
        tag: String::new(),
        classes: Vec::new(),
        background_color: bg.into(),
        background_image: String::new(),
        color: color.into(),
        opacity: 1.0,
        border_width: [bw; 4],
        border_style: [(); 4].map(|_| if bw > 0.0 { "solid".into() } else { "none".into() }),
        border_color: [(); 4].map(|_| border.into()),
        border_radius: [rad; 4],
        box_shadow: shadow.into(),
        outline: Outline { width: 0.0, style: "none".into(), color: String::new(), offset: 0.0 },
        font: font(0.0, 400, "normal", "start"),
        padding: [0.0; 4],
        visibility: "visible".into(),
        display: "block".into(),
    }
}

/// A box with per-side border widths (`#fitdockhead`'s bottom, a toggle's top).
pub fn edge_style(bg: &str, edge: [f64; 4], border: &str) -> PaintStyle {
    let mut s = box_style(bg, 0.0, border, 0.0, "", border);
    s.border_width = edge;
    s.border_style = edge.map(|w| if w > 0.0 { "solid".into() } else { "none".into() });
    s.border_color = [(); 4].map(|_| border.to_string());
    s
}

/// A text run's style: no box, just the font triple and colour.
pub fn text_style(color: &str, size: f64, weight: u32, line_h: &str, align: &str) -> PaintStyle {
    let mut s = box_style("rgba(0, 0, 0, 0)", 0.0, "", 0.0, "", color);
    s.font = font(size, weight, line_h, align);
    s
}

// ---- owner keys -------------------------------------------------------------------------------
// The sheet's root indices are the live document's (`index.html:65`: body's fifth element child),
// so a built scene and the WebKit capture key the same element the same way.

pub fn root_key() -> &'static str {
    "html[0]>body[0]>div.show#fitdocksheet[5]"
}

pub fn panel_key() -> String {
    format!("{}>{}", root_key(), keys::seg("section", &[], Some("fitdockpanel"), 0))
}
pub fn head_key() -> String {
    format!("{}>{}", panel_key(), keys::seg("header", &[], Some("fitdockhead"), 0))
}
pub fn title_key() -> String {
    format!("{}>{}", head_key(), keys::seg("h2", &[], Some("fitdocktitle"), 0))
}
pub fn close_key() -> String {
    format!("{}>{}", head_key(), keys::seg("button", &[], Some("fitdockclose"), 0))
}
pub fn body_key() -> String {
    format!("{}>{}", panel_key(), keys::seg("div", &[], Some("fitdockbody"), 0))
}
/// The MOVED source's key under the body — its only element child, so index 0.
pub fn source_key(k: Kind) -> String {
    format!("{}>{}", body_key(), keys::seg(k.tag(), &[], Some(k.source()), 0))
}

/// Paint `#fitdocksheet` through its body box. The moved source is the caller's next step
/// ([`super::fitdocksheet_body::paint`]); the panel's `overflow:hidden` + 20 px radius is the clip
/// every child of it paints in.
pub fn chrome(b: &mut Builder, k: Kind, g: &Geom, tk: &Tokens, rp: &mut Replay) {
    // `#fitdocksheet{position:fixed;inset:0;z-index:1180;background:rgba(0,0,0,.72);color:var(--fg)}`.
    b.push_box(g.root, &box_style("rgba(0, 0, 0, 0.72)", 0.0, "", 0.0, "", &tk.fg), root_key());
    // `#fitdockpanel{border:1px solid var(--line);border-radius:20px;overflow:hidden;
    // background:linear-gradient(var(--panel),var(--bg));box-shadow:0 24px 80px rgba(0,0,0,.55)}`.
    let mut panel = box_style("rgba(0, 0, 0, 0)", 1.0, &tk.line, PANEL_RADIUS, "rgba(0, 0, 0, 0.55) 0px 24px 80px 0px", &tk.fg);
    panel.background_image = format!("linear-gradient({}, {})", tk.panel, tk.bg);
    b.push_box(g.panel, &panel, &panel_key());
    b.push_clip([g.panel[0] + 1.0, g.panel[1] + 1.0, g.panel[2] - 2.0, g.panel[3] - 2.0]);
    b.push_box(g.head, &edge_style("rgba(0, 0, 0, 0)", [0.0, 0.0, 1.0, 0.0], &tk.line), &head_key());
    // `#fitdocktitle{font-size:clamp(20px,2vw,27px);font-weight:850}` — the run centred in the
    // head's 46 px line (`align-items:center`).
    let fs = title_fs(g.root[2]);
    let ts = text_style(&tk.fg, g.title[3], TITLE_WEIGHT, "normal", "start");
    let m = rp.measure_cached(k.title(), SANS, TITLE_WEIGHT, fs as f32, 0.0);
    let gh = (m.ascent + m.descent) as f64;
    b.push_text([g.title[0], g.title[1] + (g.title[3] - gh) / 2.0, g.title[2], gh.max(1.0)], k.title(), &ts, rp, &format!("{}~t0", title_key()));
    // `#fitdockclose{width:46;height:46;border:1px solid var(--line);border-radius:12px;
    // background:var(--card);color:var(--fg);font:900 30px/1 var(--sans)}` (a button: its label is
    // centred in the content box).
    b.push_box(g.close, &box_style(&tk.card, 1.0, &tk.line, CLOSE_RADIUS, "", &tk.fg), &close_key());
    let cs = text_style(&tk.fg, CLOSE_FS, 900, "1", "center");
    let cm = rp.measure_cached(CLOSE_GLYPH, SANS, 900, CLOSE_FS as f32, 0.0);
    let (cw, ch) = (cm.width as f64, (cm.ascent + cm.descent) as f64);
    b.push_text([g.close[0] + (CLOSE - cw) / 2.0, g.close[1] + (CLOSE - ch) / 2.0, cw.max(1.0), ch.max(1.0)],
        CLOSE_GLYPH, &cs, rp, &format!("{}~t0", close_key()));
    b.pop_clip();
    // `#fitdockbody{min-height:0;overflow:hidden;background:var(--bg)}`.
    b.push_box(g.body, &box_style(&tk.bg, 0.0, "", 0.0, "", &tk.fg), &body_key());
}
