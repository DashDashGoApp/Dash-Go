//! FX26f — the console page's SCROLL-ONLY notch: a wheel step on a settled page moves `scrollTop`
//! and re-places the page's items in place. No console build.
//!
//! 1.5.26 leaves the whole thing to WebKit: `#ctrlmain .ctrlpage.show` is
//! `flex:1 1 auto;overflow-y:auto;padding-right:4px;padding-left:14px;scrollbar-gutter:stable`
//! (`layout.css:62-78`), so a wheel notch is a compositor scroll — the DOM is untouched and no
//! layout runs. The native console rebuilt the entire page (`control::build`, ~11 ms on the rig,
//! FX16's table) for every notch, and the bottom-of-page clamp paid the same.
//!
//! ## What a notch may touch
//! The painter places the page's content at `page[1] + 12.0 - spec.scroll` (`control.rs:330,341`), so
//! a new offset moves EVERY page-owned item by the same `-dy` and nothing else moves: the rail, the
//! panel, the header, the keyboard and the Quick-visibility popup all sit outside the page's clip.
//!
//! The shift is a COORDINATE move, not a canvas transform: `Item::xf` makes the renderer composite a
//! group layer (`render/mod.rs:266-278`), which is not byte-identical where items overlap (each item
//! composites against a transparent layer, then the layer blends once) and costs an offscreen pixmap.
//! Shifting the geometry keeps one plain paint per item — the same items, one offset lower.
//!
//! FX26n — a page's hit bank is stored WHOLE (`scene_build::control_hits::PageHits`): the notch moves
//! it, its card frames and its visible view with the content, so the rects of what was below the fold
//! EXIST after a shift and the visible set is re-derived from the port instead of rebuilt. A page
//! banked by a build only ever described what was on screen then, which is exactly why FX26f's
//! measured notch (`0 differing bytes`, zero builds) could not ship: the shifted page's hit table was
//! the old one. The same call is what makes `focusCtrlSection`'s scroll (a card toggle) and
//! `showOSKFor`'s centre-scroll ride their own build instead of paying a second one.
//!
//! FX26r — the same shift answers a BUILD's clamp. A card that collapses can leave the carried
//! `scrollTop` past the new `scrollHeight`; WebKit clamps it inside the same layout pass, so the
//! console moves the page it just built by that delta instead of building it a second time
//! ([`Session::clamp_page`]). With that, every normal console interaction costs at most one build.
//!
//! The port clip stays where it is (it is the scroller, not the content), and nested sub-clips move
//! with their content because they are re-derived from the moved geometry by the painter's own rules
//! — nothing here re-clips an item, which is why a moved item's bbox is recomputed from its GEOMETRY
//! rather than shifted (a box built entirely below the fold carries an empty bbox: shifting that
//! would damage nothing when it slides into view — the FX27 lesson).
use std::cell::Cell;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use crate::render::scene::{Item, Kind};
use crate::render::Replay;
use crate::scene_build::hit::Hit;
use crate::scene_build::reanchor;
use crate::scene_build::Rect;

use super::app_route::Session;
use super::apps::control::Tab;

// FX26f: how many console builds THIS THREAD has run (`rebuild_control_once`).
//
// A tap, a notch and a press-clear are supposed to be cheap: the gates that prove it read this
// through the real `kiosk::run` loop, which owns the `Session` and so cannot be asked directly. One
// relaxed add per build is the whole cost.
//
// FX26p: the counter is PER THREAD, not process-wide. `cargo test` runs one test file's tests in
// parallel threads, and a gate that reads a delta across two of its own frames was counting a
// SIBLING test's console build when the scheduler interleaved them (`control_press_loop`'s
// 120 ms clear gate flaked 2 of 10 runs under load: "19 -> 20 builds" with nothing built on that
// thread). Production has exactly one loop thread, so nothing about what the counter means there
// changes; the observation a gate makes is simply no longer shared with its neighbours.
thread_local! {
    static BUILDS: Cell<u64> = const { Cell::new(0) };
}

