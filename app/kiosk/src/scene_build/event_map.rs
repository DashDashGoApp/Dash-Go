//! F4 — the EVENT MAP PREVIEW inside `#pop.eventpop`: `loadEventMap` (`app/ui/js/event-maps.js:52-100`)
//! builds `.eventmap` under the meta row whenever the event carries a location
//! (`event-popup.js:72-78`), then swaps its skeleton for a control toolbar plus the tile.
//!
//! Three painted states, exactly the ones the JS reaches:
//! * [`MapState::Loading`] — the `.eventmap.loading` skeleton `showEventPopup` appends before the
//!   metadata answer (`event-popup.js:73`): `min-height:clamp(148px,25vh,228px)`, `padding:10px 12px`,
//!   one centred mono 13 px line.
//! * [`MapState::Ready`] with no image — `draw`'s toolbar + stage with `.mapmsg` carrying either
//!   `"Loading <style> <zoom> map…"` or, after `img.onerror`, `"<Style> map unavailable"`
//!   (`event-maps.js:86-88`).
//! * [`MapState::Ready`] with a decoded tile — `.mapmsg` hidden (`display:none`), the `<img>` blit
//!   filling the stage `object-fit:contain` (`event-popup-compact.css:58`).
//! `MapState::Off` is `draw`'s `wrap.remove()`: the metadata answer was not ok, so NO block exists
//! (`event-maps.js:59-60`) — the popup is byte-identical to `popup_event`'s map-less build.
//!
//! The cascade matters twice, so both are quoted where they bite: `#pop.eventpop .eventmap`'s
//! `margin-top:10px` (`:35`) overrides the generic `14px` (`popups-alerts-maps.css:47`), and
//! `#pop.eventpop .eventmap .maptoolbar` is a ONE-COLUMN GRID (`:39-41`) — the generic rule's
//! `display:flex` row (`popups-alerts-maps.css:49-52`) is dead, which is why the two control groups
//! stack instead of sitting side by side.
//!
//! WITNESS: `fixtures/visual/scenes/evmap{,fail,aload}_1920x1080.json` and `evmap_1024x600.json`,
//! joined box-for-box and run-for-run by `tests/event_map_capture.rs`.
use std::collections::BTreeMap;
use std::sync::Arc;

use tiny_skia::Pixmap;

use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::render::Replay;

use super::event_map_geom::{BTN_H, GAP, GROUP_GAP, HEAD_H, PAD};
pub use super::event_map_geom::{block_height, blocks};
use super::keys::seg;
use super::paint::paint_run_style;
use super::popup_event::{font, four, measure, mk_style, paint_run, Tokens};
use super::Builder;

/// `.eventmap.loading`'s only text (`event-popup.js:73`).
pub const LOADING_LINE: &str = "Map loads after event details…";
/// `EVENT_MAP_STYLES` (`event-maps.js:8-11`).
pub const STYLES: [(&str, &str); 2] = [("standard", "Standard"), ("hybrid", "Hybrid")];
/// `EVENT_MAP_ZOOMS` (`event-maps.js:3-7`).
pub const ZOOMS: [(u32, &str); 3] = [(13, "Area"), (15, "Street"), (17, "Close")];
/// `loadMap`'s 5 s slow-provider line (`event-maps.js:86`), verbatim.
pub const SLOW_MSG: &str = "Trying map providers…";
/// `setTimeout(…, 5000)` (`event-maps.js:86`).
pub const SLOW_AFTER_MS: i64 = 5000;

/// The toolbar's two headings (`addControlGroup(...,"Map style"|"Map detail",...)`, `:95-96`), painted
/// through `text-transform:uppercase` (`event-popup-compact.css:48`).
pub const HEADING_STYLE: &str = "MAP STYLE";
pub const HEADING_ZOOM: &str = "MAP DETAIL";

pub use super::event_map_geom::{hits, stage_height, MapChoice, MapBlocks};

