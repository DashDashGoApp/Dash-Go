// Group transforms (T1 chunk 4): a contiguous run of scene items sharing one affine `xf` (+ `gop`)
// — e.g. the chore wheel's rotating segments, its scaled frame ring, its pulsing label — is painted
// ONCE into a cached layer pixmap (contents: the members' exact untransformed paints, org = the
// layer origin, so every raster path matches a full-frame paint exactly, same margin argument as
// damage.rs PAD), then composited with the transform by our own exact bilinear sampler (blit_layer)
// evaluated in canvas coordinates — byte-identical from full-frame and partial-paint contexts.
// The layer cache is keyed by content only (member identity hashes + animated op/colour variants +
// layer rect), never by the transform: rotating/scaling re-blits the same bytes.
//
// Deviation from WebKit (documented, deliberate): WebKit composites transforms with its own
// sampler (bilinear under accelerated compositing, bicubic-ish "low quality" heuristics vary by
// version/platform); we pin Bilinear everywhere, so full frames and partial repaints are
// byte-identical to each other (the test bar) — the reference for look parity is visual.
use std::sync::Arc;

use tiny_skia::{Pixmap, Transform};

use super::sampler::blit_layer;

use super::scene::{mapped_bbox, Item};
use super::Replay;

/// Layer margin around the members' union bbox: keeps item raster paths strictly inside the layer
/// pixmap so edge-anchored AA decisions match a full-frame paint (identical to damage.rs PAD).
pub(crate) const MARGIN: i32 = 8;

/// Cache key: (content identity, animated variant, layer rect). Content identity is the ordered
/// member hashes mixed with the layer rect origin; the variant mixes per-member op/colour bits
/// (the fields with_op/with_color change without touching the hash).
pub(crate) type GroupKey = (u64, u64, [i32; 4]);

/// The layer rect (canvas coords, integer): union of member bboxes, floored/ceiled, clamped to
/// the canvas. Empty/invalid → None (nothing to composite).
pub(crate) fn layer_rect(members: &[&Item]) -> Option<[i32; 4]> {
    let mut u = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for m in members {
        u = [u[0].min(m.bbox[0]), u[1].min(m.bbox[1]), u[2].max(m.bbox[2]), u[3].max(m.bbox[3])];
    }
    let r = [u[0].floor() as i32, u[1].floor() as i32, u[2].ceil() as i32, u[3].ceil() as i32];
    let r = [r[0].max(0), r[1].max(0), r[2].min(super::scene::W as i32), r[3].min(super::scene::H as i32)];
    (r[2] > r[0] && r[3] > r[1]).then_some(r)
}

fn mix(h: &mut std::collections::hash_map::DefaultHasher, v: u64) {
    use std::hash::Hash;
    v.hash(h);
}

/// Cache keys for one group run (same xf+gop already checked by the caller).
pub(crate) fn group_keys(members: &[&Item], rect: [i32; 4]) -> GroupKey {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::Hasher;
    let mut a = DefaultHasher::new();
    let mut b = DefaultHasher::new();
    for x in rect { mix(&mut a, x as u32 as u64); }
    for m in members {
        mix(&mut a, m.hash);
        mix(&mut b, m.op.to_bits() as u64);
        if let Some(c) = m.color() { for v in c { mix(&mut b, v.to_bits() as u64); } }
    }
    (a.finish(), b.finish(), rect)
}

/// Does the group's transformed bounds intersect the cull rect? (Groups are never split by
/// culling — the layer's contents are cull-independent.)
pub(crate) fn group_hits(members: &[&Item], cull: Option<[i32; 4]>) -> bool {
    let Some(c) = cull else { return true };
    let mut u = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for m in members {
        let b = mapped_bbox(m);
        u = [u[0].min(b[0]), u[1].min(b[1]), u[2].max(b[2]), u[3].max(b[3])];
    }
    !(u[2] <= c[0] as f32 || u[0] >= c[2] as f32 || u[3] <= c[1] as f32 || u[1] >= c[3] as f32)
}

