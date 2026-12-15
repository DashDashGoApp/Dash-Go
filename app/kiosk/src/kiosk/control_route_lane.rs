//! FX50 — the console's per-frame LANE STEP (adopt + repaint), split out of `control_route.rs` for
//! the 400-line guard. Nothing here decides what an answer MEANS (`control_pages::ctl_adopt` does);
//! this is the once-per-frame pickup and the two test seams around it.
use crate::render::Replay;

use crate::kiosk::app_route::Session;

/// FX50: how long a TEST's settle door waits for the console's lane before it gives up. The live
/// loop never waits at all — it adopts one `try_recv` per frame, and the worker's self-pipe byte
/// wakes it the instant an answer lands.
pub const SETTLE_MS: u64 = 2_000;

impl Session {
    /// Per-frame: the console's request lane (FX50), the System page's update-progress poll (F22m,
    /// an injected monotonic clock) and the 3-minute idle close (`armOverlayAutoClose`).
    /// True = the frame must repaint (a lane answer landed, the poll moved) or the surface CLOSED —
    /// the caller tells the two apart by the console's own `closed` flag, exactly as it always has.
    pub fn tick_control(&mut self, now_ms: i64, rp: &mut Replay) -> bool {
        // FX50: the console's request lane answered (the open gate, the Overview read, a card read,
        // a write) — adopt it and repaint. One `try_recv` per answer, never a wait. The RETURN
        // matters: a repaint the loop is not told about is a paint that never reaches the glass.
        // FX62-4: `managedScheduleOpenControl()`'s pending section (`:37-49`) — applied the moment the
        // console's gate has answered, which is the native `Promise.resolve(pending).then(route)`.
        let mut changed = crate::kiosk::managed_control::apply(self, rp);
        // FX59: a Settings card waiting on its first read — captured BEFORE the adopt, so the rebuild
        // that paints the body can be measured against the loading card it replaces.
        let arriving = self.arriving_card();
        if self.adopt_ctl() {
            self.rebuild_control(rp);
            if let Some((tag, prev)) = arriving {
                self.focus_opened_card(&tag, prev, rp);
            }
            changed = true;
        }
        let (closed, polled) = {
            let Some(c) = self.control.as_mut() else { return changed };
            let polled = crate::kiosk::apps::control_pages::system_poll::tick(c, now_ms);
            (c.tick(now_ms), polled)
        };
        if polled && !closed {
            self.rebuild_control(rp);
            changed = true;
        }
        if !closed {
            return changed;
        }
        if let Some(c) = self.control.as_mut()
            && let Some(tok) = c.take_revoke() {
                crate::kiosk::apps::control_pages::ctl_lane::revoke(c.port(), &tok);
            }
        true
    }
    /// FX50 — the frame step's pickup: adopt every answer the console's lane has landed, WITHOUT
    /// waiting (the worker wakes the loop itself, `req_lane`'s self-pipe byte). True = the console's
    /// state moved, so the caller pays ONE rebuild for everything that landed this frame.
    pub fn adopt_ctl(&mut self) -> bool {
        self.control.as_mut().is_some_and(|c| c.drain())
    }

    /// FX50 — TEST / one-shot door: block (bounded) until the console's lane is idle, adopt every
    /// answer and repaint once. The frame loop never calls this.
    pub fn settle_ctl(&mut self, ms: u64, rp: &mut Replay) -> bool {
        let arriving = self.arriving_card();
        if !self.control.as_mut().is_some_and(|c| c.settle(ms)) {
            return false;
        }
        self.rebuild_control(rp);
        // FX59: the same post-render focus the frame loop applies (`tick_control`): a test's settle
        // must land where the live loop would, or it reads a page the glass never shows.
        if let Some((tag, prev)) = arriving {
            self.focus_opened_card(&tag, prev, rp);
        }
        true
    }

    /// FX50 — is a console request out? (The loop's wake deadline and the gates' witness.)
    pub fn ctl_inflight(&self) -> bool {
        self.control.as_ref().is_some_and(|c| crate::kiosk::apps::control_pages::ctl_lane::busy(c.port()))
    }

    /// Escape: 1.5.26 binds none to `#ctrl`; the native slot closes it (`closeCtrl`).
    pub fn escape_control(&mut self, _rp: &mut Replay) -> bool {
        let Some(c) = self.control.as_mut() else { return false };
        // F22k: `Escape` closes the Quick-visibility popup first (the same key closes the console
        // when no popup is up) — the popup is the topmost surface while it is raised.
        // Q45 (owner D51, DELIBERATE DELTA): the popup's dismissal CONSUMES the key. Returning
        // false fell through to the slot's own Escape (`overlay::on_key`), which closed the whole
        // console too — 1.5.26's "one Escape closes everything" shape.
        if c.calvis.take().is_some() {
            self.rebuild_control(_rp);
            return true;
        }
        c.close();
        if let Some(tok) = c.take_revoke() {
            crate::kiosk::apps::control_pages::ctl_lane::revoke(c.port(), &tok);
        }
        true
    }
}
