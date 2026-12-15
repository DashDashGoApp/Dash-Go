//! F2a — the scroll REGION CONTENT LAYER.
//!
//! The S5 shape scrolled a region by translating its items (`Item::with_xf`). That was wrong three
//! ways, all of them visible on the dev device:
//!
//! * the renderer composites every run of translated items as ONE group layer built from the
//!   items' own paints, and those paints were clipped to the *scene-space* viewport, so a scroll
//!   moved a picture of the first view out of the port and revealed nothing (calendar went blank);
//! * the composite blit was not clipped at its destination, so agenda rows slid up over the clock;
//! * the damage was the whole region and every step re-rasterized it (~56 ms a frame).
//!
//! This module renders each region's FULL content once, offscreen, and keeps it:
//!
//! * `Layer` = a `Pixmap` of (viewport width + 2·PAD) × (content height + 2·PAD), painted with the
//!   proven region path (`Replay::pm` swapped in, `Replay::org` = the integer origin) so glyphs and
//!   clips are the same bytes a region repaint produces. The items are re-clipped to the CONTENT
//!   box, never to the initial viewport — that is what makes every row reachable.
//! * a scroll frame is a row `memcpy` of the visible slice into the frame pixmap + a present of the
//!   region rect only. Nothing is re-rasterized; the clip is the layer's own width × viewport
//!   height, so nothing can paint outside the region.
//! * the layer is invalidated by a rebuild (data arrival, midnight) — never by a scroll step.
//!
//! Memory: the layers are capped by a shared byte budget ([`BUDGET`]); the dev device has ~160-200 MB
//! free while the kiosk runs, and the two regions come to a few MB (printed by the loop).
use tiny_skia::Pixmap;

use super::layers_slice;
use super::regions::Region;
use crate::render::{Replay, Scene};

/// Raster margin around the layer: the rasterizer clips paths at the target edge and nudges AA on
/// the boundary column, so the painted area is padded and only the inner rect is blitted.
pub const PAD: i32 = 12;
/// Total bytes the content layers may hold (device RAM is the constraint, not the CPU).
/// 28 MiB, not 24: a measured 1920x1080 lite scene (2730 px calendar + the owner's 14-day agenda
/// + the 16-row strip) needs 23.8 MiB, i.e. 97 % of the old budget — one busier agenda tipped it
/// over and the last-funded list lost the tail of its layer (a port that scrolls into blank, or
/// stops repainting: owner FB2-A/B). Still well under [`HARD_MAX`].
pub const BUDGET: usize = 28 * 1024 * 1024;
/// Hard ceiling on the sum of every layer's allocation. Never exceeded, whatever the per-region
/// arithmetic says: the content height is clamped so that one region can never eat the budget, and
/// a layer that would still land over the ceiling is skipped outright.
pub const HARD_MAX: usize = 40 * 1024 * 1024;

/// One region's content, painted once (or one VIEWPORT of it — see [`layers_slice`]).
pub struct Layer {
    /// viewport rect in canvas px `[x0, y0, x1, y1]` (integer, the blit + damage rect)
    pub rect: [i32; 4],
    /// content height this raster covers (the region's whole content for a full layer)
    pub content_h: i32,
    /// page background, used for rows above the top of an overscroll
    pub(super) bg: [u8; 4],
    pub(super) pm: Pixmap,
    /// FX95: `None` = a full-content raster (the blit reads it at the live top). `Some(t)` = a
    /// viewport SLICE of content top `t`: the region did not fit the byte budget, so this is one
    /// port's worth of the CURRENT build, re-taken by [`settle`] whenever the top moves.
    pub(super) slice_top: Option<f64>,
}

