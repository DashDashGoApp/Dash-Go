//! FX103 — the message fade's INK MAP: a fade step's lane text written from per-step tables.
//!
//! A fade step restores the lane band from the cached background and repaints the lane's value
//! items at a new opacity (or colour). Within one leg the items are the same glyphs at the same
//! pens: only `c` and `op` change. Every glyph pixel the blend can touch therefore lands on a KNOWN
//! destination — the cached background pixel the restore just wrote — and its result is a pure
//! function of `(item colour, item alpha, mask byte, background pixel)`.
//!
//! The map records, once per leg, every pixel a glyph blit of these items can write (mask byte with
//! `lut[m] > 0`, inside the blit's own clip — `text::visible`, the same geometry `blit_mask` uses):
//! * a pixel exactly ONE blit can write is a `single`. When the background under the ink has at most
//!   `MAX_PAL` colours (the lane's flat panel), a step evaluates `rnd_u8(c·cov + d·inv)` — the scalar
//!   body's arithmetic and order, `cov = cov_table(lut, c[3]·op)[m]` — once per `(item, colour, m)`
//!   and every pixel is a table read (TABLE mode); on a busier background each pixel is blended from
//!   its stored `(item, m, background)` (DIRECT mode: no zero-coverage pixels, no per-glyph setup);
//! * a pixel two or more blits can write (overlapping glyph boxes) is a `multi`: the step replays
//!   its blits in paint order on the background pixel, exactly as the sequential blits would.
//!
//! An entry whose coverage is `<= 0` this step evaluates to the background pixel itself, which is
//! what the frame already holds there (the restore), so writing it equals not writing it. With
//! `c[3]·op` finite, `lut[m] == 0` gives coverage exactly `0` and is skipped by both paths alike;
//! a non-finite alpha falls back to the blit path.
//!
//! Preconditions, checked every step (any miss = the normal `paint_one` path, unchanged): every item
//! is a value item, the frame is painted direct (`org == (0, 0)`), the items' placements are the
//! very `Arc`s the map was built from (`Replay::value_glyphs` — a face swap or any placement input
//! change hands back a new one), the clips, the gamma LUT and the frame size match, and the ink lies
//! inside the band the step just restored (so the destination really is the cached background).
//! Gate: `tests/message_fade_pixels.rs` (every step of every mode against the uncached path) and
//! `fadeink_tests` (map vs blit path over overlaps, clips, colours, alphas and a background with
//! many colours). Lever: `DASHGO_KIOSK_FADE_INK=0` keeps the blit path.
use std::sync::Arc;

use tiny_skia::Pixmap;

use super::scene::{Item, Kind};
use super::text::{cov_table, rnd_u8, visible};
use super::vrun::VGlyph;
use super::Replay;

/// The fade cache's ink-map slot (owned by `kiosk::msgfade_layer`, dropped with its cache).
pub struct InkSlot {
    map: Option<InkMap>,
    off: bool,
    /// steps painted from the map (tests assert the fast path engaged)
    pub hits: u64,
}

impl InkSlot {
    /// `DASHGO_KIOSK_FADE_INK=0` (A/B lever) turns the map off: every step blits.
    pub fn new() -> InkSlot { InkSlot::with_off(InkSlot::env_off()) }
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn with_off(off: bool) -> InkSlot { InkSlot { map: None, off, hits: 0 } }
    /// The A/B lever's reading (`DASHGO_KIOSK_FADE_INK=0` = off).
    pub fn env_off() -> bool { std::env::var("DASHGO_KIOSK_FADE_INK").is_ok_and(|v| v == "0") }
}

impl Default for InkSlot {
    fn default() -> InkSlot { InkSlot::new() }
}

/// Background colours under the ink up to which the map runs in TABLE mode.
const MAX_PAL: usize = 4;

struct InkMap {
    /// per item: its placement (identity) and clip bits
    runs: Vec<(Arc<[VGlyph]>, [u32; 4])>,
    lut: [u8; 256],
    dims: (u32, u32),
    /// bounds of every pixel the map writes, screen `[x0, y0, x1, y1]` (empty = no ink)
    bbox: [i32; 4],
    /// TABLE mode (the background under the ink has at most `MAX_PAL` colours): the colours, and
    /// per single pixel `(frame pixel index, ((item · P + colour) << 8) | m)` — a step evaluates
    /// `items · P · 256` entries once and every pixel is a table read
    palette: Vec<[u8; 4]>,
    singles: Vec<(u32, u32)>,
    /// DIRECT mode (a busier background): per single pixel `(index, item, m, background)`, blended
    /// per step — the blit's arithmetic without its zero-coverage pixels and per-glyph setup
    direct: Vec<(u32, u16, u8, [u8; 4])>,
    /// (frame pixel index, background pixel, chain start, chain end)
    multi: Vec<(u32, [u8; 4], u32, u32)>,
    /// the blits of a multi pixel, in paint order: (item, mask byte)
    chain: Vec<(u16, u8)>,
    glyphs: u64,
}

