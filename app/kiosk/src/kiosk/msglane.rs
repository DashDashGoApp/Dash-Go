//! S5c — the rotating message lane in the run loop: find the built `#comptext` items, refit a new
//! message into the same box, and hand the run loop the pieces the A09 fade needs.
//!
//! 1.5.26 cadence: `complimentDelayMs` (app/ui/js/messages-schedule.js:75-83) — `complimentSeconds`
//! is the MINIMUM dwell (clamped ≥3 s, default 18), longer messages add
//! `ceil((words-threshold)/stepWords) * stepSeconds` (threshold 10, step 8 words / 2 s, default),
//! capped at `complimentMaxSeconds` (45). Lite + `showSeconds` nudges the swap off a second boundary
//! (`clockSafeComplimentDelay`, messages-fit.js:386-395) — `anim::message::clock_safe_delay_ms`.
//! The next delay is measured from the swap for the text that just became current
//! (`scheduleNextCompliment` is called with the new text, messages-rotation.js:1-6).
use std::sync::Arc;

use crate::data::model::Settings;
use crate::render::scene::Kind;
use crate::render::{Item, Replay, Scene};
use crate::scene_build::msgtext::{self, line_pitch, Face, MAX_LINES};

use crate::anim::message::clock_safe_delay_ms;
use super::regions;

/// The scene's message lane: the value items under `#comptext[1]`.
pub struct Lane {
    /// indices of the line items in the base scene (always `MAX_LINES`)
    pub idxs: Vec<usize>,
    /// the text box the items occupy (canvas px)
    pub rect: [f32; 4],
    pub face: Face,
    /// the first slot's owner key, reused for the swapped lines
    pub owner: String,
}

impl Lane {
    /// Find the `#comptext` line items in a built scene (a capture or the live builder).
    pub fn detect_scene(sc: &Scene, tier: &str) -> Option<Lane> {
        let mut idxs = Vec::new();
        let mut face: Option<Face> = None;
        let mut owner = String::new();
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for (i, it) in sc.items.iter().enumerate() {
            let Some(o) = it.owner.as_deref() else { continue };
            if !(o.contains("#comptext[1]>") && o.contains("span")) { continue; }
            let Kind::Value(v) = &it.kind else { continue };
            idxs.push(i);
            x0 = x0.min(v.r[0]);
            y0 = y0.min(v.r[1]);
            x1 = x1.max(v.r[0] + v.r[2]);
            // F3c-2: the box is the UNION of the painted slots, exactly like `x1` above. The old
            // `v.r[1] + v.r[3] * MAX_LINES` counted the last slot's height twice MORE — 3 slots
            // for a 2-slot lane — so the default 1920x1080 lane reconstructed as 969..1164
            // (h=195) where the lane's fitted box is 98 px tall (`build`: lane 956..1080 minus
            // the 13px comptext padding). `items_plan` then fitted the NEXT rotation for a box
            // twice as tall as the lane, so its second line landed past the lane's bottom edge:
            // the live "two-line messages cut half off".
            y1 = y1.max(v.r[1] + v.r[3]);
            if face.is_none() {
                owner = o.to_string();
                face = Some(Face { family: v.stack.clone(), weight: v.weight, px: v.px as f64, ls: v.ls as f64, color: v.c, tier: tier.to_string() });
            }
        }
        let face = face?;
        Some(Lane { idxs, rect: [x0, y0, x1, y1], face, owner })
    }

    /// The fitted line items for `text` in this lane's box (empty slots keep the item count fixed).
    pub fn items(&self, rp: &mut Replay, text: &str) -> Vec<Arc<Item>> {
        let (w, h) = ((self.rect[2] - self.rect[0]) as f64, (self.rect[3] - self.rect[1]) as f64);
        let (mut lines, size) = msgtext::fit(rp, text, &self.face, w, h);
        self.place(&mut lines, size)
    }