impl Layer {
    pub fn bytes(&self) -> usize { self.pm.data().len() }
    pub fn w(&self) -> i32 { self.rect[2] - self.rect[0] }
    pub fn h(&self) -> i32 { self.rect[3] - self.rect[1] }
    /// `(layer width, layer height)` as allocated (the memory number to report).
    pub fn dims(&self) -> (u32, u32) { (self.pm.width(), self.pm.height()) }
    /// FX95: the content top this raster was taken at — `None` for a full-content layer. The
    /// gate's witness that an unaffordable region was SLICED rather than starved.
    pub fn slice_top(&self) -> Option<f64> { self.slice_top }
    /// The region background a blit fills uncovered rows with.
    pub fn bg_rgba(&self) -> [u8; 4] { self.bg }
    /// FNV-1a over rect + content height + every pixel byte: the byte-identity gate the G2
    /// partial layer rebuild is checked against (an unchanged section must reproduce it exactly).
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |x: u64| { h ^= x; h = h.wrapping_mul(0x100_0000_01b3); };
        for v in self.rect.iter().chain(std::iter::once(&self.content_h)) { for b in v.to_le_bytes() { mix(b as u64) } }
        for b in self.pm.data() { mix(*b as u64) }
        h
    }
}

pub struct Layers {
    pub v: Vec<Layer>,
}

pub(super) fn int_rect(r: [f32; 4], vp: [i32; 2]) -> Option<[i32; 4]> {
    let r = [r[0].floor() as i32, r[1].floor() as i32, r[2].ceil() as i32, r[3].ceil() as i32];
    let r = [r[0].max(0), r[1].max(0), r[2].min(vp[0]), r[3].min(vp[1])];
    (r[2] > r[0] && r[3] > r[1]).then_some(r)
}

/// Which raster a region gets: its WHOLE content when the budget funds it, else one VIEWPORT of
/// it (`layers_slice`). One entry per region, always — `blit` is index-aligned, so a region with
/// no entry would paint the next region's picture into its port.
fn entry(sc: &Scene, g: &Region, vp: [i32; 2], bg: [u8; 4], budget: &mut usize, rp: &mut Replay, granted: bool) -> Layer {
    if granted && let Some(l) = layers_slice::full(sc, g, vp, bg, rp, budget) { return l; }
    // FX95: the region cannot be afforded in full (the agenda's `weeksBelow` horizon can outgrow
    // the calendar's own 20 MB); a slice of THIS build is always correct and always fits.
    layers_slice::sliced(sc, g, vp, bg, rp, g.scroller.top()).unwrap_or_else(|| layers_slice::none(g, vp, bg))
}

/// Paint every region's content into its own layer. `sc` is the BASE scene (untranslated).
pub fn build(sc: &Scene, regs: &[Region], rp: &mut Replay) -> Layers {
    // Entering with runs that PAINT shaped (page clips) would bake those clips into the layers
    // below the fold (the cache key is the item hash, the clip is baked into the run), so the
    // layer paints always start from a clean cache.
    rp.drop_text_runs();
    let vp = [rp.pm.width() as i32, rp.pm.height() as i32];
    let bg = [sc.bg[0] as u8, sc.bg[1] as u8, sc.bg[2] as u8, 255];
    let mut budget = BUDGET.min(HARD_MAX);
    let grant = fund(regs, vp);
    let mut v = Vec::with_capacity(regs.len());
    for (i, g) in regs.iter().enumerate() {
        v.push(entry(sc, g, vp, bg, &mut budget, rp, grant[i]));
    }
    // The layer paints carry the WIDENED clips; the shaped-run cache is keyed by item hash and
    // bakes its clip in, so drop it or the next frame blits the agenda over the clock.
    rp.drop_text_runs();
    Layers { v }
}

/// FX95: re-take every SLICE whose content top moved. A slice holds one viewport of content, so a
/// scroll step needs a new one; a full-content layer never moves. Called before every blit pass,
/// which is the only thing that knows the live tops.
pub fn settle(lyr: &mut Layers, sc: &Scene, regs: &[Region], tops: &[f64], rp: &mut Replay) {
    if !lyr.v.iter().any(|l| l.slice_top.is_some()) {
        return;
    }
    let vp = [rp.pm.width() as i32, rp.pm.height() as i32];
    let bg = [sc.bg[0] as u8, sc.bg[1] as u8, sc.bg[2] as u8, 255];
    rp.drop_text_runs();
    for (i, l) in lyr.v.iter_mut().enumerate() {
        let (Some(g), Some(at)) = (regs.get(i), l.slice_top) else { continue };
        let top = tops.get(i).copied().unwrap_or(0.0);
        if (top - at).abs() < 0.5 {
            continue;
        }
        if let Some(n) = layers_slice::sliced(sc, g, vp, bg, rp, top) {
            *l = n;
        }
    }
    rp.drop_text_runs();
}

