//! FX40 — the open app's per-frame / per-action methods (`tick`, the two `wake_step_ms*` doors,
//! `apply`, `escape`, `wheel`, `refresh`), moved VERBATIM out of `app_route.rs` so that file keeps
//! headroom under its 400-line cap. Nothing here changed: same bodies, same docs, a second
//! `impl Session` block.
use crate::kiosk::app_route::Session;
use crate::render::Replay;

impl Session {
    /// FX84: `noteOverlayInput` (`popup-overlays.js:36-41`) — the capture-phase
    /// `pointerdown`/`mousedown`/`touchstart`/`wheel`/`keydown` listener arms the shared idle close
    /// on ANY input anywhere in the document, not only on a control the page happens to own. The
    /// console carries its own 3-minute timer (`Control::IDLE_MS`, `armOverlayAutoClose`), and the
    /// loop calls this for every event it routes to an open surface, so a tap on the keyboard's
    /// own background, a card's padding or the page body keeps the console alive exactly like the
    /// reference. Without it the console closed mid-use, on the next press after three minutes
    /// during which no press had reached `Control::tap`.
    pub fn note_input(&mut self, now_ms: i64) {
        if let Some(c) = self.control.as_mut() {
            c.note_input(now_ms);
        }
    }

    /// One per-frame step (the spin's tween). True when the frame must repaint.
    pub fn tick(&mut self, now_ms: i64, rp: &mut Replay) -> bool {
        // FX40: the Lists app's request lane answered (its open load, the SSE reload, a write, the
        // checkbox batch) — adopt it and repaint. One `try_recv` per frame; never waits.
        if self.lists.poll_lane() {
            self.rebuild(rp);
            return true;
        }
        // FX51: every OTHER app's request lane answers here (family board writes + inbox unlock).
        if crate::kiosk::app_lanes::poll(self, now_ms, rp) {
            return true;
        }
        if self.control.is_some() { return self.tick_control(now_ms, rp); }
        // F27f: the checkbox batch's 80 ms timer fired (`lists-core.js:156-162`).
        if self.lists.batch_due(now_ms.max(0) as u64) {
            self.lists.flush_batch();
            self.rebuild(rp);
            return true;
        }
        let Some(w) = self.wheel.as_mut() else { return false };
        if !w.spin_in_progress() { return false; }
        w.tick(now_ms);
        self.rebuild(rp);
        true
    }

    /// How soon the open app must be sampled again: the 33 ms spin cadence (D29) while a spin runs,
    /// and the 80 ms checkbox batch cadence (F27f) while a status patch is queued.
    pub fn wake_step_ms(&self) -> Option<u64> {
        let spin = self.wheel.as_ref().filter(|w| w.spin_in_progress()).map(|_| crate::kiosk::apps::chorewheel::SPIN_STEP as u64);
        let batch = self.lists.batch.armed().then_some(crate::kiosk::apps::lists_batch::BATCH_MS);
        // FX40: a request is out — sample the lane even if the wake byte is unavailable.
        let lane = self.lists.busy().then_some(crate::kiosk::req_lane::POLL_MS);
        // FX50: same for the console's lane.
        let ctl = self.ctl_inflight().then_some(crate::kiosk::req_lane::POLL_MS);
        let lane = lane.into_iter().chain(ctl).min();
        spin.into_iter().chain(batch).chain(lane).min()
    }

    /// TEST / one-shot door: block (bounded) until every request lane this session owns is idle,
    /// adopting each answer and repainting once. The frame loop NEVER calls this — it uses `tick`'s
    /// one `poll_lane` per frame, which is what keeps the press path off the network.
    pub fn settle_lanes(&mut self, rp: &mut Replay, ms: u64) -> bool {
        let changed = self.lists.wait_lane(ms);
        if changed {
            self.rebuild(rp);
        }
        // FX50: the console's own lane (the open gate, its card reads, its writes).
        self.settle_ctl(ms, rp) || changed
    }

    /// TEST / one-shot door: block (bounded) until the System page's update poll has no request in
    /// flight, so a test's simulated window sees the same answers the live loop does. The frame
    /// thread never calls this — `tick_control` adopts with one `try_recv` per frame.
    pub fn settle_poll(&self, ms: u64) {
        if let Some(c) = self.control.as_ref() {
            crate::kiosk::apps::control_pages::system_poll::settle(c.port(), ms);
        }
    }

