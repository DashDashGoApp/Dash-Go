//! F3g-popscroll — the overlay panel's INTERNAL SCROLL: the `#popbody` box model the WebKit
//! spec declares (`popups-alerts-maps.css:14` `#pop{max-height:82vh;min-height:0;overflow-y:auto;
//! overscroll-behavior:contain}`, `day-timeline-popup.css:9-15` `#pop.daytimelinepop
//! #popbody{flex:1 1 auto;min-height:0;overflow-y:auto;overscroll-behavior:contain}`,
//! `popups-alerts-maps.css:280` `#pop.weatherpop{max-height:86vh}`).
//!
//! The panel clamps; the BODY scrolls; the scrollbar is invisible (`scrollbar-width:none`); and
//! `overscroll-behavior:contain` means a drag past either end does NOT chain to the page behind.
//! On the panel the missing piece was the last clause's counterpart — the body had a fixed
//! `scrollTop` (the initial anchor the layout bakes in) and nothing could move it, so a day with
//! more cards than 88vh showed a half card at the bottom edge and no way to reach it.
//!
//! ## How a scroll becomes pixels
//! Surfaces are prebuilt display lists (`scene_build::popup_day`), and their content is built
//! ONCE with the layout's own initial anchor baked in (`layout::day_boxes`/`list_boxes` `scroll`).
//! A scroll is therefore a TRANSLATION of the content subtree — exactly what WebKit does to the
//! scrolled contents layer — applied when the slot composes:
//!
//! * only items whose owner path runs THROUGH the scrolled content key move (`#popbody`'s sticky
//!   `.dt-viewbar`/toggle, the panel, `#pophead` and `#popclose` stay fixed — in WebKit they are
//!   either outside the scroller or `position:sticky`);
//! * every moved item keeps its clip, which IS the body's port rect: content can never paint
//!   outside `#popbody`, and a card half past the panel's lower edge is clipped exactly there;
//! * the offset is clamped to `[0, scrollHeight - clientHeight]` (`Element::scrollTop`'s own
//!   clamp), so neither end can be overrun and the overscroll never chains.
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use crate::render::scene::{Item, Kind};
#[path = "popscroll_aux.rs"]
mod popscroll_aux;
pub use popscroll_aux::{clip_debug, plan_debug};
use popscroll_aux::content_cols;
#[path = "popscroll_memo.rs"]
mod popscroll_memo;

/// One surface's scroll root: the `#popbody` port, its content height, the offset the built items
/// already encode, the live `scrollTop`, and the owner-key prefix of the scrolled content.
#[derive(Clone, Debug)]
pub struct ScrollBox {
    /// `#popbody` client box `[x, y, w, h]`, screen px — the paint clip AND the touch port.
    pub body: [f32; 4],
    /// `#popbody` scrollHeight in px (content + padding, the number `scrollTop` clamps against).
    pub content_h: f32,
    /// The scroll offset the built items were laid out at (`scroll_initial`, `day-popup.js:112`).
    pub base: f32,
    /// The live `scrollTop`.
    pub offset: f32,
    /// Owner path of the scrolled content; items below it translate, everything else is chrome.
    pub key: String,
}

impl ScrollBox {
    /// `scrollHeight - clientHeight` (never negative: a short panel does not scroll).
    pub fn max(&self) -> f32 { (self.content_h - self.body[3]).max(0.0) }

    /// Px the built content moves: `painted y = built y + dy` (negative = content moved UP, i.e.
    /// `scrollTop` grew past the build's own offset).
    pub fn dy(&self) -> f32 { self.base - self.offset }

    /// `scrollTop = v`, clamped to the element's extents. True when the picture changed.
    pub fn set(&mut self, v: f32) -> bool {
        if !v.is_finite() { return false; }
        let v = v.clamp(0.0, self.max());
        if (v - self.offset).abs() < 0.01 { return false; }
        self.offset = v;
        true
    }

    /// `scrollTop += d` — a wheel notch or a drag delta.
    pub fn scroll_by(&mut self, d: f32) -> bool { self.set(self.offset + d) }

    /// Is the point inside the scroll port (`#popbody`'s border box)?
    pub fn hits(&self, x: f64, y: f64) -> bool {
        let [bx, by, bw, bh] = self.body;
        x >= bx as f64 && x < (bx + bw) as f64 && y >= by as f64 && y < (by + bh) as f64
    }
}

