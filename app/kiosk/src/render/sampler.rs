// The group-layer compositor (T1 chunk 4b perf): bilinear sampling + premultiplied source-over,
// integer arithmetic with power-of-two scales, conservative alpha-mip block skipping. The original f32 sampler
// (`blit_layer_f32`, kept in sampler_tests.rs as the unit-test reference) costs ~260 cycles per
// blended pixel on the Pi Zero 2 W's in-order A53 (f32 divides are non-pipelined), and the
// scene's ring/label layers visit ~100k fully-transparent destination pixels per frame; blit
// alone was ~47 ms against a 16 ms gate.
//
// Semantics preserved exactly as the f32 path: canvas pixel centre -> layer texel coord, 4-tap
// bilinear weights, premul source-over, out-of-layer texels transparent, deterministic from any
// paint origin (the x-advance is an exact integer DDA, so a canvas pixel samples identical
// texels/weights in full-frame and partial-paint contexts — this is what keeps the byte-exact
// incremental-vs-full spin tests green). Alpha-mip block skips only elide destination pixels
// whose entire sampling window lies inside provably alpha-0 texel blocks (where the f32 sampler
// also leaves the destination untouched), so they are byte- — not merely look- — equivalent.
//
// Fixed point: matrix coefficients at QM=20 half-pixel scale (position error < 0.004 px over the
// whole canvas — a texel index can never flip), weights at Q=10 (weight quantization < 0.1% of a
// texel step). Scales are powers of two — color/alpha in 8.8 ("256 = one texel byte"), u8 alpha
// mapped to 0..65535 via a*257 — so the blend is shifts only (no divisions on the hot paths).
// Output differs from the f32 reference by <= 3/255 per channel (asserted against blit_layer_f32
// on every architecture); nothing pins blit output bytes (frame goldens are static scenes; the
// byte-exact spin tests compare two paths through THIS function), and 3/255 is inside the
// project's cross-arch look tolerance.
use tiny_skia::{Pixmap, Transform};

use super::group::Layer;

#[cfg(test)]
mod sampler_tests;

const Q: i64 = 10;                    // subpixel precision of the sampled coord / weights
const WMAX: i64 = 1 << Q;             // w00+w10+w01+w11 == WMAX^2 == 2^20 exactly
const QM: i64 = 20;                   // matrix coefficient precision
const HM: i64 = 1 << (QM - 1);        // half-pixel scale: canvas coord x maps via hx = 2x+1
const ROUND: i64 = 1 << (QM - Q - 1); // round-to-nearest for the QM -> Q rescale
pub(super) const MB: usize = 16;      // coarse alpha-mip block edge (Layer::amip16)
const MB4: usize = 4;                 // sub-block skip granularity (Layer::amip4)

/// u8 = round(v88 / 256) saturating (v88 is an 8.8-scale premul channel value).
#[inline(always)]
fn u8_of(v88: i32) -> u8 { let n = (v88 + 128) >> 8; if n > 255 { 255 } else if n < 0 { 0 } else { n as u8 } }