    /// TEST door: is a System-page update poll out on the lane right now?
    pub fn poll_inflight(&self) -> bool {
        self.control.as_ref().is_some_and(|c| crate::kiosk::apps::control_pages::system_poll::busy(c.port()))
    }

    /// [`Self::wake_step_ms`] plus the console's `every_open` keepalive (F27d) and its pressed-clear
    /// timer (FX26a): with the seconds hidden the loop sleeps to the next MINUTE, so both
    /// `setInterval(beat,30000)` (`control-lifecycle.js:19`) and `.tapdown`'s 120 ms clear would fire late.
    pub fn wake_step_ms_at(&self, now: u64) -> Option<u64> {
        let ctl = crate::kiosk::control_press::wake(self.control.as_ref(), now);
        // FX40: the System page's update poll is sampled at its own 1.5 s / 2.2 s cadence.
        let poll = crate::kiosk::apps::control_pages::system_poll::wake(self.control.as_ref(), now);
        self.wake_step_ms().into_iter().chain(ctl).chain(poll).min()
    }

    /// Run one app action and repaint when it changed the picture.
    pub(crate) fn apply(&mut self, act: crate::kiosk::apps::lists::Act, now_ms: i64, rp: &mut Replay) {
        use crate::kiosk::apps::lists::Act;
        match act {
            Act::None => {}
            Act::Rebuild => self.rebuild(rp),
            Act::Focus(i) => {
                self.rebuild(rp);
                self.host.focus_field(i, now_ms, rp);
                self.rebuild(rp); // the keyboard is now painted
            }
        }
    }

    /// `Escape`: the keyboard closes first (1.5.26's `#osk` keydown), then the app (`closeLists`).
    /// False = nothing consumed it, so the slot's own Escape rule may close the surface.
    pub fn escape(&mut self, rp: &mut Replay) -> bool {
        if self.control.is_some() { return self.escape_control(rp); }
        if self.chalk.is_some() {
            return self.escape_chalk(rp);
        }
        if self.maint.is_some() {
            return self.escape_maint(rp);
        }
        if self.routines.is_some() {
            return self.escape_routines(rp);
        }
        if self.family.is_some() {
            return self.escape_family(rp);
        }
        if self.host.escape(rp) {
            self.rebuild(rp);
            return true;
        }
        // `Escape` also cancels an open compose prompt (`bindShell`'s keydown bails while a prompt
        // is up, so the prompt's own `onKey` cancel runs: `lists-actions.js:110-113`).
        // Q46 (owner D51, DELIBERATE DELTA): the cancel CONSUMES the key. 1.5.26's prompt handler
        // cleared `LISTS_STATE` without `stopPropagation()`, so the document-bubble shell listener
        // (`lists-actions.js:338`) then closed the whole Lists app in the same press. Returning
        // true here is the native form of "Escape closes the prompt only".
        if self.lists.st.prompt.is_some() {
            self.lists.tap("cancel");
            self.rebuild(rp);
            return true;
        }
        false
    }

    /// A wheel notch over the app body: `scrollTop += ±120` (WebKit scrolls the scrollable area the
    /// wheel is over). True when the picture moved.
    pub fn wheel(&mut self, x: f64, y: f64, up: bool, rp: &mut Replay) -> bool {
        if self.control.is_some() { return self.wheel_control(up, rp); }
        if !self.host.scroll.hits(x, y) || self.host.scroll.max() <= 0.0 {
            return false;
        }
        if !self.host.scroll.scroll_by(if up { -120.0 } else { 120.0 }) {
            return false;
        }
        self.rebuild(rp);
        true
    }

    /// The SSE `todo`/`sync.state` path: reload the open list and repaint when it changed
    /// (`lists-actions.js:258-270` → `scheduleStreamRefresh` → `loadTasks`). True = repainted.
    pub fn refresh(&mut self, rp: &mut Replay) -> bool {
        if self.routines.is_some() {
            return false; // 1.5.26's routines app has no SSE feed (`load()` runs on open/day change)
        }
        if self.maint.is_some() {
            return false; // 1.5.26's maintenance app has no SSE feed (`load()` runs on open only)
        }
        if self.wheel.is_some() {
            return false; // the SSE `todo` burst is not the wheel's feed (`loadChoreWheel` owns it)
        }
        if !self.lists.refresh() {
            return false;
        }
        self.rebuild(rp);
        true
    }
}
