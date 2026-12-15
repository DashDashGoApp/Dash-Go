//! Interaction geometry, read from the SCENE's own layout items.
//!
//! Both scene sources land here: a LIVE build (`scene_build::build_dashboard`) and the captured
//! fallback (`--scene`). Nothing reads the capture's JSON any more — the same `Scene` the
//! renderer paints is the layout of record:
//!
//! * a scroll region's viewport is the clip rect its owner's items share (the scroll container's
//!   own `overflow` box: the built calendar rows are clipped to the port, the agenda rows to
//!   `#agendalist`);
//! * its content height is the tallest *unclipped* layout bottom of those items (box rects and
//!   text glyph boxes; the Scene's painted `bbox` is clipped, the kind data is not);
//! * scrolling is a canvas translate of the region's items — no sticky headers, no per-band
//!   clipping, damage is the whole region rect. Approximate, and says so.
use std::sync::Arc;
use tiny_skia::Transform;

use crate::input::scroller::Scroller;
use crate::render::scene::Kind;
use crate::render::{Item, Scene, mapped_bbox};

struct Cand {
    name: &'static str,
    key: &'static str,
    /// The port's DIRECT-CHILD row boxes: their union IS the `scrollHeight` content
    /// (`.agday` blocks / `.wxday` rows). `None` = no list rows to anchor on (the calendar's
    /// grid keeps the every-item measure).
    row: Option<&'static str>,
    /// The port's OWN bottom padding, which WebKit's `scrollHeight` includes:
    /// `#agendalist{padding:4px 0 8px}` (sidebar-weather-messages.css:15). `#wx14` has none (:58).
    pad_b: f64,
}

/// The regions the loop scrolls, by owner-key substring. All three clamp hard at both ends:
/// WebKitGTK 2.52.6 has no bounce on any region (audit A-2, D37 Q4 resolved by removal).
/// The wx14 key carries the trailing `>` so it owns EXACTLY the `.wxday` rows and their kids:
/// the strip's own box (`div#wx14[1]`), its `::after` pane fade and the `#wxnow` block above
/// (a different id) all fall outside. 1.5.26 scrolls `#wx14` as a VERTICAL list
/// (sidebar-weather-messages.css:58 `overflow-y:auto;flex-direction:column`), and it is one of
/// the two idle-return list lanes (settings-idle-scroll.js:245 `["#agendalist","#wx14"]`).
const CANDS: [Cand; 3] = [
    Cand { name: "calendar", key: "div#calscroll", row: None, pad_b: 0.0 },
    Cand { name: "agenda", key: "section#agenda", row: Some("div.agday["), pad_b: AGENDA_PAD_B },
    Cand { name: "wx14", key: "div#wx14[1]>", row: Some("div.wxday["), pad_b: 0.0 },
];

/// `#agendalist{padding:4px 0 8px}` — the bottom padding is part of WebKit's scroll extent
/// (the top 4 px are already inside `agenda_geom`'s row origins).
const AGENDA_PAD_B: f64 = 8.0;

