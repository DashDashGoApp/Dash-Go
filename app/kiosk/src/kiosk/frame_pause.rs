//! F27b-2 — the frame-loop half of `pauseWhileOpen`: the one surface test, the fade settle, and the
//! argument plumbing out of `kiosk/frame.rs` (which sits at its hard 400-line size guard, the same
//! reason the clock block lives in `frame_clock` and the rotation in `frame_msg`).
//!
//! [`crate::kiosk::pause::step`] decides WHAT is held and owns the clock/rotation deadlines; this
//! module supplies the two inputs it cannot see for itself —
//!
//! * [`ui_overlay_active`] — 1.5.26's `uiOverlayActive()` (`map-interactive.js:17-19`). The
//!   member-by-member mapping is the table in [`crate::kiosk::pause`]'s module docs.
//! * [`chalk_focus_active`] — 1.5.26's `chalkboardFocusActive()` (`map-interactive.js:21-23`), the
//!   predicate of the CHALKBOARD-only DEFERRAL (`deferDashboardWork`, `:24-40`): the latch it feeds
//!   ([`crate::kiosk::chalk_defer::Latch`]) parks the minute pass, the day rollover and the data
//!   refresh under that one surface and flushes each ONCE on the closing frame.
//! * [`settle`] — `openScrim` → `pauseUiAnimations` → `pauseComplimentMotion`
//!   (`popup-overlays.js:182`, `map-interactive.js:41-48`, `messages-core.js:248-252`): a fade that
//!   is in flight when the surface appears is settled AT ONCE instead of being left running behind
//!   it. The OUT leg (the text has not swapped yet) discards the pick — that is the swap's own
//!   paused branch, "discard the pick, refit the previous text, hide nothing, re-poll 5 s"
//!   (`messages-rotation.js:35-44`); the IN leg (the text already swapped) makes the NEW text
//!   fully visible immediately.
//!
//! 1.5.26's OUT-leg interruption never reaches that branch: `pauseComplimentMotion` cancels the
//! fade timer, so `swap()` never runs and `_compRotateTimer` (cleared at `messages-rotation.js:23`)
//! is never re-armed — 1.5.26 leaves NO rotation timer to re-poll. That is a stall, not a rule, so
//! the native port follows the branch's stated intent (5 s re-poll) instead.
use std::sync::Arc;

use crate::anim::clock::AnimDriver;
use crate::kiosk::regions;
use crate::render::Item;

use super::app_route::Session;
use super::msglane::Lane;
use super::msgopts;
use super::overlay::OverlaySlot;
use super::pause::{self, Gate, Step};
use super::rotator::Rotator;

/// One frame's inputs: the loop's own locals, bundled (the same shape `refresh::Rfx` uses).
pub struct Hold<'a> {
    /// F27b-3: the chalkboard latch (`deferDashboardWork`), stepped once per frame here
    pub defer: &'a mut super::chalk_defer::Latch,
    /// the monotonic ms the loop uses for deadlines
    pub now: u64,
    /// `CONFIG.pauseWhileOpen` (`config.local.js`; `true` when the file or the key is absent)
    pub enabled: bool,
    pub vp: [i32; 2],
    pub ov: &'a OverlaySlot,
    pub app: &'a Option<Session>,
    pub next_clock: &'a mut u64,
    pub msg_due: &'a mut u64,
    /// the message fade in flight, if any (`frame_msg::rotate` starts it; the loop reaps it)
    pub anim: &'a mut AnimDriver,
    pub pending: &'a mut Option<Vec<Arc<Item>>>,
    /// the lane's committed items (`msg`): what the dashboard paints under the surface
    pub base: &'a mut Vec<Arc<Item>>,
    pub rot: &'a mut Rotator,
    pub lane: Option<&'a Lane>,
    pub damage: &'a mut Vec<[i32; 4]>,
    pub recompose: &'a mut bool,
}