/// The composed display list for `scroll`: the content subtree translated, everything else shared.
/// An unscrolled box (or a short panel) returns the SAME `Arc`s — the frame stays byte-identical.
pub fn painted(items: &[Arc<Item>], scroll: Option<&ScrollBox>) -> Vec<Arc<Item>> {
    let Some(s) = scroll else { return items.to_vec() };
    let dy = s.dy();
    if dy.abs() < 0.01 { return items.to_vec() }
    popscroll_memo::painted_shifted(items, s, dy, |it| shift(it, dy, s.body))
}

/// FX27 — THE TEXTURE SHIFT. A scroll step translates the scrolled content subtree and nothing
/// else, so the port's pixels are the SAME PICTURE one integer row down. `shift_rows` performs that
/// move in place, and [`fixed_damage`] names the pixels the move cannot carry (the port's
/// non-translated chrome and the rows the move vacates) — so a step costs one band, not the port.
/// This is only sound for an INTEGER dy: a fractional offset moves every item by a subpixel amount,
/// which changes every antialiased edge, and then the port must be re-rastered.
///
/// `#popbody`'s port as the integer rows a shift may CARRY, clipped to the viewport.
///
/// FX27e (Q53): only rows the port covers WHOLE. Its vertical edges are fractional
/// (`192.59375` at 1024x600 — `popup_weather_scroll::geom` derives them from the layout), and a
/// row the port covers only partly is a composite: 41 % content, 59 % whatever paints under it.
/// A row move writes 100 % of a row, so it would replace that blend with paint — the FIRST
/// divergent row of the defect. [`port_partial`] returns such rows as damage to repaint.
pub fn port_rect(s: &ScrollBox, vp: [i32; 2]) -> [i32; 4] {
    let [x, y, w, h] = s.body;
    [x.floor().max(0.0) as i32, y.ceil().max(0.0) as i32, (x + w).ceil().min(vp[0] as f32) as i32, (y + h).floor().min(vp[1] as f32) as i32]
}

/// FX27e: the port rows a shift may not carry — its fractional edges, repainted as fixed chrome.
pub fn port_partial(s: &ScrollBox, vp: [i32; 2]) -> Vec<[i32; 4]> {
    let [_, y, _, h] = s.body;
    let p = port_rect(s, vp);
    let (x0, x1) = (p[0], p[2]);
    if x1 <= x0 {
        return Vec::new();
    }
    let mut v = Vec::new();
    for e in [y, y + h] {
        if e.fract() == 0.0 {
            continue;
        }
        let r = [x0, e.floor().max(0.0) as i32, x1, e.ceil().min(vp[1] as f32) as i32];
        if r[3] > r[1] {
            v.push(r);
        }
    }
    v
}


/// Move the frame's `port` rows `s` px down the screen (negative = up), the translation a scroll
/// step of `s` px makes. `s` is clamped away from 0 and from the port's own height: at |s| >= h the
/// port is entirely new content and the caller must repaint it whole.
pub fn shift_rows(pm: &mut tiny_skia::Pixmap, port: [i32; 4], s: i32) {
    let stride = pm.width() as usize;
    let (x0, x1) = (port[0].max(0) as usize, port[2].min(pm.width() as i32).max(0) as usize);
    let (y0, y1) = (port[1].max(0) as usize, port[3].max(0) as usize);
    let n = s.unsigned_abs() as usize;
    if s == 0 || x1 <= x0 || y1 <= y0 || n >= y1 - y0 { return }
    let row = (x1 - x0) * 4;
    let d = pm.data_mut();
    let at = |y: usize| (y * stride + x0) * 4;
    if s < 0 {
        // content moved UP: row y takes row y + n (copy downwards-to-upwards, no overlap hazard)
        for y in y0..y1 - n { let (dst, src) = (at(y), at(y + n)); d.copy_within(src..src + row, dst); }
    } else {
        // content moved DOWN: row y takes row y - n (walk from the bottom, source untouched)
        for y in (y0 + n..y1).rev() { let (dst, src) = (at(y), at(y - n)); d.copy_within(src..src + row, dst); }
    }
}

