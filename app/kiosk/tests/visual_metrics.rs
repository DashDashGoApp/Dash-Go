// T3 visual gate, V1 — calibration of the shared metrics core (src/visual/metrics.rs) and the
// Sobel edge-map violation detector (src/visual/edges.rs). Design doc Q3 + Q5/V1. The synthetic
// images and noise generators are in tests/visual_metrics/scene.rs; every image is drawn in code,
// no capture PNG is read, so this calibration is reproducible anywhere with no fonts or container.
//
// ---------------------------------------------------------------------------
// CALIBRATION LADDER — measured with DEFAULTS (Sobel 48, ±1 px tolerance, component ≥ 12 px) over
// the full 240×160 crop, MAD in 255ths. "unc" = uncovered edge px A→B / B→A, "comps" = 8-connected
// uncovered components of any size, "maxcmp" = largest of them.
//
//   missing rule: MAD 0.548/255, A-only 163x3@(19,139) 330px seed(19,139) in crop 240x160@(0,0)
//   AA noise: MAD 0.445/255, uncovered 0/0 in 0/0 components, max component 0/0
//   identical            0.000    0.00   1334/1334      0/0        0/0        0/0     0
//   shift +1px x         1.246    1.01   1334/1334      0/0        0/0        0/0     0
//   shift +2px x         1.951    1.34   1334/1334    282/282     15/15      66/66    30
//   shift +2px y         2.222    1.14   1334/1334    229/229     15/15      98/98    4
//   shift +4px x         3.359    2.01   1334/1334    428/428     15/15     136/136   30
//   missing 1px rule     0.548    0.42   1334/1004    330/0        1/0      330/0     1
//   tint +3/255          3.000    0.00   1334/1334      0/0        0/0        0/0     0
//   AA noise +/-8        0.445    0.00   1334/1334      0/0        0/0        0/0     0
//   AA noise, Δ20 stem   0.445    0.00   1237/1232      0/0        0/0        0/0     0
//   specks ±60 x64       0.044    0.08   1334/1506      0/165      0/34       0/8     0
//
// WHY THESE CONSTANTS (all numbers measured above)
//   sobel_min = 48   The weakest edge in the ladder is the 1-px glyph stem: Δ80/255 luma →
//                    |Sobel| = 3·80 = 240. The 1-px rule scores 390 (Δ130) and the card 627 (Δ209).
//                    A single ±8/255 AA wobble moves one Sobel column by at most 3·8 = 24; both
//                    sides of a transition wobble against each other for at most 48. 48 therefore
//                    sits 5× below the weakest real edge (240) and at the very ceiling of what AA
//                    jitter can produce on its own — and the AA case confirms it: uncovered 0/0.
//   tol = ±1 px      This is what makes the gate tolerate rasterizer drift: shifting the card a full
//                    pixel gives uncovered 0/0 (the 2-px-wide Sobel band of a hard step slides inside
//                    the tolerance) at MAD 1.246, while +2 px leaves the band fully uncovered
//                    (282/282) and names 30 violations. tol = 0 trips on the honest 1-px drift
//                    (break_one_rule_zero_tolerance_is_too_strict), tol = 2 would swallow the +2 px
//                    layout error the gate exists to catch: ±1 is the only usable width.
//   min_component = 12  Worst measured jitter cluster: 64 isolated ±60/255 specks → 165 uncovered px
//                    in 34 components, largest 8 px, 0 violations. Smallest measured *real*
//                    structure caught: exactly 12 px = one 10-px glyph stem's edge band (the +4 px
//                    row reports `A-only 1x12@(65,41) 12px`). So 12 is the smallest thing that is
//                    still layout, 1.5× above the worst jitter cluster — thin on purpose, and the
//                    direction to move it is UP if V5 goldens ever trip on dust, never down.
//                    With min_component = 1 the same speck pair explodes into 134 violations.
//   mad_gate = 6.0   (plan §T3, unchanged). Every shifted pair here is UNDER it — the +4 px shift is
//                    3.359/255 — so MAD alone cannot gate layout; that is precisely why "zero
//                    violations" is the gate and MAD stays a reported number. A uniform +3/255 tint
//                    reads exactly 3.000 with zero violations (Sobel is level-translation-invariant).
//
//   Honest boundary: a Δ20/255 stem (|Sobel| = 60, 1.25× the threshold) under the same ±8 AA noise
//   does not create violations either, but for a different reason — its edge pixels relocate by ≤1 px
//   (edge count 1230 → 1237/1232) and the ±1 tolerance absorbs the move. Where the tolerance does the
//   work, the 12 px rule is not what is protecting the gate; `aa_noise_probe_on_a_weak_edge` records it.
//
// NON-VACUITY: `break_one_rule_*` re-runs the +2 px case with each rule switched off (no pixel
// classified as an edge / no component large enough) and the violations disappear, so none of the
// passing assertions above can be vacuous.
// ---------------------------------------------------------------------------