/// The `/api/event-map` answer the popup needs (`loadEventMap`'s `m`, `event-maps.js:105-110`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapMeta {
    /// FX24: the query this metadata answers (`/api/event-map?q=`); the per-location cache's key,
    /// so a reload task can find its own location without the press having to hand it over.
    pub loc: String,
    pub label: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub default_zoom: Option<u32>,
    pub default_style: String,
    /// A pre-signed tile URL — `mapImageUrl`'s LAST fallback (`event-maps.js:32`). It carries no
    /// style and no zoom, so it may only answer when the payload offers nothing better; the Go
    /// server always sets it to `z=15&style=standard` (`maps_geocode_cache.go:68`), which is why
    /// preferring it froze every `.mapstyle`/`.mapzoom` press on one tile.
    pub static_url: String,
    /// `m.styleStaticUrls` (`event-maps.js:20-22`): `style -> z -> url`. The FIRST source, and the
    /// device server's real answer (both styles x 13/15/17, `maps_geocode_cache.go:59-66`).
    pub style_static_urls: BTreeMap<String, BTreeMap<String, String>>,
    /// `m.staticUrls` (`event-maps.js:23-27`): `z -> url`, consulted for `standard` ONLY.
    pub static_urls: BTreeMap<String, String>,
}

impl MapMeta {
    /// `normalizeEventMapZoom` (`event-maps.js:14-17`): anything not in `EVENT_MAP_ZOOMS` collapses
    /// to 15 — including a `defaultZoom` the popup does not offer.
    pub fn zoom(&self) -> u32 {
        let z = self.default_zoom.unwrap_or(15);
        if ZOOMS.iter().any(|(k, _)| *k == z) { z } else { 15 }
    }
    /// `normalizeEventMapStyle(CONFIG.mapImageStyle || m.defaultStyle || "standard")`
    /// (`event-maps.js:69`): nothing supplied here, so the payload's own `defaultStyle` decides —
    /// the offline/test form. The dashboard always passes its `mapImageStyle` (see
    /// [`opening_style`]), which is what the app runs.
    pub fn style(&self) -> String {
        opening_style("", &self.default_style)
    }
}

/// `normalizeEventMapStyle(CONFIG.mapImageStyle || m.defaultStyle || "standard")` (`:12-13,69`):
/// the dashboard's `mapImageStyle` wins whenever it is a real style; otherwise the payload's
/// `defaultStyle`; otherwise `standard`. 1.5.26's `CONFIG` always holds one (`config-defaults.js:100
/// mapImageStyle:"standard"`, filtered to standard|hybrid at `settings-runtime.js:268`), so a served
/// `defaultStyle` never decides on the device — that is why this takes the resolved config first.
pub fn opening_style(cfg: &str, default_style: &str) -> String {
    let raw = if !cfg.is_empty() { cfg } else if !default_style.is_empty() { default_style } else { "standard" };
    let s = raw.to_lowercase();
    if STYLES.iter().any(|(k, _)| *k == s) { s } else { "standard".to_string() }
}

/// One painted map block. `img` is the decoded tile; `msg` its `.mapmsg` line when no tile is
/// painted, which is exactly `img.style.display`'s two states (`:87-89`).
#[derive(Clone)]
pub struct MapReady {
    pub meta: Arc<MapMeta>,
    pub zoom: u32,
    pub style: String,
    pub img: Option<Arc<Pixmap>>,
    pub msg: String,
}

