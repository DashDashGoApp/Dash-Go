//! F3g-blitclip — re-paint an OPEN surface over the rects a scroll layer was just blitted into.
//!
//! Moved out of `kiosk::overlay` by F3g-popscroll (the slot grew the body scroll seam and the
//! frame loop's file is at its 400-line cap); `overlay` re-exports [`repaint_over`] so every
//! caller keeps its path.
//!
//! ## FX27 — a scroll step is a TEXTURE SHIFT, not a repaint
//! A body scroll moves the scrolled content subtree and nothing else, so the port's pixels are the
//! same picture one INTEGER row down (measured on the dev device: scrolling the weather popup's `Show
//! hourly` body by 24 px left 0.265 % of the port's pixels different, every one of them inside the
//! band the move vacated). [`shift_step`] therefore memmoves the frame's own port rows and hands
//! the loop a damage of one band plus the port's fixed chrome (the panel's border/radius ring,
//! which does NOT move) — the whole port is no longer re-rastered per move event. Every pixel is
//! the pixel a full repaint would produce (`tests/fx27_scroll_shift.rs` holds it byte for byte).
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI8, Ordering};

use super::layers::PAD;
use super::overlay::OverlaySlot;
use super::popscroll;
use crate::render::boxstat;
use crate::render::scene::Kind;
use crate::render::{Item, Replay, Scene};
use tiny_skia::Pixmap;

/// FX27d — is the GLYPH-BAND cull on? **Default ON**, and a sub-lever of the FX27 texture shift:
/// it only ever applies inside [`window_paint`], whose target is discarded outside the damage rect,
/// and it is off whenever the FX27 lever itself is off (so `DASHGO_FX27_OFF=1` still means the
/// pre-FX27 reference path, all the way down).
///
/// `DASHGO_FX27_GLYPH_OFF=1` (any value but `0`/`off`/`false`/empty) forces the run-level culling
/// this chunk started from — the oracle the pixel gate compares the default against.
pub fn glyph_cull_enabled() -> bool {
    match GLYPH_CULL.load(Ordering::Relaxed) {
        1 => true,
        0 => false,
        _ => *GLYPH_CULL_ENV.get_or_init(|| {
            let off = std::env::var("DASHGO_FX27_GLYPH_OFF").is_ok_and(|v| !matches!(v.as_str(), "0" | "off" | "false" | ""));
            !off && popscroll::shift_enabled()
        }),
    }
}

/// FX27d gate seam: `Some(true|false)` pins the cull for the rest of the process, `None` restores
/// the env/default decision. One process can therefore run all three arms of the pixel gate
/// (full paint, lever+run-level, lever+glyph-level) instead of needing three binaries.
pub fn set_glyph_cull(on: Option<bool>) {
    GLYPH_CULL.store(match on { Some(true) => 1, Some(false) => 0, None => -1 }, Ordering::Relaxed);
}

static GLYPH_CULL: AtomicI8 = AtomicI8::new(-1);
static GLYPH_CULL_ENV: OnceLock<bool> = OnceLock::new();

/// FX44 (F13): `FX27_DEBUG`, read once. It was a `std::env::var` on EVERY `shift_step` — i.e. on
/// every frame a body-scroll surface was open — and a getenv takes the process env lock and scans
/// `environ`. The knob is a launch-time diagnostic, never toggled while running.
fn fx27_debug() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("FX27_DEBUG").is_some())
}

/// FX27: serve an integer body-scroll step of the open surface from the frame's own pixels.
/// `Some(damage)` = the step was shifted; the caller adds that damage to the frame's and lets
/// [`repaint_over`] finish it (the vacated band from the COMPOSED scene). `None` = no step, a
/// fractional offset, a content change, or chrome a shift cannot model: the ordinary port repaint
/// runs, which is always correct — just slower.
pub fn shift_step(r: &mut Replay, slot: &OverlaySlot, pinned: &[[i32; 4]]) -> Option<Vec<[i32; 4]>> {
    let o = slot.active()?;
    let vp = [r.pm.width() as i32, r.pm.height() as i32];
    let plan = popscroll::shift_plan(o, vp, pinned);
    if fx27_debug() { eprintln!("FX27 shift_step plan={:?} {}\n{}", plan.as_ref().map(|(p, r)| (p.len(), r.len())), popscroll::plan_debug(o, vp), popscroll::clip_debug(o, vp)); }
    let (keep, rects) = plan?;
    let sb = o.scroll()?;
    let s = (o.paint_rec().off() - sb.offset).round() as i32;
    // The MOVE covers the whole body port: the rows outside `keep` are written too (from sources
    // the move cannot carry) and are repainted from the composed scene straight afterwards.
    popscroll::shift_rows(&mut r.pm, popscroll::port_rect(sb, vp), s);
    r.shift = Some((keep, rects.clone()));
    // The frame's port pixels now encode the CURRENT offset, whoever repairs the band.
    o.paint_rec().note(o.items(), sb.offset);
    Some(rects)
}