/// Rows past the vacated band that a shift repairs with it: the last card of a scrolled list can
/// have its own `overflow:hidden` bottom edge a few rows above the band, where the pixels are not a
/// pure translation (measured on the weather hourly list: 14 rows).
const SHIFT_MARGIN: i32 = 16;

/// The port's pixels a shift cannot carry, in paint order: every item that does NOT belong to the
/// scrolled subtree stays where it is, so the rows under it were wrongly moved. A flat-fill `Box`
/// only paints off that colour inside the port — its border/radius/shadow reach is an EDGE RING,
/// all that needs repainting (measured: 2.7 % of the port). `None` = an item a shift cannot model
/// (gradient background, inset shadow): the caller keeps the full repaint.
pub fn fixed_damage(items: &[std::sync::Arc<Item>], key: &str, port: [i32; 4]) -> Option<Vec<[i32; 4]>> {
    let prefix = format!("{key}>");
    let meets = |b: [f32; 4]| b[2] > port[0] as f32 && b[0] < port[2] as f32 && b[3] > port[1] as f32 && b[1] < port[3] as f32;
    let mut out = Vec::new();
    for it in items {
        if it.owner.as_deref().is_some_and(|o| o.starts_with(&prefix)) || !meets(it.bbox) { continue }
        match &it.kind {
            Kind::Box(b) => out.extend(box_ring(b, port)?),
            // a fixed run / raster / value does not move: repaint the rows it covers
            _ => { if let Some(r) = clip_to(it.bbox, port) { out.push(r) } }
        }
    }
    Some(out)
}

/// The edge ring of a box inside `port`, or no rects when the port sits well inside the box (its
/// flat fill is then uniform and a shift a no-op). `None` = not modellable.
fn box_ring(b: &crate::render::scene::BoxItem, port: [i32; 4]) -> Option<Vec<[i32; 4]>> {
    if !b.bgi.is_empty() || b.shadows.iter().any(|s| s.inset) { return None }
    let r = [b.r[0], b.r[1], b.r[0] + b.r[2], b.r[1] + b.r[3]];
    let rad = b.rad.iter().fold(0.0f32, |m, v| m.max(*v));
    let bw = (0..4usize).filter(|i| b.bs_on[*i]).map(|i| b.bw[i]).fold(0.0f32, f32::max);
    let inside_box = port[0] as f32 >= r[0] && port[1] as f32 >= r[1] && port[2] as f32 <= r[2] && port[3] as f32 <= r[3];
    // an OUTER shadow paints outside the border box only, so it reaches the port only when the port
    // is not inside the box; an inset one (rejected above) would paint over the fill.
    let reach = if inside_box { 0.0 } else { b.shadows.iter().map(|s| s.g[2] + s.g[3].abs()).fold(0.0f32, f32::max) };
    let t = (rad + bw + reach).ceil() + 1.0;
    if port[0] as f32 >= r[0] + t && port[1] as f32 >= r[1] + t && port[2] as f32 <= r[2] - t && port[3] as f32 <= r[3] - t {
        return Some(Vec::new()); // the port sees nothing but the flat fill
    }
    // Only the HORIZONTAL edges are non-uniform: a vertical border line and a vertical radius arc
    // hold the same pixels in every row, so a vertical shift cannot change them. The two horizontal
    // strips carry both (a horizontal border line, and the corner arcs, which lie within `t` of the
    // top/bottom edge). Emitting the vertical edges too would merge with the band into the whole
    // port and buy nothing (measured: the strips are 3.0 % of the port, the full ring 6 %).
    let e = [r[0].floor() as i32, r[1].floor() as i32, r[2].ceil() as i32, r[3].ceil() as i32];
    let t = t as i32;
    let v = vec![[e[0], e[1], e[2], e[1] + t], [e[0], e[3] - t, e[2], e[3]]];
    Some(v.into_iter().filter(|x| x[2] > x[0] && x[3] > x[1]).filter_map(|x| clip_to_ints(x, port)).collect())
}

