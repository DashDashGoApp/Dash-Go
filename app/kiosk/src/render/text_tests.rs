// FX46: the pre-vectorisation bodies of `text.rs`'s per-pixel loops, kept as the byte-for-byte
// reference the vectorised code is pinned against, plus the equivalence tests (random + adversarial:
// alpha 0/255, empty and one-pixel boxes, unaligned origins, clips that cut every side, a
// non-identity gamma LUT) and the proof of the integer round.
// FX56: three arms are compared instead of two — `blit_mask_fx45` (pre-FX46), `blit_mask_reference`
// (the FX46 scalar body the NEON kernel replaced) and `blit_mask` (NEON on aarch64) — and the corpus
// grew the group boundaries the 8-pixel kernel loops over (dense / empty / mixed 8-pixel groups).
#![cfg(test)]

use tiny_skia::Pixmap;

use super::{blit_mask, blit_mask_reference, rnd_u8};

/// The exact FX45 body of `blit_mask` (a `.round()` libcall per channel, a float divide per pixel).
#[allow(clippy::too_many_arguments)]
pub(crate) fn blit_mask_fx45(pm: &mut Pixmap, org: (i32, i32), lut: &[u8; 256], x: i32, y: i32, w: i32, h: i32, a: &[u8], c: [f32; 4], op: f32, clip: [f32; 4]) {
    let ca = c[3] * op;
    let (ox, oy, tw) = (org.0, org.1, pm.width() as i32);
    let cx0 = (clip[0].floor() as i32).max(ox);
    let cy0 = (clip[1].floor() as i32).max(oy);
    let cx1 = (clip[2].ceil() as i32).min(ox + tw);
    let cy1 = (clip[3].ceil() as i32).min(oy + pm.height() as i32);
    let (i0, i1) = ((cx0 - x).max(0), (cx1 - x).min(w));
    let (j0, j1) = ((cy0 - y).max(0), (cy1 - y).min(h));
    if i0 >= i1 || j0 >= j1 { return; }
    let d = pm.data_mut();
    for j in j0..j1 {
        let py = y + j;
        let row = &a[(j * w) as usize..((j + 1) * w) as usize];
        for i in i0..i1 {
            let m = row[i as usize];
            if m == 0 { continue; }
            let cov = lut[m as usize] as f32 / 255.0 * ca;
            if cov <= 0.0 { continue; }
            let o = (((py - oy) * tw + x + i - ox) * 4) as usize;
            for k in 0..3 { d[o + k] = (c[k] * cov + d[o + k] as f32 * (1.0 - cov)).round() as u8; }
            d[o + 3] = 255;
        }
    }
}

/// xorshift64* — deterministic, no dependency, no std RNG.
fn rng(state: &mut u64) -> u64 {
    *state ^= *state >> 12;
    *state ^= *state << 25;
    *state ^= *state >> 27;
    state.wrapping_mul(0x2545_f491_4f6c_dd1d)
}

fn identity_lut() -> [u8; 256] { let mut t = [0u8; 256]; for (i, v) in t.iter_mut().enumerate() { *v = i as u8 } t }

/// A gamma-2.2-style table: strictly increasing, but far from the identity, so the coverage values
/// a blit sees are not `m/255`.
fn gamma_lut() -> [u8; 256] {
    let mut t = [0u8; 256];
    for (i, v) in t.iter_mut().enumerate() { *v = ((i as f32 / 255.0).powf(1.0 / 2.2) * 255.0).round() as u8 }
    t
}

/// Paint `pm` with a deterministic byte pattern so the blend has real destinations to read.
fn seed(pm: &mut Pixmap, s: u64) {
    let mut st = s;
    for b in pm.data_mut().iter_mut() { *b = (rng(&mut st) >> 33) as u8 }
}

