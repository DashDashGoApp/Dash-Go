//! F3d-a: the pinned `#snapback` TODAY button, 1.5.26 semantics.
//!
//! 1.5.26 (`app/ui/js/settings-idle-scroll.js`) shows the button ONLY while the calendar is
//! away from the current week's home offset: `onAway(!atHome())` toggles the `.show` class
//! (:72, :230) where `atHome()` is `|scrollTop - homeTop| < tolerance` with `tolerance: 8`
//! (:52, :227), and `.show` off means `opacity:0; pointer-events:none` (calendar.css:141-149).
//! A tap calls `returnNow()` (:241) → `scrollTo({top: home, behavior: "smooth"})` (:120) —
//! the same WebKit smooth the `Scroller` port runs (≤200 ms ease-in-out, scroll_tuning.rs).
//!
//! Two native facts make this non-trivial (F3d-a diagnosis): the button is a `#calwrap`
//! child that floats INSIDE the calendar port rect, and `layers::blit` row-copies the region
//! layer over the FULL port — so anything painted earlier under that rect (including the
//! button) is overwritten every frame. It therefore rides the screen-space overlay pass
//! (`layers::paint_fades`, the B12 fades pass), and its composed `op` (0/1) is decided here:
//! an `op`-0 item is invisible to the painter AND skipped by `regions::hit` (>0.02), which
//! is exactly the `pointer-events:none` half of the CSS — a tap at home falls through to the
//! day cell under it, as in 1.5.26.
use std::sync::Arc;

use super::actions;
use super::regions::Region;
use crate::render::{Item, Scene};

/// The owner-key marker shared by the button's box and text items (scene_build/snapback.rs).
const MARK: &str = "button.show#snapback";

/// True for the button's items.
pub fn is_snapback(it: &Item) -> bool {
    it.owner.as_deref().is_some_and(|o| o.contains(MARK))
}

/// The button's CSS box (its `Kind::Box` border box ∪ its text run's line box) in page coords; None
/// when the scene has no button. This is the geometry CSS positions — `14px` insets from `#calwrap`
/// — and the rect a caller measures the button by (`tests/snapback_button.rs`).
pub fn rect(sc: &Scene) -> Option<[f32; 4]> {
    union(sc, |it| match &it.kind {
        crate::render::scene::Kind::Box(b) => [b.r[0], b.r[1], b.r[0] + b.r[2], b.r[1] + b.r[3]],
        _ => it.bbox,
    })
}

/// The button's PAINTED extent: the item bboxes, i.e. the border box grown by a box-shadow's reach
/// (the Balanced halo adds 25 px). Damage, pins and the repair window must cover what is painted.
pub fn painted_rect(sc: &Scene) -> Option<[f32; 4]> { union(sc, |it| it.bbox) }

fn union(sc: &Scene, of: impl Fn(&Item) -> [f32; 4]) -> Option<[f32; 4]> {
    let mut u: Option<[f32; 4]> = None;
    for i in super::scene_index::indices(sc, super::scene_index::SNAPBACK) { // FX100: memoised
        let b = of(&sc.items[i]);
        u = Some(match u {
            Some(a) => [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])],
            None => b,
        });
    }
    u
}

/// The damage a `.show` flip adds: the button's painted box, CLIPPED to the calendar region's port.
///
/// The Balanced halo widens the box 25 px past its border box, and the port's right/bottom edges sit
/// inside that reach (12x14 px at 1920x1080) — an unclipped rect makes the frame present outside the
/// region it belongs to and repaint the sidebar column (`tests/kiosk_scroll.rs`'s rule;
/// `tests/ot10_snapback_paint.rs::a_flip_frame_presents_inside_the_calendar_port`). Inside the port
/// the clip is the identity, so a halo-off frame is byte-identical.
pub fn damage(sc: &Scene, regs: &[Region], vp: [i32; 2]) -> Option<[i32; 4]> {
    let r = painted_rect(sc).and_then(|b| super::regions::rect_damage(b, vp))?;
    let Some(c) = regs.iter().find(|g| g.name == "calendar").map(|g| g.rect) else { return Some(r) };
    let c = [c[0].floor() as i32, c[1].floor() as i32, c[2].ceil() as i32, c[3].ceil() as i32];
    let x = [r[0].max(c[0]), r[1].max(c[1]), r[2].min(c[2]), r[3].min(c[3])];
    if x[2] > x[0] && x[3] > x[1] { Some(x) } else { Some(r) }
}