/// FX27 — the SCREEN-PINNED overlays a frame paints over its content: the compositor fades
/// (`Scene::fades`, `*::after` gradients pinned to the pane) and the `#snapback` button. They do not
/// scroll, so a texture-shifted port must REPAINT the rows they cover instead of carrying them:
/// `layers::paint_fades` paints them over their whole box, and a moved port would take the
/// composite of a band it no longer sits on (measured: the `#calwrap::after` fade and the snapback
/// button, 52 + 22 rows).
pub fn pinned_rects(sc: &Scene) -> Vec<[i32; 4]> {
    let one = |b: [f32; 4]| [b[0].floor() as i32, b[1].floor() as i32, b[2].ceil() as i32, b[3].ceil() as i32];
    let mut v: Vec<[i32; 4]> = sc.fades.iter().map(|f| one(f.bbox)).collect();
    v.extend(super::scene_index::indices(sc, super::scene_index::SNAPBACK).into_iter().map(|i| one(sc.items[i].bbox))); // FX100
    v
}

/// FX64 — THE OCCLUSION LEVER. Arm the base-pass cut: the damage rects an open surface replaces
/// with an OPAQUE box, which the base raster therefore cannot reach.
///
/// A step's damage is mostly the surface's own (`overpaint::repaint_over` paints the composed surface
/// over every rect), and the base pass under an OPEN surface is the dashboard the popup hides:
/// measured on the rig, the base half of a weather-hourly step was 585 µs of a 1249 µs `us_box` at
/// 1024x600 — calendar cells and their text rastered into strips the opaque `#pop` panel covers.
///
/// The test is per RECT and deliberately narrow: ONE box in the surface's own list
/// (`slot.painted() ++ above`, the list `repaint_over` paints) that
///
/// * is painted at `op == 1` with an opaque flat background (`bg.a == 1`, no gradient layer over it),
///   and no group transform (a group composites through a layer, a different path);
/// * has a clip containing the rect's pixels whole (a fractional clip edge is a partial-coverage
///   mask, which blends with what is under it);
/// * covers every pixel of the rect at coverage exactly 255 — inside the box and clear of the four
///   `rad x rad` CORNER SQUARES, the only place a rounded box's AA can be partial. There the fill is
///   a plain `source-over` with alpha 255: the destination is REPLACED.
///
/// Every pixel of such a rect is then a function of the surface's own paints (the items before the
/// box are replaced by it, the ones after composite over it), so what the base pass put there cannot
/// reach the frame. The rects are handed to `render::damage::cut_next` — the blit, fade and present
/// sets stay exactly as they were, only the invisible raster is skipped.
///
/// `DASHGO_FX64_OFF=1` disables it with the rest of the FX64 lever.
pub fn occluded(damage: &[[i32; 4]], slot: &OverlaySlot) -> Vec<[i32; 4]> {
    let occ = occluded_rects(damage, slot);
    crate::render::boxstat::cut_next(occ.clone()); // an empty set clears the previous step's
    occ
}

fn occluded_rects(damage: &[[i32; 4]], slot: &OverlaySlot) -> Vec<[i32; 4]> {
    let Some(o) = slot.active() else { return Vec::new() };
    if !boxstat::lever_on() {
        return Vec::new();
    }
    let mut items: Vec<Arc<Item>> = o.painted();
    items.extend(slot.above().iter().cloned());
    let mut occ = Vec::new();
    for &d in damage {
        if items.iter().any(|it| covers_whole(it, d)) {
            occ.push(d);
        }
    }
    occ
}

