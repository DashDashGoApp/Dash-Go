//! FX38 — the chalkboard's INK: the cached board svg (`svg#cbsvg`, committed strokes) and the live
//! segments (`#cblive`: the stroke in flight + the strokes committed since the last fold). Split out
//! of `scene_build::chalk` for the 400-line guard.
use crate::kiosk::apps::chalk::{paint_color_themed, Chalk};
use crate::scene_build::keys::seg;
use crate::scene_build::{Builder, Rect};

/// `bandId(st)` (`:96`): a persistent stroke is its own group, else the fade bucket.
pub(crate) fn band(app: &Chalk, expires_at: i64, persistent: bool) -> usize {
    if persistent { return 0 }
    let left = expires_at - app.now_ms();
    if left > 43_200_000 { 1 } else if left > 21_600_000 { 2 } else { 3 }
}

/// The whole `svg#cbsvg` (`chalkboard.js:50,108,116`): four band groups in DOM order, one
/// `<polyline>` per stroke in BOARD coordinates, plus the stroke currently being drawn.
pub fn ink_svg(app: &Chalk, board: Rect) -> String {
    let fg = crate::scene_build::app_theme::Colors::basic().fg;
    ink_svg_themed(app, board, &fg)
}

/// One stroke's `<polyline>` (`chalkboard.js:118`): board coordinates, one decimal.
fn polyline(s: &crate::kiosk::apps::chalk::Stroke, fg: &str) -> String { polyline_sel(s, fg, false) }

/// FX38c: `#cbsvg .cb-selected{filter:drop-shadow(0 0 5px var(--accent));stroke-dasharray:10 7}`
/// (`chalkboard.css:9`) — a selected stroke paints dashed with the accent glow (`url(#cbsel)`).
fn polyline_sel(s: &crate::kiosk::apps::chalk::Stroke, fg: &str, sel: bool) -> String {
    // `makeStrokeNode` (`:108`) pads a one-point stroke to a 0.1 px segment
    // (`pts=[[x,y],[x+.1,y+.1]]`). Q64 (owner D51, DELIBERATE DELTA): SVG 1.1 §11.4 makes a
    // ZERO-LENGTH subpath with `stroke-linecap:round` the spec's round dot — a full disc of the
    // stroke width — so the one-point stroke now emits its point TWICE. The 0.1 px form only
    // LOOKED like a dot because its two round caps overlapped; a zero-length subpath is the
    // honest spelling and paints the same disc (resvg: 60 painted px either way for width 8).
    let pts: Vec<[f64; 2]> = if s.pts.len() == 1 { vec![s.pts[0], s.pts[0]] } else { s.pts.clone() };
    let pts: Vec<String> = pts.iter().map(|p| format!("{:.1},{:.1}", p[0], p[1])).collect();
    let op = if s.tool == "highlighter" { " opacity=\"0.32\"" } else { "" };
    let sel = if sel { " stroke-dasharray=\"10 7\" filter=\"url(#cbsel)\"" } else { "" };
    format!(
        "<polyline points=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"{}{} data-id=\"{}\"></polyline>",
        pts.join(" "), paint_color_themed(&s.color, fg), s.width(), op, sel, s.id)
}

/// FX38c: `makeFillNode` + `spanPath` (`:100-101`): one rect per span with a bleed, filled AND
/// stroked in the pen colour, at the fill's opacity. `.cb-fill.cb-selected` glows 6 px.
fn fill_node(s: &crate::kiosk::apps::chalk::Stroke, fg: &str, lite: bool, sel: bool) -> String {
    let mut d = String::new();
    for sp in &s.spans {
        let (y, x1, x2, h) = (sp[0], sp[1], sp[2], sp[3].max(0.5));
        let bleed = (h * 0.38).clamp(0.55, 1.6);
        let (yy, xx1, xx2, hh) = (y - bleed, x1 - bleed, x2 + bleed, h + bleed * 2.0);
        d.push_str(&format!("M{:.1} {:.1}H{:.1}V{:.1}H{:.1}Z", xx1, yy, xx2, yy + hh, xx1));
    }
    let col = paint_color_themed(&s.color, fg);
    let sel = if sel { " stroke-dasharray=\"10 7\" filter=\"url(#cbselfill)\"" } else { "" };
    format!(
        "<path d=\"{d}\" fill=\"{col}\" stroke=\"{col}\" stroke-width=\"{}\" stroke-linejoin=\"round\" stroke-linecap=\"round\" opacity=\"{}\"{sel} data-id=\"{}\"></path>",
        if lite { "0.6" } else { "0.8" }, s.fill_opacity(), s.id) // app.lite is always false now (D52)
}