/// Composite one cached layer with the transform's inverse, sampling at canvas pixel centres.
/// Returns (pixels visited, pixels blended); identical outputs from any paint context.
pub(crate) fn blit_layer(pm: &mut Pixmap, org: (i32, i32), l: &Layer, inv: Transform, gop: f32, rect: [i32; 4]) -> (usize, usize) {
    let (pw, ph) = (pm.width() as usize, pm.height() as usize);
    let (lw, lh) = (l.w as i64, l.h as i64);
    let (ld, d) = (&l.data, pm.data_mut());
    // sx * 2^QM = hx*ax + hy*bx + cx0, with hx = 2x+1 (likewise for sy): the inverse matrix
    // scaled by 2^(QM-1); constants fold the layer origin and the pixel-centre +0.5.
    let f2q = |v: f32| (f64::from(v) * f64::from(HM as f32)).round() as i64;
    let (ax, bx) = (f2q(inv.sx), f2q(inv.kx));
    let (ay, by) = (f2q(inv.ky), f2q(inv.sy));
    let fq = |v: f32| (f64::from(v) * (1i64 << QM) as f64).round() as i64;
    let (cx0, cy0) = (fq(inv.tx - l.x as f32 - 0.5), fq(inv.ty - l.y as f32 - 0.5));
    let gq15 = ((gop * 32768.0).round() as i32).clamp(0, 32768); // opacity in 15-bit 0..1 scale
    let stride4 = (lw * 4) as usize;
    let (x0, x1) = (rect[0].max(org.0), rect[2].min(org.0 + pw as i32));
    let mcols = (lw as usize).div_ceil(MB); // mip cell grid columns
    let mut vis = 0usize;
    let mut op = 0usize;
    let mut yb = rect[1].max(org.1);
    while yb < rect[3] {
        let yb1 = (yb + MB as i32).min(rect[3]);
        // sampled-coord extrema over the block row: t24 is linear in x and y, so the corners
        // bound the interior; ±2 texels of margin covers the bilinear taps at those extremes.
        let tr = |hy: i64, hx: i64| (hx * ay + hy * by + cy0) >> QM;
        let (hy0, hy1) = (2 * yb as i64 + 1, 2 * (yb1 - 1) as i64 + 1);
        let (hx0g, hx1g) = (2 * x0 as i64 + 1, 2 * (x1 - 1) as i64 + 1);
        let (t00, t01) = (tr(hy0, hx0g), tr(hy0, hx1g));
        let (t10, t11) = (tr(hy1, hx0g), tr(hy1, hx1g));
        let (jlo, jhi) = (t00.min(t01).min(t10).min(t11) - 2, t00.max(t01).max(t10).max(t11) + 2);
        if jhi >= 0 && jlo < lh {
            let mut xb = x0;
            while xb < x1 {
                let xb1 = (xb + MB as i32).min(x1);
                // texel-col extrema of THIS destination block; clamp to the layer (outside texels
                // are transparent) and OR the covering mip cells: all-zero means the whole block's
                // sampling windows are alpha-0, so every pixel visit can be skipped byte-exactly.
                let tc = |hx: i64, hy: i64| (hx * ax + hy * bx + cx0) >> QM;
                let (hx0b, hx1b) = (2 * xb as i64 + 1, 2 * (xb1 - 1) as i64 + 1);
                let (b00, b01) = (tc(hx0b, hy0), tc(hx1b, hy0));
                let (b10, b11) = (tc(hx0b, hy1), tc(hx1b, hy1));
                let (ilo, ihi) = (b00.min(b01).min(b10).min(b11) - 2, b00.max(b01).max(b10).max(b11) + 2);
                if ihi >= 0 && ilo < lw {
                    let (ilo, ihi) = (ilo.max(0), ihi.max(0).min(lw - 1));
                    let (jlo2, jhi2) = (jlo.max(0), jhi.max(0).min(lh - 1));
                    let (c0, c1) = (ilo as usize / MB, ihi as usize / MB);
                    let (r0, r1) = (jlo2 as usize / MB, jhi2 as usize / MB);
                    let mut any = 0u8;
                    for r in r0..=r1 {
                        for c in c0..=c1 {
                            any |= l.amip16[r * mcols + c];
                        }
                    }
                    if any != 0 {
                        // Sub-block skip: inside a partly-nonzero 16-px block, walk 4x4 dest
                        // sub-blocks and skip any whose texel sampling window (±2 taps, clamped
                        // to the layer) covers only alpha-0 4-px mip cells. Such a window makes
                        // every tap alpha 0, so the scalar blend is a provable no-op
                        // (blend_tail returns 0 writing nothing) — byte-exact, same argument as
                        // the coarse skip; ~45% of spin-visit pixels land in these leak blocks.
                        let s4c = (lw as usize).div_ceil(MB4);
                        let mut ys = yb;
                        while ys < yb1 {
                            let ys1 = (ys + MB4 as i32).min(yb1);
                            let (hy0s, hy1s) = (2 * ys as i64 + 1, 2 * (ys1 - 1) as i64 + 1);
                            let (q0, q1) = (tr(hy0s, hx0g), tr(hy0s, hx1g));
                            let (q2, q3) = (tr(hy1s, hx0g), tr(hy1s, hx1g));
                            let (slo, shi) = (q0.min(q1).min(q2).min(q3) - 2, q0.max(q1).max(q2).max(q3) + 2);
                            if shi >= 0 && slo < lh {
                                let mut xs = xb;
                                while xs < xb1 {
                                    let xs1 = (xs + MB4 as i32).min(xb1);
                                    let (hx0s, hx1s) = (2 * xs as i64 + 1, 2 * (xs1 - 1) as i64 + 1);
                                    let (v0, v1) = (tc(hx0s, hy0s), tc(hx1s, hy0s));
                                    let (v2, v3) = (tc(hx0s, hy1s), tc(hx1s, hy1s));
                                    let (ilo, ihi) = (v0.min(v1).min(v2).min(v3) - 2, v0.max(v1).max(v2).max(v3) + 2);
                                    let (w0, w1) = (tr(hy0s, hx0s), tr(hy0s, hx1s));
                                    let (w2, w3) = (tr(hy1s, hx0s), tr(hy1s, hx1s));
                                    let (jlo, jhi) = (w0.min(w1).min(w2).min(w3) - 2, w0.max(w1).max(w2).max(w3) + 2);
                                    if ihi >= 0 && ilo < lw && jhi >= 0 && jlo < lh {
                                        let (c0, c1) = (ilo.max(0) as usize / MB4, ihi.max(0).min(lw - 1) as usize / MB4);
                                        let (r0, r1) = (jlo.max(0) as usize / MB4, jhi.max(0).min(lh - 1) as usize / MB4);
                                        let mut any4 = 0u8;
                                        for r in r0..=r1 {
                                            for c in c0..=c1 { any4 |= l.amip4[r * s4c + c]; }
                                        }
                                        if any4 != 0 {
                                            for y in ys..ys1 {
                                                let dy = y - org.1;
                                                if dy < 0 || (dy as usize) >= ph { continue; }
                                                let mut di = ((dy as usize) * pw + (xs - org.0) as usize) * 4;
                                                let hy = (2 * y + 1) as i64;
                                                let (row_x, row_y) = (hy * bx + cx0, hy * by + cy0);
                                                let hx0 = (2 * xs + 1) as i64;
                                                let (mut s24, mut t24) = (hx0 * ax + row_x, hx0 * ay + row_y);
                                                for _x in xs..xs1 {
                                                    let (sxq, txq) = ((s24 + ROUND) >> (QM - Q), (t24 + ROUND) >> (QM - Q));
                                                    s24 += 2 * ax;
                                                    t24 += 2 * ay;
                                                    let (i0, j0) = (sxq >> Q, txq >> Q); // arithmetic shift = floor
                                                    let (u, v) = (sxq & (WMAX - 1), txq & (WMAX - 1));
                                                    let w = [(WMAX - u) * (WMAX - v), u * (WMAX - v), (WMAX - u) * v, u * v];
                                                    vis += 1;
                                                    if i0 < 0 || j0 < 0 || i0 + 1 >= lw || j0 + 1 >= lh {
                                                        // band edge: per-tap transparent semantics (few % of a frame)
                                                        op += blend_pixel(ld, lw, lh, i0, j0, d, di, w, gq15);
                                                    } else {
                                                        let o00 = ((j0 * lw + i0) as usize) * 4;
                                                        op += blend_fast(ld, o00, stride4, d, di, w, gq15);
                                                    }
                                                    di += 4;
                                                }
                                            }
                                        }
                                    }
                                    xs = xs1;
                                }
                            }
                            ys = ys1;
                        }
                    }
                }
                xb = xb1;
            }
        }
        yb = yb1;
    }
    (vis, op)
}