/// Count one console build on this thread (see [`builds`]).
pub fn note_build() {
    BUILDS.with(|b| b.set(b.get() + 1));
}

/// This thread's console build count (see [`note_build`]).
pub fn builds() -> u64 {
    BUILDS.with(|b| b.get())
}

impl Session {
    /// A wheel notch over the console page: `scrollTop += ±120`, clamped to
    /// `scrollHeight - clientHeight` (`#ctrlmain .ctrlpage.show` is the scroller, `layout.css:62-78`).
    ///
    /// FX26n: the notch re-places the page ([`Self::repage`]) instead of rebuilding the console. True
    /// = the picture moved (`on_input` re-opens the surface, the loop's diff damages every changed row).
    pub fn wheel_control(&mut self, up: bool, rp: &mut Replay) -> bool {
        let _ = rp;
        let max = self.control_build.as_ref().map(|b| b.max_scroll()).unwrap_or(0.0);
        let Some(c) = self.control.as_mut() else { return false };
        // FX63-2: a wheel over the page is the second input 1.5.26's `scrollRootState` counts
        // (`settings-scroll-lifecycle.js:16`) — recorded even when the offset is already clamped,
        // because the listener fires before the scroller does.
        c.input_epoch += 1;
        let next = (c.scroll + if up { -120.0 } else { 120.0 }).clamp(0.0, max);
        if (next - c.scroll).abs() < 0.01 {
            return false;
        }
        // `dy` is the px the CONTENT moves: a scroll down (offset +120) moves it up 120.
        let dy = c.scroll - next;
        c.scroll = next;
        self.repage(dy);
        true
    }

    /// FX63-2 — a pointer press ON THE PAGE bumps `scrollRootState(page,"control-page").inputEpoch`
    /// (`settings-scroll-lifecycle.js:12-18`: `pointerdown`/`touchstart`, passive). 1.5.26 reads the
    /// count inside `focusCtrlSection`'s `ctrlAfterPaint` callback (`control-navigation.js:115,118`)
    /// and RETURNS without scrolling when it moved — "user began scrolling; never fight it". The
    /// press that opens a card is counted BEFORE the toggle reads it, so a card's own tap never
    /// cancels its own focus scroll; a press or notch AFTER it does.
    pub(crate) fn mark_page_input(&mut self, x: f64, y: f64) {
        let Some(cb) = self.control_build.as_ref() else { return };
        let p = cb.page;
        if x < p[0] || x >= p[0] + p[2] || y < p[1] || y >= p[1] + p[3] {
            return;
        }
        if let Some(c) = self.control.as_mut() {
            c.input_epoch += 1;
        }
    }

    /// FX63-1 — the open card whose body is still owed to a read in flight, with the frame it had
    /// BEFORE the answer's rebuild: what `focus_opened_card` must be re-run on once the body is on
    /// screen (the adopt's own rebuild is the deferred step, `control_route_lane`).
    ///
    /// FX63-2: `None` when the page's input epoch moved since the toggle (`focusCtrlSection`'s
    /// `:118` guard) — the household has pressed or scrolled since, so the body landing must not
    /// yank the page away from them.
    pub(crate) fn owed_card(&self) -> Option<(String, [f64; 4])> {
        let c = self.control.as_ref()?;
        if c.input_epoch != c.focus_epoch {
            return None;
        }
        let tag = match c.tab {
            Tab::Settings => {
                let st = c.settingspage.as_ref()?;
                let idx = st.open.filter(|i| st.is_owed(*i))?;
                format!("sec:{idx}")
            }
            // FX63-1: the Display page's cards carry the page prefix in their tag
            // (`scene_build/control_display.rs` passes `display:{i}` to `control_overview::section`).
            Tab::Display => {
                let st = c.display.as_ref()?;
                let idx = c.display_open.filter(|i| st.is_owed(*i))?;
                format!("sec:display:{idx}")
            }
            _ => return None,
        };
        let cb = self.control_build.as_ref()?;
        let r = *cb.cards.iter().find(|(t, _)| *t == tag).map(|(_, r)| r)?;
        Some((tag, r))
    }

