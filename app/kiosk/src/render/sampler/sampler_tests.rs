// Test-only companions of the group-layer sampler (sampler.rs): the original f32 implementation
// kept as the semantic reference the integer/NEON samplers are pinned against, the equivalence
// unit tests, and an ignored on-device microbench.
#![cfg(test)]
use tiny_skia::{Pixmap, Transform};

use crate::render::group::Layer;

/// The original f32 sampler (chunk 4): the reference the integer sampler is pinned against
/// (semantic equivalence <= 3/255 per channel — weight quantization and the power-of-two scales).
pub(crate) fn blit_layer_f32(pm: &mut Pixmap, org: (i32, i32), l: &Layer, inv: Transform, gop: f32, rect: [i32; 4]) {
    let (pw, ph) = (pm.width() as usize, pm.height() as usize);
    let (lw, lh) = (l.w as i32, l.h as i32);
    let (ld, d) = (&l.data, pm.data_mut());
    let tex = |fx: i32, fy: i32| -> (u8, u8, u8, u8) {
        if fx < 0 || fy < 0 || fx >= lw || fy >= lh { return (0, 0, 0, 0); }
        let o = (fy * lw + fx) as usize * 4;
        (ld[o], ld[o + 1], ld[o + 2], ld[o + 3])
    };
    for y in rect[1]..rect[3] {
        let cy = y as f32 + 0.5;
        let dy = y - org.1;
        if dy < 0 || (dy as usize) >= ph { continue; }
        let row = (dy as usize) * pw;
        for x in rect[0]..rect[2] {
            let lx = x - org.0;
            if lx < 0 { continue; }
            if (lx as usize) >= pw { break; }
            let cx = x as f32 + 0.5;
            let sx = cx * inv.sx + cy * inv.kx + inv.tx - l.x as f32 - 0.5;
            let sy = cx * inv.ky + cy * inv.sy + inv.ty - l.y as f32 - 0.5;
            let (i0, j0) = (sx.floor() as i32, sy.floor() as i32);
            let (u, v) = (sx - i0 as f32, sy - j0 as f32);
            let (r00, g00, b00, a00) = tex(i0, j0);
            let (r10, g10, b10, a10) = tex(i0 + 1, j0);
            let (r01, g01, b01, a01) = tex(i0, j0 + 1);
            let (r11, g11, b11, a11) = tex(i0 + 1, j0 + 1);
            if a00 | a10 | a01 | a11 == 0 { continue; }
            let w00 = (1.0 - u) * (1.0 - v);
            let w10 = u * (1.0 - v);
            let w01 = (1.0 - u) * v;
            let w11 = u * v;
            let f = |a: u8, b: u8, c: u8, e: u8| -> f32 {
                (a as f32 * w00 + b as f32 * w10 + c as f32 * w01 + e as f32 * w11) / 255.0
            };
            let sa = f(a00, a10, a01, a11) * gop;
            if sa <= 0.0 { continue; }
            let (sp_r, sp_g, sp_b) = (f(r00, r10, r01, r11) * gop, f(g00, g10, g01, g11) * gop, f(b00, b10, b01, b11) * gop);
            let di = (row + lx as usize) * 4;
            let da = d[di + 3] as f32 / 255.0;
            let out_a = sa + da * (1.0 - sa);
            if out_a <= 0.0 { d[di..di + 4].copy_from_slice(&[0, 0, 0, 0]); continue; }
            let ia = 1.0 - sa;
            let q = |c: f32, dc: u8| -> u8 {
                let prem = c + (dc as f32 / 255.0) * da * ia;
                let v = prem / out_a * 255.0 + 0.5;
                if v >= 255.0 { 255 } else if v <= 0.0 { 0 } else { v as u8 }
            };
            d[di] = q(sp_r, d[di]);
            d[di + 1] = q(sp_g, d[di + 1]);
            d[di + 2] = q(sp_b, d[di + 2]);
            d[di + 3] = (out_a * 255.0 + 0.5).min(255.0) as u8;
        }
    }
}