impl MapReady {
    /// The state right after `draw`: toolbar + stage, `.mapmsg` = `"Loading <style> <zoom> map…"`
    /// and the image hidden (`event-maps.js:84-85`).
    pub fn loading(meta: Arc<MapMeta>) -> MapReady {
        Self::loading_cfg(meta, "")
    }
    /// `draw`'s first state with the dashboard's `mapImageStyle` (`event-maps.js:69`).
    pub fn loading_cfg(meta: Arc<MapMeta>, cfg: &str) -> MapReady {
        let (zoom, style) = (meta.zoom(), opening_style(cfg, &meta.default_style));
        let msg = loading_msg(&style, zoom);
        MapReady { meta, zoom, style, img: None, msg }
    }
    /// `img.onload` (`:86`): the message is hidden and the tile shown.
    pub fn with_img(mut self, img: Arc<Pixmap>) -> MapReady {
        self.img = Some(img);
        self
    }
    /// `img.onerror` (`:88`): `sLabel + " map unavailable"`, the tile stays hidden.
    pub fn unavailable(mut self) -> MapReady {
        self.msg = format!("{} map unavailable", label_of(&self.style, &STYLES));
        self
    }
    /// `mapImageUrl(m, z, style)` (`event-maps.js:18-33`), the one URL the popup dials, in the
    /// JS's own precedence:
    /// 1. `m.styleStaticUrls[style][z]`;
    /// 2. (`standard` only) `m.staticUrls[z]`;
    /// 3. `/api/event-map-img?lat=..&lon=..&z=..&style=..` when the payload has coordinates;
    /// 4. `m.staticUrl || ""` — the pre-signed URL, which cannot honour a style or a zoom.
    pub fn image_url(&self) -> String {
        let z = self.zoom.to_string();
        if let Some(u) = self.meta.style_static_urls.get(&self.style).and_then(|by| by.get(&z)) {
            return u.clone();
        }
        if self.style == "standard"
            && let Some(u) = self.meta.static_urls.get(&z) {
                return u.clone();
            }
        match (self.meta.lat, self.meta.lon) {
            (Some(lat), Some(lon)) => {
                format!("/api/event-map-img?lat={}&lon={}&z={}&style={}", fixed6(lat), fixed6(lon), self.zoom, self.style)
            }
            _ => self.meta.static_url.clone(),
        }
    }
    /// The 5 s slow-provider state (`event-maps.js:86`): only while no tile is painted, and only
    /// when the message still reads `Loading …` (the timer is cleared on every `loadMap`).
    /// True = the line changed.
    pub fn slow_providers(&mut self) -> bool {
        if self.img.is_some() || self.msg == SLOW_MSG || !self.msg.starts_with("Loading ") {
            return false;
        }
        self.msg = SLOW_MSG.to_string();
        true
    }

    /// A click on a `.mapstyle` / `.mapzoom` button (`event-maps.js:60-73`): `None` when that button
    /// is already selected (`if(next===currentStyle)return`), else the new zoom/style to reload.
    /// FX10: the returned state carries NO image — `loadMap` hides the `<img>`
    /// (`img.style.display="none"`, `:84`) before re-assigning `src` (`:85`), so the pressed
    /// frame shows `Loading <style> <zoom> map…`, never the previous tile.
    pub fn select(&self, x: f64, y: f64, bl: &MapBlocks) -> Option<MapReady> {
        let style_idx = bl.style_buttons.iter().position(|r| within(*r, x, y));
        if let Some(i) = style_idx {
            if STYLES[i].0 == self.style {
                return None;
            }
            let mut next = MapReady { style: STYLES[i].0.to_string(), img: None, ..self.clone() };
            next.msg = loading_msg(&next.style, next.zoom);
            return Some(next);
        }
        let zoom_idx = bl.zoom_buttons.iter().position(|r| within(*r, x, y));
        if let Some(i) = zoom_idx {
            if ZOOMS[i].0 == self.zoom {
                return None;
            }
            let mut next = MapReady { zoom: ZOOMS[i].0, img: None, ..self.clone() };
            next.msg = loading_msg(&next.style, next.zoom);
            return Some(next);
        }
        None
    }
}

/// What the popup paints for the map. `Off` = `wrap.remove()`.
#[derive(Clone, Default)]
pub enum MapState {
    #[default]
    Off,
    Loading,
    Ready(MapReady),
}

/// `msg.textContent = "Loading " + sLabel.toLowerCase() + " " + zLabel.toLowerCase() + " map…"`
/// (`event-maps.js:84-85`).
fn loading_msg(style: &str, zoom: u32) -> String {
    format!("Loading {} {} map…", label_of(style, &STYLES).to_lowercase(), label_of_z(zoom).to_lowercase())
}

fn label_of(key: &str, table: &[(&str, &str)]) -> String {
    table.iter().find(|(k, _)| *k == key).map(|(_, l)| l.to_string()).unwrap_or_else(|| "Map".into())
}
fn within(r: [f64; 4], x: f64, y: f64) -> bool {
    x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]
}
fn label_of_z(z: u32) -> String {
    ZOOMS.iter().find(|(k, _)| *k == z).map(|(_, l)| l.to_string()).unwrap_or_else(|| "map".into())
}
/// `Number(m.lat).toFixed(6)`.
fn fixed6(v: f64) -> String {
    format!("{v:.6}")
}