/// One blit's exact write: `rows_scalar`'s body for a pixel whose coverage is `cov`.
#[inline(always)]
fn blend(c: [f32; 4], cov: f32, d: [u8; 4]) -> [u8; 4] {
    if cov <= 0.0 { return d; }
    let inv = 1.0 - cov;
    [rnd_u8(c[0] * cov + d[0] as f32 * inv), rnd_u8(c[1] * cov + d[1] as f32 * inv), rnd_u8(c[2] * cov + d[2] as f32 * inv), 255]
}

fn value_of(it: &Item) -> Option<&super::scene::ValueItem> {
    match &it.kind { Kind::Value(v) => Some(v), _ => None }
}

impl Replay {
    /// Paint `items` from the slot's ink map when every precondition holds (module doc); `false`
    /// leaves the frame untouched and the caller blits. `p`/`bg` are the fade cache's region and
    /// its pixels, `restored` the band the step has just copied from `bg`.
    pub(crate) fn fade_ink(&mut self, slot: &mut InkSlot, p: [i32; 4], restored: [i32; 4], bg: &Pixmap, items: &[&Arc<Item>]) -> bool {
        if slot.off || self.org != (0, 0) || items.len() > u16::MAX as usize { return false; }
        let mut runs = Vec::with_capacity(items.len());
        for it in items {
            let Some(v) = value_of(it) else { return false };
            runs.push((self.value_glyphs(v), it.clip.map(f32::to_bits)));
        }
        let dims = (self.pm.width(), self.pm.height());
        let fresh = slot.map.as_ref().is_some_and(|m| {
            m.lut == self.lut && m.dims == dims && m.runs.len() == runs.len()
                && m.runs.iter().zip(&runs).all(|(a, b)| Arc::ptr_eq(&a.0, &b.0) && a.1 == b.1)
        });
        if !fresh { slot.map = self.build_ink(items, runs, p, bg); }
        let Some(m) = slot.map.as_ref() else { return false };
        let b = m.bbox;
        let inside = b[2] <= b[0] || b[3] <= b[1]
            || (b[0] >= restored[0] && b[1] >= restored[1] && b[2] <= restored[2] && b[3] <= restored[3]);
        if !inside { return false; }
        // per item: colour and coverage table (a non-finite alpha is the blit path's business)
        let mut cs = Vec::with_capacity(items.len());
        let mut covs = Vec::with_capacity(items.len());
        for it in items {
            let v = value_of(it).expect("checked above");
            let ca = v.c[3] * it.op;
            if !ca.is_finite() { return false; }
            cs.push(v.c);
            covs.push(cov_table(&self.lut, ca));
        }
        let data = self.pm.data_mut();
        if !m.singles.is_empty() {
            let mut vals = Vec::with_capacity(items.len() * m.palette.len() * 256);
            for k in 0..items.len() {
                for &d in &m.palette { vals.extend((0..256).map(|mm| blend(cs[k], covs[k][mm], d))); }
            }
            for &(px, ci) in &m.singles {
                let o = px as usize * 4;
                data[o..o + 4].copy_from_slice(&vals[ci as usize]);
            }
        }
        for &(px, k, mm, d) in &m.direct {
            let o = px as usize * 4;
            data[o..o + 4].copy_from_slice(&blend(cs[k as usize], covs[k as usize][mm as usize], d));
        }
        for &(px, d, s, e) in &m.multi {
            let mut v = d;
            for &(k, mm) in &m.chain[s as usize..e as usize] {
                v = blend(cs[k as usize], covs[k as usize][mm as usize], v);
            }
            let o = px as usize * 4;
            data[o..o + 4].copy_from_slice(&v);
        }
        // the counters the blit path keeps (stats only)
        self.pc.kinds[4] += items.len() as u64;
        self.pc.input_glyphs += m.glyphs;
        self.pc.glyph_hits += m.glyphs;
        slot.hits += 1;
        true
    }