/// Which regions get their WHOLE content (the rest get a viewport slice). Funded BIGGEST FIRST:
/// a slice costs a port repaint per scroll step, and a port the width of the calendar's is the
/// one surface that must never pay that (13 week rows, the top of the screen). A narrow sidebar
/// list is the cheap one to slice — 0.4 x 0.4 k px instead of 1.5 x 0.9 k.
fn fund(regs: &[Region], vp: [i32; 2]) -> Vec<bool> {
    let mut left = BUDGET.min(HARD_MAX);
    let mut grant = vec![false; regs.len()];
    let mut order: Vec<usize> = (0..regs.len()).collect();
    order.sort_by_key(|i| std::cmp::Reverse(layers_slice::desire(&regs[*i], vp).map(|d| d.4).unwrap_or(0)));
    for i in order {
        if let Some(d) = layers_slice::desire(&regs[i], vp)
            && d.4 <= left {
                left -= d.4;
                grant[i] = true;
            }
    }
    grant
}

/// G2: rebuild only the layers whose region was marked dirty; the clean layers MOVE OUT of `old`
/// untouched (pixmap bytes and all). Same alignment rule as `build`/`paint_damage`: layer `i`
/// belongs to region `i` — so a dirty layer must NOT pop the iterator, or the clean layers after
/// it would move the WRONG old pixmap through (index alignment, proven by tests/refresh_sections).
pub fn rebuild_partial(sc: &Scene, regs: &[Region], old: Layers, dirty: &[bool], rp: &mut Replay) -> Layers {
    rp.drop_text_runs();
    let vp = [rp.pm.width() as i32, rp.pm.height() as i32];
    let bg = [sc.bg[0] as u8, sc.bg[1] as u8, sc.bg[2] as u8, 255];
    let mut old: Vec<Option<Layer>> = old.v.into_iter().map(Some).collect();
    let mut budget = BUDGET.min(HARD_MAX);
    let mut carry: Vec<Option<Layer>> = (0..regs.len()).map(|_| None).collect();
    // Clean layers move through untouched and are paid for first (they already exist).
    let mut rebuild: Vec<usize> = Vec::new();
    for (i, _g) in regs.iter().enumerate() {
        let keep = !dirty.get(i).copied().unwrap_or(true);
        if keep && let Some(l) = old.get_mut(i).and_then(Option::take) {
            budget = budget.saturating_sub(l.bytes());
            carry[i] = Some(l);
            continue;
        }
        rebuild.push(i);
    }
    // Same biggest-first funding as `build` (F2a/G2's partial path is the one the live device runs).
    let mut left = budget;
    let mut grant = vec![false; regs.len()];
    rebuild.sort_by_key(|i| std::cmp::Reverse(layers_slice::desire(&regs[*i], vp).map(|d| d.4).unwrap_or(0)));
    for i in rebuild.iter().copied() {
        if let Some(d) = layers_slice::desire(&regs[i], vp)
            && d.4 <= left {
                left -= d.4;
                grant[i] = true;
            }
    }
    let mut v = Vec::with_capacity(regs.len());
    for (i, g) in regs.iter().enumerate() {
        if let Some(l) = carry[i].take() {
            v.push(l);
            continue;
        }
        // FX95: the rebuild produced THIS build's raster (full, or a slice when it cannot be
        // funded). Never the previous build's: that is the owner's bug — a pre-data layer (no
        // chips, 210 px rows) blitted over the port as if it were current.
        v.push(entry(sc, g, vp, bg, &mut budget, rp, grant[i]));
    }
    rp.drop_text_runs();
    Layers { v }
}