    /// G6b task 2: the line items the lite-fit PLAN gives for `text` — the size and the line
    /// breaks come from `msgtext::lane_plan` (the planner that also gated the pick), not the
    /// greedy wrap. A `None` plan (only reachable for a message the gate accepted on another
    /// geometry, or a priority item) falls back to the legacy wrap so the lane never blanks.
    pub fn items_plan(&self, rp: &mut Replay, text: &str, priority: bool, mult: f64) -> Vec<Arc<Item>> {
        let (w, h) = ((self.rect[2] - self.rect[0]) as f64, (self.rect[3] - self.rect[1]) as f64);
        match msgtext::lane_plan(rp, text, &self.face, w, h, priority, mult) {
            Some((size, _, mut lines)) => self.place(&mut lines, size),
            None => self.items(rp, text),
        }
    }

    /// The line items for a plan the fit gate ALREADY computed (FX42-2): the same `place` call
    /// `items_plan` makes on its `Some` branch, without re-running the planner. The gate's plan
    /// is `msgtext::lane_plan` at this exact lane/face/multiplier, so the items are the ones the
    /// readable verdict was made for — byte-identical to `items_plan`'s answer.
    pub fn items_from_plan(&self, plan: (f64, i64, Vec<String>)) -> Vec<Arc<Item>> {
        let (size, _target_lines, mut lines) = plan;
        self.place(&mut lines, size)
    }

    /// Lay `lines` out as the fixed `MAX_LINES` value items in this lane's box.
    fn place(&self, lines: &mut Vec<String>, size: f64) -> Vec<Arc<Item>> {
        let w = (self.rect[2] - self.rect[0]) as f64;
        let h = (self.rect[3] - self.rect[1]) as f64;
        // Same pitch and slot rules as `msgtext::build` (F3c-2): the line-height of the lines the
        // size was fitted for, so a swap paints the grid the fit budgeted for this live box.
        let lh = line_pitch(size, lines.len());
        lines.resize(MAX_LINES, String::new());
        lines.iter().enumerate()
            .map(|(i, l)| msgtext::item(
                [self.rect[0] as f64, msgtext::slot_y(self.rect[1] as f64, i, lh, h), w, lh],
                l, size, &self.face, &format!("{}[{}]", self.owner, i),
            ))
            .collect()
    }

    /// Clip a fade frame's damage to the lane rect (a swap never touches the rest of the frame).
    pub fn clip(&self, r: [i32; 4]) -> Option<[i32; 4]> {
        let l = self.rect;
        let out = [r[0].max(l[0] as i32), r[1].max(l[1] as i32), r[2].min(l[2].ceil() as i32), r[3].min(l[3].ceil() as i32)];
        (out[2] > out[0] && out[3] > out[1]).then_some(out)
    }

    /// The lane rect as a damage rect (clamped to the frame).
    pub fn damage(&self, vp: [i32; 2]) -> Vec<[i32; 4]> {
        regions::rect_damage(self.rect, vp).into_iter().collect()
    }
}

/// Words in a message, the JS way (`messageWordCount`, messages-schedule.js:71-74).
pub fn word_count(text: &str) -> usize {
    text.split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '\u{2019}'))
        .filter(|w| !w.is_empty())
        .count()
}

/// `complimentDelayMs` (messages-schedule.js:75-83) in milliseconds.
pub fn delay_ms(text: &str, s: &Settings) -> i64 {
    let min_sec = s.compliment_seconds.max(3.0);
    let threshold = s.compliment_word_threshold.max(0.0);
    let step_words = s.compliment_extra_word_step.max(1.0);
    let step_sec = s.compliment_extra_seconds_per_step.max(0.0);
    let max_sec = s.compliment_max_seconds.max(min_sec);
    let extra_words = (word_count(text) as f64 - threshold).max(0.0);
    let extra = if extra_words > 0.0 { (extra_words / step_words).ceil() * step_sec } else { 0.0 };
    ((min_sec + extra).min(max_sec) * 1000.0).round() as i64
}

/// The dwell for `text` on screen, measured from the swap that showed it: 1.5.26
/// `scheduleNextCompliment` uses `complimentDelayMs` of the NEW text (messages-rotation.js:1-6)
/// and nudges the swap off a second boundary on Lite + showSeconds
/// (`clockSafeComplimentDelay`, messages-fit.js:386-395).
pub fn dwell_ms(text: &str, s: &Settings, now: i64, show_secs: bool) -> u64 {
    clock_safe_delay_ms(delay_ms(text, s), now, crate::tier::messages_lite() && show_secs).max(500) as u64
}