/// Scroll-region name -> the dashboard SECTION that owns the region's rows. Region names and
/// section names (`scene_build::sections::SECTIONS`) coincide 1:1 (`calendar`, `agenda`) EXCEPT
/// the forecast strip: the region is `wx14` (the `#wx14` scroll port) while the section that
/// rebuilds those rows is `weather`. The G2 layer flags MUST map through this — comparing raw
/// region names against the dirty section names never re-rasterizes the strip on a weather
/// arrival, so `paint_damage` keeps blitting the boot-time layer over the fresh rows and the
/// on-screen forecast freezes at the kiosk's boot day (the dev device, 2026-12-05).
pub fn section_of(region: &'static str) -> &'static str {
    match region {
        "wx14" => "weather",
        other => other,
    }
}

/// The per-region dirty flags for `layers::rebuild_partial`, from the names of the rebuilt
/// SECTIONS — the exact expression the frame loop's partial-refresh path
/// (`kiosk::refresh::Rfx::apply`) uses. Extracted as a pub fn so the regression test
/// (tests/refresh_sections.rs) bites the production mapping, not a copy of it.
pub fn layer_flags(dirty_sections: &[&str], regs: &[Region]) -> Vec<bool> {
    regs.iter().map(|g| dirty_sections.contains(&section_of(g.name))).collect()
}

pub struct Region {
    pub name: &'static str,
    pub owner: &'static str,
    /// viewport rect (x0, y0, x1, y1) in canvas px
    pub rect: [f32; 4],
    pub content_h: f64,
    pub scroller: Scroller,
}

pub fn contains(r: [f32; 4], x: f64, y: f64) -> bool {
    let (x, y) = (x as f32, y as f32);
    x >= r[0] && x < r[2] && y >= r[1] && y < r[3]
}

/// The frame's own clip (the union of every item's clip): the candidate that spans it is the
/// page, not a scroll port.
fn root_clip(items: &[Arc<Item>]) -> [f32; 4] {
    let mut r = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for it in items {
        r = [r[0].min(it.clip[0]), r[1].min(it.clip[1]), r[2].max(it.clip[2]), r[3].max(it.clip[3])];
    }
    if r[0] > r[2] { [0.0, 0.0, 0.0, 0.0] } else { r }
}

/// The clip rect most of the owner's items share (ties broken by first-seen order).
fn clip_rect(members: &[&Arc<Item>], root: [f32; 4]) -> Option<[f32; 4]> {
    let mut seen: Vec<([f32; 4], usize)> = Vec::new();
    for it in members {
        let r = it.clip;
        if r == root { continue; } // the page clip is not a scroll port
        match seen.iter_mut().find(|(k, _)| *k == r) {
            Some((_, n)) => *n += 1,
            None => seen.push((r, 1)),
        }
    }
    let mut best = seen.into_iter().max_by_key(|(_, n)| *n).map(|(r, _)| r);
    if best.is_none() {
        // A one-item region (nothing else clipped): fall back to the owner's painted bounds.
        let mut u = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for it in members {
            u = [u[0].min(it.bbox[0]), u[1].min(it.bbox[1]), u[2].max(it.bbox[2]), u[3].max(it.bbox[3])];
        }
        best = (u[0] <= u[2]).then_some(u);
    }
    best
}

/// The deepest painted edge of an item in *layout* coordinates (kind data, never the clipped
/// `bbox`): the box rect, the glyph boxes, or a value run's box.
pub fn layout_bottom(it: &Item) -> Option<f64> {
    match &it.kind {
        Kind::Box(b) => Some((b.r[1] + b.r[3]) as f64),
        Kind::Text(t) => t.glyphs.iter()
            .map(|g| (g.2 + g.4) as f64)
            .fold(None, |m: Option<f64>, b| Some(m.map_or(b, |m| m.max(b)))),
        Kind::Value(v) => Some((v.r[1] + v.r[3]) as f64),
        Kind::Svg(s) => Some((s.r[1] + s.r[3]) as f64),
        Kind::Img(i) => Some((i.r[1] + i.r[3]) as f64),
        Kind::Other => None,
    }
}

/// The deepest **row box** bottom of a list port: the direct-child rows (`.agday` blocks,
/// `.wxday` rows) whose stacked border boxes are exactly what WebKit's `scrollHeight` measures.
///
/// Descendants are deliberately NOT consulted. A list row's text child can clip its own
/// overflow (`#agendalist .agtitle{-webkit-line-clamp:2;overflow:hidden}`, `.wxday
/// .desc{max-height:2.35em;overflow:hidden}` — sidebar-weather-messages.css:27,68), so a 3rd
/// wrapped title line paints PAST the row box on screen while contributing NOTHING to the
/// scroll extent. Measuring glyph boxes let that overflow inflate `content_h`, and the region
/// then scrolled past its last row into a blank band (owner FB2: "scrolls past the available
/// data ... a blank portion without any data").
fn row_extent(members: &[&Arc<Item>], pat: &str) -> Option<f64> {
    members.iter()
        .filter(|it| it.owner.as_deref().is_some_and(|o| o.rsplit('>').next().unwrap_or(o).starts_with(pat)))
        .filter_map(|it| layout_bottom(it))
        .fold(None, |m: Option<f64>, b| Some(m.map_or(b, |m| m.max(b))))
}

/// Detect the scrollable regions in a scene, carrying `prev`'s scroll offsets over (clamped to
/// the new content height) so a rebuild keeps the user's place.
pub fn detect_scene(sc: &Scene, prev: &[Region]) -> Vec<Region> {
    let root = root_clip(&sc.items);
    let mut out = Vec::new();
    for c in CANDS.iter() {
        let members: Vec<&Arc<Item>> = sc.items.iter()
            .filter(|it| it.owner.as_deref().is_some_and(|o| o.contains(c.key)))
            .collect();
        if members.is_empty() { continue; }
        let Some(rect) = clip_rect(&members, root) else { continue; };
        let vh = (rect[3] - rect[1]) as f64;
        if vh <= 0.0 { continue; }
        // The port's content: a list measures its DIRECT-CHILD ROW boxes plus its own bottom
        // padding (WebKit's `scrollHeight`); anything else keeps the every-item measure.
        let every = members.iter().filter_map(|it| layout_bottom(it)).fold(rect[1] as f64, f64::max);
        let content_h = match c.row.and_then(|pat| row_extent(&members, pat)) {
            Some(bottom) => (bottom + c.pad_b - rect[1] as f64).max(vh),
            None => (every - rect[1] as f64).max(vh),
        };
        let mut scroller = Scroller::new(content_h, vh);
        if let Some(p) = prev.iter().find(|p| p.name == c.name) {
            let t = p.scroller.top();
            if t > 0.0 { scroller.scroll_to(t.min(scroller.max()), false); }
            // A data refresh mid-drag must not abort the gesture.
            scroller.resume(&p.scroller);
        }
        out.push(Region { name: c.name, owner: c.key, rect, content_h, scroller });
    }
    out
}

/// True when the item belongs to the region (its owner key carries the region's prefix).
pub fn owns(it: &Item, key: &str) -> bool {
    it.owner.as_deref().is_some_and(|o| o.contains(key))
}

/// Apply the region's scroll as a canvas translate of its items. Approximation: one translate
/// for every owned item and a whole-region damage rect, so a sticky header would move and a
/// scroll costs the full region repaint.
pub fn apply(region: &Region, base: &Scene, items: &mut [Arc<Item>]) {
    let top = region.scroller.top();
    for (i, it) in base.items.iter().enumerate() {
        if owns(it, region.owner) {
            items[i] = Arc::new(it.with_xf(Transform::from_translate(0.0, -top as f32)));
        }
    }
}

/// The rect to repaint after a scroll step: the region's viewport, clamped to the frame.
pub fn damage_rect(region: &Region, vp: [i32; 2]) -> Option<[i32; 4]> {
    rect_damage(region.rect, vp)
}

/// A canvas rect [x0, y0, x1, y1] as an integer damage rect clamped to the `vp` frame.
pub fn rect_damage(rect: [f32; 4], vp: [i32; 2]) -> Option<[i32; 4]> {
    int_rect([rect[0].floor() as i32, rect[1].floor() as i32, rect[2].ceil() as i32, rect[3].ceil() as i32], vp)
}

fn int_rect(r: [i32; 4], vp: [i32; 2]) -> Option<[i32; 4]> {
    let r = [r[0].max(0), r[1].max(0), r[2].min(vp[0]), r[3].min(vp[1])];
    (r[2] > r[0] && r[3] > r[1]).then_some(r)
}

/// The topmost item whose painted bounds contain the point; returns its owner key.
pub fn hit(sc: &Scene, x: f64, y: f64) -> Option<String> {
    sc.items.iter().rev()
        .filter(|it| it.opacity() > 0.02)
        .find(|it| contains(super::snapback::hit_rect(it), x, y))
        .and_then(|it| it.owner.clone())
}

#[path = "regions_clock.rs"]
mod regions_clock;
pub use regions_clock::{clock_runs, Clock};
