//! FX51 — the per-frame ADOPTION of every open app's request lane.
//!
//! One `try_recv` per surface per frame, never a wait: the worker answers, the loop's self-pipe
//! wake lands the next iteration, and this seam folds the answer into the app's own state and
//! repaints. It lives beside `app_route` (not inside it) because `app_route*.rs` is a shared hook
//! file: `Session::tick` gains exactly one call line, and every lane's adoption is here.
use crate::kiosk::app_route::Session;
use crate::render::Replay;

/// Adopt whatever answered since the last frame. `true` = the picture moved (repaint the panel).
/// `now_ms` is the same loop clock `Session::tick` already holds (the wheel's spin arms from it).
pub fn poll(s: &mut Session, now_ms: i64, rp: &mut Replay) -> bool {
    let mut moved = false;
    // The family board's writes / PIN unlock (`family_lane`).
    if let Some(f) = s.family.as_mut() {
        moved |= f.poll_lane();
    }
    // The chore wheel's `saveChange` POST, its 409 reload and its retry (`wheel_lane`).
    if let Some(w) = s.wheel.as_mut() {
        moved |= w.poll_lane(now_ms);
    }
    // The maintenance tracker's `mutate` (`maint_routines_lane`).
    if let Some(m) = s.maint.as_mut() {
        moved |= m.poll_lane();
    }
    // The routines app's `mutate` and its day read (`maint_routines_lane`).
    if let Some(r) = s.routines.as_mut() {
        moved |= r.poll_lane();
    }
    if moved {
        s.rebuild(rp);
    }
    moved
}

/// TEST / one-shot door: block (bounded) until the open app's lane(s) are idle, folding every
/// answer — including an unlock's second phase, which the first answer starts. The frame loop never
/// calls this; it is the `wait`-then-fold shape a test uses instead of a second press.
pub fn settle(s: &mut Session, rp: &mut Replay, ms: u64) -> bool {
    settle_at(s, rp, ms, 0)
}

/// [`settle`] with the loop clock the wheel's spin arms from.
pub fn settle_at(s: &mut Session, rp: &mut Replay, ms: u64, now_ms: i64) -> bool {
    let mut moved = false;
    for _ in 0..8 {
        let Some(f) = s.family.as_mut() else { break };
        if !f.busy {
            break;
        }
        moved |= f.wait_lane(ms);
    }
    for _ in 0..8 {
        let Some(w) = s.wheel.as_mut() else { break };
        if !w.busy() {
            break;
        }
        moved |= w.wait_lane(ms, now_ms);
    }
    for _ in 0..8 {
        let Some(m) = s.maint.as_mut() else { break };
        if !m.busy {
            break;
        }
        moved |= m.wait_lane(ms);
    }
    for _ in 0..8 {
        let Some(r) = s.routines.as_mut() else { break };
        if !r.busy() {
            break;
        }
        moved |= r.wait_lane(ms);
    }
    if moved {
        s.rebuild(rp);
    }
    moved
}
