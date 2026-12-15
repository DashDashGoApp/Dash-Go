//! T3 visual gate — edge-map structural violations (design doc Q3, plan §T3).
//!
//! "Did Rust layout put the same *structure* in the same place?" MAD answers "how much ink moved";
//! this answers "is there an edge in one frame that the other frame has no edge for". Per crop, on
//! luma ([`Rgba::luma`]):
//!
//! 1. Sobel 3×3 → `Gx`, `Gy`; a pixel is an **edge** when `max(|Gx|,|Gy|) >= sobel_min`.
//! 2. An edge pixel of A is **uncovered** when B has no edge pixel within ±`tol` px (Chebyshev,
//!    i.e. the 3×3 neighborhood for the calibrated `tol = 1`). Computed in both directions.
//! 3. Uncovered pixels are grouped into **8-connected components**; a component of
//!    `>= min_component` px is a **violation** — an isolated dot is antialiasing jitter, a run of
//!    12 px is structure.
//! 4. Gate: zero violations in both directions, per crop. Each violation reports its crop, bbox,
//!    pixel count and direction (`A-only` / `B-only`).
//!
//! The constants are the ones calibrated in `tests/visual_metrics.rs` (0/1/2/4 px injected-shift
//! ladder, missing 1px rule, uniform tint, AA noise); see the table there.

use super::metrics::{Crop, Diff, Rgba, crop_mad};

/// Tunables of the detector. Defaults are the V1 calibration in `tests/visual_metrics.rs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeParams {
    /// A pixel is an edge when `max(|Gx|,|Gy|) >= sobel_min` (Sobel 3×3, 0..=1020 on luma).
    pub sobel_min: i32,
    /// An 8-connected run of uncovered edge pixels becomes a violation at this size.
    pub min_component: usize,
    /// Covered when the other frame has an edge within ±`tol` px (Chebyshev distance).
    pub tol: i32,
}

/// Calibrated defaults: Sobel 48, component ≥ 12 px, ±1 px tolerance. Justification:
/// `tests/visual_metrics.rs` (case table in that file's header).
pub const DEFAULTS: EdgeParams = EdgeParams { sobel_min: 48, min_component: 12, tol: 1 };

impl Default for EdgeParams {
    fn default() -> EdgeParams { DEFAULTS }
}

/// Which frame holds the structure the other one lacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// present in A, missing in B
    AOnly,
    /// present in B, missing in A
    BOnly,
}

impl Direction {
    pub const fn label(self) -> &'static str {
        match self { Direction::AOnly => "A-only", Direction::BOnly => "B-only" }
    }
}

/// One named structural violation: a component of uncovered edge pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Violation {
    pub direction: Direction,
    /// crop the detector was run over (image coordinates)
    pub crop: Crop,
    /// bounding box of the component (image coordinates)
    pub bbox: Crop,
    /// uncovered edge pixels in the component
    pub pixels: usize,
    /// first pixel found in the component (image coordinates) — a stable handle for reports
    pub seed: (u32, u32),
}

impl Violation {
    /// Stable one-line identity, e.g. `A-only 1x48@(97,32) 48px seed(97,32) in crop 240x160@(0,0)`.
    pub fn name(&self) -> String {
        format!("{} {}x{}@({},{}) {}px seed({},{}) in crop {}x{}@({},{})",
            self.direction.label(), self.bbox.w, self.bbox.h, self.bbox.x, self.bbox.y,
            self.pixels, self.seed.0, self.seed.1, self.crop.w, self.crop.h, self.crop.x, self.crop.y)
    }
}

/// What the detector saw, including the sub-gate counts that justify the constants.
#[derive(Clone, Debug)]
pub struct EdgeReport {
    pub edges_a: usize,
    pub edges_b: usize,
    /// edge pixels of A with no B edge within ±tol
    pub uncovered_a: usize,
    /// edge pixels of B with no A edge within ±tol
    pub uncovered_b: usize,
    /// 8-connected components of uncovered pixels of each frame, any size
    pub components_a: usize,
    pub components_b: usize,
    /// largest uncovered component of each frame — the number the 12 px rule sits above
    pub max_component_a: usize,
    pub max_component_b: usize,
    /// components ≥ `min_component`: the gate's named violations, A→B first then B→A
    pub violations: Vec<Violation>,
}

impl EdgeReport {
    pub fn clean(&self) -> bool { self.violations.is_empty() }
}

