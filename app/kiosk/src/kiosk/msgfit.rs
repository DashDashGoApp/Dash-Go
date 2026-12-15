//! FX42-2 — the picker's readable gate, judged LAZILY and memoised.
//!
//! 1.5.26 asks `complimentLiteFit(displayText, metrics, 1, {priority}).readable`
//! (`messages-schedule.js:186`) only for the candidate it just drew — the web lane never fits the
//! whole pool. The native gate used to do exactly that: `warm()` ran `msgtext::lane_plan` once per
//! pool entry on every rotation (248 entries, ~0.5-3 ms each on the rig), so the first rotation
//! after boot and every rotation after a geometry/tier/multiplier change stalled the frame loop.
//!
//! This module keeps the same PURE decision (the lane's own lite-fit planner, at the lane's real
//! box) but computes it the first time the picker OFFERS an item, and remembers the verdict — plus
//! the plan it produced, so the lane paints the very lines the verdict was made for without
//! re-running the planner a second time (`Lane::items_from_plan`).
//!
//! Equivalence argument (and the test that pins it, `tests/message_gate_equiv.rs`): the verdict is
//! a pure function of `(text, priority, lane box, tier, multiplier, face)`, the memo key is exactly
//! that tuple, and a miss returns the same planner answer a warm-all pass would have computed
//! before the draw. Nothing in the picker reads a verdict it does not use, so the draw stream —
//! and therefore the pick sequence — is unchanged.
//!
//! The memo is invalidated by the same signature the old code used (tier, lane box, multiplier)
//! PLUS the face (family, weight, px, letter-spacing): a settings change that moves the message
//! type's weight or font without moving the lane box used to keep stale verdicts.
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use crate::messages::pick::Readable;
use crate::messages::MessageItem;
use crate::render::Replay;
use crate::scene_build::msgtext;

use super::msglane::Lane;

/// What `msgtext::lane_plan` returns: `(size, target_lines, painted line pieces)`.
pub type LanePlan = (f64, i64, Vec<String>);

/// Upper bound on remembered verdicts (a pool is a few hundred entries; a churning payload must
/// not grow the map forever). A clear is only a re-judge, never a different answer.
const MEMO_CAP: usize = 1024;

/// The memo's identity: everything the planner reads besides the text itself.
fn sig(lane: &Lane, mult: f64) -> String {
    let (w, h) = lane_box(lane);
    format!(
        "{}|{w:.1}x{h:.1}|{mult:.4}|{}|{}|{:.3}|{:.3}",
        lane.face.tier, lane.face.family, lane.face.weight, lane.face.px, lane.face.ls
    )
}

fn lane_box(lane: &Lane) -> (f64, f64) {
    ((lane.rect[2] - lane.rect[0]) as f64, (lane.rect[3] - lane.rect[1]) as f64)
}

struct GateMemo {
    sig: String,
    plans: HashMap<(String, bool), Option<LanePlan>>,
}

/// The lane's fit gate: a pure memo of the planner's verdict per pool entry, kept across rotations.
pub struct FitGate {
    inner: RefCell<GateMemo>,
    judged: Cell<u64>,
}

impl FitGate {
    pub fn new() -> FitGate {
        FitGate { inner: RefCell::new(GateMemo { sig: String::new(), plans: HashMap::new() }), judged: Cell::new(0) }
    }

    /// How many times the planner actually ran (a memo hit is free): the laziness evidence.
    pub fn judged(&self) -> u64 {
        self.judged.get()
    }

    /// Drop every verdict (a font load or a geometry change of the caller's choosing).
    pub fn clear(&self) {
        let mut m = self.inner.borrow_mut();
        m.sig.clear();
        m.plans.clear();
    }

    /// The current memo identity, for tests and diagnostics.
    pub fn signature(&self, lane: &Lane, mult: f64) -> String {
        sig(lane, mult)
    }

    fn align(&self, lane: &Lane, mult: f64) {
        let s = sig(lane, mult);
        if self.inner.borrow().sig != s {
            let mut m = self.inner.borrow_mut();
            m.sig = s;
            m.plans.clear();
        }
    }

    /// The verdict for `text` at this lane: memo hit, else one planner run (memoised).
    pub fn judge(&self, rp: &mut Replay, lane: &Lane, text: &str, priority: bool, mult: f64) -> bool {
        self.align(lane, mult);
        let k = (text.to_string(), priority);
        if let Some(p) = self.inner.borrow().plans.get(&k) {
            return p.is_some();
        }
        let (w, h) = lane_box(lane);
        let plan = msgtext::lane_plan(rp, text, &lane.face, w, h, priority, mult);
        let ok = plan.is_some();
        self.judged.set(self.judged.get() + 1);
        let mut m = self.inner.borrow_mut();
        if m.plans.len() >= MEMO_CAP {
            m.plans.clear();
        }
        m.plans.insert(k, plan);
        ok
    }

    /// The plan `judge` produced for this text at the memo's current identity (`None` = the gate
    /// has no verdict yet — the caller must fall back to the planner).
    pub fn plan(&self, text: &str, priority: bool) -> Option<Option<LanePlan>> {
        self.inner.borrow().plans.get(&(text.to_string(), priority)).cloned()
    }

    /// The pre-FX42 eager path: judge every pool entry up front (the reference side of
    /// `tests/message_gate_equiv.rs`; production no longer calls it).
    pub fn warm(&self, rp: &mut Replay, lane: &Lane, pool: &[MessageItem], mult: f64) {
        for it in pool {
            self.judge(rp, lane, &it.text, it.priority, mult);
        }
    }
}

impl Default for FitGate {
    fn default() -> Self {
        FitGate::new()
    }
}

/// The eager view: a memo LOOK (an unjudged item never blocks the lane) — exactly the old
/// `warm` + `readable` pair.
impl Readable for FitGate {
    fn readable(&mut self, item: &MessageItem) -> bool {
        matches!(self.plan(&item.text, item.priority), None | Some(Some(_)))
    }
}

/// The lazy view: judges on the first offer, through a borrowed engine. `pick_next` walks its
/// candidates in order and asks only about the one it drew, so the planner sees the ~1-4 items a
/// rotation really considers instead of the whole pool.
pub struct LaneGate<'a> {
    rp: &'a mut Replay,
    lane: &'a Lane,
    mult: f64,
    gate: &'a FitGate,
}

impl<'a> LaneGate<'a> {
    pub fn new(rp: &'a mut Replay, lane: &'a Lane, mult: f64, gate: &'a FitGate) -> Self {
        LaneGate { rp, lane, mult, gate }
    }
}

impl Readable for LaneGate<'_> {
    fn readable(&mut self, item: &MessageItem) -> bool {
        self.gate.judge(self.rp, self.lane, &item.text, item.priority, self.mult)
    }
}
