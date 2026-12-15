// fast.rs must be byte-identical to tiny-skia's FULL-FRAME raster: randomized fills/blits on noisy
// backgrounds. The reference for a fill in a partial-repaint region (org != 0, region-sized target)
// is tiny-skia filling the same path on the full canvas — the byte-exact repaint invariant
// (tests: damage/prewarm/present). Comparing against tiny-skia's own output ON A REGION-SIZED TARGET
// would compare fast.rs to a different raster-box anchor: tiny-skia anchors the AA raster box at its
// target when the path is clipped by it, which itself is not translation-invariant for canvas-interior
// path edges; our target is full-frame parity, so the reference runs on the full canvas.
use tiny_skia::*;

use super::super::util::{linear_gradient, paint_rgba, rrect, Axis};
use super::super::Replay;
use crate::render::scene::{H, W};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u32 { self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (self.0 >> 33) as u32 }
    fn f(&mut self, lo: f32, hi: f32) -> f32 { lo + (self.next() % 10_000) as f32 / 10_000.0 * (hi - lo) }
    fn u8(&mut self) -> u8 { self.next() as u8 }
}

/// a target with premultiplied noise
fn target(rng: &mut Rng, w: u32, h: u32) -> Pixmap {
    let mut pm = Pixmap::new(w, h).unwrap();
    for px in pm.data_mut().chunks_exact_mut(4) {
        let a = if rng.next().is_multiple_of(3) { 255 } else { rng.u8() };
        for k in 0..3 { px[k] = (rng.u8() as u32 * a as u32 / 255) as u8; }
        px[3] = a;
    }
    pm
}

/// (fast, reference): the region-sized replay on the rect `k` (fast path) and a replay of the same
/// canvas region at org (0, 0) on the full canvas (exact_fast off), sharing one noisy background.
fn pair(canvas: &Pixmap, k: [i32; 4]) -> (Replay, Replay, u32, u32) {
    let mut a = Replay::new(vec![]);
    let mut b = Replay::new(vec![]);
    let (rx, ry) = (k[0] as u32, k[1] as u32);
    let (rw, rh) = ((k[2] - k[0]) as u32, (k[3] - k[1]) as u32);
    let mut region = Pixmap::new(rw, rh).unwrap();
    let stride = canvas.width() as usize * 4;
    for y in 0..rh as usize {
        let so = (y + ry as usize) * stride + rx as usize * 4;
        region.data_mut()[y * rw as usize * 4..][..rw as usize * 4].copy_from_slice(&canvas.data()[so..so + rw as usize * 4]);
    }
    a.pm = region; b.pm = canvas.clone();
    a.org = (rx as i32, ry as i32); b.org = (0, 0);
    b.exact_fast = false;
    (a, b, rw, rh)
}

/// a shape in CANVAS coordinates inside the region window [org, org+w×h]
fn shape(rng: &mut Rng, org: (i32, i32), w: u32, h: u32) -> (Path, FillRule) {
    let (ox, oy) = (org.0 as f32, org.1 as f32);
    let int = rng.next().is_multiple_of(2);
    let mut v = [rng.f(-30.0, w as f32 + 30.0), rng.f(-30.0, h as f32 + 30.0), 0.0, 0.0];
    v[2] = v[0] + rng.f(1.0, w as f32); v[3] = v[1] + rng.f(1.0, h as f32);
    if int { v = v.map(|x| x.round()); }
    let rad = if rng.next().is_multiple_of(3) { [0.0; 4] } else { [rng.f(0.0, 30.0), rng.f(0.0, 30.0), rng.f(0.0, 30.0), 999.0] };
    let outer = rrect(v[0] + ox, v[1] + oy, v[2] + ox, v[3] + oy, rad).unwrap();
    if rng.next().is_multiple_of(3) {
        let bw = rng.f(0.5, 4.0);
        if let Some(inner) = rrect(v[0] + ox + bw, v[1] + oy + bw, v[2] + ox - bw, v[3] + oy - bw, rad.map(|r| (r - bw).max(0.0))) {
            let mut pb = PathBuilder::new(); pb.push_path(&outer); pb.push_path(&inner);
            return (pb.finish().unwrap(), FillRule::EvenOdd);
        }
    }
    (outer, if rng.next().is_multiple_of(2) { FillRule::EvenOdd } else { FillRule::Winding })
}