/// The `<defs>` for a selection glow (CSS `drop-shadow(0 0 R)` is a Gaussian of σ = R/2).
fn sel_defs(accent: &str) -> String {
    format!("<defs><filter id=\"cbsel\" x=\"-50%\" y=\"-50%\" width=\"200%\" height=\"200%\"><feDropShadow dx=\"0\" dy=\"0\" stdDeviation=\"2.5\" flood-color=\"{accent}\"/></filter><filter id=\"cbselfill\" x=\"-50%\" y=\"-50%\" width=\"200%\" height=\"200%\"><feDropShadow dx=\"0\" dy=\"0\" stdDeviation=\"3\" flood-color=\"{accent}\"/></filter></defs>")
}

/// The four band groups' `<g id=… opacity=…>` wrappers, in DOM order (`chalkboard.js:108`).
const BAND_IDS: [&str; 4] = ["cb-persistent", "cb-band-0", "cb-band-1", "cb-band-2"];
const BAND_OPS: [&str; 4] = ["1", "1", "0.65", "0.38"];

/// The committed strokes' ink, cached across builds.
///
/// FX15 (2): `ink_svg_themed` used to re-emit EVERY polyline on every build, and a drag move
/// rebuilds the whole surface — at 200 strokes x 50 points the ink was 3.5 ms of a 3.7 ms move on
/// this rig (tens of ms on the device's Cortex-A53), which is exactly the "way too much lag …
/// difficult to actually draw" the owner reported. The four band bodies now live here, validated
/// by the committed stroke set; the stroke IN FLIGHT is appended per build, so a move costs O(its
/// own points).
///
/// The signature is `(strokes, points, live, minute)`: the first three catch a commit/an erase/a
/// clear/a fade-out, and the minute bucket catches a stroke whose FADE BAND (an hour-scale
/// threshold, [`band`]) crosses while nothing else changes — the ink then lands in the other
/// group, which is a different `<g opacity>`.
#[derive(Default)]
pub struct InkCache {
    sig: u64,
    groups: [String; 4],
    defs: String,
}

impl InkCache {
    /// Re-emit the committed strokes iff the set (or its bands) changed. `live` counts the strokes
    /// still inside their window — the ones that paint at all.
    ///
    /// FX38c: the signature HASHES every field the markup reads (id, tool, colour, width, points,
    /// spans, opacity, persistence, the fade band, the selection, theme colours): the old
    /// `(count, points, live, minute)` tuple missed an edit that changes none of those counts — a
    /// Pin moves a stroke between band groups — and served the stale markup.
    fn sync(&mut self, app: &Chalk, strokes: &[crate::kiosk::apps::chalk::Stroke], fg: &str, accent: &str) {
        use std::hash::{Hash, Hasher};
        let now = app.now_ms();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (fg, accent, app.selected, app.lite, strokes.len()).hash(&mut h);
        for s in strokes {
            (s.id, &s.tool, &s.color, s.w.to_bits(), s.persistent, band(app, s.expires_at, s.persistent), s.expires_at > now).hash(&mut h);
            s.opacity.map(f64::to_bits).hash(&mut h);
            for p in &s.pts { (p[0].to_bits(), p[1].to_bits()).hash(&mut h); }
            for sp in &s.spans { for v in sp { v.to_bits().hash(&mut h); } }
        }
        let sig = h.finish();
        if sig == self.sig && sig != 0 {
            return;
        }
        let mut fills: [String; 4] = Default::default();
        let mut bodies: [String; 4] = Default::default();
        let mut any_sel = false;
        for s in strokes {
            if (s.pts.is_empty() && s.spans.is_empty()) || (!s.persistent && s.expires_at <= now) {
                continue;
            }
            let b = band(app, s.expires_at, s.persistent);
            let sel = app.selected == Some(s.id);
            any_sel |= sel;
            // `redraw()` (`:116`): each band holds its FILLS first, then its lines.
            if s.tool == "fill" { fills[b].push_str(&fill_node(s, fg, app.lite, sel)) } else { bodies[b].push_str(&polyline_sel(s, fg, sel)) }
        }
        for i in 0..4 { fills[i].push_str(&bodies[i]); }
        self.groups = fills;
        self.defs = if any_sel { sel_defs(accent) } else { String::new() };
        self.sig = sig;
    }
}

/// The COMMITTED ink only (`svg#cbsvg`): stable for the whole life of a stroke in flight, so its
/// raster stays cached and a move never re-rasterizes the board.
pub fn committed_svg(app: &Chalk, board: Rect, fg: &str, accent: &str) -> String {
    let (w, h) = (board[2].max(1.0), board[3].max(1.0));
    let mut cache = app.ink_cache.borrow_mut();
    let settled = &app.strokes[..app.strokes.len() - app.pending().len()];
    cache.sync(app, settled, fg, accent);
    let mut body = String::with_capacity(320 + cache.defs.len() + cache.groups.iter().map(String::len).sum::<usize>());
    body.push_str(&cache.defs);
    for i in 0..4 {
        body.push_str("<g id=\"");
        body.push_str(BAND_IDS[i]);
        body.push_str("\" opacity=\"");
        body.push_str(BAND_OPS[i]);
        body.push_str("\">");
        body.push_str(&cache.groups[i]);
        body.push_str("</g>");
    }
    format!(
        "<svg id=\"cbsvg\" preserveAspectRatio=\"none\" viewBox=\"0 0 {:.0} {:.0}\" width=\"{:.0}\" height=\"{:.0}\" xmlns=\"http://www.w3.org/2000/svg\">{body}</svg>",
        w, h, w, h
    )
}

