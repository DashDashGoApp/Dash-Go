//! F22j — the Location card body (`#ctrlloc`, `renderCtrlLocation`, `control-location-lock.js:17-38`)
//! and its editor (`locEditor`, `:39-78`).
//!
//! CSS, quoted (`control/display-location.css:6-121`):
//! `#ctrlloc.locpanel{display:flex;flex-direction:column;gap:10px;width:100%}`;
//! `.loccard{display:grid;grid-template-columns:minmax(250px,.82fr) minmax(260px,1fr);gap:12px;
//! padding:12px;align-items:stretch}`, `.locinfo{display:flex;flex-direction:column;
//! justify-content:center;gap:7px}`, `.loceyebrow{11px;850;.08em;uppercase;dimmer}`,
//! `.loctitle{21px;900;1.08}`, `.loccoords{mono 13px dim}`, `.locactions{grid 2 tracks;gap:8px;
//! margin-top:4px}` with `.actionbtn{min-height:56px;padding:8px 10px}` `.bt{14px}` `.bd{12.0px;
//! margin-top:3px}`, `.locmapcard{min-height:156px;border:1px solid var(--ctrl-line-soft);
//! border-radius:var(--ctrl-radius-sm);overflow:hidden;background:rgba(0,0,0,.16)}`,
//! `.locmapimg{width:100%;height:100%;min-height:156px;object-fit:cover;display:block}`,
//! `.locmapfallback{display:none;min-height:156px;…}` (`:17-77`); `.loceditor{padding:12px;
//! display:flex;flex-direction:column;gap:10px}`, `.locresults{grid 2 tracks;gap:10px}`,
//! `.locresult{padding:10px;grid-template-columns:140px minmax(0,1fr);gap:10px}` (`:80-121`).
//!
//! The map tile itself is NOT painted: 1.5.26 embeds `/api/event-map-img?...` as an `<img>` (the
//! native stage renders that layer from the server-proxied OSM tile), so the port paints the image
//! BOX and the card frame and leaves the tile to the map layer (`D17`).
use serde_json::Value;

use super::control::Painter;
use super::control_overview::wrap_text;
use super::control_set_ui::{copy, state_card};
use super::keys::seg;
use super::control::{font, lh_explicit, style};

fn f(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(|x| x.as_f64())
}

/// `lat.toFixed(4)+", "+lon.toFixed(4)` (`:19`), else `Coordinates unavailable`.
fn coords(lat: Option<f64>, lon: Option<f64>) -> String {
    match (lat, lon) {
        (Some(a), Some(b)) => format!("{a:.4}, {b:.4}"),
        _ => "Coordinates unavailable".into(),
    }
}

/// The harness tile box's own aspect (`width:100%` over the auto-height card): the reference's
/// `<img>` box is 517.03125 x 252.390625, i.e. 0.488128 of its width. `height:100%` over an
/// indefinite card height is what sizes it in WebKit; the port pins the reference ratio so the
/// card frame is the capture's (a real tile's aspect sizes the map LAYER, `D17`).
const MAP_TILE_RATIO: f64 = 0.488128;