/// Is every pixel of `d` painted opaque by `it`? (see [`occluded`])
fn covers_whole(it: &Item, d: [i32; 4]) -> bool {
    if it.op < 0.999 || !it.xf.is_identity() {
        return false;
    }
    let Kind::Box(b) = &it.kind else { return false };
    if b.bg[3] < 0.999 || !b.bgi.is_empty() {
        return false;
    }
    let (x0, y0) = (b.r[0].round(), b.r[1].round());
    let (x1, y1) = ((b.r[0] + b.r[2]).round(), (b.r[1] + b.r[3]).round());
    // d must sit inside the box and inside the clip's whole-pixel interior (a fractional clip edge
    // is a partial-coverage mask, and that blends with whatever is under it)
    let c = it.clip;
    if (d[0] as f32) < x0 || (d[1] as f32) < y0 || (d[2] as f32) > x1 || (d[3] as f32) > y1 {
        return false;
    }
    if (d[0] as f32) < c[0].ceil() || (d[1] as f32) < c[1].ceil() || (d[2] as f32) > c[2].floor() || (d[3] as f32) > c[3].floor() {
        return false;
    }
    // and it must clear the four corner squares — one px wider than the radius, so the arc's last
    // partially-covered pixel is never claimed as solid
    let (tl, tr) = (b.rad[0].ceil() + 1.0, b.rad[1].ceil() + 1.0);
    let (br, bl) = (b.rad[2].ceil() + 1.0, b.rad[3].ceil() + 1.0);
    let hits = |sx0: f32, sy0: f32, sx1: f32, sy1: f32| {
        (d[2] as f32) > sx0 && (d[0] as f32) < sx1 && (d[3] as f32) > sy0 && (d[1] as f32) < sy1
    };
    !(hits(x0, y0, x0 + tl, y0 + tl) || hits(x1 - tr, y0, x1, y0 + tr)
        || hits(x1 - br, y1 - br, x1, y1) || hits(x0, y1 - bl, x0 + bl, y1))
}

pub fn repaint_over(r: &mut Replay, _sc: &Scene, slot: &OverlaySlot, rects: &[[i32; 4]]) {
    // FX64: a base-pass cut no `repaint` took (the base set was empty) must not survive this step.
    crate::render::boxstat::clear_cut();
    // FX27: a shifted port's pixels are already the new picture — the base pass must not touch
    // them, and the vacated band + the fixed chrome are painted from the COMPOSED scene below.
    let shift = r.shift.take();
    // F19: the composed picture is base → slot surface → the z-220 OAuth layer, so a damage
    // repaint must restore BOTH upper layers or a region blit erases the QR panel.
    let mut painted: Vec<Arc<Item>> = slot.active().map(|o| o.painted()).unwrap_or_default();
    painted.extend(slot.above().iter().cloned());
    let (fw, fh) = (r.pm.width() as i32, r.pm.height() as i32);
    for &d in rects {
        let d = [d[0].max(0), d[1].max(0), d[2].min(fw), d[3].min(fh)];
        if d[2] <= d[0] || d[3] <= d[1] {
            continue;
        }
        if let Some((keep, _)) = &shift {
            // only the part of the rect the move did NOT carry needs this copy+paint path
            for p in hole_all(d, keep) {
                window_paint(r, &painted, p);
            }
            continue;
        }
        window_paint(r, &painted, d);
    }
    // The shifted port's own rows are the new picture already; every rect in `rects` lies outside
    // it, so the loop above painted them from the composed scene exactly as a full paint would.
    // FX27: record what the port's pixels now show, so the NEXT step may shift from here. Only a
    // paint that covers the whole port can claim it; anything less disarms the shift.
    if let Some(o) = slot.active()
        && let Some(sb) = o.scroll() {
            let port = popscroll::port_rect(sb, [fw, fh]);
            let covered = shift.is_some() || covers(rects, port);
            if covered {
                o.paint_rec().note(o.items(), sb.offset);
            } else {
                o.paint_rec().clear();
            }
        }
}

/// The overlap of two rects, if any — what `paint_fades` confines an overlay to.
pub fn clip(a: [i32; 4], b: [i32; 4]) -> Option<[i32; 4]> {
    let r = [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])];
    (r[2] > r[0] && r[3] > r[1]).then_some(r)
}

/// OT10 — paint `items` over `rects`, ONE composite per pixel: the rects are merged (`gap 0`, so
/// nothing new is painted) and each goes through [`window_paint`], which is byte-identical to a full
/// paint. A pixel outside every rect keeps the composite it already holds.
pub fn paint_over(r: &mut Replay, items: &[Arc<Item>], rects: &[[i32; 4]]) {
    if items.is_empty() {
        return;
    }
    let (fw, fh) = (r.pm.width() as i32, r.pm.height() as i32);
    for d in crate::render::damage::merge(rects.to_vec(), 0) {
        if d[2] > d[0] && d[3] > d[1] {
            window_paint(r, items, [d[0].max(0), d[1].max(0), d[2].min(fw), d[3].min(fh)]);
        }
    }
}