    /// FX26r — a BUILD's post-clamp as a re-place: `#ctrlmain .ctrlpage.show`'s `scrollTop` cannot
    /// exceed `scrollHeight - clientHeight` (`layout.css:62-78`), and WebKit clamps it on the SAME
    /// layout pass that shrank the page — the scroller moves, nothing re-renders.
    ///
    /// The build that just ran painted the page at the OLD offset, so the clamp is exactly a
    /// translation of the page body by the delta the offset lost (the content moves DOWN when the
    /// offset shrinks) — the same coordinate move a wheel notch makes ([`Self::repage`]). This used
    /// to be a SECOND full build: opening `sec:health` over an open `sec:status` collapses the
    /// taller status body, the carried offset then sits past the new `scrollHeight`, and one tap
    /// paid 2 builds (FX26p's Q56, the last two-build console interaction).
    ///
    /// FX26t: the clamp is BYTE-EXACT, fractional delta included. It used to leave a residual —
    /// `push_text` re-anchors a line-box run on its ABSOLUTE y (`reanchor::line_h`), so a run kept
    /// the height the old offset chose where the rebuild picked another (3 runs, 487 px at
    /// 1024x600 for a 99.6 px delta; 803 px for a 20.6 px notch at 1920x1080) — because the shift
    /// kept the built glyph box and moved it by an already-rounded `dy`. The item now carries its
    /// CONTENT-space y (`Item::cy`) and the shift re-asks the rule at `cy - scrollTop`, so
    /// `tests/control_scroll_exact.rs` pins every arm at `np == 0`.
    pub(crate) fn clamp_page(&mut self, max: f64) {
        let Some(c) = self.control.as_mut() else { return };
        // FX25: remember the height this page just built to, so a later switch clamps the carried
        // offset BEFORE its build instead of paying a second one here.
        c.page_max[c.tab.idx()] = Some(max);
        let old = c.scroll;
        if old <= max + 0.01 {
            return;
        }
        c.scroll = max;
        self.repage(old - max);
    }