/// One `.locmapcard` (frame + the `<img>` box); returns its height.
fn map_card(p: &mut Painter, parent: &str, idx: usize, x: f64, w: f64, y: f64, min_h: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("div", &["locmapcard"], None, idx));
    p.boxy([x, y, w, min_h], &style("rgba(0, 0, 0, 0.16)", "", 1.0, tok.line_soft.as_str(), 10.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &key);
    let ik = format!("{key}>{}", seg("img", &["locmapimg"], None, 0));
    p.boxy([x + 1.0, y + 1.0, w - 2.0, min_h - 2.0], &style("rgba(0, 0, 0, 0.04)", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &ik);
    min_h
}

/// The card body (`#ctrlloc`), the saved location or the editor when a search is being edited.
/// `d` is the loaded `GET /api/location` document; `geo` the last `GET /api/geocode` answer.
/// `parent` IS `div.ctrlrow.locpanel#ctrlloc` (the card host, `control_set.rs`).
pub(crate) fn body(p: &mut Painter, d: Option<&Value>, geo: Option<&Value>, editing: bool, osk: Option<&super::control_set::OskField>, parent: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let Some(d) = d else { return 0.0 };
    let panel = parent.to_string();
    if editing {
        return editor(p, geo, osk, &panel, x, w, y) - y;
    }
    let lat = f(d, "lat");
    let lon = f(d, "lon");
    let name = d.get("locationName").or_else(|| d.get("city")).and_then(|n| n.as_str()).filter(|n| !n.is_empty()).unwrap_or("Configured location");
    // `.loccard` split: `minmax(250px,.82fr) minmax(260px,1fr)` with a 12 px gap inside 12 px padding.
    let inner = w - 2.0 - 24.0;
    let free = inner - 12.0;
    let a = if w - 26.0 >= 534.0 { (free / 1.82 * 0.82).max(250.0) } else { free };
    let info_w = if w - 26.0 >= 534.0 { (free / 1.82).max(260.0) } else { free };
    // MEASURED (capture): the info column is 148 px (eyebrow / title / coords glyph tops 19 and 31
    // apart, the actions row 28 below the coords) and the MAP column sizes the row at 254.390625
    // (the tile box 252.390625 + 2 border), so the card is 26 + 254.390625 = 280.390625.
    let info_h = 148.0;
    let map_h = ((a - 2.0) * MAP_TILE_RATIO + 2.0).max(156.0);
    let content_h = map_h.max(info_h).max(156.0);
    let card_h = 2.0 + 24.0 + content_h;
    let ck = format!("{panel}>{}", seg("div", &["loccard"], None, 0));
    p.boxy([x, y, w, card_h], &style("rgba(255, 255, 255, 0.035)", "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &ck);
    map_card(p, &ck, 0, x + 13.0, a, y + 13.0, content_h);
    let info = format!("{ck}>{}", seg("div", &["locinfo"], None, 1));
    let ix = x + 13.0 + a + 12.0;
    let top = y + 13.0 + (content_h - info_h) / 2.0;
    let ek = format!("{info}>{}", seg("div", &["loceyebrow"], None, 0));
    let mut est = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 11.0, "850", 0.0));
    est.font.text_transform = "uppercase".into();
    super::control_set_ui::run_at(p, ix, top, info_w, "Current location", &est, &format!("{ek}~t0"));
    let tk = format!("{info}>{}", seg("div", &["loctitle"], None, 1));
    super::control_set_ui::run_at(p, ix, top + 19.0, info_w, name, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 21.0, "900", 0.0)), &format!("{tk}~t0"));
    let ck2 = format!("{info}>{}", seg("div", &["loccoords"], None, 2));
    super::control_set_ui::run_at(p, ix, top + 50.0, info_w, &coords(lat, lon), &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("DM Mono", 13.0, "500", 0.0)), &format!("{ck2}~t0"));
    let als = format!("{info}>{}", seg("div", &["locactions"], None, 3));
    let tracks = super::control::fr_tracks(info_w - 8.0, 2);
    loc_action(p, &als, "set:loc:edit", "Change location", "Search by city.", ix, top + 78.0, tracks[0], 70.0);
    card_h
}

/// The card's one action button. MEASURED: `#ctrl .ctrlpage .cbtn.actionbtn` (12 px padding, `.bt`
/// 16px/1.15, `.bd` 13px/1.3) WINS over `#ctrlloc .locactions .actionbtn` (8x10 padding, 14/12.0)
/// — 1 id + 4 classes beats 1 id + 3 — so the capture's `.bt` is 19 px tall (16 px face) and the
/// `.bd` glyph sits 29 px below it, and the button is 70 px tall.
fn loc_action(p: &mut Painter, parent: &str, tag: &str, bt: &str, bd: &str, x: f64, y: f64, w: f64, h: f64) {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("button", &["cbtn", "actionbtn"], None, 0));
    p.boxy([x, y, w, h], &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 10.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "850", 0.0)), &key);
    let bk = format!("{key}>{}", seg("span", &["bt"], None, 0));
    super::control_set_ui::run_at(p, x + 13.0, y + 12.0, w - 26.0, bt, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "850", 0.0)), &format!("{bk}~t0"));
    let dk = format!("{key}>{}", seg("span", &["bd"], None, 1));
    super::control_set_ui::run_at(p, x + 13.0, y + 41.0, w - 26.0, bd, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{dk}~t0"));
    p.hit([x, y, w, h], tag);
}