use dashgo_kiosk::visual::edges::{DEFAULTS, Direction, EdgeParams, EdgeReport, edge_violations, score_crop};
use dashgo_kiosk::visual::metrics::{Crop, MAD_GATE, Rgba, crop_mad, crop_mad_masked, worst_region_mad};

#[path = "visual_metrics/scene.rs"]
mod scene;
use scene::*;

fn rgba(px: &[u8]) -> Rgba<'_> { Rgba::new(px, W, H) }

/// `scene(0,0)` with `n` isolated single-pixel specks of ±`amp`/255 (dust / isolated AA jitter).
fn speckled(seed: u64, n: u32, amp: i32) -> Vec<u8> {
    let mut p = scene(0, 0);
    let mut g = Lcg(seed);
    for _ in 0..n {
        let at = g.roll((W * H) as u32) as usize;
        let d = g.roll(2 * amp as u32 + 1) as i32 - amp;
        for c in 0..3 { p[at * 4 + c] = (p[at * 4 + c] as i32 + d).clamp(0, 255) as u8; }
    }
    p
}

fn score(a: &[u8], b: &[u8]) -> f64 { crop_mad(rgba(a), rgba(b), CROP).mad }

fn edges(a: &[u8], b: &[u8]) -> EdgeReport { edge_violations(rgba(a), rgba(b), CROP, &DEFAULTS) }

fn nviol(r: &EdgeReport) -> usize { r.violations.len() }

fn dirs(r: &EdgeReport) -> Vec<Direction> { r.violations.iter().map(|v| v.direction).collect() }

// --------------------------------------------------------------------------- the required accepts

#[test]
fn identical_pair_is_perfect() {
    let a = scene(0, 0);
    let d = crop_mad(rgba(&a), rgba(&a), CROP);
    assert_eq!((d.mad, d.over30, d.pixels), (0.0, 0, W * H));
    assert_eq!(worst_region_mad(rgba(&a), rgba(&a), 64), (0.0, (0, 0)));
    let r = edges(&a, &a);
    assert!(r.clean(), "identical frames reported {}", r.violations.iter().map(|v| v.name()).collect::<Vec<_>>().join("; "));
    assert_eq!((r.edges_a, r.edges_b, r.uncovered_a, r.uncovered_b), (r.edges_a, r.edges_a, 0, 0));
}

#[test]
fn shift_1px_is_mad_only_and_no_violation() {
    let (a, b) = (scene(0, 0), scene(1, 0));
    let (mad, r) = (score(&a, &b), edges(&a, &b));
    assert!(mad > 0.0, "a 1-px shift must move pixels");
    assert!(mad < MAD_GATE, "1-px shift MAD {mad:.3} should stay under the 6/255 ceiling (it is not a layout error)");
    // this is what tol = ±1 buys: a whole-pixel drift is free, and it is free with zero uncovered px
    assert_eq!((r.uncovered_a, r.uncovered_b), (0, 0), "1-px shift must be fully covered by the ±1 tolerance");
    assert_eq!(nviol(&r), 0, "1-px shift: {}", r.violations.iter().map(|v| v.name()).collect::<Vec<_>>().join("; "));
    eprintln!("1px shift: MAD {mad:.3}/255, uncovered {}/{}, violations 0", r.uncovered_a, r.uncovered_b);
}