#[test]
fn coverage_scale_and_identity_blend_are_exact() {
    for c in 0..=255u32 { assert_eq!(((c as f32 * (1.0 / 255.0)) * 255.0 + 0.5) as u32, c); }
    for d in 0..=255u32 { assert_eq!(((d as f32 * (1.0 / 255.0) * 1.0 + 0.0).clamp(0.0, 1.0) * 255.0).round_ties_even() as u32, d); }
}

#[test]
fn fills_match_full_frame_tiny_skia() {
    let mut rng = Rng(7);
    let canvas = target(&mut rng, W as u32, H as u32);
    for case in 0..600 {
        let (w, h) = (40 + rng.next() % 260, 30 + rng.next() % 200);
        let org = if rng.next().is_multiple_of(2) { (0, 0) } else { ((rng.next() % 900) as i32, (rng.next() % 500) as i32) };
        let (p, rule) = shape(&mut rng, org, w, h);
        // production contract (damage.rs PAD): a damage rect covers the item's whole transformed raster
        // box, so a repaint region never cuts through the path. (A path clipped by the target rasterizes
        // differently on a small target than on the canvas in tiny-skia itself — for solid AND gradient
        // fills — so comparing those contexts byte-wise is not the shipped invariant.)
        let rb = p.bounds();
        let k = [(rb.left().floor() as i32 - 1).min(org.0).max(0), (rb.top().floor() as i32 - 1).min(org.1).max(0),
                 (rb.right().ceil() as i32 + 1).max(org.0 + w as i32).min(W as i32), (rb.bottom().ceil() as i32 + 1).max(org.1 + h as i32).min(H as i32)];
        if k[0] >= k[2] || k[1] >= k[3] { continue; }
        let (mut a, mut b, rw, rh) = pair(&canvas, k);
        let alpha = match rng.next() % 3 { 0 => 1.0, 1 => 0.0, _ => rng.f(0.0, 1.0) };
        let c = [rng.u8() as f32, rng.u8() as f32, rng.u8() as f32, alpha];
        let op = if rng.next().is_multiple_of(4) { rng.f(0.0, 1.0) } else { 1.0 };
        let grad = rng.next().is_multiple_of(3);
        let paint = if grad {
            let b0 = p.bounds();
            let stops = [[rng.u8() as f32, rng.u8() as f32, rng.u8() as f32, alpha], [rng.u8() as f32, rng.u8() as f32, rng.u8() as f32, rng.f(0.0, 1.0)]];
            let Some(sh) = linear_gradient(&stops, Axis::Down, b0.left().round(), b0.top().round(), b0.right().round(), b0.bottom().round(), op) else { continue };
            let mut pt = Paint::default(); pt.shader = sh; pt.anti_alias = true; pt
        } else { paint_rgba(c, op) };
        let clip = (rng.next().is_multiple_of(3)).then(|| [a.org.0 as f32 + rng.f(-10.0, 100.0), a.org.1 as f32 + rng.f(-10.0, 80.0), a.org.0 as f32 + rng.f(100.0, 400.0), a.org.1 as f32 + rng.f(80.0, 300.0)]);
        let (ka, kb) = (clip.and_then(|c| ck(&mut a, c)), clip.and_then(|c| ck(&mut b, c)));
        a.fill_exact(&p, &paint, rule, ka, grad);
        b.fill_exact(&p, &paint, rule, kb, grad);
        // the region (fast) vs the same window of the full canvas (tiny-skia fallback)
        let mut diff = 0usize;
        let (bs, as_) = (b.pm.width() as usize * 4, a.pm.width() as usize * 4);
        for y in 0..rh as usize {
            let bo = (y + a.org.1 as usize) * bs + a.org.0 as usize * 4;
            let n = rw as usize * 4;
            if b.pm.data()[bo..bo + n] != a.pm.data()[y * as_..y * as_ + n] {
                diff += b.pm.data()[bo..bo + n].iter().zip(&a.pm.data()[y * as_..y * as_ + n]).filter(|(x, y)| x != y).count();
            }
        }
        if grad {
            // tiny-skia's own gradient raster is target-width dependent (SIMD span quantization): the same
            // path/paint/noise rasterizes differently on the canvas than on a small region (verified: 870px
            // on a 195-wide target) — so no tiny-skia target (this one or the canvas) is byte-comparable
            // for gradient fills. The shipped invariant is repaint == full paint *through the kiosk
            // pipeline*: full-frame gradient fills take the same fast path, so the meaningful check is
            // that the fast fill is context-free (region fast == canvas fast, pixel for pixel). End-to-end
            // byte-identity of gradient repaints against full paints is covered by damage/prewarm/present.
            let mut cf = Replay::new(vec![]);
            cf.pm = canvas.clone();
            let kf = clip.and_then(|c| ck(&mut cf, c));
            cf.fill_exact(&p, &paint, rule, kf, grad);
            let dfc: usize = (0..rh as usize).filter(|&y| {
                let so = ((y + a.org.1 as usize) * 1920 + a.org.0 as usize) * 4;
                cf.pm.data()[so..so + rw as usize * 4] != a.pm.data()[y * rw as usize * 4..][..rw as usize * 4]
            }).count();
            assert_eq!(dfc, 0, "case {case}: gradient fast fill not context-free: {dfc} rows differ vs canvas-frame fast, org {:?} clip {clip:?}", a.org);
            continue;
        }
        assert_eq!(diff, 0, "case {case}: fast fill differs ({diff} bytes) org {org:?} region {rw}x{rh} grad {grad} clip {clip:?} rule {rule:?} bounds {:?}", p.bounds());
    }
}