/// An item bbox clipped to an integer rect (None when they miss).
fn clip_to(b: [f32; 4], port: [i32; 4]) -> Option<[i32; 4]> {
    clip_to_ints([b[0].floor() as i32, b[1].floor() as i32, b[2].ceil() as i32, b[3].ceil() as i32], port)
}
fn clip_to_ints(a: [i32; 4], port: [i32; 4]) -> Option<[i32; 4]> {
    let r = [a[0].max(port[0]), a[1].max(port[1]), a[2].min(port[2]), a[3].min(port[3])];
    (r[2] > r[0] && r[3] > r[1]).then_some(r)
}

/// FX27 — the paint record of the body port: the unshifted build the frame's port pixels were
/// painted from (their hashes) and the `scrollTop` those pixels encode. Interior-mutable because
/// the recorder is the paint path (`overpaint::repaint_over`, which only borrows the surface), and
/// `NaN` means "untrusted" — a content swap or a paint that did not cover the port disarms the
/// texture shift until a paint that does cover it re-arms.
#[derive(Default)]
pub struct PaintRec {
    ids: std::cell::RefCell<Vec<u64>>,
    off: std::cell::Cell<f32>,
}

impl PaintRec {
    /// The `scrollTop` the frame's port pixels show; `NaN` = no usable record.
    pub fn off(&self) -> f32 { self.off.get() }
    /// Claim the port pixels were just painted from `items` at `off`.
    pub fn note(&self, items: &[Arc<Item>], off: f32) {
        let ids: Vec<u64> = items.iter().map(|it| it.hash).collect();
        *self.ids.borrow_mut() = ids;
        self.off.set(off);
    }
    /// Disarm (a content swap, an unknown paint): the next shift must fall back to a full repaint.
    pub fn clear(&self) { self.ids.borrow_mut().clear(); self.off.set(f32::NAN); }
    /// Same unshifted build as the record's?
    pub fn same(&self, items: &[Arc<Item>]) -> bool {
        let ids = self.ids.borrow();
        ids.len() == items.len() && ids.iter().zip(items).all(|(h, it)| *h == it.hash)
    }
}

/// FX27c: is the texture shift on for this process? **Default ON.** The lever is byte-exact against
/// a full paint on every step of `tests/fx27_scroll_shift.rs` (both arms, including a fractional
/// step), so the row-translation step is the shipped path.
///
/// The old full-port repaint is kept as the ORACLE, not deleted: `DASHGO_FX27_OFF=1` (or
/// `DASHGO_FX27_SHIFT=0|off|false|reference`) forces it, which is how the equivalence gate proves
/// the two paths agree and how a suspect frame can be re-shot the pre-FX27 way.
pub fn shift_enabled() -> bool {
    // FX45: read once (it was two env lookups under the process env lock on every frame a scroll
    // surface was open); the knob is a launch-time A/B, never changed while running.
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        if std::env::var("DASHGO_FX27_OFF").is_ok_and(|v| !matches!(v.as_str(), "0" | "off" | "false" | "")) {
            return false;
        }
        match std::env::var("DASHGO_FX27_SHIFT") {
            Ok(v) => !matches!(v.as_str(), "0" | "off" | "false" | "reference" | ""),
            Err(_) => true,
        }
    })
}