    /// Build the map for `items` (placements `runs`) over the cached background `bg` at `p`.
    /// `None` when a glyph raster is missing or the ink leaves the cached region.
    fn build_ink(&mut self, items: &[&Arc<Item>], runs: Vec<(Arc<[VGlyph]>, [u32; 4])>, p: [i32; 4], bg: &Pixmap) -> Option<InkMap> {
        // raster (or touch) every glyph first, exactly as `paint_value` would
        let mut keys = Vec::new();
        for (k, it) in items.iter().enumerate() {
            let v = value_of(it)?;
            for g in runs[k].0.iter() {
                keys.push((k as u16, self.glyph(g.fi, v.px, g.gid, g.sub, g.bold), g.x, g.by, it.clip));
            }
        }
        let fw = self.pm.width() as i32;
        let mut blits = Vec::with_capacity(keys.len());
        let mut ub = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        for &(k, key, x, by, clip) in &keys {
            let e = &self.gc.map.get(&key)?.v;
            let Some(g) = visible(&self.pm, self.org, x + e.0, by - e.1, e.2, e.3, clip) else { continue };
            let (x0, y0) = (g.x + g.i0, g.y + g.j0);
            ub = [ub[0].min(x0), ub[1].min(y0), ub[2].max(g.x + g.i1), ub[3].max(g.y + g.j1)];
            blits.push((k, g, &e.4));
        }
        let lut = self.lut;
        let mut map = InkMap { runs, lut, dims: (self.pm.width(), self.pm.height()), bbox: [0, 0, 0, 0], palette: Vec::new(),
            singles: Vec::new(), direct: Vec::new(), multi: Vec::new(), chain: Vec::new(), glyphs: keys.len() as u64 };
        if blits.is_empty() { return Some(map); }
        // writes per pixel over the blits' union box
        let (uw, uh) = ((ub[2] - ub[0]) as usize, (ub[3] - ub[1]) as usize);
        let mut count = vec![0u8; uw * uh];
        let mut ib = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        for (_, g, a) in &blits {
            for j in g.j0..g.j1 {
                let row = &a[(j * g.w) as usize..];
                for i in g.i0..g.i1 {
                    if lut[row[i as usize] as usize] == 0 { continue; }
                    let (x, y) = (g.x + i, g.y + j);
                    let c = &mut count[(y - ub[1]) as usize * uw + (x - ub[0]) as usize];
                    *c = c.saturating_add(1);
                    ib = [ib[0].min(x), ib[1].min(y), ib[2].max(x + 1), ib[3].max(y + 1)];
                }
            }
        }
        if ib[2] <= ib[0] { return Some(map); }
        if ib[0] < p[0] || ib[1] < p[1] || ib[2] > p[2] || ib[3] > p[3] { return None; }
        map.bbox = ib;
        let (bw, bd) = (bg.width() as usize, bg.data());
        let bgpx = |x: i32, y: i32| -> [u8; 4] {
            let o = ((y - p[1]) as usize * bw + (x - p[0]) as usize) * 4;
            [bd[o], bd[o + 1], bd[o + 2], bd[o + 3]]
        };
        // multi pixels collect their blits with a paint-order sequence (blit order, then row-major
        // inside a blit), sorted into per-pixel chains below
        let mut multi: Vec<(u32, u32, u16, u8)> = Vec::new();
        let mut pal_ok = true;
        for (k, g, a) in &blits {
            for j in g.j0..g.j1 {
                let row = &a[(j * g.w) as usize..];
                for i in g.i0..g.i1 {
                    let m = row[i as usize];
                    if lut[m as usize] == 0 { continue; }
                    let (x, y) = (g.x + i, g.y + j);
                    let px = (y * fw + x) as u32;
                    if count[(y - ub[1]) as usize * uw + (x - ub[0]) as usize] == 1 {
                        let d = bgpx(x, y);
                        if pal_ok && !map.palette.contains(&d) {
                            if map.palette.len() < MAX_PAL { map.palette.push(d) } else { pal_ok = false }
                        }
                        map.direct.push((px, *k, m, d));
                    } else {
                        multi.push((px, multi.len() as u32, *k, m));
                    }
                }
            }
        }
        if pal_ok {
            let np = map.palette.len() as u32;
            map.singles = map.direct.drain(..).map(|(px, k, m, d)| {
                let c = map.palette.iter().position(|q| *q == d).expect("in the palette") as u32;
                (px, ((k as u32 * np + c) << 8) | m as u32)
            }).collect();
        } else {
            map.palette.clear();
        }
        multi.sort_unstable_by_key(|e| (e.0, e.1));
        let mut i = 0;
        while i < multi.len() {
            let px = multi[i].0;
            let s = map.chain.len() as u32;
            while i < multi.len() && multi[i].0 == px { map.chain.push((multi[i].2, multi[i].3)); i += 1; }
            map.multi.push((px, bgpx((px as i32) % fw, (px as i32) / fw), s, map.chain.len() as u32));
        }
        Some(map)
    }
}

#[cfg(test)]
#[path = "fadeink_tests.rs"]
mod fadeink_tests;