/// The stroke in flight as 1.5.26's `#cblive` canvas draws it (`chalkboard.js:119-121`,
/// `drawDot` `:79`): a dot of `max(1.2, width/2)` at the press, then ONE round-capped segment per
/// accepted move, each stroked on its own at `globalAlpha` (.32 highlighter) over the svg. Each
/// segment is its own tiny item, so its raster is cached the moment it is drawn and a move costs
/// O(one segment), not O(board + every stroke).
///
/// The strokes committed since the board svg was last folded (`Chalk::pending`) paint the same
/// way until the pen rests, so a release repaints only that stroke, never the board.
pub(crate) fn live_segments(b: &mut Builder, app: &Chalk, board: Rect, fg: &str, board_key: &str) {
    let key = format!("{board_key}>{}", seg("canvas", &[], Some("cblive"), 1));
    for s in app.pending() {
        if s.tool == "fill" || s.pts.is_empty() || (!s.persistent && s.expires_at <= app.now_ms()) { continue }
        let bop: f32 = BAND_OPS[band(app, s.expires_at, s.persistent)].parse().unwrap_or(1.0);
        stroke_segments(b, s, bop, board, fg, &format!("{key}~p{}", s.id));
    }
    if let Some(cur) = app.current().filter(|c| !c.pts.is_empty()) {
        stroke_segments(b, cur, 1.0, board, fg, &format!("{key}~live"));
    }
}

fn stroke_segments(b: &mut Builder, cur: &crate::kiosk::apps::chalk::Stroke, bop: f32, board: Rect, fg: &str, key: &str) {
    let w = cur.width();
    let col = paint_color_themed(&cur.color, fg);
    let op = bop * if cur.tool == "highlighter" { 0.32 } else { 1.0 };
    let pad = (w / 2.0).max(1.2) + 2.0;
    let pts = &cur.pts;
    let mut svg = String::with_capacity(256);
    for i in 0..pts.len() {
        use std::fmt::Write;
        let (a, c) = (if i == 0 { pts[0] } else { pts[i - 1] }, pts[i]);
        let x0 = (board[0] + a[0].min(c[0]) - pad).floor();
        let y0 = (board[1] + a[1].min(c[1]) - pad).floor();
        let x1 = (board[0] + a[0].max(c[0]) + pad).ceil();
        let y1 = (board[1] + a[1].max(c[1]) + pad).ceil();
        let (sw, sh) = (x1 - x0, y1 - y0);
        svg.clear();
        let _ = write!(svg, "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{sw}\" height=\"{sh}\" viewBox=\"{} {} {sw} {sh}\">", x0 - board[0], y0 - board[1]);
        let _ = if i == 0 {
            write!(svg, "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{col}\"/>", c[0], c[1], (w / 2.0).max(1.2))
        } else {
            write!(svg, "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{col}\" stroke-width=\"{w}\" stroke-linecap=\"round\"/>", a[0], a[1], c[0], c[1])
        };
        svg.push_str("</svg>");
        b.push_svg_op([x0, y0, sw, sh], &svg, op, &format!("{key}s{i}"));
    }
}

/// [`ink_svg`] under an ACTIVE theme: an `auto`-coloured stroke is `var(--fg)`, so the ink follows
/// the theme (`paint_color_themed`); every fixed pen colour stays as captured.
pub fn ink_svg_themed(app: &Chalk, board: Rect, fg: &str) -> String {
    // The LOGICAL ink (every committed stroke + the one in flight), for witnesses: a private cache
    // so it never disturbs the painted board svg's.
    let (w, h) = (board[2].max(1.0), board[3].max(1.0));
    let mut cache = InkCache::default();
    cache.sync(app, &app.strokes, fg, "");
    let live = app.current().filter(|c| !c.pts.is_empty()).map(|c| (band(app, c.expires_at, c.persistent), polyline(c, fg)));
    let mut body = String::with_capacity(64 + cache.groups.iter().map(String::len).sum::<usize>() + live.as_ref().map_or(0, |l| l.1.len()));
    for i in 0..4 {
        body.push_str("<g id=\"");
        body.push_str(BAND_IDS[i]);
        body.push_str("\" opacity=\"");
        body.push_str(BAND_OPS[i]);
        body.push_str("\">");
        body.push_str(&cache.groups[i]);
        if let Some((b, pl)) = &live
            && *b == i {
                body.push_str(pl);
            }
        body.push_str("</g>");
    }
    format!(
        "<svg id=\"cbsvg\" preserveAspectRatio=\"none\" viewBox=\"0 0 {:.0} {:.0}\" width=\"{:.0}\" height=\"{:.0}\" xmlns=\"http://www.w3.org/2000/svg\">{body}</svg>",
        w, h, w, h
    )
}