/// The 1.5.26 home tolerance (8 px): `atHome()` is `|top - home| < 8`
/// (settings-idle-scroll.js:52 with `tolerance:8` at :227). F3d-a's button and F3d-b's idle
/// return read this one constant, so "away" cannot mean two things on the same region.
pub const AWAY_TOL: f64 = 8.0;

/// True when the calendar region is scrolled more than the 1.5.26 tolerance (8 px) away from
/// the current week's home (`atHome()` negated: settings-idle-scroll.js:52, :227). No calendar
/// region means nothing to return from: at home.
pub fn away(sc: &Scene, regs: &[Region]) -> bool {
    let Some(g) = regs.iter().find(|g| g.name == "calendar") else { return false };
    (g.scroller.top() - actions::calendar_home_top(sc)).abs() >= AWAY_TOL
}

/// Rebuild the button items for the `away` state: shown keeps the built opacity, hidden
/// re-rasterizes the same items at `op` 0 (invisible + un-hittable — the `.show`-off pair).
pub fn set_opacity(away: bool, items: &mut [Arc<Item>]) {
    for it in items.iter_mut() {
        if !is_snapback(it) { continue; }
        let op = if away { 1.0 } else { 0.0 };
        if (it.opacity() - op).abs() > f32::EPSILON {
            let src = it.as_ref();
            *it = Arc::new(Item { hash: src.hash, bbox: src.bbox, op, clip: src.clip, clip_c: None, cy: None, kind: src.kind.clone(), xf: src.xf, gop: src.gop, owner: src.owner.clone() });
        }
    }
}

/// `calendar-grid-rows.js:150-167` — after a (re)build of the grid, the scroll container goes to
/// the current week's top iff it was at home (`|prevScroll - prevHomeTop| < 6`, :152-153; and the
/// FIRST build, the `scroll.dataset.built !== "1"` half); otherwise the viewer's offset is kept
/// (:166). `prev=None` is the first build (no carried region); otherwise `prev = (scrollTop,
/// homeTop)` both read off the PREVIOUS scene — the old home, not the new one: when a data
/// arrival changes the row heights (empty boot build -> real events) the new home moves, and
/// comparing the old offset with the NEW home left the grid ~70 px short on the dev device.
/// The JS's `gestureActive` branch (:156-161) is NOT a no-op for us: "a gesture that arrived during
/// this rebuild owns the position now ... leave its live offset alone instead of writing a captured
/// one back over the viewer's finger". `Scroller::scroll_to` also CLEARS `drag`/`active_touch`/
/// `fling`, so writing here does not merely move the grid — it drops the finger, and every move
/// after it is ignored until the next press (FX49: a data snapshot landing between `TouchBegin` and
/// the first `TouchMove` froze the calendar for the rest of the gesture).
pub fn restore_home(regs: &mut [Region], sc: &Scene, prev: Option<(f64, f64)>) {
    let Some(g) = regs.iter_mut().find(|g| g.name == "calendar") else { return };
    if g.scroller.dragging() || g.scroller.flinging() { return; } // gestureActive (:156-161)
    let home = actions::calendar_home_top(sc);
    if prev.is_none_or(|(top, prev_home)| (top - prev_home).abs() < 6.0) {
        g.scroller.scroll_to(home, false); // `scroll.scrollTop = homeTop` — instant, no smooth
    }
}

/// The `prev` pair `restore_home` needs, read off the scene that is about to be replaced.
pub fn home_state(regs: &[Region], sc: &Scene) -> Option<(f64, f64)> {
    regs.iter().find(|g| g.name == "calendar").map(|g| (g.scroller.top(), actions::calendar_home_top(sc)))
}