/// Copy the visible slice of layer `i` (content y = `top`) into `pm` at the region rect. Rows
/// outside the layer (a frame drawn past either end of a clamped scroll) are filled with the
/// page background, so no scroll frame can paint anything outside the viewport.
pub fn blit(lyr: &Layers, i: usize, pm: &mut Pixmap, top: f64) {
    let Some(l) = lyr.v.get(i) else { return };
    let (w, h) = (l.w(), l.h());
    if w <= 0 || h <= 0 { return } // a placeholder layer (`layers_slice::none`)
    let (pw, ph) = (pm.width() as usize, pm.height() as i32);
    // FX95: a full raster is read at the live top; a slice already starts at its own content top.
    let (sy0, sstride, dstride) = (PAD + (top - l.slice_top.unwrap_or(0.0)).round() as i32, l.pm.width() as usize * 4, pw * 4);
    let (src, dst) = (l.pm.data(), pm.data_mut());
    let row = w as usize * 4;
    for y in 0..h {
        let dy = l.rect[1] + y;
        if dy < 0 || dy >= ph { continue }
        let o = dy as usize * dstride + l.rect[0] as usize * 4;
        let sy = sy0 + y;
        if sy < 0 || sy >= l.pm.height() as i32 {
            for x in 0..w as usize {
                dst[o + x * 4..o + x * 4 + 4].copy_from_slice(&l.bg);
            }
        } else {
            let so = sy as usize * sstride + PAD as usize * 4;
            dst[o..o + row].copy_from_slice(&src[so..so + row]);
        }
    }
}

/// Blit only `rect` of layer `i` (clamped to the region) over the frame: same source rows and
/// columns `blit` would copy there, so the frame's pixels are identical — just fewer of them.
fn blit_clip(lyr: &Layers, i: usize, pm: &mut Pixmap, top: f64, rect: [i32; 4]) {
    let Some(l) = lyr.v.get(i) else { return };
    let (w, h) = (l.w(), l.h());
    if w <= 0 || h <= 0 { return } // a placeholder layer (`layers_slice::none`)
    let x0 = (rect[0] - l.rect[0]).max(0);
    let x1 = (rect[2] - l.rect[0]).min(w);
    let y0 = (rect[1] - l.rect[1]).max(0);
    let y1 = (rect[3] - l.rect[1]).min(h);
    if x1 <= x0 || y1 <= y0 { return }
    let (pw, ph) = (pm.width() as usize, pm.height() as i32);
    let (sy0, sstride, dstride) = (PAD + (top - l.slice_top.unwrap_or(0.0)).round() as i32, l.pm.width() as usize * 4, pw * 4);
    let (src, dst) = (l.pm.data(), pm.data_mut());
    let span = (x1 - x0) as usize * 4;
    for y in y0..y1 {
        let dy = l.rect[1] + y;
        if dy < 0 || dy >= ph { continue }
        let o = dy as usize * dstride + (l.rect[0] + x0).max(0) as usize * 4;
        let sy = sy0 + y;
        if sy < 0 || sy >= l.pm.height() as i32 {
            for x in 0..(x1 - x0) as usize {
                dst[o + x * 4..o + x * 4 + 4].copy_from_slice(&l.bg);
            }
        } else {
            let so = sy as usize * sstride + PAD as usize * 4 + x0 as usize * 4;
            dst[o..o + span].copy_from_slice(&src[so..so + span]);
        }
    }
}

/// Does `a` overlap `b` (empty rects never do)?
fn intersect(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// The overlap of two rects, if any (empty rects never overlap).
fn clip(a: [i32; 4], b: [i32; 4]) -> Option<[i32; 4]> {
    let r = [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])];
    (r[2] > r[0] && r[3] > r[1]).then_some(r)
}

/// Strict-overlap union — `render::damage::merge_gap(v, -1)`, the one merge in the crate
/// (FX41/F7: this file carried its own O(n³) copy).
fn merge(v: Vec<[i32; 4]>) -> Vec<[i32; 4]> { crate::render::damage::merge_gap(v, -1) }