/// Paint the block with its top-left at `(x, y)`; returns its border-box height.
#[allow(clippy::too_many_arguments)]
pub fn paint(b: &mut Builder, tk: &Tokens, body_key: &str, idx: usize, x: f64, y: f64, w: f64, vw: f64, vh: f64, state: &MapState, rp: &mut Replay) -> f64 {
    let h = block_height(w, vw, vh, state);
    if h <= 0.0 {
        return 0.0;
    }
    let loading = matches!(state, MapState::Loading);
    let plain = font(MONO_VAR_STACK, 13.0, "400", 13.0);
    let wrap = format!("{body_key}>{}{}", seg("div", &["eventmap", if loading { "loading" } else { "" }], None, idx), "");
    let wrap = wrap.trim_end_matches('>').to_string();
    // `.eventmap` (`popups-alerts-maps.css:47`): 1 px `--line-soft`, 10 px radius, 3.5 % white fill.
    // `.eventmap` (`:180`): light block `:184` → `var(--panel)` / `var(--line)`.
    let map_bg = tk.lt.child_bg("rgba(255, 255, 255, 0.035)");
    let map_bc = tk.lt.child_border(&tk.line_soft);
    b.push_box([x, y, w, h], &mk_style(&map_bg, [1.0; 4], four(&map_bc), [10.0; 4], "", plain.clone()), &wrap);
    if loading {
        // `display:flex;align-items:center;justify-content:center` (`:36-40`): one centred line.
        let tw = qwidth(rp, LOADING_LINE, 400, 13.0);
        let m = rp.measure_cached(LOADING_LINE, MONO_VAR_STACK, 400, 13.0, 0.0);
        let gh = (m.ascent + m.descent) as f64;
        let tx = x + 1.0 + 12.0 + ((w - 2.0 - 24.0 - tw) / 2.0).max(0.0);
        let ty = y + 1.0 + 10.0 + ((h - 2.0 - 20.0 - gh) / 2.0).max(0.0);
        paint_run(b, &format!("{wrap}~t0"), &tk.dimmer, MONO_VAR_STACK, 13.0, "400", 13.0, tx, ty, LOADING_LINE, rp);
        return h;
    }
    let MapState::Ready(r) = state else { return h };
    let bl = blocks(w, vw, vh);
    let (tx, ty) = (x + 1.0, y + 1.0);
    let cw = w - 2.0;
    let tb = format!("{wrap}>{}{}", seg("div", &["mapcontrols", "maptoolbar"], None, 0), "");
    let tb = tb.trim_end_matches('>').to_string();
    // `.maptoolbar` (`event-popup-compact.css:39-41`): a one-column grid with 8 px padding/gap, a
    // 1 px `--line-soft` bottom rule and a 2.5 % white fill.
    b.push_box([tx, ty, cw, bl.toolbar_h], &mk_style("rgba(255, 255, 255, 0.024)", [0.0, 0.0, 1.0, 0.0], quad("", "", &tk.line_soft, ""), [0.0; 4], "", plain.clone()), &tb);
    let g1 = format!("{tb}>{}{}", seg("section", &["mapcontrolgroup", "mapstylegroup"], None, 0), "");
    let g1 = g1.trim_end_matches('>').to_string();
    let g2 = format!("{tb}>{}{}", seg("section", &["mapcontrolgroup", "mapzoomgroup"], None, 1), "");
    let g2 = g2.trim_end_matches('>').to_string();
    let h1 = format!("{g1}>{}{}", seg("div", &["mapcontrolheading"], None, 0), "");
    heading(b, rp, &format!("{}~t0", h1.trim_end_matches('>')), tx + PAD, ty + PAD, HEADING_STYLE, &tk.dimmer);
    // The zoom group's own paint: `padding-top:8px;border-top:1px` (`:43-45`).
    let g2_top = ty + PAD + HEAD_H + GROUP_GAP + BTN_H + GAP;
    let g2_h = bl.toolbar_h - (g2_top - ty) - PAD - 1.0;
    b.push_box([tx + PAD, g2_top, cw - 2.0 * PAD, g2_h], &mk_style("rgba(0, 0, 0, 0)", [1.0, 0.0, 0.0, 0.0], quad(&tk.line_soft, "", "", ""), [0.0; 4], "", plain.clone()), &g2);
    let h2 = format!("{g2}>{}{}", seg("div", &["mapcontrolheading"], None, 0), "");
    heading(b, rp, &format!("{}~t0", h2.trim_end_matches('>')), tx + PAD, g2_top + 1.0 + PAD, HEADING_ZOOM, &tk.dimmer);
    let row1 = format!("{g1}>{}{}", seg("div", &["mapcontrolrow", "mapcontrolrow--style"], None, 1), "");
    let row1 = row1.trim_end_matches('>').to_string();
    for (i, (key, label)) in STYLES.iter().enumerate() {
        let on = *key == r.style;
        let cls = if on { vec!["mapstyle", "on"] } else { vec!["mapstyle"] };
        button(b, tk, rp, &row1, seg("button", &cls, None, i), tx, ty, bl.style_buttons[i], label, on);
    }
    let row2 = format!("{g2}>{}{}", seg("div", &["mapcontrolrow", "mapcontrolrow--zoom"], None, 1), "");
    let row2 = row2.trim_end_matches('>').to_string();
    let r2_top = g2_top + 1.0 + PAD + HEAD_H + GROUP_GAP;
    for (i, (_, label)) in ZOOMS.iter().enumerate() {
        let on = ZOOMS[i].0 == r.zoom;
        let cls = if on { vec!["mapzoom", "on"] } else { vec!["mapzoom"] };
        let mut rc = bl.zoom_buttons[i];
        rc[1] = r2_top - ty;
        button(b, tk, rp, &row2, seg("button", &cls, None, i), tx, ty, rc, label, on);
    }
    // `.mapstage` (`popups-alerts-maps.css:63`): a `--bg` box holding the tile or the message.
    let sy = ty + bl.toolbar_h;
    let stage = format!("{wrap}>{}{}", seg("div", &["mapstage"], None, 1), "");
    let stage = stage.trim_end_matches('>').to_string();
    let bg = tk.bg.clone();
    b.push_box([tx, sy, cw, bl.stage_h], &mk_style(&bg, [0.0; 4], four(""), [0.0; 4], "", plain.clone()), &stage);
    let img_key = format!("{stage}>{}{}", seg("img", &[], None, 0), "");
    let img_key = img_key.trim_end_matches('>').to_string();
    match &r.img {
        Some(px) => {
            // The `<img>` element's own box (`background:var(--bg)`), then the contain-fit blit.
            b.push_box([tx, sy, cw, bl.stage_h], &mk_style(&bg, [0.0; 4], four(""), [0.0; 4], "", plain.clone()), &img_key);
            let (iw, ih) = (px.width() as f64, px.height() as f64);
            let s = (cw / iw).min(bl.stage_h / ih);
            let (dw, dh) = (iw * s, ih * s);
            b.push_img([tx + (cw - dw) / 2.0, sy + (bl.stage_h - dh) / 2.0, dw, dh], px.clone(), &img_key);
        }
        None => {
            // `.mapmsg` (`:64`): fills the stage, `--bg`, the message centred in mono 12 px.
            let msg = format!("{stage}>{}{}", seg("div", &["mapmsg"], None, 0), "");
            let msg = msg.trim_end_matches('>').to_string();
            b.push_box([tx, sy, cw, bl.stage_h], &mk_style(&bg, [0.0; 4], four(&tk.dimmer), [0.0; 4], "", plain.clone()), &msg);
            let tw = qwidth(rp, &r.msg, 400, 12.0);
            let m = rp.measure_cached(&r.msg, MONO_VAR_STACK, 400, 12.0, 0.0);
            let gh = (m.ascent + m.descent) as f64;
            let mx = tx + 10.0 + ((cw - 20.0 - tw) / 2.0).max(0.0);
            // QUIRK (captured): `.mapmsg` is `position:absolute;inset:0;display:flex;
            // align-items:center`, but WebKit paints the line at the stage's TOP edge in both tiers
            // (`evmapfail_1920x1080`, `evmap_1024x600`), so the port does the same.
            let _ = gh;
            paint_run(b, &format!("{msg}~t0"), &tk.dimmer, MONO_VAR_STACK, 12.0, "400", 12.0, mx, sy + 1.8, &r.msg, rp);
        }
    }
    2.0 + bl.toolbar_h + bl.stage_h
}

