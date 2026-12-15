//! F16 — the CHORE WHEEL app as a PURE state machine: `state` (the normalized `/api/chore-wheel`
//! payload), `view`, `spin`, `status`, the form/confirm/picker state, and the entry points the live
//! loop needs — `tap(x, y)`, `frame(now)`, `tick(now)` and `scene(rp)`.
//!
//! 1.5.26 behaviour this reproduces (`app/ui/chore-wheel.js`, tag v1.5.26):
//! * `openChoreWheel` resets the view to `today`, the form, the confirm panel and the spin, loads
//!   `/api/chore-wheel` and renders (`:262-273`).
//! * `spinNext` (`:226-231`): `if(spinInProgress())return;` — a SECOND spin tap while a spin is live
//!   is a no-op, not a restart; the winner is `chooseFairCandidate(...)`, the target
//!   `spinTargetDegrees(count,index)`, the assignment is written FIRST and only then does the wheel
//!   animate (`armWheelSpin`, `:237-240`).
//! * `saveChange` (`:208-213`): the mutation is applied to an IN-MEMORY copy first, the whole
//!   normalized model is POSTed, a 409 takes `reloadAfterChoreConflict` (`:24-27`), and every other
//!   failure restores the pre-write model and shows `error.message`.
//! * `onAction` bails while `state.busy || spinInProgress()` (`:256`) — every action is locked for
//!   the whole spin; the close control is always honoured (`bindShell`).
//!
//! The tween itself is `anim::chorewheel` (B07-B11), already perf-gated; this module samples it, so
//! a frame is a pure function of `now` and the spin's start tick. The form drafts, confirm prompts,
//! write bodies and the tag dispatch live in the `actions` child module.
use serde_json::Value;

use crate::anim::{spin_easing, Easing, Jump, LABEL_MS, LABEL_PULSE_OPACITY, LABEL_PULSE_SCALE,
    POINTER_MS, POINTER_ROT, POINTER_Y, POP_MS, POP_OPACITY, POP_SCALE, DRIFT_MS, DRIFT_SCALE,
    SPIN_MS, SPIN_TURNS, SPIN_STEP_MS, FALLBACK_MS};
use crate::data::chores_api::{self, Chore, Person, State};
use crate::render::Replay;
use crate::scene_build::chorewheel::{self as cw, Props, SpinView, View, WheelBody};

pub mod actions;
pub mod forms;
pub use forms::{After, Confirm, Form, Pending, PickKind, Picker};

/// What a tap asks the loop to do. Everything is an explicit effect so the app stays testable.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// `openChoreWheel` reset to the Today view.
    Open,
    /// A state change that only needs a repaint (`render()`).
    Redraw,
    /// `setBusy`-free view switch (`state.view = …; render()`).
    View(View),
    /// The close control (`closeChoreWheel`) — the shell dismisses.
    Close,
    /// One `api(path,"POST",state.data)` — the exact body.
    Write(Write),
    /// `reloadAfterChoreConflict`'s GET `/api/chore-wheel`.
    Reload,
}

/// One write: the exact POST body, the status label `saveChange` showed, and its route.
#[derive(Clone, Debug, PartialEq)]
pub struct Write { pub body: Value, pub label: String, pub path: &'static str }

#[derive(Clone, Debug, PartialEq)]
pub struct Spin {
    pub phase: &'static str,
    pub chore: String,
    pub chore_id: String,
    pub winner: String,
    pub winner_id: String,
    pub count: usize,
    pub index: usize,
    pub target_deg: f32,
    /// Tick the transition starts on (`arm`); `None` while the write is in flight (`saving`).
    pub started: Option<i64>,
}

/// One sampled frame of the spin (`anim::chorewheel`'s values for `now`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub angle_deg: f32,
    pub drift_scale: f32,
    pub label_scale: f32,
    pub label_opacity: f32,
    pub pointer_ty: f32,
    pub pointer_rot: f32,
    pub pop_scale: f32,
    pub pop_opacity: f32,
    pub done: bool,
}

pub struct ChoreWheelApp {
    pub state: State,
    /// `todayKey()` — INJECTED (`open` / `set_today`), never read off the host clock here, so a test
    /// or a capture pins the day.
    pub today: String,
    pub view: View,
    pub spin: Option<Spin>,
    pub vp: (f64, f64),
    /// `state.status` — the head's status line.
    pub status: String,
    pub form: Option<Form>,
    pub confirm: Option<Confirm>,
    pub picker: Option<Picker>,
    /// `data-cw-manual` values: chore id -> chosen person id.
    pub manual: Vec<(String, String)>,
    /// The write in flight (its pre-write model is what a failure restores).
    pub pending: Option<Pending>,
    /// The loop's clock for the current frame, so `scene` can sample the tween.
    pub now: i64,
    /// `idFor`'s sequence (`Math.random` has no kiosk seam; see `actions.rs`).
    pub id_seq: u32,
    /// FX51: the wheel's request lane (`chore-wheel.js:208-213`, `:24-27`) — the write and the
    /// conflict reload leave the frame thread here.
    pub lane: crate::kiosk::req_lane::Lane<crate::kiosk::wheel_lane::Reply>,
}

