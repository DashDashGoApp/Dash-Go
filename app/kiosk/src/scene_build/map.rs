//! F21 — the interactive map PAINTED from 1.5.26's own CSS (`popups-alerts-maps.css:74-135`) and
//! markup (`app/index.html:156-164`), with the Google iframe replaced by the native OSM stage (D17):
//!
//! ```text
//! #mapfull{position:fixed;inset:0;display:flex;flex-direction:column;background:var(--bg)}
//! #mapbar{flex:0 0 auto;display:flex;align-items:center;gap:10px;padding:10px 12px;
//!         border-bottom:1px solid var(--line);background:var(--panel)}
//! #maptitle{font-size:18px;font-weight:700;white-space:nowrap;text-overflow:ellipsis;max-width:26vw;min-width:64px}
//! #mapsearch{flex:1;min-width:0;min-height:52px;border:1px solid var(--line);border-radius:10px;
//!            padding:0 14px;font:700 17px/1.2 var(--sans)}
//! #mapframewrap{flex:1 1 auto;min-height:0;position:relative;overflow:hidden}
//! #maphint{position:absolute;left:12px;bottom:12px;right:12px;pointer-events:none;
//!          font-family:var(--mono);font-size:12px}
//! #maptools{position:absolute;left:12px;top:12px;display:flex;flex-direction:column;gap:7px;
//!           max-width:min(360px,calc(100% - 24px))}
//! #maptools .maptoolbtn{flex:1 1 0;min-width:54px;min-height:44px;border:1px solid rgba(255,255,255,.25);
//!                       border-radius:10px;background:rgba(15,15,20,.84);font-family:var(--mono);
//!                       font-size:17px;font-weight:800}  .wide{flex:1.8 1 0;font-size:13px}
//! #mapkeyboard{flex:0 0 auto;border-top:1px solid var(--line);padding:12px 16px max(12px,env(...))}
//! #mapkeyboard .oskrow{display:flex;justify-content:center;gap:8px;margin:0 auto 8px;max-width:1040px}
//! #mapkeyboard .oskkey{flex:1 1 0;min-width:0;min-height:clamp(50px,6vh,64px);border-radius:9px;
//!                      font-size:clamp(18px,1.4vw,22px)}  .wide{flex:1.6 1 0}  .space{flex:5 1 0}
//! @media (max-height:700px){#mapbar{padding:8px 10px} #mapkeyboard{padding:8px 10px}
//!   #mapkeyboard .oskrow{gap:6px;margin-bottom:6px} #mapkeyboard .oskkey{min-height:44px;font-size:17px}
//!   #maptools .maptoolbtn{min-height:38px;font-size:15px} #maptools .maptoolhint{display:none}}
//! ```
//!
//! `.cbtn` (`control-overlay.css:48-53`, tokens `control/tokens.css:6-18`) sizes the two bar
//! buttons: `padding:12px 16px`, `min-height:48px`, 17 px sans, 1 px border, radius 9.
//!
//! KNOWN_OPEN (recorded in `docs/Dash-Go_2.0.0_Quirks.md`; none silent):
//! * the `#mapframe` IFRAME and everything Google drew inside it — the stage is the OSM tile layer;
//! * three chrome STRINGS name OpenStreetMap where 1.5.26 named Google Maps (`#mapsearch`'s
//!   placeholder, `.maposkhint`, and the `.locbtn` hint). The boxes are identical; only those runs'
//!   glyphs differ, and D17's imagery is OSM, so the old label would be a false credit;
//! * `© OpenStreetMap contributors` (a new attribution pill, bottom-right of the stage) is the
//!   credit OSM's tile policy requires; 1.5.26 had none because Google drew its own.
//! * `#maphint` keeps 1.5.26's one-line idle notice verbatim (it never named Google).
use std::sync::Arc;

use tiny_skia::Pixmap;

use crate::layout::map_state::MAP_ZOOM_PRESETS;
use crate::layout::map_tiles::Slot;
use crate::render::scene::Item;
use crate::render::Replay;
use crate::visual::styles::{FontStyle, Outline, PaintStyle};

pub use super::map_geom::{geom, geom_kb, wrap_lines, Geom};
use super::keys::seg;
use super::{paint::paint_run_style, Builder, Rect};

