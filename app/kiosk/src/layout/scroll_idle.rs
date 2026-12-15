//! `scroll_idle` — T3(C6c) port of the IDLE SCROLL RETURN CONTROLLER
//! (app/ui/js/settings-idle-scroll.js, T3a #22), replayed decision-exact by
//! `tests/layout_scroll_idle.rs` against fixtures/layout/scroll_idle.json on an injected fake clock.
//!
//! User-visible policy: after `snapBackSeconds` (default 35) away from the home target, emit
//! "return to top=T now" (smooth when near, direct when far). FX75 (Q20, deliberate delta): an
//! explicit `snapBackSeconds: 0` means snap-back OFF — no idle deadline is armed at all (1.5.26
//! fell back to 35 s); missing/null/junk still resolve to 35 s — see `return_delay_ms`. A user
//! gesture within `INPUT_GRACE = 140 ms` of an idle fire defers via reconcile; `atHome` is
//! `|scrollTop - homeTop| < tolerance` (8 calendar / 4 lists; note STRICT `<` — sitting exactly on
//! the tolerance counts as away, pinned by the tolOn/tolOff fixtures); away toggles drive the
//! snap-back button; suspend stops everything; visibility hidden stops timers until visible again.
//!
//! D32 skips (see `scroll_policy` module docs): the 400 ms prewarm-before-return re-arm, the
//! prewarm-lead timer and the prewarm/clearPrewarm callback decisions are simply absent here — a far
//! return goes direct at the deadline. The 700 ms timer is kept as an arrival CHECK only (never the
//! "interrupted, jump" fallback).
use serde_json::{json, Value};

use crate::layout::scroll_policy::{return_delay_ms, return_off};

