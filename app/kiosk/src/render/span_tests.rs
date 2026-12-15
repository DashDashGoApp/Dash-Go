// FX46: the pre-change bodies of `span.rs`'s kernels as the byte-for-byte reference, and the
// equivalence tests (every length 0..=200, every channel value at the ends, random destinations).
#![cfg(test)]

use super::{fill_span, over_span};

/// The shipped pre-FX46 `fast::fill_span`.
fn fill_span_reference(d: &mut [u8], s: [u32; 4]) {
    let s8 = s.map(|v| v as u8);
    for px in d.chunks_exact_mut(4) { px.copy_from_slice(&s8); }
}

/// The shipped pre-FX46 `fast::over_span`.
fn over_span_reference(d: &mut [u8], s: [u32; 4]) {
    let ia = (255 - s[3]) as u16;
    let mut pat = [0u16; 16];
    for (i, v) in pat.iter_mut().enumerate() { *v = s[i & 3] as u16; }
    let mut ch = d.chunks_exact_mut(16);
    for c in &mut ch {
        for i in 0..16 { c[i] = pat[i].wrapping_add((c[i] as u16).wrapping_mul(ia).wrapping_add(255) >> 8) as u8; }
    }
    for (i, v) in ch.into_remainder().iter_mut().enumerate() { *v = pat[i & 3].wrapping_add((*v as u16).wrapping_mul(ia).wrapping_add(255) >> 8) as u8; }
}

fn rng(state: &mut u64) -> u64 {
    *state ^= *state >> 12;
    *state ^= *state << 25;
    *state ^= *state >> 27;
    state.wrapping_mul(0x2545_f491_4f6c_dd1d)
}

const COLOURS: [[u32; 4]; 6] = [
    [0, 0, 0, 255],
    [255, 255, 255, 255],
    [17, 34, 51, 255],
    [255, 0, 128, 0],
    [1, 2, 3, 1],
    [131072, 65535, 4, 254],
];

/// Every length a span can take on a kiosk frame (0..=200 bytes = 0..=50 px) and every channel
/// combination, including the `as u8` truncations a lowp colour above 255 produces.
#[test]
fn fill_span_matches_the_reference_at_every_length() {
    for n in 0..=200usize {
        for s in COLOURS {
            let mut seed = [0u8; 200];
            for (i, b) in seed.iter_mut().enumerate() { *b = (i * 71 + 3) as u8 }
            let (mut a, mut b) = (seed.to_vec(), seed.to_vec());
            fill_span_reference(&mut a[..n], s);
            fill_span(&mut b[..n], s);
            assert_eq!(a, b, "fill_span n = {n}, s = {s:?}");
        }
    }
}

/// The same lengths for the source-over, over random destinations (the `wrapping` u16 lanes are where a
/// "close enough" vector kernel would drift a byte), plus the fully-transparent and fully-opaque ends.
#[test]
fn over_span_matches_the_reference_at_every_length() {
    let mut st = 0x0bad_c0de_1234_5678u64;
    for n in 0..=200usize {
        for (ci, s) in COLOURS.iter().enumerate() {
            let mut dst = vec![0u8; 200];
            for b in dst.iter_mut() {
                *b = match ci {
                    0 => 0,
                    1 => 255,
                    _ => (rng(&mut st) >> 40) as u8,
                }
            }
            let (mut a, mut b) = (dst.clone(), dst.clone());
            over_span_reference(&mut a[..n], *s);
            over_span(&mut b[..n], *s);
            assert_eq!(a, b, "over_span n = {n}, s = {s:?}");
        }
    }
}

/// A single full row of a 1920-wide frame, all-transparent destination: the "was anything blended at
/// all" arm — an all-zero `ia` and an all-255 one.
#[test]
fn over_span_hits_the_end_cases_on_a_full_row() {
    let mut dst = vec![7u8; 1920 * 4];
    for s in [[10, 20, 30, 255], [10, 20, 30, 0], [255, 255, 255, 128]] {
        let (mut a, mut b) = (dst.clone(), dst.clone());
        over_span_reference(&mut a, s);
        over_span(&mut b, s);
        assert_eq!(a, b, "s = {s:?}");
    }
    let _ = &mut dst;
}
