//! FX64 — BOX-FILL attribution: where a scroll step's `us_box` goes, per fill ROLE and per paint
//! WINDOW. Armed only when the µs `stats` map is (`Replay::set_paint_stats`, `DASHGO_PAINT_STATS`),
//! so the shipped paint path pays one `Cell` read per fill and nothing else.
//!
//! The three numbers per role answer three different questions, and confusing them picks the wrong
//! lever:
//! * `us` — wall time in the fill (what the step actually pays);
//! * `blend px` — pixels the source-over/span body touched (the irreducible part: area × colour);
//! * `mask px` — pixels the AA coverage raster had to allocate, clear and scan (the OVERHEAD: a
//!   rounded box clipped to a 40-row strip pays its whole bbox in mask, and a ring pays the strip
//!   for an edge that is 1-2 px thick).
//!
//! A role whose `us` is dominated by `mask px` is a fill the window cannot change — that is the FX64
//! lever (reduce the path to a solid rect, or skip it). A role dominated by `blend px` is real ink.
use std::cell::{Cell, RefCell};
use std::time::Instant;

/// fill roles, in `NAMES` order
pub const R_BG_RECT: u8 = 0;
pub const R_BG_RAD: u8 = 1;
pub const R_GRAD: u8 = 2;
pub const R_RING: u8 = 3;
pub const R_SIDE: u8 = 4;
pub const R_SHADOW: u8 = 5;
pub const R_INSET: u8 = 6;
pub const R_SKIPPED: u8 = 7;
pub const R_BLUR: u8 = 8;
pub const R_NONE: u8 = 9;
pub const N: usize = 10;
pub const NAMES: [&str; N] = ["bg_rect", "bg_rrect", "grad", "border_ring", "border_side", "shadow_flat", "shadow_inset", "skipped", "shadow_blur", "other"];

/// One paint WINDOW (`overpaint::window_paint`): the damage rect it copies back, its time, the box
/// time inside it, and how many items/boxes the filtered list held.
#[derive(Clone, Copy, Default)]
pub struct Win {
    pub d: [i32; 4],
    pub us: u64,
    pub us_box: u64,
    pub boxes: u64,
    pub items: u64,
    pub mask_px: u64,
    pub blend_px: u64,
}

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static ROLE: Cell<u8> = const { Cell::new(R_NONE) };
    static US: Cell<[u64; N]> = const { Cell::new([0; N]) };
    static CNT: Cell<[u64; N]> = const { Cell::new([0; N]) };
    static PX: Cell<[u64; N]> = const { Cell::new([0; N]) };
    static MASK: Cell<[u64; N]> = const { Cell::new([0; N]) };
    static WINS: RefCell<Vec<Win>> = const { RefCell::new(Vec::new()) };
}

/// Is the attribution armed for this thread? A `Replay` armed by `set_paint_stats` arms it; the
/// `DASHGO_PAINT_STATS` launch knob arms it too (the same read-once flag the µs map uses).
#[inline]
pub fn on() -> bool {
    ON.with(|c| c.get()) || super::pcount::paint_stats_on()
}

/// `Replay::set_paint_stats` arms/disarms the attribution with the µs map.
pub fn set_on(b: bool) {
    ON.with(|c| c.set(b));
    if !b {
        ROLE.with(|c| c.set(R_NONE));
    }
}

/// Start a timed fill under `role`; returns the clock the caller hands back to [`end`].
#[inline]
pub fn begin(role: u8) -> Instant {
    ROLE.with(|c| c.set(role));
    Instant::now()
}

/// Close a timed fill: µs, fill count, and the role back to `R_NONE`.
#[inline]
pub fn end(role: u8, t0: Instant) {
    let us = t0.elapsed().as_micros() as u64;
    add(&US, role, us);
    add(&CNT, role, 1);
    ROLE.with(|c| c.set(R_NONE));
}

/// A fill that was not issued because the window cannot see its ink (the FX64 skip): counted, so
/// "the lever engaged" is a number and not a claim.
pub fn skip() {
    add(&CNT, R_SKIPPED, 1);
}

/// FX64 — is the box-fill lever on? **Default ON.** `DASHGO_FX64_OFF=1` (any value but `0`/`off`/
/// `false`/empty) forces the pre-FX64 fill (the whole rounded/ring path per window, mask and all),
/// which is the oracle the pixel gate compares against and the A/B's base arm.
pub fn lever_on() -> bool {
    match LEVER.load(std::sync::atomic::Ordering::Relaxed) {
        1 => true,
        0 => false,
        _ => *LEVER_ENV.get_or_init(|| {
            !std::env::var("DASHGO_FX64_OFF").is_ok_and(|v| !matches!(v.as_str(), "0" | "off" | "false" | ""))
        }),
    }
}

/// Gate seam: `Some(true|false)` pins the lever for the rest of the process, `None` restores the
/// env/default decision — one binary runs both arms of the equivalence gate.
pub fn set_lever(on: Option<bool>) {
    LEVER.store(match on { Some(true) => 1, Some(false) => 0, None => -1 }, std::sync::atomic::Ordering::Relaxed);
}