/// FX27 — the texture-shift step: `Some((port, damage))` when the frame's body port can be moved by
/// an INTEGER dy instead of re-rastered, `None` when the caller must repaint the port (the first
/// step, a fractional offset, a content change, or chrome a shift cannot model).
///
/// `port` is the window the move actually CARRIES — the body port minus the rows that must be
/// repainted anyway (the vacated band, and any fixed chrome that sits inside the port). The damage
/// is exactly those rows plus the chrome, all of it OUTSIDE `port`, so the frame's ordinary damage
/// path paints it from the composed scene: the same base paint, region blit and surface pass a full
/// repaint would run. That is what makes a shifted frame byte-identical to a full one — repairing
/// the band from `repaint(composed)` instead painted a directly-rastered dashboard under the panel's
/// translucent bottom corners where a full paint shows the blitted layer (1,529 px, FX27b).
pub fn shift_plan(o: &crate::kiosk::overlay::Overlay, vp: [i32; 2], pinned: &[[i32; 4]]) -> Option<(Vec<[i32; 4]>, Vec<[i32; 4]>)> {
    let sb = o.scroll()?;
    let port = port_rect(sb, vp);
    if port[2] <= port[0] || port[3] <= port[1] { return None }
    let off = o.paint_rec().off();
    if !off.is_finite() || !o.paint_rec().same(o.items()) { return None }
    let d = off - sb.offset; // px the content moves (positive = down)
    if (d - d.round()).abs() > 1e-4 { return None }
    let s = d.round() as i32;
    let n = s.unsigned_abs() as i32;
    if s == 0 || n >= port[3] - port[1] { return None }
    let fixed = fixed_damage(o.items(), &sb.key, port)?;
    // The rows a shift cannot carry: the port's fixed chrome, and the screen-pinned overlays whose
    // composite does not move (a fade or the snapback button painted over the port).
    let mut block: Vec<[i32; 4]> = fixed;
    block.extend(port_partial(sb, vp)); // FX27e (Q53): fractional edge rows, repainted not moved
    block.extend(pinned.iter().filter(|p| p[2] > port[0] && p[0] < port[2] && p[3] > port[1] && p[1] < port[3]).copied());
    // Every blocking rect is a horizontal strip of the port: sweep them into row windows.
    let mut rows: Vec<[i32; 4]> = block.clone();
    rows.sort_by_key(|r| r[1]);
    let mut wins: Vec<(i32, i32)> = Vec::new();
    let mut top = port[1];
    for r in &rows {
        if r[1] > top && r[3] > top { wins.push((top, r[1].min(port[3]))); }
        top = top.max(r[3]);
        if top >= port[3] { break }
    }
    if top < port[3] { wins.push((top, port[3])); }
    // The vacated band comes off the moving end of the port.
    if s < 0 { if let Some(w) = wins.last_mut() { w.1 = (w.1 + s - SHIFT_MARGIN).max(w.0); } }
    else if let Some(w) = wins.first_mut() { w.0 = (w.0 + s + SHIFT_MARGIN).min(w.1); }
    // FX27e (Q53): a step carries the CONTENT columns only; the padding columns are damage.
    let cols = content_cols(o.items(), &sb.key, port);
    let keep: Vec<[i32; 4]> = wins.iter().filter(|w| w.1 > w.0).map(|w| [cols[0], w.0, cols[2], w.1]).collect();
    if keep.is_empty() { return None }
    let moved: i64 = keep.iter().map(|r| (r[3] - r[1]) as i64).sum();
    if moved < n as i64 * 2 { return None } // less than two steps of carry: not a win
    // Row strips are clipped to the content columns (the bands cover the rest). The bands are
    // pushed AFTER the merge: merging a full-height strip with row strips fills the whole port,
    // the very repaint a shift avoids (the area guard would then reject every step).
    let mut damage: Vec<[i32; 4]> = block.iter().filter_map(|r| clip_to_ints(*r, cols)).collect();
    damage = crate::render::damage::merge(damage, 8);
    let [_, body_y, _, body_h] = sb.body;
    let (by, bb) = (body_y.floor().max(0.0) as i32, (body_y + body_h).ceil().min(vp[1] as f32) as i32);
    if cols[0] > port[0] { damage.push([port[0], by, cols[0], bb]) }
    if cols[2] < port[2] { damage.push([cols[2], by, port[2], bb]) }
    damage.retain(|r| r[2] > r[0] && r[3] > r[1]);
    let port_area = (port[2] - port[0]) as i64 * (port[3] - port[1]) as i64;
    let area: i64 = damage.iter().map(|r| (r[2] - r[0]) as i64 * (r[3] - r[1]) as i64).sum();
    if area * 2 >= port_area { return None }
    Some((keep, damage))
}



