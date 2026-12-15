//! F3f-launcher — the APP LAUNCHER overlay as a native paint surface: the scrim, the panel, the
//! head (title, subtitle, close button) and the 3×3 app grid, painted from the LIVE payload.
//!
//! Sources ported (one line each so a divergence is traceable):
//! * `app/ui/css/dashboard/app-launcher.css:2-6` — `#applauncher` is a fixed `inset:0` scrim
//!   (`background:rgba(0,0,0,.58)`) with `place-items:center`; `.app-launcher-panel` is
//!   `min(820px,100%) × min(760px,calc(100vh - 16px))`, `1px solid var(--line)`,
//!   `border-radius:22px`, `background:var(--bg)`, and its `@media(max-height:660px)` row
//!   (height `calc(100vh - 14px)`, padding 10, radius 18) — the geometry itself is
//!   [`crate::layout::launcher::layout_launcher`] (C1, already gated at six captures), so this
//!   module never recomputes a box: it paints the C1 rects.
//! * `app-launcher.css:4,7` — the head is a grid `minmax(0,1fr) auto`, gap 10, `align-items:start`;
//!   `.app-launcher-head h2` is `800 clamp(22px,2.4vw,32px)/1.08 var(--sans)`; the subtitle is
//!   `margin:4px 0 0`, `clamp(12px,1.5vw,15px)/1.25 var(--sans)`, `var(--dim)`, and
//!   `display:none` under `max-height:660px`. `.app-launcher-close` is a 48px (46px compact)
//!   `1px solid var(--line)` / `radius:14px` / `background:var(--panel)` box, `800 24px/1`.
//! * `app-launcher.css:8` — `.app-launcher-grid` is `repeat(3,minmax(0,1fr))` both ways (C1);
//!   `.app-launcher-tile` is a grid `minmax(0,1fr) auto auto`, `align-items:center`,
//!   `justify-items:center`, `gap:clamp(2px,.6vw,7px)`, `padding:clamp(7px,1.35vw,14px)`,
//!   `1px solid var(--line)`, `radius:18px` (14px compact), `background:var(--panel)`,
//!   `overflow:hidden`. Its icon is `clamp(36px,5.8vw,64px)` square in `var(--accent)`; the title
//!   is `850 clamp(13px,1.7vw,18px)/1.08`; the detail is a 2-line `-webkit-box`
//!   (`clamp(10px,1.25vw,13px)/1.18`, `var(--dim)`) that the compact media clamps to ONE line —
//!   the capture shows the second line still inked below the reserved row, clipped by the tile.
//!
//! Two facts the capture pins that CSS alone does not say:
//! 1. **Line boxes snap to whole CSS px, floored** (19.44 → 19 for the tile title, 15.34 → 15 for
//!    the detail). With the floored heights, the C1 grid remainder reproduces every captured icon
//!    top to 1/128 px at both viewports (1920: 291.531 / 284.031; 1024: 102.328), and the glyph
//!    rows land on WebKit's baseline through the shared half-leading rule
//!    ([`super::paint::paint_run_style`]) — including the title's negative half-leading, because
//!    the face box (≈21px) is taller than its 19px line box.
//! 2. **The tile labels are NOT `var(--sans)`**: `.app-launcher-tile` is a `<button>` and 1.5.26
//!    never resets its `font-family`, so the title/detail inherit the UA button face. The capture
//!    records `f: "Sans"` for both runs while the head's h2 records `"Libre Franklin"`; the
//!    registry text table therefore carries the captured family strings verbatim.
//!
//! The registry is code-owned in 1.5.26 (`app-launcher.js:108-199` `DASHBOARD_APPS`, ordered by
//! `availableDashboardApps()` `:204`): that frozen list is the fallback, and a `apps` array in the
//! payload (the same `{id,title,description,available}` shape served to the dashboard) OVERRIDES
//! it, entry for entry — that is what "from the live payload" means here: the paint follows the
//! registry the server hands the kiosk, not a hardcoded screen.
//!
//! The dashboard behind the overlay is [`super::build_dashboard`]'s; this module produces only the
//! overlay's own items, in paint order, for the frame to append when the launcher action is open.
use std::sync::Arc;