    /// FX26n — move the console's page body by `dy` px (negative = up, i.e. the offset grew) with NO
    /// build: every page item's geometry, the whole hit bank, every card frame and the pressed box.
    ///
    /// The page is identified by its CLIP: `control::build` wraps the body in `push_clip(page)`, so a
    /// page item's clip is the page port (or a tighter box inside it), while the shell, the rail, the
    /// `#osk` panel and the Quick-visibility popup carry the panel/viewport clip. Items are re-keyed
    /// (`hash ^ dy`) because FX22's damage is a hash multiset diff: an item that moved is a new item.
    pub(crate) fn repage(&mut self, dy: f64) {
        if dy.abs() < 0.01 {
            return;
        }
        let Some(cb) = self.control_build.as_mut() else { return };
        let port = cb.page;
        // FX26t: the offset the page is being moved TO — the shift re-derives every item's screen y
        // from its content y and this, instead of adding `dy` to an already-rounded f32.
        let scroll = self.control.as_ref().map_or(0.0, |c| c.scroll);
        // FX26t: a page item is the one the builder marked, not one whose clip merely fits inside
        // the port — a card's content clip legitimately runs past it, and reading membership off
        // the PAINTED clip is what pinned card bottoms to the port (`pageclip.rs`).
        let mine = |it: &Arc<Item>| it.clip_c.is_some();
        let dyf = dy as f32;
        // The painted list (`items`, which may carry the pressed paint) and the RESTING list
        // (`control_build.items`, what the 120 ms clear restores from) stay index-aligned, and hold
        // the SAME `Arc` wherever no press ink is on the item — so FX43 shifts each item ONCE and
        // shares the result: one `Kind` clone per notch instead of two (a `TextItem` clone is its
        // glyphs + src + idx + stack + owner, ~1 000 allocations for a 369-item page).
        let resting = cb.items.len();
        for i in 0..resting.min(self.items.len()) {
            if !Arc::ptr_eq(&self.items[i], &cb.items[i]) {
                continue;
            }
            if mine(&cb.items[i])
                && let Some(n) = shift(&cb.items[i], dyf, port, scroll) {
                    cb.items[i] = Arc::new(n);
                }
            self.items[i] = cb.items[i].clone();
        }
        // What the painted list carries that the resting list does not — the pressed item's recolour
        // (and any list that is not index-aligned) — still moves on its own.
        for (i, it) in self.items.iter_mut().enumerate() {
            if i < resting && Arc::ptr_eq(it, &cb.items[i]) {
                continue;
            }
            if mine(it)
                && let Some(n) = shift(it, dyf, port, scroll) {
                    *it = Arc::new(n);
                }
        }
        for h in cb.page_hits.full.iter_mut() {
            h.rect[1] += dy;
        }
        for (_, r) in cb.cards.iter_mut() {
            r[1] += dy;
        }
        // The visible view: the same clip the painter applied at build time, re-run over the bank.
        let at = cb.page_hits.at.clone();
        let mut vis: Vec<Hit> = Vec::with_capacity(at.len());
        for h in &cb.page_hits.full {
            if let Some(r) = clip_to(h.rect, port) {
                vis.push(Hit::new(r, h.tag.clone()));
            }
        }
        let mut hits = Vec::with_capacity(cb.hits.len() + vis.len());
        hits.extend_from_slice(&cb.hits[..at.start]);
        let shown = vis.len();
        hits.extend(vis);
        hits.extend_from_slice(&cb.hits[at.end.min(cb.hits.len())..]);
        cb.hits = hits;
        // FX37: the bank is whole but `vis` is the CLIPPED view, which may be shorter — the range
        // must end where the tail really begins, or the next shift eats the hits painted after
        // the page (the `#osk` panel's box).
        cb.page_hits.at = at.start..at.start + shown;
        // FX96 item 7: the scrollbar THUMB is not page content — it travels `(port_h - h) / range` px
        // per scrolled px, not 1:1, so `shift` is the wrong rule for it. Put it where a REBUILD at
        // this offset would (one formula, `control_scrollthumb::ThumbGeom::y`), re-keyed like any
        // moved item so the damage diff sees a new key.
        if let Some(t) = cb.thumb
            && let Some(i) = cb.items.iter().position(|it| it.owner.as_deref().is_some_and(|o| o.ends_with("::-webkit-scrollbar-thumb")))
            // The bar lives in the reserved GUTTER, just past the page port — so the box is clipped
            // to the PANEL, not to the port that stops at the gutter's left edge.
            && let Some(n) = place_thumb(&cb.items[i], t.y(scroll) as f32, cb.panel)
        {
            cb.items[i] = Arc::new(n);
            if i < self.items.len() {
                self.items[i] = cb.items[i].clone();
            }
        }
        // A press in flight keeps its band on screen: `press.rect` is the box in SCREEN coords, and
        // the 120 ms clear restores the resting item at that rect.
        if let Some(p) = self.control.as_mut().and_then(|c| c.press.as_mut()) {
            p.rect[1] += dy;
        }
    }
}

/// The port intersection the painter applies to a page hit, or `None` when the box is out of view.
fn clip_to(r: Rect, c: Rect) -> Option<Rect> {
    let (x0, y0) = (r[0].max(c[0]), r[1].max(c[1]));
    let (x1, y1) = ((r[0] + r[2]).min(c[0] + c[2]), (r[1] + r[3]).min(c[1] + c[3]));
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1 - x0, y1 - y0])
}