/// Interior fast-path blend (x86 production; on aarch64 the translucent-destination fallback of
/// sampler_neon::blend_fast — identical formula on both sides). All four taps are inside the
/// layer at o00, o00+4, o00+stride4, o00+stride4+4. Returns 1 if anything was blended.
#[inline(always)]
pub(super) fn blend_fast(ld: &[u8], o00: usize, stride4: usize, d: &mut [u8], di: usize, w: [i64; 4], gq15: i32) -> usize {
    let o = [o00, o00 + 4, o00 + stride4, o00 + stride4 + 4];
    let aq = ld[o[0] + 3] as i64 * w[0] + ld[o[1] + 3] as i64 * w[1] + ld[o[2] + 3] as i64 * w[2] + ld[o[3] + 3] as i64 * w[3];
    let mut cs = [0i32; 3];
    for c in 0..3 {
        let cq = ld[o[0] + c] as i64 * w[0] + ld[o[1] + c] as i64 * w[1] + ld[o[2] + c] as i64 * w[2] + ld[o[3] + c] as i64 * w[3];
        cs[c] = ((cq + 2048) >> 12) as i32;
    }
    blend_tail(aq, cs, d, di, gq15)
}

/// Band-edge blend: per-tap bounds, out-of-layer texels transparent (few % of a frame).
#[inline(always)]
pub(super) fn blend_pixel(ld: &[u8], lw: i64, lh: i64, i0: i64, j0: i64, d: &mut [u8], di: usize, w: [i64; 4], gq15: i32) -> usize {
    let tap = |i: i64, j: i64, c: usize| -> i64 {
        if i >= 0 && j >= 0 && i < lw && j < lh { ld[((j * lw + i) as usize) * 4 + c] as i64 } else { 0 }
    };
    let aq = tap(i0, j0, 3) * w[0] + tap(i0 + 1, j0, 3) * w[1] + tap(i0, j0 + 1, 3) * w[2] + tap(i0 + 1, j0 + 1, 3) * w[3];
    let mut cs = [0i32; 3];
    for c in 0..3 {
        let cq = tap(i0, j0, c) * w[0] + tap(i0 + 1, j0, c) * w[1] + tap(i0, j0 + 1, c) * w[2] + tap(i0 + 1, j0 + 1, c) * w[3];
        cs[c] = ((cq + 2048) >> 12) as i32;
    }
    blend_tail(aq, cs, d, di, gq15)
}