pub(super) const FG: &str = "rgb(232, 232, 234)";
pub(super) const DIM: &str = "rgb(138, 138, 147)";
pub(super) const LINE: &str = "rgb(67, 69, 79)";
pub(super) const BG: &str = "rgb(10, 10, 13)";
pub(super) const PANEL: &str = "rgba(255, 255, 255, 0.024)";
const CARD: &str = "rgba(255, 255, 255, 0.07)";
const TOOL_BG: &str = "rgba(15, 15, 20, 0.84)";
pub(super) const ACCENT: &str = "rgb(127, 214, 168)";

/// `#maphint` — 1.5.26's idle notice, verbatim (`index.html:163`; the sentence never named Google).
pub const HINT: &str = "Interactive map closes after 5 minutes without dashboard input.";
/// The credit OSM's tile usage policy requires, painted over the stage's bottom-right corner.
pub const ATTRIB: &str = "\u{00a9} OpenStreetMap contributors";
/// `buildMapTools`' `.maptoolhint` before the first lookup (`map-keyboard-controls.js:84`).
pub const TOOLS_HINT: &str = "Choose a zoom level. Center is available after the local lookup resolves the searched location.";
/// The `#mapsearch` placeholder (D17: OSM, not Google — see the module note).
pub const PLACEHOLDER: &str = "Search OpenStreetMap\u{2026}";
/// `buildMapKeyboard`'s hint (D17 wording of the same sentence).
pub const OSK_HINT: &str = "Double-tap SHIFT for caps lock. Use Search to reload the OpenStreetMap view.";

/// One press target the surface owns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapHit {
    Close,
    Search,
    /// The search field (re-arms the idle timer — 1.5.26's `#mapsearch` click listener).
    Field,
    /// The OSM stage: a press here starts a PAN (`#mapframe`'s drag).
    Stage,
    /// `MAP_ZOOM_PRESETS[i]` (`map-keyboard-controls.js:68-73`).
    Preset(usize),
    ZoomIn,
    ZoomOut,
    Center,
    /// A key of the on-screen keyboard: (row, index within the row).
    Key(usize, usize),
}

/// Everything the surface paints, resolved by the caller from its own state.
pub struct MapPaint<'a> {
    pub vp: (f64, f64),
    pub title: &'a str,
    pub query: &'a str,
    pub zoom: i64,
    /// The visible OSM grid `(slot, tile)` in paint order (top row first).
    pub tiles: Vec<(Slot, Arc<Pixmap>)>,
    /// The searched place's marker box, when the lookup resolved.
    pub marker: Option<[f64; 4]>,
    /// The keyboard's rendered labels: the letter/symbol rows, then the action row.
    pub rows: Vec<Vec<String>>,
    /// `updateMapTools`' `hasBase` — Center enabled and the hint's second sentence.
    pub has_base: bool,
    /// Is the SHIFT key in its `.on` state (`_mapOskShift || _mapOskCapsLock`)?
    pub shifted: bool,
    /// FX109: is `#mapkeyboard` up? Docked = not painted, and the stage takes its height.
    pub keyboard: bool,
    /// FX109: the stage's one-line notice (finding / not found) when there is no place to show.
    pub notice: Option<&'a str>,
    /// FX109b: pool stand-ins for tiles still loading — `(image box, slot clip, tile)`.
    pub stand_ins: Vec<([f64; 4], [f64; 4], Arc<Pixmap>)>,
}

pub struct MapBuild {
    pub items: Vec<Arc<Item>>,
    pub bar: [f64; 4],
    /// `#mapframewrap` — the tile viewport (the ONLY damage a pan may touch).
    pub stage: [f64; 4],
    pub keyboard: [f64; 4],
    pub close: [f64; 4],
    pub field: [f64; 4],
    pub hits: Vec<(MapHit, [f64; 4])>,
}

pub(super) fn font(family: &str, size: f64, weight: &str) -> FontStyle {
    FontStyle {
        family: family.to_string(), size, weight: weight.to_string(), style: "normal".into(), letter_spacing: 0.0,
        line_height: "normal".into(), text_transform: "none".into(), text_align: "start".into(),
        white_space: "normal".into(), text_overflow: "clip".into(),
    }
}