/// One page item moved by `dy`, re-clipped, re-bboxed and re-keyed. Nothing is re-laid out: the
/// painter places the whole page body at `page[1] + 12.0 - spec.scroll`, so a new offset is a pure
/// translation of every page item AND of the content clips inside it.
///
/// FX26t: the clip comes from `Item::clip_c` — the content boxes pushed INSIDE the page port — and
/// not from the painted clip. Every edge of it belongs to the page's own content, so every edge
/// moves; intersecting the moved rect with the (stationary) port is exactly the clip a rebuild at
/// the new offset produces. The old rule ("an edge level with a port edge was clamped by the port,
/// so pin it") could not tell the port's own edge from a card's `overflow:hidden` bottom that the
/// port had clamped, and pinned the latter: an item banked BELOW the port then painted past its
/// card the moment a scroll swept it in.
///
/// The damage bounds are recomputed from the item's own GEOMETRY, with the painter's own slack
/// (`Builder::push_box`'s 1 px border, `push_text`'s `px.max(8)` pad), because the build clipped the
/// source bbox: a box painted entirely below the fold carries an empty one, and shifting that would
/// damage nothing when it slides into view (FX27's last 98 px).
///
/// The hash is re-keyed: FX22's damage is a hash multiset diff, so a moved item must read as a new
/// one. The painter caches placed runs by hash, so the re-key also keeps the cache honest.
fn shift(it: &Item, dy: f32, port: Rect, scroll: f64) -> Option<Item> {
    let content = it.clip_c?;
    // FX26t: the screen y a REBUILD at this offset puts this item at — its content y minus
    // `scrollTop`, in f64 — not `y + dy`, whose last bit drifts a ulp per notch and flips
    // `push_text`'s half-pixel baseline (a whole run 1 px out) and a clip edge's AA row.
    let y = it.cy.map(|cy| (cy - scroll) as f32);
    let mut kind = it.kind.clone();
    // The run's line top at this offset — the y `push_text`'s re-anchor is asked about (below).
    let top = match &kind {
        Kind::Text(t) if t.lh > 0.0 && !t.glyphs.is_empty() => Some(y.unwrap_or(t.glyphs[0].2 + dy)),
        _ => None,
    };
    match &mut kind {
        Kind::Box(b) => b.r[1] = y.unwrap_or(b.r[1] + dy),
        Kind::Text(t) => {
            for g in &mut t.glyphs { g.2 = y.unwrap_or(g.2 + dy) }
            // FX26t: `push_text` re-anchors a line-box run on its ABSOLUTE y, so a run moved by a
            // fractional `dy` must ask that rule again: the height the OLD offset chose can be a
            // pixel or three off the height the rebuild at this offset picks.
            if let Some(y) = top {
                let h = reanchor::line_h(y as f64, t.lh as f64, t.asc, t.desc);
                for g in &mut t.glyphs { g.4 = h }
            }
        }
        Kind::Svg(s) => s.r[1] = y.unwrap_or(s.r[1] + dy),
        Kind::Img(i) => i.r[1] = y.unwrap_or(i.r[1] + dy),
        Kind::Value(v) => v.r[1] = y.unwrap_or(v.r[1] + dy),
        Kind::Other => return None,
    }
    let (px0, px1) = (port[0] as f32, (port[0] + port[2]) as f32);
    let (pt, pb) = (port[1] as f32, (port[1] + port[3]) as f32);
    // The content clip is content-space and f64, so this is `f32(content - scrollTop)` — the ONE
    // rounding a rebuild does — intersected with the port, which is the only clip that stays put.
    let clip = [
        (content[0] as f32).max(px0), ((content[1] - scroll) as f32).max(pt),
        (content[2] as f32).min(px1), ((content[3] - scroll) as f32).min(pb),
    ];
    // The painter's own bbox rules, per kind (`scene_build/mod.rs` push_box / push_text / push_svg).
    let mut e = extent(&kind);
    match kind {
        Kind::Box(ref b) => {
            e = [b.r[0] - 1.0, b.r[1] - 1.0, b.r[0] + b.r[2] + 1.0, b.r[1] + b.r[3] + 1.0];
            for s in &b.shadows {
                if s.inset { continue; }
                let reach = s.g[3] + 1.5 * s.g[2] + 4.0;
                e = [e[0].min(e[0] + s.g[0] - reach), e[1].min(e[1] + s.g[1] - reach), e[2].max(e[2] + s.g[0] + reach), e[3].max(e[3] + s.g[1] + reach)];
            }
            e = [e[0].max(clip[0]), e[1].max(clip[1]), e[2].min(clip[2]), e[3].min(clip[3])];
        }
        Kind::Text(_) => {
            e = [e[0].max(clip[0]), e[1].max(clip[1]), e[2].min(clip[2]), e[3].min(clip[3])];
        }
        _ => {}
    }
    let bbox = [e[0].max(0.0), e[1].max(0.0), e[2], e[3]];
    let mut h = DefaultHasher::new();
    it.hash.hash(&mut h);
    dy.to_bits().hash(&mut h);
    Some(Item { hash: h.finish(), bbox, op: it.op, clip, clip_c: it.clip_c, cy: it.cy, kind, xf: it.xf, gop: it.gop, owner: it.owner.clone() })
}

