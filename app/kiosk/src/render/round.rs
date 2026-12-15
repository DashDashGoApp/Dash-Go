//! FX101 — a rounded box's FILL is painted as five exact rects + four WINDOWED corner fills, never
//! as one box-sized anti-aliased mask.
//!
//! A rounded rect is 255-coverage everywhere except inside its four `rad x rad` corner squares, yet
//! `try_fast_fill` rasterizes an AA coverage mask over the whole box: the day popup's `.dt-grid`
//! (940x757, radius 14) paid a 711 k px mask + clear + scan to paint 784 corner pixels of AA. On the
//! dev device that one box is most of the day popup's Timeline-vs-List delta.
//!
//! The split is byte-identical by construction:
//! * the four bands and the centre are integer rects, so `fast.rs` takes its exact-255 rect path
//!   (no mask at all);
//! * a corner is painted from the WHOLE rrect path with `fast::fill_win`, whose mask and blend span
//!   are the corner square (+ `COV_PAD` for the rasterizer's chop). The path is unchanged, so the
//!   arc's coverage — including the pixels where it joins the straight edges — is the whole path's
//!   coverage; only the raster box shrinks. (A hand-built corner quarter is NOT byte-identical
//!   there: at the arc's join pixel the neighbouring edge direction changes the AA by 1/255.)
//! The parts are disjoint, so the blend order cannot matter.
//!
//! Preconditions, all checked here: the paint window covers the box, the four radii are the same
//! integer `>= 1`, `2*rad` fits inside the box, and the paint can take the windowed fast path
//! (`fast::fast_fill_ok`) — a corner that fell back to tiny-skia would paint the whole path once per
//! corner. Everything else keeps the single-path paint (`solid_fill`'s window levers still win there).
//! `DASHGO_ROUND_OFF=1` / [`set_split`]`(None|Some(false))` restores it as the oracle
//! (`tests/round_fill.rs` compares frames).
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

use tiny_skia::*;

use super::Replay;

/// Is the rounded-fill split on? **Default ON.** `DASHGO_ROUND_OFF=1` paints the whole rrect path.
pub fn split_on() -> bool {
    match SPLIT.load(Ordering::Relaxed) {
        1 => true,
        0 => false,
        _ => *SPLIT_ENV.get_or_init(|| {
            !std::env::var("DASHGO_ROUND_OFF").is_ok_and(|v| !matches!(v.as_str(), "0" | "off" | "false" | ""))
        }),
    }
}

/// Gate seam: `Some(true|false)` pins the lever, `None` restores the env/default decision.
pub fn set_split(on: Option<bool>) {
    SPLIT.store(match on { Some(true) => 1, Some(false) => 0, None => -1 }, Ordering::Relaxed);
}

static SPLIT: std::sync::atomic::AtomicI8 = std::sync::atomic::AtomicI8::new(-1);
static SPLIT_ENV: OnceLock<bool> = OnceLock::new();
static FILLS: AtomicUsize = AtomicUsize::new(0);

/// How many box fills took the split (the gate's non-vacuity witness: a run where this does not move
/// measured nothing).
pub fn fills() -> usize { FILLS.load(Ordering::Relaxed) }
pub fn reset_fills() { FILLS.store(0, Ordering::Relaxed); }

/// Paint a rounded box's body: `true` = done (five rects + four corner windows), `false` = the
/// caller must paint the whole rrect path itself (the split declined).
#[allow(clippy::too_many_arguments)]
pub(crate) fn fill_round(r: &mut Replay, role: u8, x0: f32, y0: f32, x1: f32, y1: f32, rad: [f32; 4], paint: &Paint, ck: Option<[i32; 4]>, grad: Option<bool>) -> bool {
    if !split_on() { return false }
    let rr = rad[0];
    if rad.iter().any(|v| *v != rr) || rr < 1.0 || rr.fract() != 0.0 { return false }
    if !r.window_covers(x0, y0, x1, y1) { return false }
    if 2.0 * rr >= (x1 - x0).min(y1 - y0) { return false }
    // MATERIALITY: nine fills instead of one is only a win where the mask it replaces is big. Below
    // 200 k px (a 450x450 box) the AA mask is a small memset and the extra fill calls cost more than
    // they save — measured on the dev device's dashboard, whose many chip/card-sized rounded boxes
    // gained nothing (+0.9 ms) while the 940x757 grid and the 1480x920 panel gained 1-2 ms.
    if (x1 - x0) * (y1 - y0) < 200_000.0 { return false }
    // every part must take the fast path: the four corners are windowed calls (`fill_win`)
    if !r.fast_fill_ok(paint, grad.unwrap_or(false)) { return false }
    let Some(whole) = super::util::rrect(x0, y0, x1, y1, rad) else { return false };
    let rect = |a: f32, b: f32, c: f32, d: f32| -> Option<Path> {
        if c <= a || d <= b { return None }
        Rect::from_ltrb(a, b, c, d).map(PathBuilder::from_rect)
    };
    // the straight parts: exact-255 integer rects (no coverage mask at all)
    let parts: [Option<Path>; 5] = [
        rect(x0 + rr, y0, x1 - rr, y0 + rr),      // top band
        rect(x0 + rr, y1 - rr, x1 - rr, y1),      // bottom band
        rect(x0, y0 + rr, x0 + rr, y1 - rr),      // left band
        rect(x1 - rr, y0 + rr, x1, y1 - rr),      // right band
        rect(x0 + rr, y0 + rr, x1 - rr, y1 - rr), // centre
    ];
    if parts.iter().any(|p| p.is_none()) { return false }
    FILLS.fetch_add(1, Ordering::Relaxed);
    for p in parts.into_iter().flatten() {
        r.sub_fill(role, &p, paint, ck, grad);
    }
    // the corners: the whole path, windowed to its own `rad x rad` square
    let a = rr as i32;
    let (bx1, by1) = (x1 as i32, y1 as i32);
    for w in [[x0 as i32, y0 as i32], [bx1 - a, y0 as i32], [bx1 - a, by1 - a], [x0 as i32, by1 - a]] {
        r.sub_fill_win(role, &whole, paint, ck, grad, [w[0], w[1], w[0] + a, w[1] + a]);
    }
    true
}