static LEVER: std::sync::atomic::AtomicI8 = std::sync::atomic::AtomicI8::new(-1);
static LEVER_ENV: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// Pixels the blend body of the current fill touched (called from `fast::try_fast_fill`).
#[inline]
pub fn blend(px: u64) {
    if let Some(r) = role_if_on() {
        add(&PX, r, px);
    }
}

/// Pixels the AA coverage raster of the current fill had to cover (mask allocate + clear + scan).
#[inline]
pub fn mask(px: u64) {
    if let Some(r) = role_if_on() {
        add(&MASK, r, px);
    }
}

#[inline]
fn role_if_on() -> Option<u8> {
    let r = ROLE.with(|c| c.get());
    (r != R_NONE).then_some(r)
}

fn add(slot: &'static std::thread::LocalKey<Cell<[u64; N]>>, r: u8, v: u64) {
    slot.with(|c| {
        let mut a = c.get();
        a[r as usize] += v;
        c.set(a);
    });
}

/// Record one completed paint window (overpaint.rs calls this when armed).
pub fn win(w: Win) {
    WINS.with(|v| {
        let mut v = v.borrow_mut();
        if v.len() < 512 {
            v.push(w);
        }
    });
}

/// One whole `paint_box` call: its µs (fills + path build + clip mask + cache probes) and the
/// `Kind::Box` item count, so "what the roles do not explain" is a number and not a guess.
#[derive(Clone, Copy, Default, Debug)]
pub struct Boxes {
    pub us: u64,
    pub n: u64,
}

thread_local! {
    static BOXES: Cell<Boxes> = const { Cell::new(Boxes { us: 0, n: 0 }) };
}

/// Close one `paint_box` call.
pub fn box_done(t0: Instant) {
    let us = t0.elapsed().as_micros() as u64;
    BOXES.with(|c| { let mut b = c.get(); b.us += us; b.n += 1; c.set(b); });
}

/// `(us, fills, blend px, mask px, windows, whole paint_box calls)` and RESET.
pub fn take() -> ([u64; N], [u64; N], [u64; N], [u64; N], Vec<Win>, Boxes) {
    (
        US.with(|c| c.replace([0; N])),
        CNT.with(|c| c.replace([0; N])),
        PX.with(|c| c.replace([0; N])),
        MASK.with(|c| c.replace([0; N])),
        WINS.with(|v| std::mem::take(&mut *v.borrow_mut())),
        BOXES.with(|c| c.replace(Boxes::default())),
    )
}

// ---- FX64: the base-pass CUT ----------------------------------------------------------------------
//
// `kiosk::overpaint::occluded` names, per step, the damage rects the open surface covers with an
// OPAQUE box: the surface pass REPLACES those pixels, so the base raster there cannot reach the
// frame. The set is handed over here and consumed by the next `Replay::repaint` — never by reshaping
// the damage list, because the region blits, the pinned fades and the present set are derived from
// that list and must stay exactly what they were.

thread_local! {
    static CUT: std::cell::RefCell<Vec<[i32; 4]>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Arm the cut for the NEXT `Replay::repaint`.
pub fn cut_next(v: Vec<[i32; 4]>) {
    CUT.with(|c| *c.borrow_mut() = v);
}

/// Drop a cut that no `repaint` took (its base set was empty), so no later paint inherits it.
pub fn clear_cut() {
    CUT.with(|c| c.borrow_mut().clear());
}

/// `rects` minus the armed cut — `None` when there is nothing to cut (the caller then paints the
/// list it already has, with no allocation).
pub fn cut_rects(rects: &[[i32; 4]]) -> Option<Vec<[i32; 4]>> {
    let cut = CUT.with(|c| std::mem::take(&mut *c.borrow_mut()));
    if cut.is_empty() {
        return None;
    }
    Some(rects.iter().flat_map(|r| hole_all(*r, &cut)).collect())
}

/// `a` minus `hole`, as up to four disjoint strips (empty when `a` is inside `hole`).
pub fn hole(a: [i32; 4], hole: [i32; 4]) -> Vec<[i32; 4]> {
    if a[2] <= hole[0] || a[0] >= hole[2] || a[3] <= hole[1] || a[1] >= hole[3] {
        return vec![a];
    }
    let mut v = vec![
        [a[0], a[1], a[2], hole[1].max(a[1])],
        [a[0], hole[3].min(a[3]), a[2], a[3]],
        [a[0], hole[1].max(a[1]), hole[0].max(a[0]), hole[3].min(a[3])],
        [hole[2].min(a[2]), hole[1].max(a[1]), a[2], hole[3].min(a[3])],
    ];
    v.retain(|r| r[2] > r[0] && r[3] > r[1]);
    v
}

/// `a` minus every rect of `holes` (each subtraction is up to four disjoint strips).
pub fn hole_all(a: [i32; 4], holes: &[[i32; 4]]) -> Vec<[i32; 4]> {
    let mut out = vec![a];
    for h in holes {
        out = out.into_iter().flat_map(|d| hole(d, *h)).collect();
    }
    out
}