impl ChoreWheelApp {
    /// `openChoreWheel`: normalize the GET payload and reset the transient state.
    pub fn open(payload: &Value, today: &str, vp: (f64, f64)) -> ChoreWheelApp {
        ChoreWheelApp {
            state: State::normalize(payload), today: today.to_string(), view: View::Today, spin: None, vp,
            // `openChoreWheel` writes "Loading Chore Wheel…", then `render()`'s own fallback line.
            status: "Local, fair chore rotations · calendar-backed".into(),
            form: None, confirm: None, picker: None, manual: Vec::new(), pending: None, now: 0, id_seq: 0,
            lane: crate::kiosk::req_lane::Lane::new("wheel"),
        }
    }

    /// `todayKey()` re-read — the seam a midnight landing needs, and the reason the day is a field:
    /// every view computes its days from `self.today`.
    pub fn set_today(&mut self, key: &str) { self.today = key.to_string() }

    pub fn spin_in_progress(&self) -> bool { self.spin.as_ref().is_some_and(|s| s.phase != "complete") }
    pub fn busy(&self) -> bool { self.pending.is_some() }

    /// The view-model `scene_build::chorewheel` paints for the current state.
    pub fn spin_view(&self) -> Option<SpinView> {
        self.spin.as_ref().map(|s| SpinView { phase: s.phase, chore: s.chore.clone(), winner: s.winner.clone(), count: s.count, target_deg: s.target_deg })
    }

    /// The wheel's rotation for this frame (`segments.style.transform = rotate(angle deg)`).
    pub fn wheel_angle(&self) -> f64 {
        if self.spin.as_ref().and_then(|s| s.started).is_none() { return 0.0 }
        self.frame(self.now).map(|f| f.angle_deg as f64).unwrap_or(0.0)
    }

    /// Build the body for the current state (`None` when the state has no household at all).
    pub fn scene(&self, body_key: &str, rp: &mut Replay) -> WheelBody {
        self.scene_themed(body_key, "basic", rp)
    }

    /// [`scene`] painting the ACTIVE theme (`chore-wheel.css` is all `var(--)`).
    pub fn scene_themed(&self, body_key: &str, theme: &str, rp: &mut Replay) -> WheelBody {
        cw::build_view_themed(body_key, self.vp, &self.state, &self.today, self.spin_view().as_ref(), self.wheel_angle(), &self.props(), theme, rp)
    }

    /// The spin the Today view would start right now (`nextDue` + the fair winner), without
    /// mutating anything. `None` when there is no due chore or nobody eligible.
    pub fn next_spin(&self) -> Option<(Chore, Person, usize, usize)> {
        let chore = self.state.next_due(&self.today)?.clone();
        let ix = chores_api::FairIndex::build(&self.state, &self.today);
        let winner = chores_api::choose_fair_candidate(&self.state, &ix, &chore, &self.today, "")?.clone();
        let candidates = self.state.eligible_people(&chore);
        let index = candidates.iter().position(|p| p.id == winner.id)?;
        Some((chore, winner, index, candidates.len()))
    }

    /// `spinNext` up to the `await saveChange(...)`: returns the write. `None` when there is nothing
    /// to spin, a spin is already live, or another write is in flight.
    pub fn begin_spin(&mut self) -> Option<Effect> {
        if self.spin_in_progress() || self.busy() { return None }
        let (chore, winner, index, count) = match self.next_spin() {
            Some(v) => v,
            None => {
                // `spinNext`'s own guard: `state.status="Choose eligible people before spinning."`
                self.status = "Choose eligible people before spinning.".into();
                return Some(Effect::Redraw)
            }
        };
        let before = self.state.clone();
        let (next, body) = chores_api::spin_write_body(&self.state, &chore, &winner, &self.today);
        self.state = next;
        self.spin = Some(Spin {
            phase: "saving", chore: chore.name.clone(), chore_id: chore.id.clone(), winner: winner.name.clone(),
            winner_id: winner.id.clone(), count, index,
            target_deg: crate::anim::spin_target_degrees(count, index), started: None,
        });
        self.pending = Some(Pending { before, label: "Locking assignment…".into(), spin: true, after: After::Spin });
        self.status = format!("Preparing {}…", chore.name);
        Some(Effect::Write(Write { body, label: "Locking assignment…".into(), path: chores_api::PATH }))
    }

    /// `armWheelSpin`'s first half: the write landed, the wheel starts turning at `now`.
    /// Reduced motion: 1.5.26 calls `finishWheelSpin` directly (the wheel is already at the target).
    pub fn arm(&mut self, now: i64, reduced_motion: bool) {
        let Some(spin) = self.spin.as_mut() else { return };
        if spin.phase != "saving" { return }
        spin.started = Some(now);
        self.now = now;
        spin.phase = if reduced_motion { "complete" } else { "spinning" };
        if reduced_motion {
            let (chore, winner) = (spin.chore.clone(), spin.winner.clone());
            self.status = format!("Assigned {winner} to {chore}.");
        }
    }

