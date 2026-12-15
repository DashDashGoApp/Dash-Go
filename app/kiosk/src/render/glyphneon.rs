//! FX56 — the glyph coverage blend in NEON (`render::text::blit_mask`'s aarch64 body).
//!
//! `blit_mask` is 22 % of the frame's self time on the dev device (FX46's profile), and its ship
//! shape — one pixel per iteration in `f32` with the channels 2-lane SLP'd by LLVM — is 40
//! instructions a pixel. This kernel does eight pixels per iteration: `ld4` deinterleaves the
//! destination into four channel vectors, the mask gathers coverage out of the per-blit table, each
//! channel is `rnd_u8(c[k]·cov + d·inv)` in four `f32` lanes with the scalar body's operation order
//! and the same integer round, and `st4` writes the channels back interleaved. 124 instructions a
//! group = 15.5 a pixel (`text.rs`'s scalar loop is 20 lines above the same counter).
//!
//! The lanes are `f32` and not `u16` fixed point, because the value being rounded is
//! `fl(fl(c·cov) + fl(d·inv))` where `cov = fl(fl(lut[m]/255)·ca)` is itself two roundings: no
//! fixed-point form reproduces that bit for bit for every `(m, k, d)`
//! (`text_tests::a_u16_fixed_point_blend_is_not_byte_identical` measures a Q16 blitter at 1427 of
//! 8192 bytes wrong). The `u32` lanes carry the reference's wrapping semantics: the saturating `+1`,
//! the `>> 1`, the `min 255` and the narrow.
//!
//! Everything per lane that can be a vector op is one: `inv` is `1 - cov` in a register, and "does
//! this lane paint" is the reference's own predicate on the vector — `NOT (cov <= 0.0)`, so NaN
//! takes the write path exactly as `!(NaN <= 0.0)` does. Only the byte-indexed table read is scalar
//! (NEON has no gather), which is why a group is gathered into an `f32x4` pair before the blend.

#![cfg(target_arch = "aarch64")]

use core::arch::aarch64::*;

use super::text::{Geom, rnd_u8};

/// The same blend, per row of the clipped box: eight pixels at a time for a group the whole of
/// which is inked, the reference's per-pixel body for anything sparser.
///
/// The gate is the shape of the data, not a taste: a glyph's mask is 10-25 % ink (the FX12-A comment
/// in `text.rs` says it outright), the scalar body skips a coverage-0 pixel for ~5 instructions, and a
/// vector group costs ~124 whatever it covers. Measured (rig, `qemu-aarch64`, `text_tests::
/// blit_mask_neon_vs_scalar_microbench`): a 71 %-ink group is 2.4× the scalar body's work saved, a
/// 12 %-ink group is 1.9× worse *if* it takes the vector path. So the vector path is taken only when
/// all eight mask bytes are non-zero — which no correctness hangs on: a group whose coverage is 0
/// anyway (`ca == 0`) selects every lane back to its own byte, and a NaN coverage writes, exactly as
/// the scalar body does.
pub(crate) fn rows(d: &mut [u8], a: &[u8], c: [f32; 4], covt: &[f32; 256], g: Geom) {
    let n = g.n();
    // SAFETY: NEON is part of the aarch64 baseline. Every `ld4`/`st4` sits at pixel `i + 8 <= n`, i.e.
    // inside the row's `4·n` destination bytes and inside the mask row; the table is indexed by a
    // `u8`, so a coverage read is always in `0..256`.
    unsafe {
        let ck = [vdupq_n_f32(c[0]), vdupq_n_f32(c[1]), vdupq_n_f32(c[2])];
        let zero = vdupq_n_f32(0.0);
        let onef = vdupq_n_f32(1.0);
        let opaque = vdup_n_u8(255);
        for j in g.j0..g.j1 {
            let (o, mo) = g.row(j);
            let drow = &mut d[o..o + n * 4];
            let mrow = &a[mo + g.i0 as usize..mo + g.i1 as usize];
            let mp = mrow.as_ptr();
            let mut i = 0;
            while i + 8 <= n {
                // one vector load and one reduction decide the group's shape
                if vminv_u8(vld1_u8(mp.add(i))) == 0 {
                    for t in i..i + 8 { pixel(drow, t, *mp.add(t), covt, c); }
                    i += 8;
                    continue;
                }
                // the gather: a byte-indexed table has no NEON form, so the eight coverage values are
                // collected one lane at a time (LLVM turns the array into lane inserts); the raw reads
                // are `i + t < i + 8 <= n`, the mask row's length
                let mut cv = [0f32; 8];
                for t in 0..8 { cv[t] = covt[*mp.add(i + t) as usize]; }
                let (cov_lo, cov_hi) = (vld1q_f32(cv.as_ptr()), vld1q_f32(cv.as_ptr().add(4)));
                // the reference's `if cov <= 0.0 { continue }`, on the vector: `wr` marks the lanes
                // that paint (NOT `le`, so a NaN coverage paints, as it does in the scalar body)
                let (w0, w1) = (vmvnq_u32(vcleq_f32(cov_lo, zero)), vmvnq_u32(vcleq_f32(cov_hi, zero)));
                // a group no lane of which paints writes nothing at all (`ca == 0`, an inkless lut)
                if vmaxvq_u32(vorrq_u32(w0, w1)) == 0 { i += 8; continue }
                let sel = vmovn_u16(vcombine_u16(vmovn_u32(w0), vmovn_u32(w1)));
                let (inv_lo, inv_hi) = (vsubq_f32(onef, cov_lo), vsubq_f32(onef, cov_hi));
                let p = drow.as_mut_ptr().add(i * 4);
                let px = vld4_u8(p);
                // an unselected lane gets its own byte back: no change to the target
                let ch = |k: usize, dst: uint8x8_t| vbsl_u8(sel, chan(dst, cov_lo, cov_hi, inv_lo, inv_hi, ck[k]), dst);
                let aa = vbsl_u8(sel, opaque, px.3);
                vst4_u8(p, uint8x8x4_t(ch(0, px.0), ch(1, px.1), ch(2, px.2), aa));
                i += 8;
            }
            // tail (< 8 px): the reference's per-pixel body
            for i in i..n { pixel(drow, i, mrow[i], covt, c); }
        }
    }
}