/// One (pm, org, box, colour, opacity, clip) trial against all three bodies: the pre-FX46 oracle, the
/// FX46 scalar body (`blit_mask_reference`) and the shipped path (`blit_mask` — NEON on aarch64, the
/// scalar body elsewhere, so the equality is only load-bearing under `qemu-aarch64`).
#[allow(clippy::too_many_arguments)]
fn trial(pw: u32, ph: u32, org: (i32, i32), box_: [i32; 4], c: [f32; 4], op: f32, clip: [f32; 4], lut: &[u8; 256], mask: &[u8], seed_v: u64) -> usize {
    let mut a = Pixmap::new(pw, ph).unwrap();
    let mut b = Pixmap::new(pw, ph).unwrap();
    let mut n = Pixmap::new(pw, ph).unwrap();
    seed(&mut a, seed_v);
    let before = a.data().to_vec();
    b.data_mut().copy_from_slice(a.data());
    n.data_mut().copy_from_slice(a.data());
    blit_mask_fx45(&mut a, org, lut, box_[0], box_[1], box_[2], box_[3], mask, c, op, clip);
    blit_mask_reference(&mut b, org, lut, box_[0], box_[1], box_[2], box_[3], mask, c, op, clip);
    blit_mask(&mut n, org, lut, box_[0], box_[1], box_[2], box_[3], mask, c, op, clip);
    let mut painted = 0usize;
    for (i, (((x, y), z), o0)) in a.data().iter().zip(b.data().iter()).zip(n.data().iter()).zip(before.iter()).enumerate() {
        assert_eq!(x, y, "byte {i} differs: FX45 {x} vs scalar {y} (org {org:?}, box {box_:?}, c {c:?}, op {op}, clip {clip:?})");
        assert_eq!(x, z, "byte {i} differs: reference {x} vs shipped {z} (org {org:?}, box {box_:?}, c {c:?}, op {op}, clip {clip:?})");
        if i % 4 == 3 && x != o0 { painted += 1 }
    }
    painted
}

/// The rounding trick is `f32::round` for every input the blend can produce — and for the ones it
/// cannot: thorough enough that every exponent and every half-integer boundary is visited.
#[test]
fn rnd_u8_is_f32_round_plus_a_saturating_cast() {
    assert_eq!(rnd_u8(0.0), 0);
    assert_eq!(rnd_u8(0.5), 1, "half rounds away from zero, as round() does");
    assert_eq!(rnd_u8(127.5), 128);
    assert_eq!(rnd_u8(254.5), 255);
    assert_eq!(rnd_u8(255.5), 255, "round() gives 256, which the u8 cast saturates");
    assert_eq!(rnd_u8(f32::NAN), f32::NAN.round() as u8);
    assert_eq!(rnd_u8(f32::INFINITY), f32::INFINITY.round() as u8);
    assert_eq!(rnd_u8(f32::NEG_INFINITY), f32::NEG_INFINITY.round() as u8);
    for v in [1e-7f32, 6e-5, -1e-7, -6e-5] {
        assert_eq!(rnd_u8(v), v.round() as u8, "v = {v}");
    }
    for v in [-1e30f32, -300.0, -2.5, -0.5, -0.0, 0.0, 1.0, 300.0, 1e30] {
        assert_eq!(rnd_u8(v), v.round() as u8, "v = {v}");
    }
    // every f32 in [2^-14, 256] and in [-256, -2^-14]: a bit-pattern walk, so every ulp is visited.
    // (Smaller magnitudes are not swept: for |v| < 2^-14 the product `v * 2.0` truncates to 0 and
    // `round()` returns 0 for the same input — asserted directly above with 1e-7-scale values.)
    let mut bits = 0x3880_0000u32;
    while bits <= 0x4380_0000 {
        let v = f32::from_bits(bits);
        assert_eq!(rnd_u8(v), v.round() as u8, "v = {v} (bits {bits:#x})");
        bits += 1;
    }
    // ... and the neighbourhood of every half-integer in [0, 256] from below/above.
    for n in 0..=255u32 {
        let h = n as f32 + 0.5;
        for v in [h, f32::from_bits(h.to_bits() - 1), f32::from_bits(h.to_bits() + 1)] {
            assert_eq!(rnd_u8(v), v.round() as u8, "boundary v = {v}");
        }
    }
    // negative side: every f32 in [-256, -2^-14]
    let mut bits = 0xb880_0000u32;
    while bits <= 0xc380_0000 {
        let v = f32::from_bits(bits);
        assert_eq!(rnd_u8(v), v.round() as u8, "v = {v} (bits {bits:#x})");
        bits += 1;
    }
}