/// Track the away state across frames; true when it FLIPPED, i.e. the frame must recompose
/// and damage the button rect (the only moment its painted state changes).
pub fn set_away(state: &mut bool, sc: &Scene, regs: &[Region]) -> bool {
    let a = away(sc, regs);
    let flipped = a != *state;
    *state = a;
    flipped
}

/// OT10 — the paint inputs of a frame carrying the pinned `#snapback` button: the scene to repair the
/// damage FROM (button removed), the damage list with its box dragged in, and the rects the button may
/// be painted over. The halo is translucent, so the button is composited exactly ONCE per frame, over
/// content painted this frame, by [`super::layers::paint_fades`] — on all three paint paths (step,
/// rebuild, boot). Borrowed, no allocation, when the button is hidden.
pub fn bare_button<'a>(sc: &'a Scene, damage: Vec<[i32; 4]>, regs: &[super::regions::Region]) -> (std::borrow::Cow<'a, Scene>, Vec<[i32; 4]>, Vec<[i32; 4]>) {
    // Shown only: a `.show`-off button is `opacity:0` (`calendar.css:141-149`) and paints nothing.
    let mut bb: [i32; 4] = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
    let ix = super::scene_index::indices(sc, super::scene_index::SNAPBACK); // FX100: no per-frame walk
    for it in ix.iter().map(|&i| &sc.items[i]).filter(|it| it.opacity() > 0.02) {
        let b = it.bbox;
        bb = [bb[0].min(b[0].floor() as i32), bb[1].min(b[1].floor() as i32), bb[2].max(b[2].ceil() as i32), bb[3].max(b[3].ceil() as i32)];
    }
    if bb[2] <= bb[0] {
        return (std::borrow::Cow::Borrowed(sc), damage, Vec::new());
    }
    // A `#calwrap` child: the halo may not cross into the SIDEBAR's column (the sidebar paints after
    // the calendar column and covers it). Clipping to the calendar's port keeps the windowed paint
    // exact there — unclipped, 4 076 px of the sidebar's layer-vs-direct difference reached the glass.
    if let Some(r) = regs.iter().find(|g| g.name == "calendar").map(|g| g.rect) {
        let cr = [r[0].floor() as i32, r[1].floor() as i32, r[2].ceil() as i32, r[3].ceil() as i32];
        bb = [bb[0].max(cr[0]), bb[1].max(cr[1]), bb[2].min(cr[2]), bb[3].min(cr[3])];
    }
    if bb[2] <= bb[0] || bb[3] <= bb[1] {
        return (std::borrow::Cow::Borrowed(sc), damage, Vec::new());
    }
    // Only a frame whose damage MEETS the box repairs (and then paints) the button: a press on a
    // Control button 500 px away must not drag the calendar's overlay into its damage.
    let meets = damage.iter().any(|d| d[0] < bb[2] && bb[0] < d[2] && d[1] < bb[3] && bb[1] < d[3]);
    if !meets {
        // Nothing this frame paints inside the box, and the repair copies back only the damage
        // interior — so the button's pixels cannot be touched: no filter, no allocation.
        return (std::borrow::Cow::Borrowed(sc), damage, Vec::new());
    }
    let mut damage = damage;
    damage.push(bb);
    let mut skip = ix.into_iter().peekable();
    let items = sc.items.iter().enumerate().filter(|(i, _)| skip.next_if_eq(i).is_none()).map(|(_, it)| it.clone()).collect();
    (std::borrow::Cow::Owned(sc.with_items(items)), damage, vec![bb])
}

/// The rect a tap tests for this item: a box answers inside its BORDER box, because a box-shadow is
/// not hit-testable in WebKit — `#snapback`'s Balanced halo widens the item bbox by its 25 px blur
/// reach, and with the bbox the halo's ring swallowed taps meant for the day cell under it
/// (`tests/event_taps.rs`). Everything else keeps its painted bbox.
pub fn hit_rect(it: &Item) -> [f32; 4] {
    match &it.kind {
        crate::render::scene::Kind::Box(b) if !b.shadows.is_empty() && it.xf.is_identity() => {
            [b.r[0], b.r[1], b.r[0] + b.r[2], b.r[1] + b.r[3]]
        }
        _ => crate::render::scene::mapped_bbox(it),
    }
}