pub(super) fn style(bg: &str, bw: f64, border: &str, rad: f64, color: &str, f: FontStyle) -> PaintStyle {
    PaintStyle {
        sig: String::new(), tag: String::new(), classes: Vec::new(),
        background_color: bg.to_string(), background_image: String::new(), color: color.to_string(), opacity: 1.0,
        border_width: [bw; 4], border_style: [(); 4].map(|_| if bw > 0.0 { "solid".into() } else { "none".into() }),
        border_color: [(); 4].map(|_| border.to_string()), border_radius: [rad; 4], box_shadow: String::new(),
        outline: Outline { width: 0.0, style: "none".into(), color: String::new(), offset: 0.0 },
        font: f, padding: [0.0; 4], visibility: "visible".into(), display: "block".into(),
    }
}

/// Only ONE edge of the box carries the `1px solid var(--line)` border (the bars).
pub(super) fn edge_border(bg: &str, top: bool) -> PaintStyle {
    let mut s = style(bg, 0.0, LINE, 0.0, FG, font("Libre Franklin", 16.0, "400"));
    s.border_width = if top { [1.0, 0.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0, 0.0] };
    s.border_style = if top {
        ["solid".into(), "none".into(), "none".into(), "none".into()]
    } else {
        ["none".into(), "none".into(), "solid".into(), "none".into()]
    };
    s
}

pub(super) fn measure(rp: &mut Replay, st: &PaintStyle, text: &str) -> f64 {
    let w = st.font.weight.parse::<u32>().unwrap_or(400);
    rp.measure_cached(text, &st.font.family, w, st.font.size as f32, st.font.letter_spacing as f32).width as f64
}

/// A run centred in `r` horizontally (a flex/UA button label), on the `lh` line box.
pub(super) fn run_c(b: &mut Builder, rp: &mut Replay, st: &PaintStyle, key: &str, r: Rect, lh: f64, text: &str) {
    let tw = measure(rp, st, text);
    let x = r[0] + (r[2] - tw) / 2.0;
    let y = r[1] + (r[3] - lh) / 2.0;
    paint_run_style(b, st, key, [x, y, tw.max(1.0), lh], lh, text, rp);
}

/// A run left-aligned in `r`, vertically centred.
fn run_l(b: &mut Builder, rp: &mut Replay, st: &PaintStyle, key: &str, r: Rect, lh: f64, text: &str) {
    let y = r[1] + (r[3] - lh) / 2.0;
    paint_run_style(b, st, key, [r[0], y, r[2], lh], lh, text, rp);
}

/// A `.cbtn`'s border-box width. QUIRK (cascade, captured): `control-overlay.css:48-53` declares
/// `padding:var(--ctrl-space-3) var(--ctrl-space-4)` and `min-height:var(--ctrl-tap-min)`, and the
/// DASHBOARD bundle ships no `control/tokens.css`, so both declarations are invalid at computed-value
/// time and the button is its text + 2 px border, 22 px high (`map_1920x1080.json`: Search 57.78 x 22).
/// Its radius is 10, not 9 — the shipped dashboard `.cbtn` rule wins on that property.
fn cbtn_w(rp: &mut Replay, label: &str) -> f64 {
    let tw = rp.measure_cached(label, "Libre Franklin", 400, 17.0, 0.0).width as f64;
    tw + 2.0
}

/// The same build, also handing back a `Scene` so the CAPTURE gate uses the standard inspectors
/// (`scene_build::inspect::box_items` / `text_runs`) instead of reaching into `Item`.
pub fn build_scene(p: &MapPaint<'_>, rp: &mut Replay) -> (MapBuild, crate::render::Scene) {
    let mb = build(p, rp);
    let sc = crate::render::Scene { bg_raw: Some(BG.to_string()), bg: [10.0 / 255.0, 10.0 / 255.0, 13.0 / 255.0, 1.0], items: mb.items.clone(), fades: Vec::new() };
    (mb, sc)
}