pub const INPUT_GRACE_MS: f64 = 140.0;
pub const VERIFY_MS: f64 = 700.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum HomeMode {
    Global,        // calendarScrollHomeTop (CALENDAR_SCROLL_HOME.top)
    Zero,          // agenda/wx14 lists
    Fixed(f64),    // probe controllers
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum IsFar {
    None,          // lists: never far -> always smooth
    Fixed(f64),    // cust probes: distance > threshold
    Cal,           // cullVh > 0 && distance > cullVh * 1.5
}

#[derive(Clone, Copy)]
pub struct IdleOpts {
    pub tolerance: f64,
    pub home: HomeMode,
    pub home_ready_from_global: bool, // opts.homeReady exists (calendar) -> CALENDAR_SCROLL_HOME.ready
    pub is_far: IsFar,
    pub prewarm: bool,                // opts.prewarm exists (drives D32-skipped lead scheduling)
    pub after_direct: bool,           // opts.afterDirectReturn exists -> cullCommit decision
}

#[derive(Default, Clone, Copy)]
pub struct Home {
    pub top: f64,
    pub ready: bool,
    pub suspended: bool, // CALENDAR_SCROLL_HOME.suspended (module-global, distinct from controller)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Job {
    Idle,
    Lead,        // prewarm lead (D32-skipped arm; never actually armed by the Rust port)
    Verify,      // smooth-return arrival check
    DirectRaf,   // post-direct-write atHome verification hop (rAF, not a timer)
}

/// Timer queue entry: (due, id, delay, job). Timer slots hold ids so cancel decisions mirror the JS
/// `dashboardScrollReturnCancel` rule (a cancel is logged only while the id is still live).
pub struct IdleCtl {
    pub opts: IdleOpts,
    pub home: Home,
    pub cull_vh: f64,
    pub cfg_seconds: f64,
    pub scroll_top: f64,
    pub now: f64,
    pub next_id: u64,
    pub jobs: Vec<(f64, u64, f64, Job)>,
    pub idle_timer: Option<u64>,
    pub lead_timer: Option<u64>,
    pub verify_timer: Option<u64>,
    pub away: bool,
    pub suspended: bool,
    pub returning: bool,
    pub prewarmed: bool, // kept for snapshot fidelity; the Rust port never returns late for it
    pub last_input_at: f64,
    pub destroyed: bool,
    pub raf: Vec<Job>,
}

impl IdleCtl {
    pub fn new(opts: IdleOpts, home: Home, cull_vh: f64, cfg_seconds: f64) -> Self {
        IdleCtl {
            opts, home, cull_vh, cfg_seconds, scroll_top: 0.0, now: 0.0, next_id: 0,
            jobs: vec![], idle_timer: None, lead_timer: None, verify_timer: None,
            away: false, suspended: false, returning: false, prewarmed: false, last_input_at: 0.0,
            destroyed: false, raf: vec![],
        }
    }

    fn home_top(&self) -> f64 {
        match self.opts.home {
            HomeMode::Global => self.home.top.max(0.0), // calendarScrollHomeTop (clamped on set)
            HomeMode::Zero => 0.0,
            HomeMode::Fixed(h) => h.max(0.0),           // Math.max(0, Number(fn())||0)
        }
    }
    fn home_ready(&self) -> bool {
        !self.opts.home_ready_from_global || self.home.ready
    }
    fn at_home(&self) -> bool {
        !self.home_ready() || (self.scroll_top - self.home_top()).abs() < self.opts.tolerance
    }
    fn distance(&self) -> f64 {
        (self.scroll_top - self.home_top()).abs()
    }
    fn is_far(&self) -> bool {
        match self.opts.is_far {
            IsFar::None => false,
            IsFar::Fixed(t) => self.distance() > t,
            IsFar::Cal => self.cull_vh > 0.0 && self.distance() > self.cull_vh * 1.5,
        }
    }

    fn arm(&mut self, out: &mut Vec<Value>) {
        self.clear_timers(out);
        if self.suspended || self.returning || !self.refresh_away(out) {
            return;
        }
        // FX75 (Q20): `snapBackSeconds: 0` = snap-back OFF. The away state above is still tracked
        // (the TODAY button keeps showing), but no idle deadline is ever armed.
        if return_off(self.cfg_seconds) {
            return;
        }
        let delay = return_delay_ms(self.cfg_seconds);
        let id = self.next_id;
        self.next_id += 1;
        self.idle_timer = Some(id);
        self.jobs.push((self.now + delay, id, delay, Job::Idle));
        out.push(json!({"t": "arm", "d": delay, "at": self.now}));
        // D32 skip: the prewarm-lead timer (settings-idle-scroll.js:135-138) is not scheduled.
    }

    fn clear_timers(&mut self, out: &mut Vec<Value>) {
        self.cancel_slot(Slot::Idle, out);
        self.cancel_slot(Slot::Lead, out);
    }
    fn clear_verification(&mut self, out: &mut Vec<Value>) {
        self.cancel_slot(Slot::Verify, out);
    }
    fn cancel_slot(&mut self, which: Slot, out: &mut Vec<Value>) {
        let slot = match which {
            Slot::Idle => &mut self.idle_timer,
            Slot::Lead => &mut self.lead_timer,
            Slot::Verify => &mut self.verify_timer,
        };
        if let Some(id) = slot.take()
            && let Some(p) = self.jobs.iter().position(|(_, jid, _, _)| *jid == id) {
                let d = self.jobs[p].2;
                self.jobs.remove(p);
                out.push(json!({"t": "cancel", "d": d, "at": self.now}));
            }
    }
}

/// Which timer slot a cancel targets (borrow-splitting shim for cancel_slot).
#[derive(Clone, Copy)]
enum Slot {
    Idle,
    Lead,
    Verify,
}

impl IdleCtl {
    fn clear_prewarm(&mut self, out: &mut Vec<Value>) {
        if !self.prewarmed {
            return;
        }
        self.prewarmed = false;
        out.push(json!({"t": "clearPrewarm", "top": 0})); // D32-skipped kind; emitted for stream symmetry
    }

    fn set_away(&mut self, next: bool, out: &mut Vec<Value>) {
        if self.away == next {
            return;
        }
        self.away = next;
        out.push(json!({"t": "away", "v": next}));
    }
    fn refresh_away(&mut self, out: &mut Vec<Value>) -> bool {
        let next = !self.at_home();
        self.set_away(next, out);
        next
    }

    fn finish_return(&mut self, out: &mut Vec<Value>) {
        self.clear_verification(out);
        self.returning = false;
        self.clear_prewarm(out);
        let away = self.refresh_away(out);
        if away && !self.suspended {
            self.arm(out);
        }
    }

    fn direct_return(&mut self, out: &mut Vec<Value>) {
        let top = self.home_top();
        self.scroll_top = top;
        out.push(json!({"t": "st", "v": top}));
        if self.opts.after_direct {
            out.push(json!({"t": "cullCommit", "top": top}));
        }
        self.raf.push(Job::DirectRaf);
        out.push(json!({"t": "rafArm"}));
    }

    fn start_return(&mut self, manual: bool, out: &mut Vec<Value>) {
        self.clear_timers(out);
        if self.suspended || self.at_home() {
            self.finish_return(out);
            return;
        }
        if !manual && self.now - self.last_input_at < INPUT_GRACE_MS {
            self.reconcile(out);
            return;
        }
        // D32 skip: the prewarm-before-return re-arm (settings-idle-scroll.js:108-112) is absent —
        // a far return goes direct at the deadline instead of 400 ms later.
        self.returning = true;
        let top = self.home_top();
        if !manual && self.is_far() {
            self.direct_return(out);
            return;
        }
        out.push(json!({"t": "scrollTo", "top": top, "beh": "smooth"}));
        let id = self.next_id;
        self.next_id += 1;
        self.verify_timer = Some(id);
        self.jobs.push((self.now + VERIFY_MS, id, VERIFY_MS, Job::Verify));
        out.push(json!({"t": "arm", "d": VERIFY_MS, "at": self.now}));
    }

    pub fn reconcile(&mut self, out: &mut Vec<Value>) {
        let away = self.refresh_away(out);
        if !away {
            self.clear_timers(out);
            if self.returning {
                self.finish_return(out);
            }
            return;
        }
        if !self.suspended && !self.returning {
            self.arm(out);
        }
    }

    pub fn set_suspended(&mut self, next: bool, out: &mut Vec<Value>) {
        self.suspended = next;
        if self.suspended {
            self.returning = false;
            self.clear_timers(out);
            self.clear_verification(out);
            self.clear_prewarm(out);
            return;
        }
        self.reconcile(out);
    }

    pub fn set_scroll_top(&mut self, top: f64) {
        self.scroll_top = top;
    }

    pub fn on_scroll(&mut self, top: f64, out: &mut Vec<Value>) {
        if self.destroyed {
            return;
        }
        self.scroll_top = top;
        if self.returning {
            if self.at_home() {
                self.finish_return(out);
            } else {
                self.refresh_away(out);
            }
            return;
        }
        self.reconcile(out);
    }

    pub fn on_input(&mut self, out: &mut Vec<Value>) {
        if self.destroyed {
            return;
        }
        self.last_input_at = self.now; // + CALENDAR_SCROLL_HOME.lastInputAt (not observable here)
        self.returning = false;
        self.clear_timers(out);
        self.clear_verification(out);
        self.clear_prewarm(out);
        self.refresh_away(out);
    }

    pub fn on_release(&mut self, out: &mut Vec<Value>) {
        if self.destroyed || self.suspended {
            return;
        }
        self.reconcile(out);
    }

    pub fn on_visibility(&mut self, hidden: bool, out: &mut Vec<Value>) {
        if self.destroyed {
            return;
        }
        if hidden {
            self.clear_timers(out);
            self.clear_verification(out);
            self.clear_prewarm(out);
            return;
        }
        self.reconcile(out);
    }

    pub fn return_now(&mut self, out: &mut Vec<Value>) {
        self.start_return(true, out);
    }

    pub fn destroy(&mut self, out: &mut Vec<Value>) {
        self.clear_timers(out);
        self.clear_verification(out);
        self.clear_prewarm(out);
        self.destroyed = true;
    }

    /// Advance the fake clock to `until`, firing due timers FIFO by (due, id) — the scroll_clock.mjs
    /// contract: timers armed during a fired callback with due <= until fire in the same drain.
    pub fn fire_due(&mut self, until: f64, out: &mut Vec<Value>) {
        loop {
            let mut due: Vec<usize> = (0..self.jobs.len()).filter(|&i| self.jobs[i].0 <= until).collect();
            if due.is_empty() {
                break;
            }
            due.sort_by(|&a, &b| {
                match self.jobs[a].0.partial_cmp(&self.jobs[b].0) {
                    Some(std::cmp::Ordering::Equal) | None => self.jobs[a].1.cmp(&self.jobs[b].1),
                    Some(o) => o,
                }
            });
            let i = due[0];
            let (at, id, delay, job) = self.jobs.remove(i);
            if self.idle_timer == Some(id) {
                self.idle_timer = None;
            }
            if self.lead_timer == Some(id) {
                self.lead_timer = None;
            }
            if self.verify_timer == Some(id) {
                self.verify_timer = None;
            }
            if at > self.now {
                self.now = at;
            }
            out.push(json!({"t": "fire", "d": delay, "at": self.now}));
            match job {
                Job::Idle => self.start_return(false, out),
                Job::Lead => {} // D32: the lead prewarm is not scheduled by the Rust port
                Job::Verify => {
                    if self.suspended || !self.returning {
                        // the JS verifyReturn returns silently here; no decisions
                    } else if self.at_home() {
                        self.finish_return(out);
                    } else {
                        out.push(json!({"t": "jump"})); // D32-skipped fallback; the recorder gates it away
                    }
                }
                Job::DirectRaf => unreachable!("DirectRaf is a rAF job, never a timer"),
            }
        }
        if until > self.now {
            self.now = until;
        }
    }

    /// The direct-return rAF verification body (shared queue: the host replays this entry when the
    /// frame fires; rafArm was already emitted by direct_return).
    pub fn raf_direct(&mut self, out: &mut Vec<Value>) {
        if self.at_home() {
            self.finish_return(out);
        } else {
            self.returning = false;
            self.clear_prewarm(out);
            self.reconcile(out);
        }
    }
}
