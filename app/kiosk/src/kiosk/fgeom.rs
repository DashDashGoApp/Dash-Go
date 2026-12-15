//! Small frame-loop geometry/timing helpers, split out of `frame.rs` to keep the loop readable.
use crate::input::xevents::InputEvent;

/// The canvas point an event carries (None for a wheel/key event).
pub fn point(ev: &InputEvent) -> Option<(f64, f64)> {
    match ev {
        InputEvent::TouchBegin { x, y, .. } | InputEvent::TouchUpdate { x, y, .. } | InputEvent::TouchEnd { x, y, .. }
        | InputEvent::PointerDown { x, y, .. } | InputEvent::PointerMove { x, y, .. } | InputEvent::PointerUp { x, y, .. } => Some((*x, *y)),
        _ => None,
    }
}

/// True for a gesture-ending event (touch end / pointer up).
pub fn is_end(ev: &InputEvent) -> bool {
    matches!(ev, InputEvent::TouchEnd { .. } | InputEvent::PointerUp { .. })
}

/// The clock deadline after `now`: the next whole second (showSeconds on, 1.5.26 arms at
/// `1000-(now%1000)+15`, clock.js:107) or the next whole minute (off: `60000-(now%60000)+25`).
pub fn next_tick(now: u64, show_secs: bool) -> u64 {
    let step = if show_secs { 1_000 } else { 60_000 };
    (now / step + 1) * step
}

/// Union overlapping-or-touching damage rects into their bounding boxes (the present count matters
/// more than rect tightness on this paint path) — `render::damage::merge_gap(v, 0)`, the one merge
/// in the crate (FX41/F7: this file carried its own O(n³) copy; the rule is unchanged).
pub fn merge(v: Vec<[i32; 4]>) -> Vec<[i32; 4]> { crate::render::damage::merge_gap(v, 0) }