/// MAD + violations for one crop, with the plan §T3 gate applied.
#[derive(Clone, Debug)]
pub struct CropScore {
    pub crop: Crop,
    pub diff: Diff,
    pub edges: EdgeReport,
    /// MAD ceiling this score was checked against ([`metrics::MAD_GATE`] in the gate)
    pub mad_max: f64,
    pub params: EdgeParams,
}

impl CropScore {
    pub fn mad_pass(&self) -> bool { self.diff.mad <= self.mad_max }
    pub fn edges_pass(&self) -> bool { self.edges.violations.is_empty() }
    pub fn pass(&self) -> bool { self.mad_pass() && self.edges_pass() }
    /// One report line; violations listed on following lines with their names.
    pub fn line(&self) -> String {
        let mut s = format!("crop {}x{}@({},{}) MAD {:.3}/255 (max {:.1}) %px>30 {:.2} violations {} -> {}",
            self.crop.w, self.crop.h, self.crop.x, self.crop.y, self.diff.mad, self.mad_max,
            self.diff.over30_pct, self.edges.violations.len(), if self.pass() { "PASS" } else { "FAIL" });
        for v in &self.edges.violations { s.push_str(&format!("\n  VIOLATION {}", v.name())); }
        s
    }
}

/// Score one crop: MAD over RGB + edge violations in both directions.
pub fn score_crop(a: Rgba, b: Rgba, crop: Crop, mad_max: f64, params: &EdgeParams) -> CropScore {
    CropScore { crop, diff: crop_mad(a, b, crop), edges: edge_violations(a, b, crop, params), mad_max, params: *params }
}

/// Sobel edge map of `crop`: row-major `cw * ch` booleans, `cw`/`ch` the clamped crop size.
/// Sampling outside the crop stays inside the image; at the image border the edge pixel repeats.
pub fn edge_map(img: Rgba, crop: Crop, sobel_min: i32) -> Vec<bool> {
    let c = crop.clamp(img.w, img.h);
    let g = |x: i64, y: i64| img.luma(x.clamp(0, img.w as i64 - 1) as usize, y.clamp(0, img.h as i64 - 1) as usize);
    let mut out = vec![false; c.w as usize * c.h as usize];
    for ly in 0..c.h as usize {
        let y = c.y as i64 + ly as i64;
        for lx in 0..c.w as usize {
            let x = c.x as i64 + lx as i64;
            let gx = -g(x - 1, y - 1) + g(x + 1, y - 1) - 2 * g(x - 1, y) + 2 * g(x + 1, y) - g(x - 1, y + 1) + g(x + 1, y + 1);
            let gy = -g(x - 1, y - 1) - 2 * g(x, y - 1) - g(x + 1, y - 1) + g(x - 1, y + 1) + 2 * g(x, y + 1) + g(x + 1, y + 1);
            out[ly * c.w as usize + lx] = gx.abs().max(gy.abs()) >= sobel_min;
        }
    }
    out
}

/// Edge pixels of `a` that `b` has no edge for, within ±`tol` px. Both maps must be the same size.
fn uncovered(ea: &[bool], eb: &[bool], cw: usize, ch: usize, tol: i32) -> Vec<bool> {
    assert_eq!(ea.len(), eb.len());
    let mut out = vec![false; ea.len()];
    for y in 0..ch {
        for x in 0..cw {
            let p = y * cw + x;
            if !ea[p] { continue; }
            let mut covered = false;
            for dy in -(tol as i64)..=(tol as i64) {
                for dx in -(tol as i64)..=(tol as i64) {
                    let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                    if nx < 0 || ny < 0 || nx >= cw as i64 || ny >= ch as i64 { continue; }
                    if eb[(ny as usize) * cw + nx as usize] { covered = true; break; }
                }
                if covered { break; }
            }
            if !covered { out[p] = true; }
        }
    }
    out
}