/// FX96 item 7 — the thumb's box at `y`, with the bbox `shift` would give a Box and a key re-derived
/// from the move (`hash ^ dy`), which is what the damage multiset diff needs.
fn place_thumb(it: &Item, y: f32, port: Rect) -> Option<Item> {
    let Kind::Box(mut b) = it.kind.clone() else { return None };
    let dy = y - b.r[1];
    b.r[1] = y;
    let (px0, px1) = (port[0] as f32, (port[0] + port[2]) as f32);
    let (pt, pb) = (port[1] as f32, (port[1] + port[3]) as f32);
    let bbox = [(b.r[0] - 1.0).max(px0).max(0.0), (b.r[1] - 1.0).max(pt).max(0.0), (b.r[0] + b.r[2] + 1.0).min(px1), (b.r[1] + b.r[3] + 1.0).min(pb)];
    let mut h = DefaultHasher::new();
    it.hash.hash(&mut h);
    dy.to_bits().hash(&mut h);
    Some(Item { hash: h.finish(), bbox, op: it.op, clip: it.clip, clip_c: it.clip_c, cy: it.cy, kind: Kind::Box(b), xf: it.xf, gop: it.gop, owner: it.owner.clone() })
}

/// The item's painted bounds from its own geometry, before the port clip. Generous on purpose: a bbox
/// may be too large (it only repaints more), never too small (every cull drops an item whose bbox
/// misses its rect, which silently loses pixels).
fn extent(k: &Kind) -> [f32; 4] {
    match k {
        Kind::Box(b) => [b.r[0], b.r[1], b.r[0] + b.r[2], b.r[1] + b.r[3]],
        Kind::Text(t) => {
            let pad = t.px.max(8.0);
            let mut u = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            for &(_, x, y, w, h) in &t.glyphs {
                u = [u[0].min(x - pad), u[1].min(y - pad), u[2].max(x + w + pad), u[3].max(y + h + pad)];
            }
            if u[0] > u[2] { [0.0; 4] } else { u }
        }
        Kind::Svg(s) => [s.r[0], s.r[1], s.r[0] + s.r[2], s.r[1] + s.r[3]],
        Kind::Img(i) => [i.r[0], i.r[1], i.r[0] + i.r[2], i.r[1] + i.r[3]],
        Kind::Value(v) => [v.r[0], v.r[1], v.r[0] + v.r[2], v.r[1] + v.r[3]],
        Kind::Other => [0.0; 4],
    }
}