impl Replay {
    /// Composite one group run (members share xf+gop, xf non-identity): take the cached layer for
    /// the run (build on miss), then blit it transformed, clipped to its transformed bounds by
    /// draw_pixmap's own destination clip. `org` is the current paint origin (full frame: 0,0).
    ///
    /// Cache purity: layer contents depend only on the members' untransformed paints (build_layer
    /// swaps in its own canvas-anchored origin), so the cache is valid across full and partial paints.
    pub(crate) fn paint_group(&mut self, members: &[Arc<Item>], gop: f32, xf: Transform) {
        let refs: Vec<&Item> = members.iter().map(|m| m.as_ref()).collect();
        let Some(rect) = layer_rect(&refs) else { return };
        let key = group_keys(&refs, rect);
        if !self.groups.touch(&key) {
            let layer = match self.build_layer(&refs, rect) { Some(l) => l, None => return };
            self.groups.insert(key, layer);
        }
        {
            let t0 = std::time::Instant::now();
            let Some(inv) = xf.invert() else { return };
            let e = &self.groups.map[&key].v;
            let (ex, ey) = (e.x as f32, e.y as f32);
            let (ew, eh) = (e.w as f32, e.h as f32);
            let mut q = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            for (cx, cy) in [(ex, ey), (ex + ew, ey), (ex, ey + eh), (ex + ew, ey + eh)] {
                let (dx, dy) = (cx * xf.sx + cy * xf.kx + xf.tx, cx * xf.ky + cy * xf.sy + xf.ty);
                q = [q[0].min(dx), q[1].min(dy), q[2].max(dx), q[3].max(dy)];
            }
            let r = [q[0].floor().max(0.0) as i32, q[1].floor().max(0.0) as i32,
                     q[2].ceil().min(super::scene::W) as i32, q[3].ceil().min(super::scene::H) as i32];
            // destination clamp additionally to the strip pixmap (org-anchored target window)
            let r = [r[0].max(self.org.0), r[1].max(self.org.1),
                     r[2].min(self.org.0 + self.pm.width() as i32), r[3].min(self.org.1 + self.pm.height() as i32)];
            if r[2] <= r[0] || r[3] <= r[1] { return; }
            let Replay { pm, groups, org, .. } = self;
            let e = &groups.map[&key].v;
            let (vis, op) = blit_layer(pm, *org, e, inv, gop.clamp(0.0, 1.0), [r[0], r[1], r[2], r[3]]);
            let dt = t0.elapsed().as_micros() as usize;
            let st = &mut self.stats;
            let bk = (key.0 % 8) as usize;
            *st.entry(["blit_v0","blit_v1","blit_v2","blit_v3","blit_v4","blit_v5","blit_v6","blit_v7"][bk]).or_default() += vis;
            *st.entry(["blit_o0","blit_o1","blit_o2","blit_o3","blit_o4","blit_o5","blit_o6","blit_o7"][bk]).or_default() += op;
            *st.entry("us_blit").or_default() += dt;
            *st.entry("blit_vis").or_default() += vis;
            *st.entry("blit_op").or_default() += op;
        }
    }
}

impl Replay {
    /// Paint the members untransformed into a MARGIN-padded layer pixmap at origin rect−MARGIN.
    /// The pixmap is transparent before painting (CSS transform layers are transparent); the bytes
    /// are stored PREMULTIPLIED for the sampler. Layers are cached across full and partial paints;
    /// member clip masks are canvas-coordinate cache entries, so a member's paint is
    /// origin-independent and the layer is cache-pure by construction.
    fn build_layer(&mut self, members: &[&Item], rect: [i32; 4]) -> Option<Layer> {
        let (mx0, my0) = (rect[0] - MARGIN, rect[1] - MARGIN);
        let (mx1, my1) = (rect[2] + MARGIN, rect[3] + MARGIN);
        let (w, h) = ((mx1 - mx0) as u32, (my1 - my0) as u32);
        let mut lay = Pixmap::new(w, h)?;
        let outer = std::mem::replace(&mut self.pm, lay);
        let outer_org = self.org;
        self.org = (mx0, my0);
        // FX27d: a group layer is CACHED and reused at other transforms/damage bands, so its
        // contents must never be shaped by the band of the pass that happened to build it.
        let outer_band = self.band.take();
        for m in members { self.paint_one(m); }
        self.band = outer_band;
        lay = std::mem::replace(&mut self.pm, outer);
        self.org = outer_org;
        let (sw, sh) = (lay.width(), lay.height());
        let mut data = lay.data().to_vec();
        for p in data.chunks_exact_mut(4) {
            let a = p[3];
            if a != 255 {
                for c in p[..3].iter_mut() { *c = (((*c as u32) * a as u32 + 127) / 255) as u8; }
            }
        }
        Some(Layer { amip16: alpha_mip(&data, sw, sh, 16), amip4: alpha_mip(&data, sw, sh, 4), data, w: sw, h: sh, x: mx0, y: my0 })
    }
}

/// A cached group layer: PREMULTIPLIED raw bytes + size + canvas origin (kept as a Vec because
/// tiny-skia's Pixmap cannot be stored beside a borrow cycle through self.pm; the copy happens
/// once per build, never per blit) + a 16x16-block max-alpha mip used by the sampler to skip
/// destination blocks whose whole sampling window is provably transparent (byte-exact skip), plus
/// the same mip at 4-px granularity for sub-block skips inside a partly-nonzero 16-block.
pub(crate) struct Layer {
    pub data: Vec<u8>,
    /// Max source alpha per non-overlapping 16x16 texel block (ceil rows x ceil cols).
    pub amip16: Vec<u8>,
    /// Max source alpha per non-overlapping 4x4 texel block (ceil rows x ceil cols).
    pub amip4: Vec<u8>,
    pub w: u32,
    pub h: u32,
    /// Canvas coord of layer pixel (0,0) — the MARGIN-padded bbox corner it was painted at.
    pub x: i32,
    pub y: i32,
}

/// `mb`-block max-alpha mip over premul RGBA bytes (alpha at byte 3 of each pixel).
pub(crate) fn alpha_mip(data: &[u8], w: u32, h: u32, mb: usize) -> Vec<u8> {
    let cw = mb;
    let (mc, mr) = ((w as usize).div_ceil(cw), (h as usize).div_ceil(cw));
    let mut m = vec![0u8; mc * mr];
    for j in 0..h as usize {
        for i in 0..w as usize {
            let a = data[(j * w as usize + i) * 4 + 3];
            let c = &mut m[(j / cw) * mc + i / cw];
            if a > *c { *c = a; }
        }
    }
    m
}

impl super::cache::Cost for Layer {
    fn cost(&self) -> usize { self.data.len() }
}