use serde_json::Value;

use crate::layout::launcher::{app_grid_order, layout_launcher, LauncherGeom, RectL};
use crate::render::scene::Item;
use crate::render::Replay;
use crate::visual::styles::{FontStyle, Outline, PaintStyle};

use super::app_theme::Colors;
use super::keys::seg;
use super::paint::{paint_run_style, wrap_lines};
use super::Builder;

/// `#applauncher`'s own scrim (`app-launcher.css:2` `background:rgba(0,0,0,.58)`) — a 1.5.26 literal
/// with no theme variable, so it stays for every theme.
const SCRIM: &str = "rgba(0, 0, 0, 0.58)";
/// The head copy (`index.html`'s static `#applauncher` shell) — no payload field drives it.
const TITLE: &str = "Apps";
const SUBTITLE: &str = "Open a dashboard tool.";

/// The frozen 1.5.26 registry text (`app-launcher.js:108-199`): id, title, description. Order is
/// `availableDashboardApps()`'s sort by `order`, i.e. [`app_grid_order`]'s.
const APP_TEXT: [(&str, &str, &str); 9] = [
    ("chalkboard", "Chalkboard", "Draw notes and quick sketches."),
    ("radar", "Weather Radar", "View local radar and recent motion."),
    ("todo", "To Do", "Your device-local task list."),
    ("grocery", "Grocery", "Your device-local shopping list."),
    ("family-board", "Family Message Board", "Short household notes and reminders."),
    ("chore-wheel", "Chore Wheel", "Fair, calendar-backed chore rotations."),
    ("maintenance", "Maintenance", "Recurring home and vehicle upkeep."),
    ("routines", "Routines", "Person-centered scheduled checklists."),
    ("dashboard-control", "Dashboard Control", "Display, calendar, system, and household settings."),
];

/// One launcher tile's content: the registry entry the grid paints.
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub id: String,
    pub title: String,
    pub description: String,
}

/// The overlay's display list plus its coverage report.
pub struct LauncherBuild {
    /// The overlay's items in paint order (scrim → panel → head → grid row-major).
    pub items: Vec<Arc<Item>>,
    pub boxes: usize,
    pub runs: usize,
    pub icons: usize,
    /// Tile count actually painted (the registry after `available:false` filtering).
    pub apps: usize,
}

impl LauncherBuild {
    /// Every built box as `(owner key, [x, y, w, h])` — the structural gate's input.
    pub fn box_rects(&self) -> Vec<(String, [f64; 4])> {
        self.items
            .iter()
            .filter_map(|i| match &i.kind {
                crate::render::scene::Kind::Box(b) => Some((i.owner.clone().unwrap_or_default(), b.r.map(f64::from))),
                _ => None,
            })
            .collect()
    }

    /// Every built text run as `(owner key, first glyph x, first glyph y, glyph count)` — the
    /// placement check beside the box gate (a run on the wrong line box shows up here first).
    pub fn text_runs(&self) -> Vec<(String, f32, f32, usize)> {
        self.items
            .iter()
            .filter_map(|i| match &i.kind {
                crate::render::scene::Kind::Text(t) => t.glyphs.first().map(|g| (i.owner.clone().unwrap_or_default(), g.1, g.2, t.glyphs.len())),
                _ => None,
            })
            .collect()
    }

    /// Every built icon as `(owner key, [x, y, w, h])`.
    pub fn icon_rects(&self) -> Vec<(String, [f64; 4])> {
        self.items
            .iter()
            .filter_map(|i| match &i.kind {
                crate::render::scene::Kind::Svg(s) => Some((i.owner.clone().unwrap_or_default(), s.r.map(f64::from))),
                _ => None,
            })
            .collect()
    }