/// Grow `p` to contain the box of every item in `keep` (vertically: a run's box is clipped by the
/// target's extent in rows), by at most `2 * PAD` a side. True when `p` changed.
fn grow_to_boxes(keep: &[Arc<Item>], p: &mut [i32; 4], vp: (i32, i32)) -> bool {
    let lim = 2 * PAD;
    let mut q = *p;
    for it in keep {
        let b = [it.bbox[0].floor() as i32, it.bbox[1].floor() as i32, it.bbox[2].ceil() as i32, it.bbox[3].ceil() as i32];
        q[1] = q[1].min(b[1].max(q[1] - lim));
        q[3] = q[3].max(b[3].min(q[3] + lim));
    }
    q[1] = q[1].max(0);
    q[3] = q[3].min(vp.1);
    let changed = q != *p;
    *p = q;
    changed
}

/// Paint the surface's items over `d` in an INTEGER-origin window of the frame itself — the same
/// rule `Replay::repaint` proves byte-identical to a full paint (no scissor mask, so every raster
/// path through the target matches the frame's; the padded margin is discarded).
fn window_paint(r: &mut Replay, painted: &[Arc<Item>], d: [i32; 4]) {
    let (fw, fh) = (r.pm.width() as i32, r.pm.height() as i32);
    if d[2] <= d[0] || d[3] <= d[1] {
        return;
    }
    let mut p = [(d[0] - PAD).max(0), (d[1] - PAD).max(0), (d[2] + PAD).min(fw), (d[3] + PAD).min(fh)];
    // FX27c: ONE cull for this pass — the padded window `p` — and the SAME rect is handed to
    // `paint_items`. It used to filter `keep` on a window grown by 32 px (an opt-in workaround for
    // items whose bbox did not contain their ink) and then paint with the ungrown `p`: the filter
    // rescued an item, the inner cull dropped it again, and the ink never painted (the hourly icons
    // whose bbox bottom sat 5 px above the band a shift repairs — FX27's last 98 px). The bbox now
    // holds the ink (`popscroll::shift`), so `p` alone is exact; painting an item that lies outside
    // the damage would be free anyway, the copy-back below keeps only the damage interior.
    r.windows += 1;
    let mut keep: Vec<Arc<Item>> = painted.iter().filter(|it| meets(it.bbox, p)).cloned().collect();
    // OT10 — the window must also CONTAIN the box of every item it paints.
    //
    // A text run whose line box the target clips paints its glyphs through a mask clipped to the
    // target's extent (`render::text::visible`), and the coverage of a row the damage KEEPS can then
    // differ from a full paint's by a channel step. Measured (the weather popup's hour-toggle run,
    // bbox bottom 513.59, painted into a window whose bottom was 511): 6 px at row 498, ±3/channel,
    // while a window one row taller reproduced the full paint byte for byte. The damage edge landed
    // one AA row inside that run's box because the `#snapback` halo widened the shift's band.
    //
    // The growth is bounded by `2 * PAD` per side: an item whose box reaches further past the
    // damage than that is a backing panel/scrim, whose flat interior is exact (and growing to it
    // would make every band a port-sized target — the repaint a texture shift exists to avoid).
    if grow_to_boxes(&keep, &mut p, (fw, fh)) {
        keep = painted.iter().filter(|it| meets(it.bbox, p)).cloned().collect();
    }
    let (pw, ph) = ((p[2] - p[0]) as u32, (p[3] - p[1]) as u32);
    if r.scratch.width() != pw || r.scratch.height() != ph {
        let Some(pm) = Pixmap::new(pw, ph) else { return };
        r.scratch = pm;
    }
    let (bs, rs) = (fw as usize * 4, pw as usize * 4);
    {
        let (src, dst) = (r.pm.data(), r.scratch.data_mut());
        for y in 0..ph as usize {
            let (so, dp) = ((p[1] as usize + y) * bs + p[0] as usize * 4, y * rs);
            dst[dp..dp + rs].copy_from_slice(&src[so..so + rs]);
        }
    }
    // FX41 (R12): park the frame in `scratch` itself — two swaps, no per-window placeholder Pixmap.
    std::mem::swap(&mut r.pm, &mut r.scratch); // r.pm = the copied window, r.scratch = the frame
    r.org = (p[0], p[1]);
    // FX27d: this pass's pixels survive only inside `d` (the copy-back below keeps the damage
    // interior; the padded margin's AA is the target's). So the glyph walk may skip every glyph
    // whose covering box misses `d` — it could not have changed a surviving pixel.
    r.band = if glyph_cull_enabled() { Some(d) } else { None };
    // FX64 attribution: one record per WINDOW — its rect, its µs, and the share the box walk took,
    // so "the pass costs N windows of this area" can be answered per damage rect instead of guessed.
    let inst = r.stats_on;
    let (tw, bx0, nb0) = (inst.then(std::time::Instant::now), if inst { r.stats.get("us_box").copied().unwrap_or(0) } else { 0 }, r.pc.kinds[0]);
    r.paint_slice(&keep, Some(p)); // same cull rect the filter above used; no throwaway Scene (FX41/R12)
    if let Some(tw) = tw {
        let bx = r.stats.get("us_box").copied().unwrap_or(0).saturating_sub(bx0) as u64;
        crate::render::boxstat::win(crate::render::boxstat::Win {
            d, us: tw.elapsed().as_micros() as u64, us_box: bx, boxes: r.pc.kinds[0] - nb0,
            items: keep.len() as u64, mask_px: 0, blend_px: 0,
        });
    }
    r.band = None;
    r.org = (0, 0);
    std::mem::swap(&mut r.pm, &mut r.scratch); // r.pm = the frame, r.scratch = the painted window
    // Only the damage interior goes back: the margin's AA is the target's, not the frame's.
    {
        let (src, dst) = (r.scratch.data(), r.pm.data_mut());
        let row = (d[2] - d[0]) as usize * 4;
        for y in d[1]..d[3] {
            let (so, dp) = ((y - p[1]) as usize * rs + (d[0] - p[0]) as usize * 4, y as usize * bs + d[0] as usize * 4);
            dst[dp..dp + row].copy_from_slice(&src[so..so + row]);
        }
    }
}