#[test]
fn shift_2px_is_a_named_violation_in_both_directions() {
    let (a, b) = (scene(0, 0), scene(2, 0));
    let r = edges(&a, &b);
    assert!(nviol(&r) >= 1, "+2 px shift must produce at least one named violation");
    assert!(dirs(&r).contains(&Direction::AOnly) && dirs(&r).contains(&Direction::BOnly),
        "+2 px shift must be named in both directions, got {:?}", dirs(&r));
    // The A-only components point at the card's OLD edges, the B-only ones at its NEW edges.
    // (A hard step produces a 2-px-wide Sobel band; with a +2 px x-shift only the far column of each
    //  pair is uncovered, so each reported bbox is a thin strip hugging one card edge.)
    let (x0, y0, x1, y1) = (CX as i64, CY as i64, (CX + CW) as i64, (CY + CH) as i64);
    let span = |d: Direction| -> (i64, i64, i64, i64) {
        let v: Vec<&_> = r.violations.iter().filter(|v| v.direction == d).collect();
        let (mut a, mut b, mut c, mut e) = (i64::MAX, i64::MIN, i64::MAX, i64::MIN);
        for k in v {
            a = a.min(k.bbox.x as i64); b = b.max(k.bbox.x as i64 + k.bbox.w as i64);
            c = c.min(k.bbox.y as i64); e = e.max(k.bbox.y as i64 + k.bbox.h as i64);
        }
        (a, b, c, e)
    };
    let (ax, ax1, ay, ay1) = span(Direction::AOnly);
    let (bx, bx1, by, by1) = span(Direction::BOnly);
    assert!(ax <= x0 && ax1 >= x1 && ay <= y0 && ay1 >= y1 + 1,
        "A-only components span ({ax},{ax1})x({ay},{ay1}), expected the old card band ({x0}..{x1})x({y0}..{y1})");
    assert!(bx >= x0 && bx1 >= x1 && bx > ax,
        "B-only components span ({bx},{bx1})x({by},{by1}): should sit right of the old card left edge");
    assert!(r.violations.iter().all(|v| v.pixels >= DEFAULTS.min_component), "every violation is >= min_component");
    assert!(r.violations.iter().all(|v| v.crop == CROP), "every violation names its crop");
    eprintln!("2px shift: MAD {:.3}/255, violations {}", score(&a, &b), r.violations.iter().map(|v| v.name()).collect::<Vec<_>>().join(" | "));
}

#[test]
fn bigger_shifts_are_also_caught() {
    for (dx, dy) in [(3usize, 0), (4, 0), (0, 2), (0, 4), (2, 2)] {
        let r = edges(&scene(0, 0), &scene(dx, dy));
        assert!(nviol(&r) >= 1, "+({dx},{dy}) px shift must produce a violation");
    }
}