/// 1.5.26's `uiOverlayActive()` in native terms: the overlay slot holds a surface (a popup, the
/// launcher, an app shell, the Control console, the map, the chalkboard) or an app session is live
/// behind one. Display sleep is deliberately NOT part of it (a suspended screen is
/// `lifecycle::suspended`, which the loop already gates on), and neither is the OAuth display: it
/// is raised with `OverlaySlot::set_above`, so `is_open()` stays false — exactly what 1.5.26's
/// `overlayIsOpen()` says about `#oauthdisplay`.
pub fn ui_overlay_active(ov: &OverlaySlot, app: &Option<Session>) -> bool {
    ov.is_open() || app.is_some()
}

/// `chalkboardIsOpen()` (`map-interactive.js:18`) in native terms: the chalkboard is the live app
/// `Session` with a board (`Session::open_chalk`). Its root is `position:fixed;inset:0`
/// (`chalkboard.css:2`), which is why it is the one surface that defers dashboard work.
pub fn chalk_open(app: &Option<Session>) -> bool {
    app.as_ref().is_some_and(|s| s.chalk.is_some())
}

/// `chalkboardFocusActive()` (`map-interactive.js:21-23`): `CONFIG.pauseWhileOpen !== false &&
/// chalkboardIsOpen()`. Nothing else defers — not the launcher, not a popup, not an app.
pub fn chalk_focus_active(enabled: bool, app: &Option<Session>) -> bool {
    enabled && chalk_open(app)
}

/// One frame of the gate. Returns whether the dashboard's clock TEXT and rotation are held after
/// this frame — the caller hands it to [`crate::kiosk::frame_clock::Tick::text_held`] and skips the
/// rotation block (`msgopts::take_skip` must not be consumed while held: `Skip once` closes the
/// popup first, so the skip and the close land on the same frame).
pub fn hold(g: &mut Gate, mut h: Hold<'_>) -> bool {
    let surface = ui_overlay_active(h.ov, h.app);
    let step = pause::step(g, h.enabled, surface, h.now, h.next_clock, h.msg_due);
    // F27b-3: `chalkboardFocusActive()` (`map-interactive.js:21-23`) — the one surface that parks
    // dashboard work; every other surface runs it at once (`deferDashboardWork` returns false).
    h.defer.step(chalk_focus_active(h.enabled, h.app));
    if step == Step::First {
        settle(&mut h);
    }
    g.paused()
}

/// `pauseComplimentMotion()` when the surface opens: settle the fade in flight.
fn settle(h: &mut Hold<'_>) {
    if !h.anim.active() {
        return;
    }
    // The fade's swap boundary: the in-leg tween is the one carrying the replacement item
    // (`MessageFade::begin`, `anim/message.rs`). The driver only reaps tweens when ALL of them
    // have ended (`all_ended`), so a finished fade's pair can still be resident while the next one
    // runs — the fade IN FLIGHT is the newest, i.e. the LATEST boundary. No such tween = not a
    // message fade: leave it alone.
    let Some(swap) = h.anim.tweens().iter().filter(|t| t.replace.is_some()).map(|t| t.begin()).max()
    else { return };
    h.anim.clear();
    if (h.now as i64) < swap {
        // OUT leg: the text never swapped. Discard the pick, keep the previous one on screen.
        *h.pending = None;
        h.rot.rollback();
        match h.rot.current.as_ref() {
            Some(c) => msgopts::remember(c),
            None => msgopts::forget(), // nothing picked yet: the popup falls back to the painted text
        }
        *h.msg_due = h.now + pause::ROTATION_REPOLL_MS;
    } else if let Some(n) = h.pending.take() {
        // IN leg: the NEW text is already the visible one — show it fully, at once.
        *h.base = n;
        *h.recompose = true;
    }
    // The frame buffer still holds a half-faded lane: repaint it from the (unchanged or settled)
    // items, or the surface would keep the frozen blend underneath it.
    if let Some(l) = h.lane
        && let Some(rc) = regions::rect_damage(l.rect, h.vp) {
            h.damage.push(rc);
        }
}