/// Shared source-over tail: apply opacity, then blend the premul color cs (8.8) over the
/// destination byte. Scales are powers of two (u8 alpha -> 0..65535 via a*257); the only
/// division is the unpremultiply for a translucent destination (rare). Returns 1 if blended.
#[inline(always)]
fn blend_tail(aq: i64, mut cs: [i32; 3], d: &mut [u8], di: usize, gq15: i32) -> usize {
    let mut a88 = ((aq + 2048) >> 12) as i32; // bilinear alpha, 8.8 scale (<= 65280)
    if gq15 != 32768 {
        a88 = ((a88 as i64 * gq15 as i64 + 16384) >> 15) as i32;
        for v in cs.iter_mut() { *v = ((*v as i64 * gq15 as i64 + 16384) >> 15) as i32; }
    }
    let ae = (a88 + 128) >> 8; // effective source alpha as u8 (bilinear alpha x opacity)
    if ae == 0 { return 0; }
    if d[di + 3] == 255 {
        // opaque destination: out_prem = cs + d*(1 - alpha), out_a = 255 exactly
        for c in 0..3 {
            let term = if ae >= 255 { 0 } else { (((d[di + c] as i32 * (255 - ae)) * 257 + 32768) >> 16) << 8 };
            d[di + c] = u8_of(cs[c] + term);
        }
        d[di + 3] = 255;
    } else {
        // translucent destination: full source-over with a (rare, integer) unpremultiply
        let da = d[di + 3] as i64;
        let p88 = if ae >= 255 { 0 } else { (((da * (255 - ae) as i64) * 257 + 32768) >> 16) << 8 };
        let oa88 = (a88 as i64) + p88;
        if oa88 <= 0 { d[di..di + 4].copy_from_slice(&[0, 0, 0, 0]); return 1; }
        for c in 0..3 {
            let dca = (d[di + c] as i64) * da;
            let dc = if ae >= 255 { 0 } else { ((dca * (255 - ae) as i64) * 257 + 32768) >> 16 };
            let prem = (cs[c] as i64) + dc;
            let v = ((prem << 8) + (oa88 >> 1)) / oa88;
            d[di + c] = if v > 255 { 255 } else if v < 0 { 0 } else { v as u8 };
        }
        d[di + 3] = u8_of(oa88 as i32);
    }
    1
}