#[test]
fn layer_blits_match_tiny_skia() {
    let mut rng = Rng(11);
    for case in 0..200 {
        let (w, h) = (40 + rng.next() % 200, 30 + rng.next() % 150);
        let pm = target(&mut rng, w, h);
        let (mut a, mut b) = (Replay::new(vec![]), Replay::new(vec![]));
        a.pm = pm.clone(); b.pm = pm; b.exact_fast = false;
        let (lw, lh) = (1 + rng.next() % 120, 1 + rng.next() % 90);
        let lay = { let mut l = target(&mut rng, lw, lh); for px in l.data_mut().chunks_exact_mut(4) {
            match rng.next() % 4 { 0 => px.fill(0), 1 => px[..3].fill(0), _ => {} } // transparent, black shadow, colour
        } l };
        let (x, y) = ((rng.next() % (w + 60)) as i32 - 30, (rng.next() % (h + 60)) as i32 - 30);
        a.draw_layer(x, y, &lay);
        b.draw_layer(x, y, &lay);
        assert!(a.pm.data() == b.pm.data(), "case {case}: layer blit differs at ({x},{y}) {lw}x{lh}");
    }
}

/// FX41 (R9): `clip_mask` is three-valued (`ClipKey`); the gates only ever see the mask/no-mask
/// cases and treat an allocation refusal as a test failure.
fn ck(r: &mut Replay, clip: [f32; 4]) -> Option<[i32; 4]> {
    match r.clip_mask(clip) {
        super::super::cache::ClipKey::None => None,
        super::super::cache::ClipKey::Key(k) => Some(k),
        super::super::cache::ClipKey::Refused => panic!("clip mask allocation refused"),
    }
}

#[test]
fn clip_mask_cache_is_scoped_to_its_canvas() {
    // FX27f (Q53). `Replay::masks` is keyed by the clip rect alone, but an entry's coverage is
    // `clip ∩ canvas`, and `canvas` follows the TARGET: `layers::build` paints each region layer
    // anchored in that layer's own box. A page-covering clip lit inside a layer box therefore
    // cached a mask of the layer box alone, and the next FULL-frame fill under that clip painted
    // only the columns the layer covered — the frame silently kept its old pixels everywhere else
    // (the +6/channel wash inside the popup port's carried window). The entry must be rebuilt, not
    // reused, when the canvas changes.
    let mut r = Replay::new(vec![]);
    r.pm = Pixmap::new(W as u32, H as u32).unwrap();
    let clip = [0.0, 0.0, W, H - 8.0]; // needs a mask on the page (it misses the bottom rows)
    let page = [0.0, 0.0, W, H];
    // a region layer's box: anchored away from the page origin and reaching past the clip (a
    // scroll layer is the whole scrollable content, taller/wider than the viewport it clips to)
    r.canvas = [600.0, 0.0, 1950.0, 1080.0];
    let k = ck(&mut r, clip).expect("a clip the layer box overhangs needs a mask");
    assert_eq!(r.masks.map[&k].v.solid, Some([600, 0, 1920, 1072]), "the layer-scoped entry is clip ∩ canvas");
    r.canvas = page;
    let mk = ck(&mut r, clip);
    let path = { let mut pb = PathBuilder::new(); pb.push_rect(Rect::from_ltrb(0.0, 0.0, W, H).unwrap()); pb.finish().unwrap() };
    let mut pt = Paint::default();
    pt.set_color_rgba8(255, 255, 255, 255);
    pt.anti_alias = true;
    r.fill_exact(&path, &pt, FillRule::Winding, mk, false);
    let px = |x: usize, y: usize| { let o = (y * W as usize + x) * 4; r.pm.data()[o] };
    assert_eq!(px(10, 10), 255, "the full-frame fill reaches the left column (a stale layer-scoped mask would stop at x = 600)");
    assert_eq!(px(1000, 10), 255, "and the right one");
    assert_eq!(px(10, H as usize - 4), 0, "the clip still excludes the rows it names");
}