/// An item's own painted extent `[x0, y0, x1, y1]` from its geometry (shadow reach included for a
/// box, glyph boxes padded for a run — the same pad `Builder::push_text` uses).
fn extent(kind: &Kind) -> [f32; 4] {
    const SHADOW: f32 = 65.0; // `0 16px 60px`: blur 60 + 1.5 · spread 0 + 4 (Builder's own reach)
    match kind {
        Kind::Box(b) => [b.r[0] - SHADOW, b.r[1] - SHADOW, b.r[0] + b.r[2] + SHADOW, b.r[1] + b.r[3] + SHADOW],
        Kind::Text(t) => {
            let mut u = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            for &(_, x, y, w, h) in &t.glyphs {
                u = [u[0].min(x - 8.0), u[1].min(y - 8.0), u[2].max(x + w + 8.0), u[3].max(y + h + 8.0)];
            }
            if u[0] > u[2] { [0.0; 4] } else { u }
        }
        Kind::Svg(s) => [s.r[0], s.r[1], s.r[0] + s.r[2], s.r[1] + s.r[3]],
        Kind::Img(i) => [i.r[0], i.r[1], i.r[0] + i.r[2], i.r[1] + i.r[3]],
        Kind::Value(v) => [v.r[0], v.r[1], v.r[0] + v.r[2], v.r[1] + v.r[3]],
        Kind::Other => [0.0; 4],
    }
}

/// One content item moved by `dy` and re-bboxed inside the port. The clip is LEFT ALONE (it is
/// the port); only the geometry and the damage bounds move, and the hash is re-keyed because the
/// painter caches placed text runs by hash (the clip is baked into the cached run).
fn shift(it: &Item, dy: f32, body: [f32; 4]) -> Item {
    let mut kind = it.kind.clone();
    match &mut kind {
        Kind::Box(b) => b.r[1] += dy,
        Kind::Text(t) => for g in &mut t.glyphs { g.2 += dy; },
        Kind::Svg(s) => s.r[1] += dy,
        Kind::Img(i) => i.r[1] += dy,
        Kind::Value(v) => v.r[1] += dy,
        Kind::Other => {}
    }
    // The build clipped the SOURCE bbox to the port, so a card that sat entirely below the fold
    // carries an empty (even inverted) bbox — shifting it could never recover the pixels. The
    // moved item's damage bounds are therefore taken from its own GEOMETRY, then clipped to the
    // port. They are deliberately generous (a box keeps its shadow's reach): a bbox is a cull/damage
    // hint, and too large only repaints more.
    //
    // FX27c: `extent` reads the SHIFTED `kind`, so `dy` is already in `e` — adding it again put
    // every moved item's bbox one step ABOVE the ink it describes (a 49 px row pitch, 24 px step:
    // the hourly icons' bbox bottom sat 5 px above the band a shift repairs). A bbox is allowed to
    // be too large, never too small: every cull in the kiosk (damage.rs `repaint`,
    // overpaint.rs `window_paint`, `diff_damage`) drops an item whose bbox misses its rect, so a
    // bbox above its ink silently loses pixels — that was FX27's last 98 px.
    let e = extent(&kind);
    // FX22: an item scrolled ENTIRELY out of the port used to keep `y1.max(y0)` with `y0` already
    // past the port's bottom — a zero-height bbox a few px BELOW the port. That is invisible while
    // the frame is repainted whole, but it is what a presented-scene damage diff would then paint:
    // the bbox must never leave the port (the clip already guarantees nothing paints there).
    let bottom = body[1] + body[3];
    let y0 = e[1].max(body[1]).min(bottom);
    let y1 = e[3].min(bottom).max(y0);
    let bbox = [e[0].max(body[0]), y0, e[2].min(body[0] + body[2]), y1];
    let clip = moved_clip(it, dy, body);
    let mut h = DefaultHasher::new();
    it.hash.hash(&mut h);
    dy.to_bits().hash(&mut h);
    Item { hash: h.finish(), bbox, op: it.op, clip, clip_c: None, cy: None, kind, xf: it.xf, gop: it.gop, owner: it.owner.clone() }
}

/// FX104: the clip a moved item paints under. Inside a scroll PORT (`push_clip_port`, the day
/// popup's `#popbody`) the clips nested in the content live in `Item::clip_c` (screen space at the
/// build offset) and move by `dy`; only the port (`body`) stays put, and x never moves.
/// No port (`clip_c == None`): the old rule, the clip IS the port.
fn moved_clip(it: &Item, dy: f32, body: [f32; 4]) -> [f32; 4] {
    let Some(c) = it.clip_c else { return it.clip };
    let (top, bottom) = (body[1], body[1] + body[3]);
    let y0 = ((c[1] + dy as f64) as f32).max(top);
    let y1 = ((c[3] + dy as f64) as f32).min(bottom);
    [it.clip[0], y0, it.clip[2], y1]
}