/// `locEditor` — the search shell, its field row, results and the sticky action row.
fn editor(p: &mut Painter, geo: Option<&Value>, osk: Option<&super::control_set::OskField>, panel: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let ek = format!("{panel}>{}", seg("div", &["loceditor"], None, 1));
    let x2 = x + 13.0;
    let w2 = w - 26.0;
    let mut yy = y + 13.0;
    yy = state_card(p, &ek, 0, "info", "Change location",
        "Search a city, then use the static map preview to verify the region before saving.", x2, w2, yy);
    yy += 10.0;
    // `msgField("Search", q, …)`: `.msgfield` is a label + the `.oskfield` input.
    let field = format!("{ek}>{}", seg("div", &["msgfield"], None, 1));
    let lk = format!("{field}>{}", seg("div", &["settinglabel"], None, 0));
    let lh = lh_explicit(13.0, 1.35);
    let mut lst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "800", 0.0));
    lst.font.text_transform = "uppercase".into();
    p.run([x2, yy, w2, lh], "Search", &lst, &format!("{lk}~t0"));
    yy += lh + 6.0;
    let ik = format!("{field}>{}", seg("input", &["oskfield"], None, 1));
    // F22m: the field's own live state — the seam's typed term replaces the placeholder and the
    // caret rides the value (`#ctrl .oskfield` paints `value` or `::placeholder`, `consistency.css:50-68`).
    let focused = osk.is_some_and(|o| o.tag == "osk:loc:search");
    let bc = super::control_set_ui::field_border(&p.t, focused);
    p.boxy([x2, yy, w2, 52.0], &style("rgba(255, 255, 255, 0.025)", "", 1.0, bc, 10.0, "", tok.fg.as_str(), font("Libre Franklin", 17.0, "700", 0.0)), &ik);
    if let Some(o) = osk.filter(|o| o.tag == "osk:loc:search") {
        super::control_set_ui::osk_value(p, &ik, [x2, yy, w2, 52.0], "city name (e.g. Chicago)", &o.text, o.caret, 17.0, 700);
    }
    // F22j-b: the field's own `focus`/`click` handler (`control-content-osk.js:97-98`).
    p.hit([x2, yy, w2, 52.0], "osk:loc:search");
    yy += 52.0 + 10.0;
    // `div.ctrlrow.compact.ctrlstickyactions` with Search (`on`) + Cancel.
    let row = format!("{ek}>{}", seg("div", &["ctrlrow", "compact", "ctrlstickyactions"], None, 2));
    let mut bx = x2;
    for (i, (tag, label, extra)) in [("set:loc:search", "Search", &["on"][..]), ("set:loc:cancel", "Cancel", &[][..])].iter().enumerate() {
        let bw = super::control_set_ui::pill_w(p, label, 15.0, 800);
        super::control_set_ui::pill(p, &row, i, tag, label, extra, bx, yy, bw, 48.0);
        bx += bw + 12.0;
    }
    yy += 48.0 + 10.0;
    // `div.locresults` — two tracks of `.locresult`.
    if let Some(g) = geo
        && let Some(list) = g.get("results").and_then(|r| r.as_array()) {
            let rk = format!("{ek}>{}", seg("div", &["locresults"], None, 3));
            let tracks = super::control::fr_tracks(w2 - 10.0, 2);
            let mut ry = yy;
            let mut rh_max = 0.0f64;
            for (i, m) in list.iter().enumerate() {
                let col = i % 2;
                let rx = x2 + tracks[..col].iter().sum::<f64>() + 10.0 * col as f64;
                let label = m.get("label").or_else(|| m.get("city")).and_then(|l| l.as_str()).unwrap_or("Location");
                let tw = tracks[col];
                let info_w = tw - 22.0 - 140.0 - 10.0;
                let title_lines = wrap_text(p, label, "Libre Franklin", 900, 15.0, info_w).len().max(1) as f64;
                let h = (2.0 + 20.0 + (title_lines * lh_explicit(15.0, 1.35) + 6.0 + lh_explicit(13.0, 1.35) + 6.0 + 48.0).max(96.0)).max(118.0);
                let card = format!("{rk}>{}", seg("div", &["locresult"], None, i));
                p.boxy([rx, ry, tw, h], &style("rgba(255, 255, 255, 0.035)", "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &card);
                map_card(p, &card, 0, rx + 11.0, 140.0, ry + 11.0, h - 22.0);
                let info = format!("{card}>{}", seg("div", &["locresultinfo"], None, 1));
                let ix = rx + 11.0 + 140.0 + 10.0;
                let mut iy = ry + 11.0;
                let tk = format!("{info}>{}", seg("div", &["loctitle"], None, 0));
                for line in wrap_text(p, label, "Libre Franklin", 900, 15.0, info_w) {
                    p.run([ix, iy, info_w, lh_explicit(15.0, 1.35)], &line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 15.0, "900", 0.0)), &format!("{tk}~t0"));
                    iy += lh_explicit(15.0, 1.35);
                }
                iy += 6.0;
                let ck = format!("{info}>{}", seg("div", &["loccoords"], None, 1));
                let c = coords(m.get("lat").and_then(|v| v.as_f64()), m.get("lon").and_then(|v| v.as_f64()));
                p.run([ix, iy, info_w, lh_explicit(13.0, 1.35)], &c, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("DM Mono", 13.0, "500", 0.0)), &format!("{ck}~t0"));
                let _ = copy;
                let mut extra: Vec<&'static str> = vec!["on"];
                extra.truncate(1);
                let _ = extra;
                let use_tag = format!("set:loc:use:{i}");
                let mut classes = vec!["cbtn", "on"];
                classes.truncate(1);
                super::control_set_ui::pill(p, &info, 2, &use_tag, "Use this location", &["on"], ix, ry + h - 11.0 - 48.0, info_w.min(220.0), 48.0);
                rh_max = rh_max.max(h);
                if col == 1 || i + 1 == list.len() {
                    ry += rh_max + 10.0;
                    rh_max = 0.0;
                }
            }
            yy = ry;
        }
    yy + 13.0
}