/// The vectorised blit is byte-identical to the pre-FX46 body over random boxes, colours,
/// opacities, origins and clips — on a page and on a taller content layer, with the identity and a
/// gamma LUT.
#[test]
fn blit_mask_matches_the_reference_over_random_boxes() {
    let mut st = 0x1234_5678_9abc_def0u64;
    let luts = [identity_lut(), gamma_lut()];
    let mut painted_total = 0usize;
    for it in 0..4000 {
        let lut = &luts[it & 1];
        let (w, h) = (1 + (rng(&mut st) % 9) as i32, 1 + (rng(&mut st) % 9) as i32);
        let mask: Vec<u8> = (0..(w * h) as usize).map(|_| (rng(&mut st) >> 40) as u8).collect();
        let colour = if it % 7 == 0 {
            [255.0, 0.0, 128.0, 1.0]
        } else if it % 11 == 0 {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            [
                (rng(&mut st) >> 40) as f32 / 255.0 * 255.0,
                (rng(&mut st) >> 40) as f32,
                (rng(&mut st) >> 40) as f32 / 255.0 * 255.0 / 255.0,
                (rng(&mut st) >> 40) as f32 / 255.0,
            ]
        };
        let op = match it % 5 { 0 => 1.0, 1 => 0.0, _ => (rng(&mut st) >> 40) as f32 / 255.0 };
        // a page target, and a taller-than-page content layer with a negative origin
        let (pw, ph, org) = if it % 3 == 0 {
            (40u32, 60u32, (-7, -11))
        } else {
            (32u32, 32u32, (0, 0))
        };
        let x = (rng(&mut st) % 48) as i32 - 12;
        let y = (rng(&mut st) % 48) as i32 - 12;
        let (fx, fy) = (x as f32, y as f32);
        let clip = match it % 6 {
            // a sub-pixel-tight box around the glyph
            0 => [fx + 0.5, fy + 0.5, (x + w) as f32 - 0.25, (y + h) as f32 - 0.75],
            // the whole target
            1 => [org.0 as f32 - 100.0, org.1 as f32 - 100.0, org.0 as f32 + 100.0, org.1 as f32 + 100.0],
            // cuts the left/top edges
            2 => [fx - 3.0, fy - 3.0, fx + (rng(&mut st) % 9) as f32, fy + (rng(&mut st) % 9) as f32],
            // cuts the right/bottom edges
            3 => [fx + (rng(&mut st) % 9) as f32, fy + (rng(&mut st) % 9) as f32, (x + w) as f32 + 3.0, (y + h) as f32 + 3.0],
            // nowhere near the target, or an empty/negative box
            4 => [40.0, 40.0, 50.0, 50.0],
            _ => {
                let (cx0, cy0) = ((rng(&mut st) % 40) as f32 - 8.0, (rng(&mut st) % 40) as f32 - 8.0);
                [cx0, cy0, cx0 + (rng(&mut st) % 40) as f32, cy0 + (rng(&mut st) % 40) as f32]
            }
        };
        painted_total += trial(pw, ph, org, [x, y, w, h], colour, op, clip, lut, &mask, rng(&mut st));
    }
    assert!(painted_total > 15_000, "the trials must actually paint ({painted_total})");
}