    /// This overlay composited over `base` (the dashboard display list): any launcher-layer item the
    /// base already carries (`#applauncher` owners, e.g. a WebKit capture) is REPLACED by this build,
    /// everything else keeps its own paint order and is followed by the overlay's items.
    pub fn compose_over(&self, base: &crate::render::scene::Scene) -> crate::render::scene::Scene {
        let mut out = base.clone();
        out.items.retain(|i| !i.owner.as_deref().is_some_and(|o| o.contains("#applauncher")));
        out.items.extend(self.items.iter().cloned());
        out
    }
}

/// The registry for this payload: `payload["apps"]` (live) when present, else the frozen 1.5.26
/// constants. Entries with `available:false` are dropped, mirroring `availableDashboardApps()`'s
/// `available()` filter (`app-launcher.js:204`); the grid is row-major in returned order.
pub fn apps_from_payload(payload: &Value) -> Vec<App> {
    if let Some(list) = payload.get("apps").and_then(Value::as_array).filter(|l| !l.is_empty()) {
        let mut out = Vec::new();
        for e in list {
            if e.get("available").and_then(Value::as_bool) == Some(false) {
                continue;
            }
            let Some(id) = e.get("id").and_then(Value::as_str) else { continue };
            let frozen = APP_TEXT.iter().find(|(i, _, _)| *i == id);
            let title = e.get("title").and_then(Value::as_str).or(frozen.map(|f| f.1)).unwrap_or(id);
            let desc = e.get("description").and_then(Value::as_str).or(frozen.map(|f| f.2)).unwrap_or("");
            out.push(App { id: id.to_string(), title: title.to_string(), description: desc.to_string() });
        }
        if !out.is_empty() {
            return out;
        }
    }
    app_grid_order()
        .iter()
        .filter_map(|(id, _)| APP_TEXT.iter().find(|(i, _, _)| i == id))
        .map(|(id, t, d)| App { id: id.to_string(), title: t.to_string(), description: d.to_string() })
        .collect()
}

/// `clamp(lo, <vw>vw, hi)` in CSS px — the same clamp `app-launcher.css` writes, mirrored here
/// because the C1 layout only exports the boxes (its private `vw64`/`clamp64` version works in
/// LayoutUnits; font sizes and paddings are not part of its public geometry).
fn clamp(lo: f64, vw_pct: f64, hi: f64, vw: f64) -> f64 { (vw * vw_pct / 100.0).clamp(lo, hi) }

/// One LayoutUnit: CSS sizes that feed a box are truncated to 1/64 px exactly like WebKit's
/// `LayoutUnit` (observed: the 59.392px icon box is captured as 59.390625).
fn lu(v: f64) -> f64 { (v * 64.0).floor() / 64.0 }

/// WebKit line placement snaps a line box's height to whole CSS px, floored (see the module docs:
/// 34/18 in the head at 1920, 19/15 in a tile at both viewports).
fn line_box(lh: f64) -> f64 { lh.floor() }

/// CSS px rect of a C1 [`RectL`] (1/64 px LayoutUnits).
fn rect(r: RectL) -> [f64; 4] { [r.x as f64 / 64.0, r.y as f64 / 64.0, r.w as f64 / 64.0, r.h as f64 / 64.0] }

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