/// Boundary probe, not a gate case: an edge with only Δ20/255 luma contrast (|Sobel| = 60, close to
/// `sobel_min`) under ±8/255 AA noise. The measured result is the honest one: the noise *relocates*
/// edge pixels by at most 1 px (edge counts differ) and the ±1 tolerance absorbs that, so uncovered
/// stays 0. It documents where the tolerance, not the 12 px rule, is doing the work.
#[test]
fn aa_noise_probe_on_a_weak_edge() {
    let clean = scene_with(0, 0, true, 20);
    let (mut a, mut b) = (clean.clone(), clean.clone());
    aa_noise(&mut a, 0x5eed_0001, 8);
    aa_noise(&mut b, 0x5eed_c0de, 8);
    let (r, rc) = (edges(&a, &b), edges(&clean, &clean));
    eprintln!("Δ20 stem probe: edges clean {} → A {} / B {} (relocated), uncovered {}/{} → {} violations",
        rc.edges_a, r.edges_a, r.edges_b, r.uncovered_a, r.uncovered_b, r.violations.len());
    assert_eq!(nviol(&r), 0, "relocated weak edges must stay inside the ±1 tolerance");
    assert_eq!((r.uncovered_a, r.uncovered_b), (0, 0));
    assert!(r.edges_a != rc.edges_a || r.edges_b != rc.edges_b, "the probe must actually move edge pixels, else it proves nothing");
}

/// What `min_component` actually protects: sparse isolated specks (a dust/AA-jitter stand-in, here
/// ±60/255 on scattered single pixels — far stronger than AA but isolated) create uncovered edge
/// clusters of a few pixels, and must not be reported as layout structure.
#[test]
fn isolated_specks_are_not_structure() {
    let (a, b) = (scene(0, 0), speckled(0xfeed_face, 64, 60));
    let r = edges(&a, &b);
    eprintln!("specks: MAD {:.3}/255, uncovered {}/{} in {}/{} components, max component {}/{} (bar {})",
        score(&a, &b), r.uncovered_a, r.uncovered_b, r.components_a, r.components_b,
        r.max_component_a, r.max_component_b, DEFAULTS.min_component);
    assert!(r.uncovered_a + r.uncovered_b > 40, "the specks must actually create uncovered edges, else the case proves nothing");
    let worst = r.max_component_a.max(r.max_component_b);
    assert!(worst < DEFAULTS.min_component,
        "the bar must sit above the worst jitter cluster ({worst} px vs {min} px)", min = DEFAULTS.min_component);
    assert_eq!(nviol(&r), 0, "isolated jitter is not layout: {}", r.violations.iter().map(|v| v.name()).collect::<Vec<_>>().join("; "));
    // break the rule: with min_component = 1 the same pair explodes into violations
    let tight = EdgeParams { min_component: 1, ..DEFAULTS };
    assert!(edge_violations(rgba(&a), rgba(&b), CROP, &tight).violations.len() > 20,
        "min_component is load-bearing: without it, dust reads as structure");
}

#[test]
fn missing_1px_rule_is_a_violation() {
    let (a, b) = (scene(0, 0), scene_no_rule());
    let r = edges(&a, &b);
    assert!(nviol(&r) >= 1, "a deleted 1-px rule must be a violation");
    let v = &r.violations[0];
    assert_eq!(v.direction, Direction::AOnly, "the rule exists only in A");
    // the Sobel band sits one row above and below the 1-px rule and one column past each end
    assert!(v.bbox.x <= RULE_X0 as u32 && v.bbox.x + v.bbox.w >= RULE_X1 as u32 + 1
        && v.bbox.y <= RULE_Y as u32 && v.bbox.y + v.bbox.h >= RULE_Y as u32 + 1
        && v.bbox.h <= 4, "bbox {:?} should be the thin band around the deleted rule", v.bbox);
    eprintln!("missing rule: MAD {:.3}/255, {}", score(&a, &b), v.name());
}

#[test]
fn uniform_tint_is_mad_only() {
    let a = scene(0, 0);
    let b = tinted(&a, 3);
    let d = crop_mad(rgba(&a), rgba(&b), CROP);
    assert_eq!(d.mad, 3.0, "a uniform +3/255 tint must read as exactly 3/255");
    assert_eq!(d.over30, 0);
    assert_eq!(nviol(&edges(&a, &b)), 0, "a tint moves no edge: Sobel is translation-invariant in level");
}