/// Adversarial shapes by construction: every box width 0..=67 (the brief's span), alpha 0 and 255
/// masks, a clip on each side, glyph boxes hanging off every target edge, unaligned starts.
#[test]
fn blit_mask_matches_the_reference_on_adversarial_inputs() {
    let lut = identity_lut();
    let mut painted = 0usize;
    for w in 0..=67i32 {
        for h in 0..3i32 {
            for (alpha, op) in [(1.0f32, 1.0f32), (1.0, 0.0), (0.0, 1.0), (0.5, 0.37), (1.0, 1e-7)] {
                let mask: Vec<u8> = (0..(w * h) as usize)
                    .map(|i| match i % 4 { 0 => 0, 1 => 255, 2 => (i * 7 % 256) as u8, _ => (i % 3) as u8 })
                    .collect();
                // unaligned starts on every side, plus boxes that straddle the target
                for (x, y) in [(-3, -2), (0, 0), (1, 1), (5, 7), (29, 30), (31, 31), (33, -4)] {
                    for (pw, ph, org) in [(32u32, 32u32, (0, 0)), (40, 40, (-9, 4)), (17, 23, (100, 100))] {
                        let clip = [org.0 as f32, org.1 as f32, (org.0 + pw as i32) as f32, (org.1 + ph as i32) as f32];
                        painted += trial(pw, ph, org, [x, y, w, h], [255.0, 127.0, 1.0, alpha], op, clip, &lut, &mask, (w * 31 + h * 7 + x * 3 + y) as u64 + 1);
                    }
                }
            }
        }
    }
    assert!(painted > 1_000, "the adversarial trials must paint ({painted})");
}

/// A clip that cuts each side separately, and one that lies entirely off the target (nothing paints).
#[test]
fn blit_mask_clip_edges_match_the_reference() {
    let lut = gamma_lut();
    let (w, h) = (12i32, 9i32);
    let mask: Vec<u8> = (0..(w * h) as usize).map(|i| (i * 13 % 256) as u8).collect();
    let cuts = [
        [12.5, 8.0, 24.0, 24.0],
        [8.0, 12.5, 24.0, 24.0],
        [8.0, 8.0, 15.5, 24.0],
        [8.0, 8.0, 24.0, 15.5],
        [-5.0, -5.0, 100.0, 100.0],
        [40.0, 40.0, 50.0, 50.0],
        [8.0, 8.0, 8.0, 8.0],
    ];
    for clip in cuts {
        trial(32, 32, (0, 0), [10, 11, w, h], [10.0, 200.0, 255.0, 0.75], 0.9, clip, &lut, &mask, 99);
    }
    // fully clipped: identical (still) pixmaps
    let mut a = Pixmap::new(32, 32).unwrap();
    seed(&mut a, 7);
    let mut b = Pixmap::new(32, 32).unwrap();
    b.data_mut().copy_from_slice(a.data());
    let off = [40.0f32, 40.0, 50.0, 50.0];
    blit_mask_fx45(&mut a, (0, 0), &lut, 10, 11, w, h, &mask, [1.0, 2.0, 3.0, 1.0], 1.0, off);
    blit_mask(&mut b, (0, 0), &lut, 10, 11, w, h, &mask, [1.0, 2.0, 3.0, 1.0], 1.0, off);
    assert_eq!(a.data(), b.data());
}

/// The 8-pixel groups the NEON kernel walks: a DENSE mask (every lane writes), an all-zero mask (no
/// group may store: the reference `continue`s every pixel), and a mask whose zero runs start and end
/// inside a group (the `vbsl` arm), at every row width through two group boundaries and an unaligned x.
#[test]
fn blit_mask_matches_the_reference_across_neon_group_boundaries() {
    let lut = gamma_lut();
    let mut painted = 0usize;
    for w in 1..=33i32 {
        for shape in 0..4 {
            for h in 1..=3i32 {
                for (op, alpha) in [(1.0f32, 1.0f32), (0.4, 1.0), (1.0, 0.0), (0.9, 0.25)] {
                    let mask: Vec<u8> = (0..(w * h) as usize)
                        .map(|i| match shape {
                            0 => 255,                                     // dense: nw == 8 every group
                            1 => 0,                                       // empty: nw == 0 every group
                            2 => if 3 <= i % w as usize && (i % w as usize) < 3 + (i / 7 % 6) { 200 } else { 0 }, // zero runs inside groups
                            _ => if (i / 8) % 2 == 0 { 0 } else { (i * 29 % 256) as u8 }, // whole groups on/off
                        })
                        .collect();
                    for x in [-1, 0, 3, 8, 9, 16, 23] {
                        painted += trial(48, 40, (0, 0), [x, 2, w, h], [12.0, 130.0, 250.0, alpha], op, [2.0, 1.0, 44.0, 37.0], &lut, &mask, (w * 7 + h * 3 + shape) as u64);
                    }
                }
            }
        }
    }
    assert!(painted > 5_000, "the group-boundary trials must paint ({painted})");
}