/// One pixel of the reference body: `rnd_u8(c[k]·cov + d·inv)`, `inv` = `1 - cov` (= `inft[m]`), and
/// the pixel left exactly as it was when its coverage is 0.
#[inline(always)]
fn pixel(drow: &mut [u8], i: usize, m: u8, covt: &[f32; 256], c: [f32; 4]) {
    let cov = covt[m as usize];
    if cov <= 0.0 { return; }
    let inv = 1.0 - cov;
    let px = &mut drow[i * 4..i * 4 + 4];
    let mut out = [0u8; 4];
    for k in 0..3 { out[k] = rnd_u8(c[k] * cov + px[k] as f32 * inv); }
    out[3] = 255;
    px.copy_from_slice(&out);
}

/// One channel of eight pixels: `rnd_u8(c·cov + d·inv)`, the multiply/add order of the scalar body.
#[inline(always)]
unsafe fn chan(dst: uint8x8_t, lo: float32x4_t, hi: float32x4_t, ilo: float32x4_t, ihi: float32x4_t, ck: float32x4_t) -> uint8x8_t {
    // SAFETY: register-to-register arithmetic and conversions only.
    unsafe {
        let w = vmovl_u8(dst);
        let a = rnd4(vaddq_f32(vmulq_f32(ck, lo), vmulq_f32(vcvtq_f32_u32(vmovl_u16(vget_low_u16(w))), ilo)));
        let b = rnd4(vaddq_f32(vmulq_f32(ck, hi), vmulq_f32(vcvtq_f32_u32(vmovl_high_u16(w)), ihi)));
        // both halves are already `<= 255`: narrowing truncates, never saturates
        vmovn_u16(vcombine_u16(vmovn_u32(a), vmovn_u32(b)))
    }
}

/// `rnd_u8` over four lanes, the identical chain: `(v·2) as u32` (`fcvtzu` is Rust's saturating
/// `as u32`: negatives and NaN to 0, overflow to `u32::MAX`), `saturating_add(1)`, `>> 1`, `min 255`.
#[inline(always)]
unsafe fn rnd4(v: float32x4_t) -> uint32x4_t {
    // SAFETY: register-to-register arithmetic only.
    unsafe {
        let t = vcvtq_u32_f32(vmulq_f32(v, vdupq_n_f32(2.0)));
        vminq_u32(vshrq_n_u32(vqaddq_u32(t, vdupq_n_u32(1)), 1), vdupq_n_u32(255))
    }
}