/// Build the whole surface.
pub fn build(p: &MapPaint<'_>, rp: &mut Replay) -> MapBuild {
    let (vw, vh) = p.vp;
    let g = geom_kb(p.vp, p.keyboard);
    let mut b = Builder::new(vw, vh);
    let mut hits: Vec<(MapHit, [f64; 4])> = Vec::new();
    let root_key = format!("html[0]>body[0]>{}{}", seg("div", &["show"], Some("mapfull"), 8), "");

    // ---- #mapfull ------------------------------------------------------------
    b.push_box([0.0, 0.0, vw, vh], &style(BG, 0.0, LINE, 0.0, FG, font("Libre Franklin", 16.0, "400")), &root_key);

    // ---- the OSM grid, FIRST and UNCLIPPED (FX109b) ---------------------------
    // Blitted 1:1 at integer offsets under no clip, every tile takes the renderer's FAST blit (a
    // row copy) instead of the clip-mask + transform path; the bar and the keyboard are painted
    // AFTER it on an opaque underlay, which is what hides a tile's overhang (the old `push_clip`).
    let stage_key = format!("{root_key}>{}", seg("div", &[], Some("mapframewrap"), 1));
    // `#mapframewrap`/`#mapframe` are `var(--bg)` over the `var(--bg)` root: identical pixels, so they
    // paint TRANSPARENT (their boxes stay, for the capture gate) — two full-stage fills a frame saved.
    let stage_st = style("transparent", 0.0, LINE, 0.0, FG, font("Libre Franklin", 16.0, "400"));
    b.push_box(g.stage, &stage_st, &stage_key);
    let frame_key = format!("{stage_key}>{}", seg("iframe", &[], Some("mapframe"), 0));
    b.push_box(g.stage, &stage_st, &frame_key);
    for (i, (r, clip, img)) in p.stand_ins.iter().enumerate() {
        b.push_clip(*clip);
        b.push_img(*r, img.clone(), &format!("{frame_key}>div.osm-tile-layer[0]>img.osm-standin#s{i}"));
        b.pop_clip();
    }
    // Each tile's owner names its (z, x, y): an `Img` item's hash covers its box, not its pixels,
    // so two tiles at one box (a zoom swap) must differ by owner or the frame diff keeps the old one.
    for (slot, img) in &p.tiles {
        let key = format!("{frame_key}>div.osm-tile-layer[0]>img.osm-tile#t{}-{}-{}", slot.z, slot.x, slot.y);
        b.push_img([slot.rect[0].round(), slot.rect[1].round(), slot.rect[2], slot.rect[3]], img.clone(), &key);
    }

    // ---- #mapbar -------------------------------------------------------------
    let bar_key = format!("{root_key}>{}", seg("div", &[], Some("mapbar"), 0));
    b.push_box([0.0, 0.0, vw, g.bar_h], &style(BG, 0.0, LINE, 0.0, FG, font("Libre Franklin", 16.0, "400")), &format!("{root_key}>div.mapbar-underlay"));
    b.push_box([0.0, 0.0, vw, g.bar_h], &edge_border(PANEL, false), &bar_key);
    let gap = 10.0;
    let title_st = style("transparent", 0.0, LINE, 0.0, FG, font("Libre Franklin", 18.0, "700"));
    let title_lh = 21.0; // 18 px normal line box
    let title_w = measure(rp, &title_st, p.title).clamp(64.0, vw * 26.0 / 100.0);
    // FX109: the two bar buttons are the field's full 52 px row with 16 px side padding — the 1.5.26
    // 22 px `.cbtn` quirk (below) was too small to hit reliably on the panel (KNOWN_OPEN in the gate).
    let go_w = cbtn_w(rp, "Search") + 32.0;
    let close_w = (cbtn_w(rp, "\u{00d7} Close") + 32.0).min((vw - 2.0 * g.pad_x).max(1.0));
    let field_w = (vw - 2.0 * g.pad_x - title_w - go_w - close_w - 3.0 * gap).max(40.0);
    let row_y = g.pad_y;

    let title_key = format!("{bar_key}>{}~t0", seg("div", &[], Some("maptitle"), 0));
    run_l(&mut b, rp, &title_st, &title_key, [g.pad_x, row_y, title_w, 52.0], title_lh, p.title);
    let mut tx = g.pad_x + title_w + gap;

    let field_st = style("transparent", 1.0, LINE, 0.0, FG, font("Libre Franklin", 17.0, "700"));
    let field = [tx, row_y, field_w, 52.0];
    let field_key = format!("{bar_key}>{}", seg("input", &[], Some("mapsearch"), 1));
    b.push_box(field, &field_st, &field_key);
    let (shown, fg) = if p.query.is_empty() { (PLACEHOLDER, DIM) } else { (p.query, FG) };
    let text_st = style("transparent", 0.0, LINE, 0.0, fg, font("Libre Franklin", 17.0, "700"));
    let text_lh = 20.0; // 17 px / 1.2
    run_l(&mut b, rp, &text_st, &format!("{field_key}~t0"), [tx + 15.0, row_y, field_w - 30.0, 52.0], text_lh, shown);
    hits.push((MapHit::Field, field));
    tx += field_w + gap;

    let btn_st = style(CARD, 1.0, LINE, 10.0, FG, font("Libre Franklin", 17.0, "400"));
    let mut on_st = btn_st.clone();
    on_st.border_color = [(); 4].map(|_| ACCENT.to_string());
    on_st.background_color = "rgba(127, 214, 168, 0.16)".into();
    let go = [tx, row_y, go_w, 52.0];
    let go_key = format!("{bar_key}>{}", seg("button", &["cbtn", "on"], Some("mapgo"), 2));
    b.push_box(go, &on_st, &go_key);
    run_c(&mut b, rp, &on_st, &format!("{go_key}~t0"), [go[0] + 1.0, go[1] + 1.0, go_w - 2.0, 50.0], 20.0, "Search");
    hits.push((MapHit::Search, go));
    tx += go_w + gap;

    let close = [tx, row_y, close_w.max(1.0).min((vw - g.pad_x - tx).max(1.0)), 52.0];
    let close_key = format!("{bar_key}>{}", seg("button", &["cbtn"], Some("mapclose"), 3));
    b.push_box(close, &btn_st, &close_key);
    run_c(&mut b, rp, &btn_st, &format!("{close_key}~t0"), [close[0] + 1.0, close[1] + 1.0, close[2] - 2.0, 50.0], 20.0, "\u{00d7} Close");
    hits.push((MapHit::Close, close));

    // ---- #mapframewrap overlays (the grid itself is painted first, above) ------
    hits.push((MapHit::Stage, g.stage));
    b.push_clip(g.stage);
    if let Some(m) = p.marker {
        let mut cen = style("rgba(127, 214, 168, 0.35)", 2.0, "rgba(255, 255, 255, 0.86)", 9.0, FG, font("Libre Franklin", 16.0, "400"));
        cen.box_shadow = "rgba(0, 0, 0, 0.34) 0px 0px 0px 2px".into();
        let cen_key = format!("{stage_key}>{}", seg("div", &[], Some("mapcenter"), 0));
        b.push_box(m, &cen, &cen_key);
    }
    if let Some(n) = p.notice {
        super::map_kb::notice(&mut b, rp, g.stage, n, &stage_key);
    }
    // `#maphint` — 1.5.26's one line, bottom-left of the wrap (`left/right:12;bottom:12`).
    let hint_st = style("transparent", 0.0, LINE, 0.0, "rgba(255, 255, 255, 0.68)", font("DM Mono", 12.0, "400"));
    let hint_key = format!("{stage_key}>{}~t0", seg("div", &[], Some("maphint"), 0));
    paint_run_style(&mut b, &hint_st, &hint_key, [g.stage[0] + 12.0, g.stage[1] + g.stage[3] - 12.0 - 15.0, (g.stage[2] - 24.0).max(1.0), 15.0], 15.0, HINT, rp);
    // The OSM credit (new — see the module note): a 10 px pill, right-aligned on the same baseline.
    let att_st = style("rgba(0, 0, 0, 0.52)", 0.0, LINE, 5.0, "rgb(255, 255, 255)", font("Libre Franklin", 10.0, "400"));
    let att_w = measure(rp, &att_st, ATTRIB) + 12.0;
    let att = [g.stage[0] + g.stage[2] - 12.0 - att_w, g.stage[1] + g.stage[3] - 12.0 - 12.0, att_w, 12.0];
    let att_key = format!("{stage_key}>{}", seg("div", &[], Some("mapattrib"), 0));
    b.push_box(att, &att_st, &att_key);
    paint_run_style(&mut b, &att_st, &format!("{att_key}~t0"), [att[0] + 6.0, att[1], att_w - 12.0, 12.0], 12.0, ATTRIB, rp);

    // ---- #maptools -----------------------------------------------------------
    let btn_h = if g.compact { 38.0 } else { 44.0 };
    let tools_w = g.tools_w.min((g.stage[2] - 24.0).max(1.0));
    let (tools_x, tools_y) = (g.stage[0] + 12.0, g.stage[1] + 12.0);
    let tools_key = format!("{stage_key}>{}", seg("div", &["maptools"], Some("maptools"), 0));
    let preset_st = style(TOOL_BG, 1.0, "rgba(255, 255, 255, 0.25)", 10.0, FG, font("DM Mono", if g.compact { 15.0 } else { 17.0 }, "800"));
    let preset_lh = if g.compact { 18.0 } else { 22.0 };
    let pw = crate::layout::map_tiles::grow_rows(tools_w, &[1.0; 5], 7.0);
    let presets_key = format!("{tools_key}>{}", seg("div", &["maptoolrow", "maptoolzoom"], None, 0));
    let mut px = tools_x;
    for (i, (label, zoom, _title)) in MAP_ZOOM_PRESETS.iter().enumerate() {
        let r = [px, tools_y, pw[i].max(54.0).min(tools_w), btn_h];
        let on = *zoom as i64 == p.zoom;
        let mut st = preset_st.clone();
        if on {
            st.border_color = [(); 4].map(|_| ACCENT.to_string());
            st.background_color = "rgba(127, 214, 168, 0.16)".into();
        }
        let key = format!("{presets_key}>{}", seg("button", &["maptoolbtn", "zoom"], None, i));
        b.push_box(r, &st, &key);
        run_c(&mut b, rp, &st, &format!("{key}~t0"), [r[0] + 4.0, r[1], (r[2] - 8.0).max(1.0), btn_h], preset_lh, label);
        hits.push((MapHit::Preset(i), r));
        px += pw[i] + 7.0;
    }
    let utility_y = tools_y + btn_h + 7.0;
    // `−`, `+`, `Center` grow 1 / 1 / 1.8 (`map-keyboard-controls.js:76-79`).
    let uw = crate::layout::map_tiles::grow_rows(tools_w, &[1.0, 1.0, 1.8], 7.0);
    let util_key = format!("{tools_key}>{}", seg("div", &["maptoolrow", "maptoolutility"], None, 1));
    let utility: [(&str, MapHit, bool); 3] = [("\u{2212}", MapHit::ZoomOut, false), ("+", MapHit::ZoomIn, false), ("Center", MapHit::Center, true)];
    let mut ux = tools_x;
    for (i, (label, hit, wide)) in utility.iter().enumerate() {
        let r = [ux, utility_y, uw[i].max(54.0).min(tools_w), btn_h];
        let mut st = preset_st.clone();
        if *wide {
            st.font.size = 13.0; // both tiers were 13px
        }
        if matches!(hit, MapHit::Center) && !p.has_base {
            st.color = DIM.to_string();
            st.opacity = 0.36;
        }
        let cls: &[&str] = if *wide { &["maptoolbtn", "wide"] } else { &["maptoolbtn"] };
        let key = format!("{util_key}>{}", seg("button", cls, None, i));
        b.push_box(r, &st, &key);
        run_c(&mut b, rp, &st, &format!("{key}~t0"), [r[0] + 4.0, r[1], (r[2] - 8.0).max(1.0), btn_h], preset_lh, label);
        hits.push((*hit, r));
        ux += uw[i] + 7.0;
    }
    if !g.compact {
        let hint = if p.has_base {
            format!("Zoom {}. Center returns to the searched location.", p.zoom)
        } else {
            format!("Zoom {}. Center enables after local lookup resolves this place.", p.zoom)
        };
        let th_st = style("rgba(9, 9, 13, 0.72)", 1.0, "rgba(255, 255, 255, 0.16)", 10.0, "rgba(255, 255, 255, 0.72)", font("DM Mono", 11.0, "400"));
        let lines = wrap_lines(&hint, tools_w - 20.0, &mut |s| measure(rp, &th_st, s));
        let th_h = 7.0 * 2.0 + lines.len() as f64 * 13.75;
        let th = [tools_x, utility_y + btn_h + 7.0, tools_w, th_h];
        let th_key = format!("{tools_key}>{}", seg("div", &["maptoolhint"], None, 2));
        b.push_box(th, &th_st, &th_key);
        for (i, line) in lines.iter().enumerate() {
            paint_run_style(&mut b, &th_st, &format!("{th_key}~t{i}"), [th[0] + 9.0, th[1] + 7.0 + i as f64 * 13.75, (th[2] - 18.0).max(1.0), 13.75], 13.75, line, rp);
        }
        let _ = TOOLS_HINT;
    }
    b.pop_clip();

    // ---- #mapkeyboard (FX109: docked = not painted; `scene_build::map_kb`) ---
    if p.keyboard {
        super::map_kb::keyboard(&mut b, rp, p, &g, &root_key, &mut hits);
    }

    MapBuild { items: b.into_items(), bar: [0.0, 0.0, vw, g.bar_h], stage: g.stage, keyboard: g.keyboard, close, field, hits }
}