/// A computed paint style for one launcher element: the S2 fixture tables were captured with the
/// overlay CLOSED, so `#applauncher`'s owners have no table entry — the values below are the
/// `app-launcher.css` declarations the capture resolved at this viewport instead.
fn style(bg: &str, bw: f64, border: &str, rad: f64, color: &str, f: FontStyle) -> PaintStyle {
    PaintStyle {
        sig: String::new(),
        tag: String::new(),
        classes: Vec::new(),
        background_color: bg.to_string(),
        background_image: String::new(),
        color: color.to_string(),
        opacity: 1.0,
        border_width: [bw; 4],
        border_style: [(); 4].map(|_| if bw > 0.0 { "solid".into() } else { "none".into() }),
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

/// A centred run on its CSS line box: `w` is the containing block's width, `line_h` the line's
/// height, `top` the line box top. Centring measures the shaped run ([`Replay::measure`]), so the
/// same advances that paint also decide the placement.
fn centred(b: &mut Builder, s: &PaintStyle, key: &str, x: f64, w: f64, top: f64, line_h: f64, text: &str, rp: &mut Replay) {
    if text.is_empty() {
        return;
    }
    let wt = s.font.weight.parse::<u32>().unwrap_or(400);
    let m = rp.measure_cached(text, &s.font.family, wt, s.font.size as f32, s.font.letter_spacing as f32);
    let rx = x + (w - m.width as f64) / 2.0;
    paint_run_style(b, s, key, [rx, top, m.width as f64, line_h], line_h, text, rp);
}

/// Paint the overlay for an already-resolved C1 geometry. Split out so the gate's mutation proof
/// can drive a deliberately wrong grid origin/pitch through the SAME paint pass
/// (`tests/launcher_surface.rs`); production always enters via [`build_launcher_overlay`].
pub fn build_launcher_geom(g: &LauncherGeom, viewport: (f64, f64), apps: &[App], profile: &str, rp: &mut Replay) -> LauncherBuild {
    build_launcher_geom_themed(g, viewport, apps, profile, "basic", rp)
}

/// [`build_launcher_geom`] under `theme`: every colour below comes from the ACTIVE theme's palette
/// (`app-launcher.css` references `--bg --panel --fg --dim --line --accent`, nothing else). `basic`
/// reproduces the pre-F25 paint byte for byte.
pub fn build_launcher_geom_themed(g: &LauncherGeom, viewport: (f64, f64), apps: &[App], profile: &str, theme: &str, rp: &mut Replay) -> LauncherBuild {
    let c = Colors::of(theme);
    let (vw, vh) = viewport;
    let mut b = Builder::new(vw, vh);
    let short_h = vh <= 660.0; // @media(max-height:660px)
    let short_w = vw <= 600.0; // @media(max-width:600px)
    let compact = short_h || short_w;
    let tile_pad = if compact { 7.0 } else { clamp(7.0, 1.35, 14.0, vw) };
    let tile_gap = if compact { 7.0 } else { clamp(2.0, 0.6, 7.0, vw) };
    let h2_fs = clamp(22.0, 2.4, 32.0, vw);
    let p_fs = clamp(12.0, 1.5, 15.0, vw);
    let title_fs = clamp(13.0, 1.7, 18.0, vw);
    let detail_fs = clamp(10.0, 1.25, 13.0, vw);
    let icon_sz = lu(clamp(36.0, 5.8, 64.0, vw));
    let h2_lh = line_box(h2_fs * 1.08);
    let p_lh = line_box(p_fs * 1.25);
    let title_lh = line_box(title_fs * 1.08);
    let detail_lh = line_box(detail_fs * 1.18);
    // `-webkit-line-clamp`: 2 lines normally, ONE under the compact media — the reserved grid row
    // is the clamp, while every wrapped line is still painted (the capture inks the overflow).
    let clamp_lines = if short_h { 1usize } else { 2 };

    let root = crate::tier::root_class(profile);
    let scrim_key = format!("{root}>body[0]>{}", seg("div", &["app-launcher", "show"], Some("applauncher"), 11));
    let panel_key = format!("{scrim_key}>{}", seg("section", &["app-launcher-panel"], None, 0));
    let head_key = format!("{panel_key}>{}", seg("header", &["app-launcher-head"], None, 0));
    let copy_key = format!("{head_key}>{}", seg("div", &[], None, 0));

    let scrim_st = style(SCRIM, 0.0, &c.line, 0.0, &c.fg, font("Libre Franklin", 16.0, "400"));
    let panel_st = style(&c.bg, 1.0, &c.line, if compact { 18.0 } else { 22.0 }, &c.fg, font("Libre Franklin", 16.0, "400"));
    let close_st = style(&c.panel, 1.0, &c.line, 14.0, &c.fg, font("Libre Franklin", 24.0, "800"));
    let tile_rad = if compact { 14.0 } else { 18.0 };
    let tile_st = style(&c.panel, 1.0, &c.line, tile_rad, &c.fg, font("Sans", title_fs, "850"));
    let h2_st = style("transparent", 0.0, &c.line, 0.0, &c.fg, font("Libre Franklin", h2_fs, "800"));
    let p_st = style("transparent", 0.0, &c.line, 0.0, &c.dim, font("Libre Franklin", p_fs, "400"));
    let title_st = style("transparent", 0.0, &c.line, 0.0, &c.fg, font("Sans", title_fs, "850"));
    let detail_st = style("transparent", 0.0, &c.line, 0.0, &c.dim, font("Sans", detail_fs, "400"));

    // Scrim + panel. The panel clips its own overflow (`app-launcher.css:4 overflow:hidden`).
    b.push_box(rect(g.scrim), &scrim_st, &scrim_key);
    b.push_box(rect(g.panel), &panel_st, &panel_key);
    b.push_clip(rect(g.panel));

    // Head: h2 at the head's top, the subtitle one h2 line box + its 4px margin below; both start
    // at the head's left edge and take the copy column's width (grid `minmax(0,1fr) auto`, gap 10).
    let head = rect(g.head);
    let h2_key = format!("{copy_key}>{}~t0", seg("h2", &[], Some("applauncher-title"), 0));
    paint_run_style(&mut b, &h2_st, &h2_key, [head[0], head[1], head[2], h2_lh], h2_lh, TITLE, rp);
    if !short_h {
        let p_key = format!("{copy_key}>{}~t0", seg("p", &[], Some("applauncher-subtitle"), 0));
        paint_run_style(&mut b, &p_st, &p_key, [head[0], head[1] + h2_lh + 4.0, head[2], p_lh], p_lh, SUBTITLE, rp);
    }

    // Close button (48/46px, `1px solid var(--line)`, radius 14) and its centred `×` glyph on the
    // button's own line box (`font:800 24px/1`, the button box is the line box).
    let close = rect(g.close);
    let close_key = format!("{head_key}>{}", seg("button", &["app-launcher-close"], Some("applauncherclose"), 0));
    b.push_box(close, &close_st, &close_key);
    b.push_clip(close);
    centred(&mut b, &close_st, &format!("{close_key}~t0"), close[0], close[2], close[1], close[3], "×", rp);
    b.pop_clip();

    // Grid, row-major. Every tile is `minmax(0,1fr) auto auto` with gap `tile_gap`: the 1fr row
    // holds the centred icon, the two auto rows the title and the (clamped) detail block.
    let grid_key = format!("{panel_key}>{}", seg("div", &["app-launcher-grid"], Some("applaunchergrid"), 0));
    let mut icons = 0usize;
    let mut painted = 0usize;
    for (i, app) in apps.iter().enumerate() {
        let Some(t) = g.tiles.get(i).copied() else { break };
        let tr = rect(t);
        let tile_key = format!("{grid_key}>{}", seg("button", &["app-launcher-tile"], None, i));
        b.push_box(tr, &tile_st, &tile_key);
        b.push_clip(tr);
        // Content box: border box minus the 1px border and the tile padding.
        let (cx, cy) = (tr[0] + 1.0 + tile_pad, tr[1] + 1.0 + tile_pad);
        let (cw, ch) = (tr[2] - 2.0 - 2.0 * tile_pad, tr[3] - 2.0 - 2.0 * tile_pad);
        // Greedy wrap at the content box for both label runs (`overflow-wrap:anywhere` on the
        // title, `-webkit-box` on the detail): the tile's `auto` rows grow with the lines, so a
        // two-line title pushes the icon up exactly as the capture's tile 4 does
        // ("Family Message"/"Board" at y 572.156/591.156). The paint API is one run per LINE while
        // a capture run carries a whole span, so continuation lines take a `~wN` key.
        let mut w_of = |s: &str| rp.measure_cached(s, &title_st.font.family, 850, title_fs as f32, 0.0).width as f64;
        let title_lines = wrap_lines(&app.title, cw, &mut w_of);
        let mut w_d = |s: &str| rp.measure_cached(s, &detail_st.font.family, 400, detail_fs as f32, 0.0).width as f64;
        let detail_lines = wrap_lines(&app.description, cw, &mut w_d);
        let n_detail = detail_lines.len().min(clamp_lines);
        // Rows: 1fr + title lines + clamped detail lines, two gaps between the three tracks.
        let fixed = title_lines.len() as f64 * title_lh + n_detail as f64 * detail_lh + 2.0 * tile_gap;
        let flex = (ch - fixed).max(0.0);
        let icon_top = cy + (flex - icon_sz) / 2.0;
        let icon_x = cx + (cw - icon_sz) / 2.0;
        let icon_key = format!("{tile_key}>{}>{}", seg("span", &["app-launcher-icon"], None, 0), seg("svg", &[], None, 0));
        if let Some(svg) = super::launcher_icons::icon_svg(&app.id, &c.accent, &c.panel) {
            b.push_svg([icon_x, icon_top, icon_sz, icon_sz], &svg, &icon_key);
            icons += 1;
        }
        let mut top = cy + flex + tile_gap;
        let title_key = format!("{tile_key}>{}~t0", seg("span", &["app-launcher-tile-title"], None, 1));
        for (li, line) in title_lines.iter().enumerate() {
            let key = if li == 0 { title_key.clone() } else { format!("{tile_key}>~w{li}") };
            centred(&mut b, &title_st, &key, cx, cw, top, title_lh, line, rp);
            top += title_lh;
        }
        top += tile_gap;
        let detail_key = format!("{tile_key}>{}~t0", seg("span", &["app-launcher-tile-detail"], None, 2));
        for (li, line) in detail_lines.iter().enumerate() {
            let key = if li == 0 { detail_key.clone() } else { format!("{tile_key}>~w{li}") };
            centred(&mut b, &detail_st, &key, cx, cw, top, detail_lh, line, rp);
            top += detail_lh;
        }
        b.pop_clip();
        painted += 1;
    }
    b.pop_clip();

    let items = b.into_items();
    let boxes = items.iter().filter(|i| matches!(i.kind, crate::render::scene::Kind::Box(_))).count();
    let runs = items.iter().filter(|i| matches!(i.kind, crate::render::scene::Kind::Text(_))).count();
    LauncherBuild { items, boxes, runs, icons, apps: painted }
}

/// Build the launcher overlay for `viewport` from the live payload. `profile` selects the owner
/// key's document class (`html.profile-lite` on the lite tier), exactly as `build_dashboard` does.
pub fn build_launcher_overlay(payload: &Value, viewport: (f64, f64), profile: &str, rp: &mut Replay) -> LauncherBuild {
    build_launcher_overlay_themed(payload, viewport, profile, "basic", rp)
}

/// [`build_launcher_overlay`] painting the ACTIVE theme's palette (F25-4).
pub fn build_launcher_overlay_themed(payload: &Value, viewport: (f64, f64), profile: &str, theme: &str, rp: &mut Replay) -> LauncherBuild {
    let g = layout_launcher(viewport.0 as i64, viewport.1 as i64);
    let apps = apps_from_payload(payload);
    build_launcher_geom_themed(&g, viewport, &apps, profile, theme, rp)
}