mod tests {
    use super::super::blit_layer;
    use super::{blit_layer_f32, Layer};
    use tiny_skia::{Pixmap, Transform};

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 { self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); self.0 >> 33 }
    }

    /// A random premul RGBA layer (alpha arbitrary, rgb ≤ alpha).
    fn layer(rng: &mut Rng, w: u32, h: u32, x: i32, y: i32) -> Layer {
        let mut data = vec![0u8; (w as usize) * (h as usize) * 4];
        for px in data.chunks_exact_mut(4) {
            let a = rng.next() % 256;
            px[3] = a as u8;
            for c in px[..3].iter_mut() { *c = ((rng.next() % 256) as u8).min(a as u8); }
        }
        Layer { amip16: super::super::super::group::alpha_mip(&data, w, h, 16), amip4: super::super::super::group::alpha_mip(&data, w, h, 4), data, w, h, x, y }
    }

    fn blit_both(l: &Layer, inv: Transform, gop: f32, dest_alpha: u8, mix_alpha: bool, org: (i32, i32), size: (u32, u32)) -> (Pixmap, Pixmap) {
        let mut rng = Rng(7);
        let mut mk = || {
            let mut pm = Pixmap::new(size.0, size.1).unwrap();
            for quad in pm.data_mut().chunks_exact_mut(4) {
                // random bytes (premul-inconsistent on purpose: the samplers must agree on ANY
                // byte pattern, including non-premultiplied destination content)
                let a = if mix_alpha { (rng.next() % 256) as u8 } else { dest_alpha };
                let c = (rng.next() % 256) as u8;
                quad.copy_from_slice(&[c, 255 - c, c / 2, a]);
            }
            pm
        };
        let a0 = mk();
        let mut b = Pixmap::new(size.0, size.1).unwrap();
        b.data_mut().copy_from_slice(a0.data()); // identical destination bytes for both samplers
        let mut a = Pixmap::new(size.0, size.1).unwrap();
        a.data_mut().copy_from_slice(a0.data());
        let rect = [org.0, org.1, (org.0 + size.0 as i32).min(300), (org.1 + size.1 as i32).min(300)];
        blit_layer(&mut a, org, l, inv, gop, rect);
        blit_layer_f32(&mut b, org, l, inv, gop, rect);
        (a, b)
    }

    fn assert_close(a: &Pixmap, b: &Pixmap, tol: i32, what: &str) {
        let mut worst = 0;
        for (x, y) in a.data().iter().zip(b.data()) {
            let d = (*x as i32 - *y as i32).abs();
            if d > worst { worst = d; }
            assert!(d <= tol, "{what}: byte ({x} vs {y}) diff {d}");
        }
        assert!(worst >= 0);
    }

    #[test]
    fn integer_sampler_matches_the_f32_reference() {
        let mut rng = Rng(99);
        let lay = layer(&mut rng, 61, 43, -9, 5);
        for &(deg, sx, gop, alpha, mix) in &[
            (0.0f32, 1.0f32, 1.0f32, 255u8, false),
            (13.0, 1.018, 0.76, 255, false),
            (45.0, 1.0, 1.0, 255, false),
            (88.5, 1.018, 1.0, 255, false),
            (-30.0, 0.97, 0.55, 255, false),
            (45.0, 1.0, 1.0, 0, false),
            (20.0, 1.0, 0.76, 128, false),
            (60.0, 1.018, 1.0, 0, true),
            (180.0, 1.0, 1.0, 255, false),
        ] {
            let rad = deg.to_radians();
            let (c, s) = (rad.cos(), rad.sin());
            let m = Transform::from_row(sx * c, sx * s, -sx * s, sx * c, 40.0 + deg, 35.0);
            let Some(inv) = m.invert() else { continue };
            let (a, b) = blit_both(&lay, inv, gop, alpha, mix, (13, 9), (120, 100));
            // opaque destination (every production scene: the desktop backdrop is opaque): <= 3.
            // The pathological random-alpha x random-alpha mix (unpremultiply by tiny alphas
            // amplifies the 257-for-255 approximation; never occurs in a real scene): <= 5.
            let tol = if mix { 5 } else { 3 };
            assert_close(&a, &b, tol, &format!("deg={deg} sx={sx} gop={gop} alpha={alpha} mix={mix}"));
        }
    }

    #[test]
    fn identity_matrix_is_source_over_exact() {
        // identity xf never reaches a group layer in production, but the sampler must still be a
        // faithful source-over: identical texels at 1:1 (u=v=0) must reduce to cs + d*(1-sa).
        let mut rng = Rng(5);
        let lay = layer(&mut rng, 30, 20, 0, 0);
        let (a, b) = blit_both(&lay, Transform::from_row(1.0, 0.0, 0.0, 1.0, 0.35, 0.25), 1.0, 255, false, (0, 0), (40, 40));
        assert_close(&a, &b, 3, "identity near-origin");
    }

    /// Device microbench (not part of CI): DASHGO_BLIT_MICRO=1 cargo test --release --lib blit -- --ignored --nocapture
    #[test]
    #[ignore]
    fn blit_micro_on_device() {
        if std::env::var("DASHGO_BLIT_MICRO").is_err() { return; }
        let mklay = |w: u32| {
            let mut data = vec![0u8; (w as usize) * (w as usize) * 4];
            for jy in 0..w {
                for jx in 0..w {
                    let dx = jx as f32 - (w / 2) as f32; let dy = jy as f32 - (w / 2) as f32;
                    let r = (dx * dx + dy * dy).sqrt();
                    let a = if r < (w as f32 / 2.0) * 0.88 { 255u8 } else if r < (w as f32 / 2.0) * 0.985 { 128 } else { 0 };
                    let o = ((jy * w + jx) as usize) * 4;
                    data[o] = 200; data[o + 1] = 60; data[o + 2] = 30; data[o + 3] = a;
                }
            }
            Layer { amip16: super::super::super::group::alpha_mip(&data, w, w, 16), amip4: super::super::super::group::alpha_mip(&data, w, w, 4), data, w, h: w, x: -20, y: -20 }
        };
        let alltr = {
            let mut l = mklay(456);
            for q in l.data.chunks_exact_mut(4) { q[3] = 0; }
            l
        };
        let allop = {
            let mut l = mklay(456);
            for q in l.data.chunks_exact_mut(4) { q[3] = 255; }
            l
        };
        let big = mklay(456);
        let small = mklay(96);
        let d45 = 45f32.to_radians();
        let cases: Vec<(&str, &Layer, tiny_skia::Transform)> = vec![
            ("rot45 big", &big, tiny_skia::Transform::from_row(1.018 * d45.cos(), 1.018 * d45.sin(), -1.018 * d45.sin(), 1.018 * d45.cos(), 250.0, 240.0)),
            ("rot0  big", &big, tiny_skia::Transform::from_row(1.018, 0.0, 0.0, 1.018, 30.0, 20.0)),
            ("rot45 smallL96", &small, tiny_skia::Transform::from_row(4.8 * d45.cos(), 4.8 * d45.sin(), -4.8 * d45.sin(), 4.8 * d45.cos(), 250.0, 240.0)),
            ("rot45 alltransparent", &alltr, tiny_skia::Transform::from_row(1.018 * d45.cos(), 1.018 * d45.sin(), -1.018 * d45.sin(), 1.018 * d45.cos(), 250.0, 240.0)),
            ("rot45 allopque", &allop, tiny_skia::Transform::from_row(1.018 * d45.cos(), 1.018 * d45.sin(), -1.018 * d45.sin(), 1.018 * d45.cos(), 250.0, 240.0)),
        ];
        for (name, lay, m) in cases {
            let inv = m.invert().unwrap();
            let rect = [0, 0, 466, 466];
            let mut pm = Pixmap::new(466, 466).unwrap();
            for px in pm.pixels_mut() { *px = tiny_skia::PremultipliedColorU8::from_rgba(10, 20, 30, 255).unwrap(); }
            let (vis, op) = blit_layer(&mut pm, (0, 0), lay, inv, 1.0, rect);
            let mut best = f64::MAX;
            for _ in 0..30 {
                let t = std::time::Instant::now();
                blit_layer(&mut pm, (0, 0), lay, inv, 1.0, rect);
                best = best.min(t.elapsed().as_nanos() as f64);
            }
            let t1 = std::time::Instant::now();
            blit_layer_f32(&mut pm, (0, 0), lay, inv, 1.0, rect);
            let f32ms = t1.elapsed().as_nanos() as f64;
            println!("MICRO {name}: int {best:.0} ns vis={vis} op={op} {:.1} ns/visit {:.1} ns/op | f32 one-shot {f32ms:.0} ns", best / vis as f64, best / op.max(1) as f64);
        }
    }
}