#[test]
fn aa_text_noise_is_not_structure() {
    let (mut a, mut b) = (scene(0, 0), scene(0, 0));
    aa_noise(&mut a, 0x5eed_0001, 8);
    aa_noise(&mut b, 0x5eed_c0de, 8);
    let r = edges(&a, &b);
    let mad = score(&a, &b);
    assert!(mad > 0.0, "the AA noise must actually move pixels");
    assert_eq!(nviol(&r), 0, "AA jitter is not layout: uncovered {} px in {} components (max {}), none of them structure",
        r.uncovered_a + r.uncovered_b, r.components_a + r.components_b, r.max_component_a.max(r.max_component_b));
    assert!(r.max_component_a.max(r.max_component_b) < DEFAULTS.min_component);
    eprintln!("AA noise: MAD {mad:.3}/255, uncovered {}/{} in {}/{} components, max component {}/{}",
        r.uncovered_a, r.uncovered_b, r.components_a, r.components_b, r.max_component_a, r.max_component_b);
}

#[test]
fn crop_rect_scopes_both_metrics() {
    let (a, b) = (scene(0, 0), scene(2, 0));
    // the card lives at y 32..96: a crop below it sees neither MAD nor structure change
    let below = Crop::new(0, 110, W as u32, (H - 110) as u32);
    assert_eq!(crop_mad(rgba(&a), rgba(&b), below).mad, 0.0);
    assert!(edges_cropped(&a, &b, below).clean());
    // the rule at y=140 is in that crop: shifting only the card must stay invisible there
    let card_only = Crop::new(CX as u32 - 8, CY as u32 - 8, (CW + 16) as u32, (CH + 16) as u32);
    assert!(crop_mad(rgba(&a), rgba(&b), card_only).mad > crop_mad(rgba(&a), rgba(&b), CROP).mad);
    let v = edges_cropped(&a, &b, card_only).violations;
    assert!(!v.is_empty());
    assert!(v.iter().all(|x| x.crop == card_only.clamp(W, H)), "violations must report the crop they came from");
    // out-of-image crops clamp instead of panicking; an empty one is neutral
    assert_eq!(crop_mad(rgba(&a), rgba(&b), Crop::new(W as u32 + 5, 0, 40, 40)).pixels, 0);
}

fn edges_cropped(a: &[u8], b: &[u8], c: Crop) -> EdgeReport { edge_violations(rgba(a), rgba(b), c, &DEFAULTS) }

// ------------------------------------------------------------- break one rule → the gate goes blind

#[test]
fn break_one_rule_nothing_is_an_edge() {
    let (a, b) = (scene(0, 0), scene(2, 0));
    assert!(nviol(&edges(&a, &b)) >= 1, "control: the +2 px case must fail when the rules are off");
    let blind = EdgeParams { sobel_min: i32::MAX, ..DEFAULTS };
    let r = edge_violations(rgba(&a), rgba(&b), CROP, &blind);
    assert_eq!((r.edges_a, r.edges_b, r.uncovered_a, r.uncovered_b, r.violations.len()), (0, 0, 0, 0, 0),
        "with no pixel classified as an edge the detector must be vacuous — the +2 px assert above is only \
         meaningful because sobel_min actually classifies edges");
}

#[test]
fn break_one_rule_no_component_is_big_enough() {
    let (a, b) = (scene(0, 0), scene(2, 0));
    let blind = EdgeParams { min_component: usize::MAX, ..DEFAULTS };
    let r = edge_violations(rgba(&a), rgba(&b), CROP, &blind);
    assert!(r.edges_a > 0 && r.uncovered_a > 0, "edges and uncovered px must still be found");
    assert_eq!(r.violations.len(), 0, "with the size rule raised past any structure nothing is a violation");
}

#[test]
fn break_one_rule_zero_tolerance_is_too_strict() {
    // tol = 0 (no ±1 cover): even the honest 1-px drift becomes a violation — the tolerance is what
    // makes the gate tolerate rasterizer drift, not an accident of these constants.
    let (a, b) = (scene(0, 0), scene(1, 0));
    let tight = EdgeParams { tol: 0, ..DEFAULTS };
    assert!(!edge_violations(rgba(&a), rgba(&b), CROP, &tight).clean(), "tol=0 should trip on a 1-px drift");
}

