//! `osk_flex` — the flexbox grow distribution the on-screen keyboard's rows stand on, and the
//! Q42 space-key cap's footprint check. Split out of `osk_geom` for the 400-line guard; the
//! geometry module re-exports every item so callers keep using `osk_geom::…`.
//!
//! Quirk 1 + 2 (C9, capture-proven): WebKit distributes the free space over the keys' CONTENT
//! boxes (`flex:G 1 0`), not their border boxes, and re-rounds each track to the 1/64 LayoutUnit
//! on every freeze round, so the row can over-cover by up to `n/64 px`.
//!
//! Q42 (owner D52): a `max-width` on one flex item freezes it AT the cap and the remaining free
//! space is re-shared by the items that are still growing — reproduced here as the flexbox
//! max-violation rule so the space key's cap hands its surplus to the `.wide` keys.

use super::osk_geom::{lu_px, SPACE_MAX_W};

/// Quirk 1 + 2: WebKit's grow distribution over CONTENT boxes with min-width freeze rounds.
/// Inputs are CSS px; returned widths are LayoutUnits (nearest, halves up).
pub fn flex_widths(free: f64, grows: &[f64], extra: &[f64], floors: &[f64]) -> Vec<i64> {
    flex_widths_capped(free, grows, extra, floors, &vec![f64::INFINITY; grows.len()])
}

/// [`flex_widths`] with a per-item `max-width` cap (Q42): an item whose grown width would exceed
/// its cap freezes AT the cap (the flexbox max-violation rule) and the rest re-share the free
/// space — exactly how a `max-width` on one flex item hands its surplus to its siblings.
pub fn flex_widths_capped(free: f64, grows: &[f64], extra: &[f64], floors: &[f64], caps: &[f64]) -> Vec<i64> {
    let n = grows.len();
    assert_eq!(caps.len(), n, "one cap per item");
    let mut w: Vec<f64> = vec![0.0; n];
    let mut frozen = vec![false; n];
    for _ in 0..n + 2 {
        let g_free: f64 = grows.iter().zip(frozen.iter()).filter(|(_, f)| !**f).map(|(g, _)| *g).sum();
        let fixed: f64 = (0..n).map(|i| if frozen[i] { w[i] } else { extra[i] }).sum();
        let share = if g_free > 0.0 { (free - fixed) / g_free } else { 0.0 };
        let mut next = vec![0.0; n];
        let mut viol = false;
        for i in 0..n {
            if frozen[i] {
                next[i] = w[i];
                continue;
            }
            next[i] = extra[i] + grows[i] * share;
            if next[i] < extra[i] {
                next[i] = extra[i]; // content size >= 0
            }
            if next[i] < floors[i] - 1e-9 {
                next[i] = floors[i];
                frozen[i] = true;
                viol = true;
                continue;
            }
            if next[i] > caps[i] + 1e-9 {
                next[i] = caps[i];
                frozen[i] = true;
                viol = true;
            }
        }
        w = next;
        if !viol {
            break;
        }
    }
    w.iter().map(|v| lu_px(*v)).collect()
}

/// Q42 (owner D52) — the space-key cap's footprint on ONE row, checked against a 1.5.26 capture:
/// the space key is exactly [`SPACE_MAX_W`] wide where 1.5.26 left it wider, and every other key
/// in the compared set absorbs the freed width (flexbox max-violation redistribution). Works on
/// the keys a capture actually PAINTED; [`q42_row_conserved`] adds the whole-row total.
pub fn q42_row_delta(model: &[f64], scene: &[f64], space: usize) -> Result<(), String> {
    let lu = 1.0 / 64.0;
    assert_eq!(model.len(), scene.len(), "one width per key");
    if (model[space] - SPACE_MAX_W).abs() > lu {
        return Err(format!("space key is {}px, not the {SPACE_MAX_W}px cap", model[space]));
    }
    if scene[space] <= SPACE_MAX_W {
        return Err(format!("the capture's space key is {}px — not wider than the cap, so this row is not a Q42 case", scene[space]));
    }
    for (i, (m, s)) in model.iter().zip(scene).enumerate() {
        if i != space && *m <= *s {
            return Err(format!("key {i} ({m}px) did not absorb the freed width (capture {s}px)"));
        }
    }
    Ok(())
}

/// [`q42_row_delta`] plus the whole-row conservation clause: the capped row must still cover the
/// width 1.5.26's row covered, within the row's own LayoutUnit round-off (`n × 1/64 px` — the same
/// over-cover `flex_widths` documents), i.e. the freed width moved between keys and nothing left
/// the row. Needs the COMPLETE row.
pub fn q42_row_conserved(model: &[f64], scene: &[f64], space: usize) -> Result<(), String> {
    q42_row_delta(model, scene, space)?;
    let (sm, ss): (f64, f64) = (model.iter().sum(), scene.iter().sum());
    if (sm - ss).abs() > model.len() as f64 / 64.0 {
        return Err(format!("the row total moved: model {sm}px vs capture {ss}px"));
    }
    Ok(())
}