/// Colour and opacity are never NaN/inf in the shipped pipeline, but the two bodies must still agree
/// there (FX45 does not: for `m == 0` it `continue`s before it ever forms `0 * NaN`, while the FX46
/// body forms the NaN, fails `NaN <= 0.0`, and writes a rounded NaN — a pre-existing corner this
/// chunk inherits and pins). `blit_mask` vs `blit_mask_reference`, no FX45 arm.
#[test]
fn blit_mask_matches_the_scalar_body_on_non_finite_colours() {
    let lut = identity_lut();
    let (w, h) = (19i32, 5i32);
    let mask: Vec<u8> = (0..(w * h) as usize).map(|i| ((i * 37) % 256) as u8).collect();
    for c in [
        [f32::NAN, 1.0, 2.0, 1.0],
        [1.0, f32::INFINITY, 2.0, 1.0],
        [1.0, 2.0, -f32::INFINITY, 1.0],
        [1.0, 2.0, 3.0, f32::NAN],
        [1e30, -1e30, 3.0, 1.0],
    ] {
        for op in [1.0f32, 0.0, f32::INFINITY, 0.5] {
            let mut a = Pixmap::new(64, 48).unwrap();
            seed(&mut a, 0xfeed);
            let mut b = Pixmap::new(64, 48).unwrap();
            b.data_mut().copy_from_slice(a.data());
            blit_mask_reference(&mut a, (0, 0), &lut, 5, 4, w, h, &mask, c, op, [1.0, 1.0, 60.0, 40.0]);
            blit_mask(&mut b, (0, 0), &lut, 5, 4, w, h, &mask, c, op, [1.0, 1.0, 60.0, 40.0]);
            assert_eq!(a.data(), b.data(), "c {c:?} op {op}");
        }
    }
}

/// WHY the kernel's lanes are f32 and not 16-bit fixed point (the brief's first shape): this is the
/// scanline blend with `cov`/`inv` in Q16 (u16·u16 → u32, rounded), the classic integer blitter, and
/// it is NOT byte-identical — the count is the argument, so it is asserted, not assumed.
#[test]
fn a_u16_fixed_point_blend_is_not_byte_identical() {
    let lut = gamma_lut();
    let (w, h) = (40i32, 12i32);
    let mask: Vec<u8> = (0..(w * h) as usize).map(|i| ((i * 61 + 17) % 256) as u8).collect();
    let c = [0.4f32, 0.71, 0.13, 0.83];
    let op = 0.62f32;
    let ca = c[3] * op;
    let mut a = Pixmap::new(64, 32).unwrap();
    seed(&mut a, 4242);
    let mut b = Pixmap::new(64, 32).unwrap();
    b.data_mut().copy_from_slice(a.data());
    blit_mask_reference(&mut a, (0, 0), &lut, 3, 2, w, h, &mask, c, op, [0.0, 0.0, 64.0, 32.0]);
    // Q16 fixed point: cov = fl(lut[m]/255 · ca), quantised once per blit
    let q = |v: f32| (v * 65536.0).round() as u32;
    for j in 0..h {
        for i in 0..w {
            let m = mask[(j * w + i) as usize];
            let cov = q(lut[m as usize] as f32 / 255.0 * ca);
            if cov == 0 { continue; }
            let inv = 65536 - cov;
            let o = ((2 + j) * 64 + 3 + i) as usize * 4;
            for k in 0..3 {
                let cf = q(c[k]) as u64;
                let dst = b.data()[o + k] as u64;
                let v = (cf * cov as u64 + dst * inv as u64 + (1 << 31)) >> 32;
                b.data_mut()[o + k] = v.min(255) as u8;
            }
            b.data_mut()[o + 3] = 255;
        }
    }
    let diff = a.data().iter().zip(b.data().iter()).filter(|(x, y)| x != y).count();
    assert!(diff > 0, "the Q16 body must diverge (that is why the kernel rounds in f32 lanes)");
    println!("Q16 fixed point vs the reference: {diff} of {} bytes differ", a.data().len());
}