#[test]
fn score_crop_applies_the_gate() {
    let (a, b) = (scene(0, 0), scene(2, 0));
    let s = score_crop(rgba(&a), rgba(&b), CROP, MAD_GATE, &DEFAULTS);
    assert!(s.mad_pass() && !s.edges_pass() && !s.pass(), "MAD alone passes a +2 px shift, the edge gate must not: {}", s.line());
    let same = score_crop(rgba(&a), rgba(&a), CROP, MAD_GATE, &DEFAULTS);
    assert!(same.pass() && same.line().ends_with("PASS"));
}

// ------------------------------------------------- the moved core still matches the harness math

/// Verbatim copy of `tests/oracle.rs`'s former `region_mad` (the 64 px scan behind the golden's
/// cross-arch MAD numbers), with `region` parameterized, run against the crate's `worst_region_mad`.
fn old_region_mad(a: &[u8], b: &[u8], w: u32, h: u32, region: u32) -> (f64, (u32, u32)) {
    let mut worst = (0.0, (0, 0));
    for ry in (0..h).step_by(region as usize) {
        for rx in (0..w).step_by(region as usize) {
            let (mut sum, mut n) = (0u64, 0u64);
            for y in ry..(ry + region).min(h) {
                for x in rx..(rx + region).min(w) {
                    let i = ((y * w + x) * 4) as usize;
                    for c in 0..3 { sum += (a[i + c] as i32 - b[i + c] as i32).unsigned_abs() as u64; n += 1; }
                }
            }
            let m = sum as f64 / n as f64;
            if m > worst.0 { worst = (m, (rx, ry)); }
        }
    }
    worst
}

/// Verbatim copy of `tests/inkparity.rs`'s former `measure` MAD loops (full-frame MAD + %>30, and
/// the masked text-only MAD), run against the crate's `crop_mad` / `crop_mad_masked`.
fn old_measure(a: &[u8], b: &[u8], w: usize, h: usize, mask: &[bool]) -> (f64, f64, f64) {
    let (mut sum, mut over, mut n) = (0u64, 0usize, 0usize);
    for p in 0..w * h {
        let i = p * 4;
        let (d0, d1, d2) = ((a[i] as i32 - b[i] as i32).unsigned_abs(), (a[i + 1] as i32 - b[i + 1] as i32).unsigned_abs(), (a[i + 2] as i32 - b[i + 2] as i32).unsigned_abs());
        sum += (d0 + d1 + d2) as u64;
        n += 3;
        if d0.max(d1).max(d2) > 30 { over += 1; }
    }
    let mut tsum = 0u64; let mut tn = 0u64;
    for p in 0..w * h { if mask[p] { let i = p * 4; tsum += (a[i] as i64 - b[i] as i64).unsigned_abs() + (a[i + 1] as i64 - b[i + 1] as i64).unsigned_abs() + (a[i + 2] as i64 - b[i + 2] as i64).unsigned_abs(); tn += 3; } }
    (sum as f64 / n as f64, 100.0 * over as f64 / (w * h) as f64, if tn > 0 { tsum as f64 / tn as f64 } else { 0.0 })
}