/// Paint the frame for `damage` and keep the scroll regions coherent: repaint the damage from the
/// (untranslated) base scene, then re-blit every region whose top moved (whole) or whose rect the damage touches.
////
/// `hold` = a region whose content layer must not land this frame (F23-3: the fit dock sheet MOVED
/// that region's source out of the dashboard, so its layer holds the raster of a node that is no
/// longer there). Its rect is repainted from the base scene instead (`surfpaint::base_scene` has
/// dropped the node), i.e. the page's own background — and its `painted` slot is invalidated, so the
/// first frame after the sheet closes re-blits the layer whole.
pub fn paint_damage(r: &mut Replay, cur: &Scene, lyr: &mut Layers, regs: &[Region], painted: &mut [f64],
                    damage: Vec<[i32; 4]>, tops: &[f64], hold: Option<&str>) -> Vec<[i32; 4]> {
    // OT10: one painter for `#snapback` — the repair paints what it floats over, `paint_fades` composites
    // it once; a region whose top MOVED re-blits whole, so its box joins the damage (clipped to the port).
    let mut damage = damage;
    // Only the CALENDAR's own move re-blits the button's port (tests/wx14_scroll.rs).
    let moved = regs.iter().position(|g| g.name == "calendar").is_some_and(|i| tops.get(i).is_some_and(|t| (t - painted.get(i).copied().unwrap_or(f64::MAX)).abs() > 0.01));
    if moved
        && let Some(b) = super::snapback::rect(cur).and_then(|b| super::regions::rect_damage(b, [r.pm.width() as i32, r.pm.height() as i32]))
        && let Some(c) = regs.iter().find(|g| g.name == "calendar").and_then(|g| int_rect(g.rect, [r.pm.width() as i32, r.pm.height() as i32]))
        && let Some(b) = clip(b, c)
    {
        damage.push(b);
    }
    let (repair, damage, btn_rects) = super::snapback::bare_button(cur, damage, regs);
    let hold = hold.and_then(|n| regs.iter().position(|g| g.name == n)).filter(|i| lyr.v.get(*i).is_some());
    // FX95: a sliced region's raster is one viewport of content — re-take it at the live top
    // before anything is blitted, so a scroll step can never show the previous viewport.
    settle(lyr, cur, regs, tops, r);
    // FX27: a TEXTURE-SHIFTED port is already the new picture — the base pass paints only the damage outside it.
    let (mut base, shifted) = super::overpaint::mask_port(merge(damage), r.shift.as_ref().map(|(k, _)| &k[..]));
    if let Some(i) = hold { base = merge([base, vec![lyr.v[i].rect]].concat()); } // the vacated rect
    if !base.is_empty() { r.repaint(&repair, &base); }
    let mut out = base;
    out.extend(shifted);
    for (i, _g) in regs.iter().enumerate() {
        let Some(l) = lyr.v.get(i) else { continue };
        if hold == Some(i) {
            // The node is not in the sidebar: its old raster must never land (`base` painted the rect).
            if let Some(p) = painted.get_mut(i) { *p = f64::NEG_INFINITY; }
            out.push(l.rect);
            continue;
        }
        let top = tops.get(i).copied().unwrap_or(0.0);
        let moved = tops.get(i).is_some_and(|t| (t - painted.get(i).copied().unwrap_or(f64::MAX)).abs() > 0.01);
        // P3: a damage rect that merely TOUCHES a region re-blits only their overlap. The rest of
        // the region's pixels in `pm` were already right — the whole-port blit (and the whole-port
        // present that came with it) was pure waste whenever a sidebar frame clipped a scroll port
        // by a few pixels. A region whose scroll top MOVED still re-blits whole.
        let mut hits: Vec<[i32; 4]> = if moved { vec![l.rect] } else { out.iter().filter_map(|d| clip(*d, l.rect)).collect() };
        // FX27: a TEXTURE-SHIFTED port already holds the new picture — no layer may land on it.
        if let Some(k) = r.shift.as_ref().map(|(k, _)| &k[..]) {
            hits = hits.into_iter().flat_map(|d| super::overpaint::hole_all(d, k)).collect();
        }
        if hits.is_empty() && !moved { continue; }
        for h in &hits { blit_clip(lyr, i, &mut r.pm, top, *h); }
        if moved { out.push(l.rect); }
        out.extend(hits);
        if let Some(p) = painted.get_mut(i) { *p = top; }
    }
    let out = super::overpaint::present_set(out, r.shift.as_ref().map(|(k, _)| &k[..])); // FX27c
    // B12: fades ride on top of every blit, in screen space — same rows before/after a scroll.
    paint_fades(r, cur, &out, &btn_rects);
    out
}