    /// `finishWheelSpin` — the transitionend (or the 2750 ms safety timer) lands here.
    pub fn finish(&mut self, _now: i64) {
        let Some(spin) = self.spin.as_mut() else { return };
        if spin.phase == "spinning" || spin.phase == "arming" { spin.phase = "complete" }
        let (chore, winner) = (spin.chore.clone(), spin.winner.clone());
        self.status = format!("Assigned {winner} to {chore}.");
    }

    /// One frame of the spin. `None` before the transition starts (the `saving` phase paints the
    /// static wheel). Exactly `anim::chorewheel`'s values, sampled at `now`.
    pub fn frame(&self, now: i64) -> Option<Frame> {
        let spin = self.spin.as_ref()?;
        let started = spin.started?;
        let t = (now - started).max(0);
        let eased = spin_easing().eval((t as f64 / SPIN_MS as f64).min(1.0)) as f32;
        let angle = if spin.phase == "complete" { spin.target_deg } else { spin.target_deg * eased };
        let looped = |period: i64, easing: Easing| -> f32 {
            let leg = (period / 2).max(1);
            let tt = t.rem_euclid(period) as f64 / leg as f64;
            if tt <= 1.0 { easing.eval(tt) as f32 } else { 1.0 - easing.eval(tt - 1.0) as f32 }
        };
        let spinning = spin.phase == "spinning";
        let drift = if spinning { 1.0 + (DRIFT_SCALE - 1.0) * looped(DRIFT_MS, Easing::EaseInOut) } else { 1.0 };
        let pulse = if spinning { 1.0 - (1.0 - LABEL_PULSE_SCALE) * looped(LABEL_MS, Easing::EaseInOut) } else { 1.0 };
        let pop_p = if spin.phase == "complete" { ((now - started - SPIN_MS) as f64 / POP_MS as f64).clamp(0.0, 1.0) } else { 0.0 };
        let pop_e = Easing::EaseOut.eval(pop_p) as f32;
        let (pop_scale, pop_opacity) = if spin.phase == "complete" {
            (POP_SCALE + (1.0 - POP_SCALE) * pop_e, POP_OPACITY + (1.0 - POP_OPACITY) * pop_e)
        } else { (1.0, 1.0) };
        let steps = looped(POINTER_MS, Easing::Steps(2, Jump::End));
        Some(Frame {
            angle_deg: angle,
            drift_scale: drift,
            label_scale: pulse,
            label_opacity: if spinning { 1.0 - (1.0 - LABEL_PULSE_OPACITY) * looped(LABEL_MS, Easing::EaseInOut) } else { 1.0 },
            pointer_ty: POINTER_Y * steps,
            pointer_rot: POINTER_ROT * steps,
            pop_scale, pop_opacity,
            done: spin.phase == "complete" && pop_p >= 1.0,
        })
    }

    /// The spin is over when the transition's own duration has elapsed (`transitionend`) or the
    /// 2750 ms safety timer fires — 1.5.26 keeps the safety net because a transition can be lost.
    pub fn tick(&mut self, now: i64) {
        self.now = now;
        let Some(spin) = self.spin.as_ref() else { return };
        let Some(started) = spin.started else { return };
        if spin.phase != "spinning" { return }
        if now - started >= SPIN_MS || now - started >= FALLBACK_MS { self.finish(now) }
    }

    /// `tap(x, y)`: the close control, then the body's own press targets. Any tap while
    /// `state.busy || spinInProgress()` is swallowed (`onAction`, `:256`) — except the close
    /// control, which 1.5.26 always honours (`bindShell` → `closeChoreWheel`).
    pub fn tap(&mut self, x: f64, y: f64, body: &WheelBody) -> Option<Effect> {
        if hit(body.close, x, y) { return Some(Effect::Close) }
        let (tag, rect) = body.hits.iter().find(|(_, r)| hit(*r, x, y)).map(|(t, r)| (t.clone(), *r))?;
        if self.busy() || self.spin_in_progress() { return None }
        Some(self.dispatch(&tag, rect))
    }
}

fn hit(r: [f64; 4], x: f64, y: f64) -> bool { x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3] }

/// The spin's presentation cadence for the loop (`33 ms`, D29).
pub const SPIN_STEP: i64 = SPIN_STEP_MS;
/// Turns folded into the target angle by `spinTargetDegrees` (`WHEEL_SPIN_TURNS`).
pub const TURNS: f32 = SPIN_TURNS;

/// The props the body builder paints — the one place that maps app state to the view layer.
impl ChoreWheelApp {
    pub fn props(&self) -> Props {
        Props {
            view: self.view,
            status: self.status.clone(),
            form: self.form.as_ref().map(|f| f.props(&self.state)),
            confirm: self.confirm.as_ref().map(|c| (c.title.clone(), c.detail.clone(), c.accept.clone())),
            menu: self.picker.as_ref().map(|p| p.menu(self)),
            manual: self.manual.clone(),
            calendar_off: !self.state.settings.calendar_output_enabled,
        }
    }
}