#[test]
fn moved_core_is_bit_identical_to_the_harness_math() {
    // pseudo-random AND structured frames: the extracted code must equal the originals it replaced,
    // to the last bit, before oracle.rs and inkparity.rs are allowed to call it.
    let (w, h) = (97usize, 43usize); // deliberately not a multiple of the 64 px region
    let mut g = Lcg(0xdead_beef);
    let mut a = vec![0u8; w * h * 4];
    for p in 0..w * h { a[p * 4] = g.roll(256) as u8; a[p * 4 + 1] = g.roll(256) as u8; a[p * 4 + 2] = g.roll(256) as u8; a[p * 4 + 3] = 255; }
    let mut b = a.clone();
    for p in 0..w * h / 3 { b[p * 4] = (b[p * 4] as u16 + 40) as u8; b[p * 4 + 2] = b[p * 4 + 2].wrapping_sub(17); }
    let mut mask = vec![false; w * h];
    for y in 5..20usize { for x in 7..60usize { mask[y * w + x] = true; } }

    let (na, nb) = (Rgba::new(&a, w, h), Rgba::new(&b, w, h));
    assert_eq!(worst_region_mad(na, nb, 64), old_region_mad(&a, &b, w as u32, h as u32, 64));
    assert_eq!(worst_region_mad(na, nb, 32), old_region_mad(&a, &b, w as u32, h as u32, 32));
    let d = crop_mad(na, nb, Crop::new(0, 0, w as u32, h as u32));
    let (mad, pct, _) = old_measure(&a, &b, w, h, &mask);
    assert_eq!(d.mad, mad);
    assert_eq!(d.over30_pct, pct);
    assert_eq!(crop_mad_masked(na, nb, Crop::new(0, 0, w as u32, h as u32), &mask).mad, old_measure(&a, &b, w, h, &mask).2);
    // and on the synthetic scene pair, not just noise
    let (s0, s2) = (scene(0, 0), scene(2, 0));
    let (mad2, pct2, _) = old_measure(&s0, &s2, W, H, &vec![true; W * H]);
    assert_eq!(crop_mad(rgba(&s0), rgba(&s2), CROP).mad, mad2);
    assert_eq!(crop_mad(rgba(&s0), rgba(&s2), CROP).over30_pct, pct2);
}

#[test]
fn calibration_ladder_prints_the_record() {
    let mut a = scene(0, 0);
    let mut b = scene(0, 0);
    aa_noise(&mut a, 0x5eed_0001, 8);
    aa_noise(&mut b, 0x5eed_c0de, 8);
    let mut weak_a = scene_with(0, 0, true, 20);
    let mut weak_b = scene_with(0, 0, true, 20);
    aa_noise(&mut weak_a, 0x5eed_0001, 8);
    aa_noise(&mut weak_b, 0x5eed_c0de, 8);
    let cases: Vec<(&str, Vec<u8>, Vec<u8>)> = vec![
        ("identical", scene(0, 0), scene(0, 0)),
        ("shift +1px x", scene(0, 0), scene(1, 0)),
        ("shift +2px x", scene(0, 0), scene(2, 0)),
        ("shift +2px y", scene(0, 0), scene(0, 2)),
        ("shift +4px x", scene(0, 0), scene(4, 0)),
        ("missing 1px rule", scene(0, 0), scene_no_rule()),
        ("tint +3/255", scene(0, 0), tinted(&scene(0, 0), 3)),
        ("AA noise +/-8", a.clone(), b.clone()),
        ("AA noise, Δ20 stem", weak_a, weak_b),
        ("specks ±60 x64", scene(0, 0), speckled(0xfeed_face, 64, 60)),
    ];
    eprintln!("case                MAD/255  %px>30  edges A/B   unc A/B   comps A/B  maxcmp A/B  violations");
    for (name, x, y) in &cases {
        let r = edges(x, y);
        let d = crop_mad(rgba(x), rgba(y), CROP);
        eprintln!("{:<19} {:6.3}  {:6.2}  {:5}/{:<5} {:5}/{:<5} {:4}/{:<4} {:5}/{:<5} {}",
            name, d.mad, d.over30_pct, r.edges_a, r.edges_b, r.uncovered_a, r.uncovered_b,
            r.components_a, r.components_b, r.max_component_a, r.max_component_b, r.violations.len());
        for v in &r.violations { eprintln!("    {}", v.name()); }
    }
}