/// True for WebKit `::after` fade items — they never belong inside a scroll layer raster (B12:
/// in WebKit they are pinned to the pane, not to the scrolled content; `Scene::fades` carries
/// them and `paint_fades` paints them after every blit).
fn is_fade(it: &crate::render::scene::Item) -> bool {
    it.owner.as_deref().is_some_and(|o| o.ends_with("::after"))
}

/// Paint the screen-space overlays: `Scene::fades` and the pinned `#snapback` button, ONE composite
/// per pixel each, over exactly the rects this frame painted (`rects` for a fade, `btn_rects` for the
/// button). A rebuild passes the whole frame; a step what its repair touched.
pub fn paint_fades(r: &mut Replay, sc: &Scene, rects: &[[i32; 4]], btn_rects: &[[i32; 4]]) {
    let hits = |b: [f32; 4]| rects.iter().any(|d| intersect(*d, [b[0].floor() as i32, b[1].floor() as i32, b[2].ceil() as i32, b[3].ceil() as i32]));
    // A translucent overlay may only be composited over pixels painted THIS frame: painting it over
    // its whole box darkens whatever the frame already held (measured 4 076 px at 1024x600 when a
    // tall column fade's box met the dragged button box). Both go through `paint_over`.
    for f in sc.fades.iter().filter(|f| hits(f.bbox)) {
        let fb = [f.bbox[0].floor() as i32, f.bbox[1].floor() as i32, f.bbox[2].ceil() as i32, f.bbox[3].ceil() as i32];
        let cut: Vec<[i32; 4]> = rects.iter().filter_map(|d| super::overpaint::clip(*d, fb)).collect();
        super::overpaint::paint_over(r, std::slice::from_ref(f), &cut);
    }
    let inb = |b: [f32; 4]| btn_rects.iter().any(|d| intersect(*d, [b[0].floor() as i32, b[1].floor() as i32, b[2].ceil() as i32, b[3].ceil() as i32]));
    let btn: Vec<_> = super::scene_index::indices(sc, super::scene_index::SNAPBACK).into_iter().map(|i| &sc.items[i]).filter(|it| inb(it.bbox)).cloned().collect(); // FX100: memoised
    super::overpaint::paint_over(r, &btn, btn_rects);
}

/// After a FULL paint of `cur`, blit every region at its current scroll top. `hold` = a region
/// whose layer must not land (F23-3's moved source; see [`paint_damage`]).
pub fn blit_all(lyr: &mut Layers, regs: &[Region], painted: &mut [f64], tops: &[f64], pm: &mut Pixmap, hold: Option<&str>) {
    let hold = hold.and_then(|n| regs.iter().position(|g| g.name == n));
    for (i, l) in lyr.v.iter().enumerate() {
        if hold == Some(i) { if let Some(p) = painted.get_mut(i) { *p = f64::NEG_INFINITY; } continue; }
        let top = tops.get(i).copied().unwrap_or(0.0);
        blit(lyr, i, pm, top);
        if let Some(p) = painted.get_mut(i) { *p = top; }
        let _ = l;
    }
}

/// Print the layer geometry + memory once per build (`SCROLL` lines are the device evidence).
pub fn report(what: &str, lyr: &Layers) {
    let (bytes, dims) = stats(lyr);
    let kb = bytes / 1024;
    println!("LAYERS {what} n={} bytes={} ({kb} KiB of {} KiB budget, hard max {} KiB) dims={:?}",
        lyr.v.len(), bytes, BUDGET / 1024, HARD_MAX / 1024, dims);
    assert!(bytes <= HARD_MAX, "content layers over the hard cap: {bytes} > {HARD_MAX}");
}

/// Total layer bytes + their `(w, h)` dims, for the loop's report line.
pub fn stats(lyr: &Layers) -> (usize, Vec<(u32, u32)>) {
    (lyr.v.iter().map(|l| l.bytes()).sum(), lyr.v.iter().map(|l| l.dims()).collect())
}