/// 8-connected components of `mask` with `>= min_component` pixels, as `(bbox, count, seed)`.
/// Seeds are crop-local; components are emitted in scan order, so the list is deterministic.
fn big_components(mask: &[bool], cw: usize, ch: usize, min_component: usize) -> Vec<(Crop, usize, (usize, usize))> {
    let mut seen = vec![false; mask.len()];
    let mut stack: Vec<usize> = Vec::new();
    let mut out: Vec<(Crop, usize, (usize, usize))> = Vec::new();
    for start in 0..mask.len() {
        if !mask[start] || seen[start] { continue; }
        seen[start] = true;
        stack.clear();
        stack.push(start);
        let (mut n, mut bbox) = (0usize, Crop::default());
        let seed = (start % cw, start / cw);
        while let Some(p) = stack.pop() {
            let (x, y) = (p % cw, p / cw);
            n += 1;
            bbox = if bbox.area() == 0 { Crop::new(x as u32, y as u32, 1, 1) } else { bbox.union(&Crop::new(x as u32, y as u32, 1, 1)) };
            for dy in 0i64..=2 {
                for dx in 0i64..=2 {
                    if dx == 1 && dy == 1 { continue; }
                    let (nx, ny) = (x as i64 + dx - 1, y as i64 + dy - 1);
                    if nx < 0 || ny < 0 || nx >= cw as i64 || ny >= ch as i64 { continue; }
                    let q = (ny as usize) * cw + nx as usize;
                    if mask[q] && !seen[q] { seen[q] = true; stack.push(q); }
                }
            }
        }
        if n >= min_component { out.push((bbox, n, seed)); }
    }
    out
}

/// All components of `mask`, with the largest size and the count (report-only evidence).
fn component_stats(mask: &[bool], cw: usize, ch: usize) -> (usize, usize) {
    let mut seen = vec![false; mask.len()];
    let mut stack: Vec<usize> = Vec::new();
    let (mut count, mut largest) = (0usize, 0usize);
    for start in 0..mask.len() {
        if !mask[start] || seen[start] { continue; }
        seen[start] = true;
        stack.clear();
        stack.push(start);
        let mut n = 0usize;
        while let Some(p) = stack.pop() {
            let (x, y) = (p % cw, p / cw);
            n += 1;
            for dy in 0i64..=2 {
                for dx in 0i64..=2 {
                    if dx == 1 && dy == 1 { continue; }
                    let (nx, ny) = (x as i64 + dx - 1, y as i64 + dy - 1);
                    if nx < 0 || ny < 0 || nx >= cw as i64 || ny >= ch as i64 { continue; }
                    let q = (ny as usize) * cw + nx as usize;
                    if mask[q] && !seen[q] { seen[q] = true; stack.push(q); }
                }
            }
        }
        count += 1;
        largest = largest.max(n);
    }
    (count, largest)
}

/// Run the detector over one crop in both directions.
pub fn edge_violations(a: Rgba, b: Rgba, crop: Crop, params: &EdgeParams) -> EdgeReport {
    assert_eq!((a.w, a.h), (b.w, b.h), "edge_violations: size mismatch {}x{} vs {}x{}", a.w, a.h, b.w, b.h);
    let c = crop.clamp(a.w, a.h);
    let (cw, ch) = (c.w as usize, c.h as usize);
    if c.is_empty() {
        return EdgeReport { edges_a: 0, edges_b: 0, uncovered_a: 0, uncovered_b: 0, components_a: 0,
                            components_b: 0, max_component_a: 0, max_component_b: 0, violations: vec![] };
    }
    let ea = edge_map(a, c, params.sobel_min);
    let eb = edge_map(b, c, params.sobel_min);
    let ua = uncovered(&ea, &eb, cw, ch, params.tol);
    let ub = uncovered(&eb, &ea, cw, ch, params.tol);
    let (ca, maxa) = component_stats(&ua, cw, ch);
    let (cb, maxb) = component_stats(&ub, cw, ch);
    let mut violations: Vec<Violation> = vec![];
    for (dir, um) in [(Direction::AOnly, &ua), (Direction::BOnly, &ub)] {
        for (bb, n, (sx, sy)) in big_components(um, cw, ch, params.min_component) {
            violations.push(Violation {
                direction: dir,
                crop: c,
                bbox: Crop::new(bb.x + c.x, bb.y + c.y, bb.w, bb.h),
                pixels: n,
                seed: (sx as u32 + c.x, sy as u32 + c.y),
            });
        }
    }
    EdgeReport {
        edges_a: ea.iter().filter(|e| **e).count(),
        edges_b: eb.iter().filter(|e| **e).count(),
        uncovered_a: ua.iter().filter(|e| **e).count(),
        uncovered_b: ub.iter().filter(|e| **e).count(),
        components_a: ca,
        components_b: cb,
        max_component_a: maxa,
        max_component_b: maxb,
        violations,
    }
}