/// The kernel's own A/B, with no scene in the way: 200 repetitions of 256 glyph boxes through each
/// body, in TWO ink shapes — a DENSE box (every interior pixel covered) and a SPARSE one (a two-pixel
/// stem, like a real glyph's mask) — because the two arms' costs respond oppositely to density: the
/// scalar body pays ~5 instructions for a covered-0 pixel (`continue`), the kernel pays a whole
/// 8-pixel group (124 instructions) however few of its lanes paint.
/// `#[ignore]`d so it never runs in a gate; run it under `qemu-aarch64` to time the real NEON body:
///   cargo test --lib -- --ignored --nocapture blit_mask_neon_vs_scalar
#[test]
#[ignore = "timing: run with --ignored --nocapture (qemu-aarch64 for the device ISA)"]
fn blit_mask_neon_vs_scalar_microbench() {
    let lut = identity_lut();
    let mut st = 0x5eed_1234_u64;
    for (dense, shape) in [(true, "dense "), (false, "sparse")] {
        let corpus: Vec<(i32, i32, Vec<u8>)> = (0..256)
            .map(|k| {
                let (w, h) = (7 + (k % 10), 12 + (k % 5));
                let mask = (0..w * h)
                    .map(|i| {
                        let (x, y) = (i % w, i / w);
                        let hollow = x == 0 || y == 0 || x == w - 1 || y == h - 1;
                        // a 2 px stem in the left third vs the whole interior
                        let stem = x >= 2 && x < 4 && y > 1 && y < h - 2;
                        if hollow || (!dense && !stem) { 0 } else { (rng(&mut st) >> 40) as u8 }
                    })
                    .collect();
                (w, h, mask)
            })
            .collect();
        let ink: usize = corpus.iter().map(|(_, _, m)| m.iter().filter(|v| **v != 0).count()).sum();
        let blits = 200 * corpus.len();
        for (arm, name) in [(false, "scalar"), (true, "neon")] {
            super::set_glyph_neon(Some(arm));
            let mut pm = Pixmap::new(256, 256).unwrap();
            seed(&mut pm, 11);
            let t = std::time::Instant::now();
            for _ in 0..200 {
                for (i, (w, h, mask)) in corpus.iter().enumerate() {
                    let (x, y) = ((i % 16) as i32 * 15, (i / 16) as i32 * 15);
                    blit_mask(&mut pm, (0, 0), &lut, x, y, *w, *h, mask, [230.0, 120.0, 40.0, 1.0], 1.0, [0.0, 0.0, 256.0, 256.0]);
                }
            }
            let ns = t.elapsed().as_secs_f64() * 1e9 / blits as f64;
            let body = if cfg!(target_arch = "aarch64") { name } else { "scalar" };
            println!("blit_mask {shape} {name:<6}: {ns:7.1} ns/blit ({blits} blits, {:.0}% ink, {body} body)", 100.0 * ink as f64 / corpus.iter().map(|(w, h, _)| (w * h) as f64).sum::<f64>());
        }
    }
    super::set_glyph_neon(None);
}