fn quad(a: &str, b: &str, c: &str, d: &str) -> [String; 4] {
    [a.to_string(), b.to_string(), c.to_string(), d.to_string()]
}

/// `.mapcontrolheading` (`event-popup-compact.css:46-49`): mono 10 px / 800, `letter-spacing:.08em`,
/// `--dimmer`, uppercase, left-aligned at the group's own origin.
fn heading(b: &mut Builder, rp: &mut Replay, key: &str, x: f64, y: f64, text: &str, color: &str) {
    let mut st = mk_style(color, [0.0; 4], four(""), [0.0; 4], "", font(MONO_VAR_STACK, 10.0, "800", 10.0));
    st.font.letter_spacing = 0.8;
    let w = measure(rp, text, MONO_VAR_STACK, 800, 10.0) + text.chars().count() as f64 * 0.8;
    paint_run_style(b, &st, key, [x, y, w.max(1.0), 10.0], 10.0, text, rp);
}

/// One `.mapstyle` / `.mapzoom` button (`event-popup-compact.css:53-56`): 44 px min height, 8 px
/// radius, mono 13 / 800, `--dim` (or `--fg` when `.on`), a 6 % white fill, and the accent pair when
/// selected (`popups-alerts-maps.css:55-62`); its label is centred both ways.
#[allow(clippy::too_many_arguments)]
fn button(b: &mut Builder, tk: &Tokens, rp: &mut Replay, row: &str, leaf: String, ox: f64, oy: f64, r: [f64; 4], label: &str, on: bool) {
    let abs = [ox + r[0], oy + r[1], r[2], r[3]];
    let key = format!("{row}>{leaf}");
    let (bg, bc, fg) = if on {
        ("rgba(127, 214, 168, 0.14)", tk.accent.clone(), tk.fg.clone())
    } else {
        ("rgba(255, 255, 255, 0.06)", tk.line_soft.clone(), tk.dim.clone())
    };
    b.push_box(abs, &mk_style(bg, [1.0; 4], four(&bc), [8.0; 4], "", font(MONO_VAR_STACK, 13.0, "800", 13.0)), &key);
    let tw = qwidth(rp, label, 800, 13.0);
    let m = rp.measure_cached(label, MONO_VAR_STACK, 800, 13.0, 0.0);
    let gh = (m.ascent + m.descent) as f64;
    let tx = abs[0] + (abs[2] - tw) / 2.0;
    // WebKit's button content is centred on the HINTED line box: at 13 px the glyph sits 1.9 px
    // below `(44 - ascent - descent)/2` (the T2 metrics carry the unhinted line gap). Calibrated on
    // the `evmap` capture, both tiers.
    let ty = abs[1] + (abs[3] - gh) / 2.0 + 1.9;
    paint_run(b, &format!("{key}~t0"), &fg, MONO_VAR_STACK, 13.0, "800", 13.0, tx, ty, label, rp);
}

/// A centred MONO run's width the way WebKit hinted it: every glyph's advance rounds to a whole px
/// and the rounded advances sum (`cal_wrap::quantized_width`'s rule for the mono faces). Shaped
/// width would put a 31-character line 3 px right of the capture.
fn qwidth(rp: &mut Replay, text: &str, weight: u32, px: f64) -> f64 {
    // A space measures 0 in the T2 tables, so the advance comes from one inked glyph and every
    // character (spaces included) is charged it.
    let adv = measure(rp, "0", MONO_VAR_STACK, weight, px).round();
    text.chars().count() as f64 * adv
}


/// `.eventpopupdesc`'s own `margin-top:10px` (`event-popup.js:51`), which the map block does not
/// change — the popup applies it after whatever detail node precedes the description.
pub const DESC_GAP: f64 = 10.0;
