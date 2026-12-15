// The exact fast compositor's two span kernels (`fast.rs` calls them for every horizontal run of a
// fill): a solid pattern store and the lowp source-over of `tiny-skia`'s `store_8888`.
//
// FX46: moved out of `fast.rs` (which is at its line cap) so the scalar body, the NEON body and the
// equivalence tests live together. The scalar bodies are the shipped pre-FX46 code, kept verbatim in
// `span_tests.rs` as `*_reference`; the vector paths must produce the same bytes, not merely look alike.

/// opaque solid over full coverage (tiny-skia: memset / Source store): write `s` as u8 over every pixel.
pub(crate) fn fill_span(d: &mut [u8], s: [u32; 4]) {
    let s8 = s.map(|v| v as u8);
    // whole pixels only: the reference walks `chunks_exact_mut(4)`, so a trailing partial pixel (which
    // no caller ever produces — spans are pixel runs) stays untouched here too.
    let whole = d.len() & !3;
    let d = &mut d[..whole];
    #[cfg(target_arch = "aarch64")]
    {
        fill_neon(d, s8);
        return;
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        // 64 bytes per step, then 16, then one pixel: a quad-word pattern store instead of one 4-byte
        // copy per pixel, and no byte-at-a-time tail (a 30 px clock strip is a single damage-band fill).
        let mut pat = [0u8; 64];
        for (i, v) in pat.iter_mut().enumerate() { *v = s8[i & 3]; }
        let n = d.len();
        let mut i = 0;
        while i + 64 <= n { d[i..i + 64].copy_from_slice(&pat); i += 64 }
        while i + 16 <= n { d[i..i + 16].copy_from_slice(&pat[..16]); i += 16 }
        while i + 4 <= n { d[i..i + 4].copy_from_slice(&s8); i += 4 }
    }
}

#[cfg(target_arch = "aarch64")]
fn fill_neon(d: &mut [u8], s8: [u8; 4]) {
    use core::arch::aarch64::*;
    let n = d.len();
    let p = d.as_mut_ptr();
    // SAFETY: NEON is part of the aarch64 baseline; every store below is at `i + 16 <= n` (or
    // `i + 4`) inside `d`, whose length `n` is a multiple of 4.
    unsafe {
        let pat = vreinterpretq_u8_u32(vdupq_n_u32(u32::from_ne_bytes(s8)));
        let mut i = 0;
        while i + 64 <= n {
            vst1q_u8(p.add(i), pat);
            vst1q_u8(p.add(i + 16), pat);
            vst1q_u8(p.add(i + 32), pat);
            vst1q_u8(p.add(i + 48), pat);
            i += 64;
        }
        while i + 16 <= n { vst1q_u8(p.add(i), pat); i += 16 }
        while i + 4 <= n {
            d[i..i + 4].copy_from_slice(&s8);
            i += 4;
        }
    }
}

/// lowp source-over at full coverage: `d' = s + div255(d·(255 − sa))`, u16 lanes truncated to u8 like
/// `store_8888`. `wrapping_*` is the reference's arithmetic, so the NEON `vmulq_u16`/`vaddq_u16`
/// (which also wrap) is the same function.
pub(crate) fn over_span(d: &mut [u8], s: [u32; 4]) {
    let ia = (255 - s[3]) as u16;
    #[cfg(target_arch = "aarch64")]
    {
        over_neon(d, s, ia);
        return;
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        let mut pat = [0u16; 16];
        for (i, v) in pat.iter_mut().enumerate() { *v = s[i & 3] as u16; }
        over_words(d, &pat, ia);
    }
}

/// The 16-byte scalar body (the shipped shape on non-aarch64 targets).
#[cfg_attr(target_arch = "aarch64", allow(dead_code))]
fn over_words(d: &mut [u8], pat: &[u16], ia: u16) {
    let mut ch = d.chunks_exact_mut(16);
    for c in &mut ch {
        for i in 0..16 { c[i] = pat[i].wrapping_add((c[i] as u16).wrapping_mul(ia).wrapping_add(255) >> 8) as u8; }
    }
    for (i, v) in ch.into_remainder().iter_mut().enumerate() { *v = pat[i & 3].wrapping_add((*v as u16).wrapping_mul(ia).wrapping_add(255) >> 8) as u8; }
}

#[cfg(target_arch = "aarch64")]
fn over_neon(d: &mut [u8], s: [u32; 4], ia: u16) {
    use core::arch::aarch64::*;
    // pat[i & 3] for 16 lanes: the same u16 pattern the scalar body builds
    let lanes: [u16; 8] = [s[0] as u16, s[1] as u16, s[2] as u16, s[3] as u16, s[0] as u16, s[1] as u16, s[2] as u16, s[3] as u16];
    let n = d.len();
    let p = d.as_mut_ptr();
    // SAFETY: NEON is part of the aarch64 baseline; the 16-byte group is at `i + 16 <= n` inside `d`,
    // and the pattern/`ia` registers are plain locals.
    unsafe {
        let pat = vcombine_u16(vld1_u16(lanes.as_ptr()), vld1_u16(lanes.as_ptr()));
        let iav = vdupq_n_u16(ia);
        let half = vdupq_n_u16(255);
        let mut i = 0;
        while i + 16 <= n {
            let v = vld1q_u8(p.add(i));
            let lo = blend8(vmovl_u8(vget_low_u8(v)), iav, half, pat);
            let hi = blend8(vmovl_u8(vget_high_u8(v)), iav, half, pat);
            vst1q_u8(p.add(i), vcombine_u8(lo, hi));
            i += 16;
        }
        // tail: the same expression, one byte at a time
        while i < n {
            d[i] = (s[i & 3] as u16).wrapping_add((d[i] as u16).wrapping_mul(ia).wrapping_add(255) >> 8) as u8;
            i += 1;
        }
    }
}

/// `pat + ((x·ia + 255) >> 8)` over 8 u16 lanes, narrowed with truncation (never saturation: the sum
/// can exceed 255 and the reference stores it with `as u8`).
#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn blend8(x: core::arch::aarch64::uint16x8_t, ia: core::arch::aarch64::uint16x8_t, half: core::arch::aarch64::uint16x8_t, pat: core::arch::aarch64::uint16x8_t) -> core::arch::aarch64::uint8x8_t {
    use core::arch::aarch64::*;
    // SAFETY: register-to-register arithmetic only.
    unsafe {
        let t = vaddq_u16(vmulq_u16(x, ia), half);
        vmovn_u16(vaddq_u16(vshrq_n_u16(t, 8), pat))
    }
}

#[cfg(test)]
#[path = "span_tests.rs"]
mod span_tests;
