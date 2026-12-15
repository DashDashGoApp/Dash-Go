// Synthetic image kit for the T3 visual-gate calibration (tests/visual_metrics.rs). Drawn in code:
// no capture PNGs, so the calibration runs anywhere with no fonts and no container. A 240×160 crop
// carries three structures of deliberately different weight — a filled card (the thing layout gets
// misplaced), a 1-px rule, and a band of low-contrast 1-px glyph stems — plus the noise generators
// (AA wobble, isolated specks) that the gate constants have to survive.
use dashgo_kiosk::visual::edges::edge_map;
use dashgo_kiosk::visual::metrics::{Crop, Rgba};

pub(crate) const W: usize = 240;
pub(crate) const H: usize = 160;
pub(crate) const CROP: Crop = Crop::new(0, 0, W as u32, H as u32);
pub(crate) const BG: [u8; 3] = [24, 28, 36];
pub(crate) const CARD: [u8; 3] = [236, 240, 246];
pub(crate) const RULE: [u8; 3] = [150, 160, 170];
/// low-contrast "glyph stem": CARD − Δ/255. Δ = 80 is the realistic Dash-Go ink-on-card text edge;
/// Δ = 20 is a deliberate sub-threshold probe (see `aa_noise_probe_on_a_weak_edge`).
pub(crate) fn stem(delta: i32) -> [u8; 3] {
    [CARD[0].saturating_sub(delta as u8), CARD[1].saturating_sub(delta as u8), CARD[2].saturating_sub(delta as u8)]
}

// the synthetic layout: a filled card (the thing that gets shifted) + a 1-px rule + an AA stem band
pub(crate) const CX: usize = 48;
pub(crate) const CY: usize = 32;
pub(crate) const CW: usize = 96;
pub(crate) const CH: usize = 64;
pub(crate) const RULE_Y: usize = 140;
pub(crate) const RULE_X0: usize = 20;
pub(crate) const RULE_X1: usize = 180;

pub(crate) fn blank() -> Vec<u8> {
    let mut p = vec![0u8; W * H * 4];
    for i in (3..p.len()).step_by(4) { p[i] = 255; }
    p
}

pub(crate) fn fill(px: &mut [u8], x: usize, y: usize, w: usize, h: usize, c: [u8; 3]) {
    for j in y..(y + h).min(H) {
        for i in x..(x + w).min(W) {
            let o = (j * W + i) * 4;
            px[o] = c[0]; px[o + 1] = c[1]; px[o + 2] = c[2];
        }
    }
}

/// The scene: card at (CX+dx, CY+dy) with a band of low-contrast 1-px stems inside it (both move),
/// plus a 1-px rule that never moves.
pub(crate) fn scene_with(dx: usize, dy: usize, rule: bool, delta: i32) -> Vec<u8> {
    let mut p = blank();
    fill(&mut p, 0, 0, W, H, BG);
    fill(&mut p, CX + dx, CY + dy, CW, CH, CARD);
    for x in (CX + dx + 10..CX + dx + CW - 10).step_by(6) {
        fill(&mut p, x, CY + dy + 10, 1, 10, stem(delta));
    }
    if rule { fill(&mut p, RULE_X0, RULE_Y, RULE_X1 - RULE_X0 + 1, 1, RULE); }
    p
}

pub(crate) fn scene(dx: usize, dy: usize) -> Vec<u8> { scene_with(dx, dy, true, 80) }

/// Same scene with the 1-px rule deleted (the "missing rule" case).
pub(crate) fn scene_no_rule() -> Vec<u8> { scene_with(0, 0, false, 80) }

/// uniform +delta/255 tint of every RGB channel
pub(crate) fn tinted(src: &[u8], delta: i32) -> Vec<u8> {
    let mut p = src.to_vec();
    for i in 0..(W * H) {
        for c in 0..3 { p[i * 4 + c] = (src[i * 4 + c] as i32 + delta).clamp(0, 255) as u8; }
    }
    p
}

pub(crate) struct Lcg(pub(crate) u64);
impl Lcg {
    pub(crate) fn roll(&mut self, m: u32) -> u32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) % m as u64) as u32
    }
}

/// Text-like antialiasing: ±`amp`/255 on every pixel within 1 px of an edge (the AA band of a stem
/// or card edge, both sides of the transition — a render's rasterizer wobble moves the ramp, not one
/// pixel of it), drawn independently in each frame.
pub(crate) fn aa_noise(px: &mut [u8], seed: u64, amp: i32) {
    let base = px.to_vec();
    let band = edge_map(Rgba::new(&base, W, H), CROP, 1);
    let mut near = vec![false; W * H];
    for y in 0..H {
        for x in 0..W {
            if !band[y * W + x] { continue; }
            for j in y.saturating_sub(1)..=(y + 1).min(H - 1) {
                for i in x.saturating_sub(1)..=(x + 1).min(W - 1) { near[j * W + i] = true; }
            }
        }
    }
    let mut g = Lcg(seed);
    for y in 0..H {
        for x in 0..W {
            if !near[y * W + x] { continue; }
            let o = (y * W + x) * 4;
            for c in 0..3 {
                let d = g.roll(2 * amp as u32 + 1) as i32 - amp;
                px[o + c] = (base[o + c] as i32 + d).clamp(0, 255) as u8;
            }
        }
    }
}