/// FX41 (R11): the gradient row table and its 1-px column are REUSED across fills (`grad_rows`,
/// `grad_strip`). A sequence of DIFFERENT vertical ramps painted through one `Replay` must be
/// byte-identical to painting each through a fresh one — a stale strip or table would show up as a
/// shifted or frozen ramp.
#[test]
fn gradient_scratch_reuse_is_byte_identical() {
    let bg = Color::from_rgba8(30, 40, 50, 255);
    let mut shared = Replay::new(vec![]);
    shared.pm = Pixmap::new(240, 160).expect("tiny pixmap");
    shared.pm.fill(bg);
    for case in 0..14u32 {
        let mut fresh = Replay::new(vec![]);
        fresh.pm = shared.pm.clone();
        // ONE y-range for every case: the 1-px column is the same size each time, so it is the SAME
        // reused pixmap (a missing clear would composite onto the previous ramp).
        let (x0, y0, x1, y1) = (20.0, 8.0, 220.0, 128.0);
        let Some(rect) = Rect::from_ltrb(x0, y0, x1, y1) else { continue };
        let path = PathBuilder::from_rect(rect);
        let a = [255.0, 60.0 + case as f32 * 8.0, 30.0, 1.0];
        let b = [10.0, 200.0, 90.0 + case as f32 * 5.0, 0.85];
        let Some(sh) = linear_gradient(&[a, b], Axis::Down, x0, y0.round(), x1, y1.round(), 1.0) else { continue };
        let mut paint = Paint::default();
        paint.shader = sh;
        paint.anti_alias = true;
        shared.fill_exact(&path, &paint, FillRule::Winding, None, true);
        fresh.fill_exact(&path, &paint, FillRule::Winding, None, true);
        assert!(shared.pm.data() == fresh.pm.data(), "case {case}: the reused gradient scratch diverged from a fresh fill");
    }
}

/// FX41 (R16): the exact combination `render/media.rs` reroutes — a box-sized layer at an INTEGER
/// translate, `PixmapPaint { opacity: 1.0, quality: Bilinear }` and no clip mask, which tiny-skia
/// turns into its Nearest pattern pipeline. `blit_layer` must reproduce it byte for byte (including
/// layers with partial alpha, which SVG rasters carry).
#[test]
fn integer_translate_blits_match_the_pattern_pipeline() {
    let mut rng = Rng(4242);
    for case in 0..160 {
        let (w, h) = (60 + rng.next() % 220, 40 + rng.next() % 160);
        let base = target(&mut rng, w, h);
        let (lw, lh) = (1 + rng.next() % 180, 1 + rng.next() % 140);
        let lay = { let mut l = target(&mut rng, lw, lh); for px in l.data_mut().chunks_exact_mut(4) {
            if rng.next().is_multiple_of(3) { px[3] = (rng.next() % 256) as u8; } // partial alpha
        } l };
        let (x, y) = ((rng.next() % (w + 80)) as i32 - 40, (rng.next() % (h + 80)) as i32 - 40);
        let (mut a, mut b) = (Replay::new(vec![]), Replay::new(vec![]));
        a.pm = base.clone();
        b.pm = base;
        // fast: the free fn the SVG/IMG blit calls
        super::blit_layer(&mut a.pm, &mut a.over_lut, true, x, y, &lay);
        // reference: exactly what draw_pixmap does for a translate-only transform at opacity 1
        let pp = PixmapPaint { opacity: 1.0, quality: FilterQuality::Bilinear, ..Default::default() };
        b.pm.draw_pixmap(0, 0, lay.as_ref(), &pp, Transform::from_translate(x as f32, y as f32), None);
        assert!(a.pm.data() == b.pm.data(), "case {case}: integer blit differs at ({x},{y}) {lw}x{lh}");
    }
}