/// FX27: split `damage` around a texture-shifted `keep` window set — the rects the base pass may
/// paint, and those it must not (their pixels are already the new picture).
pub fn mask_port(damage: Vec<[i32; 4]>, keep: Option<&[[i32; 4]]>) -> (Vec<[i32; 4]>, Vec<[i32; 4]>) {
    match keep {
        Some(k) => (damage.into_iter().flat_map(|d| hole_all(d, k)).collect(), k.to_vec()),
        None => (damage, Vec::new()),
    }
}

/// FX27c: the present/paint set a damage list becomes while a port is TEXTURE-SHIFTED.
///
/// [`repaint_over`] subtracts the carried windows (`keep`) before it paints, so the paint set must
/// be merged with those windows REMOVED. A plain `merge` joins a damage strip to a carried window —
/// they are adjacent by construction — and the subtraction then explodes the joined rect into the
/// strips AROUND the window: 43 % of the frame repainted over a 13 % damage, 42.8 ms of a 63.8 ms
/// device step (FX27c). The carried windows are appended afterwards as present-only rects, so the
/// caller presents exactly what it presented before. Same pixels: everything dropped is merged-in
/// area no damage ever named.
pub fn present_set(damage: Vec<[i32; 4]>, keep: Option<&[[i32; 4]]>) -> Vec<[i32; 4]> {
    let Some(k) = keep else { return crate::render::damage::merge(damage, 8) };
    let mut m = crate::render::damage::merge(damage.into_iter().flat_map(|d| hole_all(d, k)).collect(), 8);
    m.extend_from_slice(k);
    m
}

/// `a` minus every rect of `holes` (each subtraction is up to four disjoint strips).
pub fn hole_all(a: [i32; 4], holes: &[[i32; 4]]) -> Vec<[i32; 4]> {
    crate::render::boxstat::hole_all(a, holes)
}

/// Do these rects cover `port`? (the test that lets a paint claim the port's pixels)
fn covers(rects: &[[i32; 4]], port: [i32; 4]) -> bool {
    if port[2] <= port[0] || port[3] <= port[1] {
        return false;
    }
    let cl: Vec<[i32; 4]> = rects
        .iter()
        .filter_map(|r| {
            let c = [r[0].max(port[0]), r[1].max(port[1]), r[2].min(port[2]), r[3].min(port[3])];
            (c[2] > c[0] && c[3] > c[1]).then_some(c)
        })
        .collect();
    let m = crate::render::damage::merge(cl, 0);
    let a: i64 = m.iter().map(|r| (r[2] - r[0]) as i64 * (r[3] - r[1]) as i64).sum();
    a >= (port[2] - port[0]) as i64 * (port[3] - port[1]) as i64
}

/// Does the painted box `b` (`[x0, y0, x1, y1]`) meet the integer rect `d`? Half-open, the rule
/// every damage/blit test in the kiosk uses.
fn meets(b: [f32; 4], d: [i32; 4]) -> bool {
    b[2] > d[0] as f32 && b[0] < d[2] as f32 && b[3] > d[1] as f32 && b[1] < d[3] as f32
}
