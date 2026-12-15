// The fixed-timestep animation clock (T1 anim): tweens on scene item properties, evaluated at an
// injectable time source (deterministic tests), producing the animated scene variant plus the
// damage rects to repaint. Damage is the union of the animated items' bboxes — never a hash diff:
// a tweened variant keeps its source item's content hash, so `diff_damage`/`update()` would (by
// design) report no change. Repaint happens through Replay::repaint, the same exact partial-repaint
// path the damage gate pins byte-exact against full paints.
//
// Idle behaviour: with no live tweens `next_wake()` is None — the main loop schedules nothing
// (no busy loop). Wake times sit on a fixed `step_ms` grid anchored at each tween's start+delay,
// so a fade presents at identical relative times every run.
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// FX103: a step's animated variants, `(scene index, item)` — see [`AnimDriver::paint_overlay`].
pub type Overlay = Vec<(usize, Arc<Item>)>;

use super::easing::Easing;
use super::tfx::{Origin, Tfx};
use crate::render::damage::{int_rect, merge};
use crate::render::{mapped_bbox, Item, Scene};

/// fill-mode of a finished tween (CSS animation fill keywords; a transition behaves as Forwards
/// while it runs and then leaves the to value on the element — Forwards matches that).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill { None, Forwards, Backwards, Both }

/// The tweened property and its endpoints. Colour tweens interpolate in premultiplied RGBA,
/// matching CSS colour transitions (premultiplied interpolation, so fading to `transparent`
/// never darkens the text). Transform tweens interpolate the declared CSS list component-wise
/// (Tfx) and compose with the item's existing group transform on top (parent-over-child:
/// chained tweens on one item stack as CSS compositing does, e.g. drift ∘ spin).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Prop {
    Opacity { from: f32, to: f32 },
    Color { from: [f32; 4], to: [f32; 4] },
    Transform { from: Tfx, to: Tfx, origin: Origin },
    /// CSS group opacity of the item's transform group (applied once to the composited layer).
    /// Requires a transform tween on the same item (a non-identity xf) to be visible.
    GroupOpacity { from: f32, to: f32 },
}

/// A single property tween on `item` (index into the base scene's paint-ordered items).
/// Times are absolute milliseconds from the driver's time source. `replace` (when set) swaps in a
/// different item for the tween's active phase — this is how a message fade swaps its text at the
/// out/in boundary while damage still covers both variants' bboxes.
/// `pingpong` turns the tween into a symmetric keyframe loop (CSS `0%: from 50%: to 100%: from`
/// with the same easing on both legs, `animation-iteration-count: infinite`): the value runs
/// from→to over `duration_ms` then back over the same, forever, until the owner removes it.
#[derive(Clone)]
pub struct Tween {
    pub item: usize,
    pub prop: Prop,
    pub start_ms: i64,
    pub delay_ms: i64,
    pub duration_ms: i64, // >= 0; 0 = instant (one frame jumps to `to`); pingpong: ONE leg's half-period
    pub easing: Easing,
    pub fill: Fill,
    pub replace: Option<Arc<Item>>,
    pub pingpong: bool,
}

impl Tween {
    pub fn opacity(item: usize, from: f32, to: f32, start_ms: i64, duration_ms: i64, easing: Easing) -> Tween {
        Tween { item, prop: Prop::Opacity { from, to }, start_ms, delay_ms: 0, duration_ms, easing, fill: Fill::Forwards, replace: None, pingpong: false }
    }
    pub fn color(item: usize, from: [f32; 4], to: [f32; 4], start_ms: i64, duration_ms: i64, easing: Easing) -> Tween {
        Tween { item, prop: Prop::Color { from, to }, start_ms, delay_ms: 0, duration_ms, easing, fill: Fill::Forwards, replace: None, pingpong: false }
    }
    /// CSS transform tween: the declared list `from → to` (Tfx), composed about `origin` of the
    /// item's box and stacked on top of the item's existing group transform.
    pub fn transform(item: usize, from: Tfx, to: Tfx, origin: Origin, start_ms: i64, duration_ms: i64, easing: Easing) -> Tween {
        Tween { item, prop: Prop::Transform { from, to, origin }, start_ms, delay_ms: 0, duration_ms, easing, fill: Fill::Forwards, replace: None, pingpong: false }
    }
    /// CSS group opacity of the item's transform group (needs a non-identity xf to show).
    pub fn group_opacity(item: usize, from: f32, to: f32, start_ms: i64, duration_ms: i64, easing: Easing) -> Tween {
        Tween { item, prop: Prop::GroupOpacity { from, to }, start_ms, delay_ms: 0, duration_ms, easing, fill: Fill::Forwards, replace: None, pingpong: false }
    }
    pub fn with_delay(mut self, delay_ms: i64) -> Tween { self.delay_ms = delay_ms; self }
    pub fn with_fill(mut self, fill: Fill) -> Tween { self.fill = fill; self }
    pub fn with_replace(mut self, item: Arc<Item>) -> Tween { self.replace = Some(item); self }
    pub fn with_pingpong(mut self) -> Tween { self.pingpong = true; self }

    pub(crate) fn begin(&self) -> i64 { self.start_ms + self.delay_ms }
    pub(crate) fn end(&self) -> i64 { self.begin() + self.duration_ms.max(0) }
    /// One full period of a pingpong loop (both legs).
    pub(crate) fn period(&self) -> i64 { 2 * self.duration_ms.max(1) }

    /// The tween's eased fraction at `now` (0..1, pingpong-folded); `before` = delay-phase flag.
    fn frac_at(&self, now: i64, before: bool) -> f64 {
        if self.pingpong && now >= self.begin() {
            let t = (now - self.begin()).rem_euclid(self.period()) as f64 / self.duration_ms.max(1) as f64;
            // exactly at 50% the value holds `to` (both CSS keyframe legs agree there)
            return if t <= 1.0 { self.easing.eval(t) } else { 1.0 - self.easing.eval(t - 1.0) };
        }
        let p = if self.duration_ms <= 0 { 1.0 } else { ((now - self.begin()) as f64 / self.duration_ms as f64).clamp(0.0, 1.0) };
        self.easing.eval_before(p, before)
    }

    /// The item this tween yields at `now`, or None when the tween leaves the item untouched
    /// (pending without backwards fill, or finished with fill: none). `base` is the item as it
    /// stands in the scene under construction (chained tweens on one item compose in add order).
    fn value_at(&self, base: &Item, now: i64) -> Option<Arc<Item>> {
        let (b, e) = (self.begin(), self.end());
        if !self.pingpong {
            if now >= e && self.fill == Fill::None { return None; } // revert frame handled by caller
            if now < b {
                if self.fill == Fill::Backwards || self.fill == Fill::Both {
                    // delay phase: the before flag holds the bottom of a step at exact boundaries
                    let v = self.easing.eval_before(0.0, true);
                    return Some(self.apply(base, v));
                }
                return None;
            }
        }
        Some(self.apply(base, self.frac_at(now, false)))
    }

    fn apply(&self, base: &Item, e: f64) -> Arc<Item> {
        // a `replace` item carries its own geometry/identity; the animation applies to it instead
        let target = self.replace.as_deref().unwrap_or(base);
        Arc::new(match self.prop {
            Prop::Opacity { from, to } => target.with_op(from + (to - from) * e as f32),
            Prop::Color { from, to } => target.with_color(lerp_color(from, to, e as f32)),
            Prop::Transform { from, to, origin } => {
                let t = Tfx::lerp(from, to, e as f32);
                // parent-over-child: this matrix applies on top of whatever the item already carries
                target.with_xf(target.xf.post_concat(t.matrix(origin, target.bbox)))
            }
            Prop::GroupOpacity { from, to } => target.with_gop(from + (to - from) * e as f32),
        })
    }
}

/// Premultiplied-alpha RGB interpolation (CSS colour transitions interpolate premultiplied).
pub fn lerp_color(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let (pa, pb) = (premul(a), premul(b));
    let p: [f32; 4] = [pa[0] + (pb[0] - pa[0]) * t, pa[1] + (pb[1] - pa[1]) * t, pa[2] + (pb[2] - pa[2]) * t, pa[3] + (pb[3] - pa[3]) * t];
    if p[3] <= 1e-6 { return [0.0; 4]; } // transparent: RGB is meaningless; (0,0,0,0) is stable
    [p[0] / p[3], p[1] / p[3], p[2] / p[3], p[3]]
}
fn premul(c: [f32; 4]) -> [f32; 4] { [c[0] * c[3], c[1] * c[3], c[2] * c[3], c[3]] }

/// Injectable time source (ms since the same epoch the tweens use).
pub type TimeFn = Box<dyn Fn() -> i64 + Send + Sync>;

/// A manual clock for deterministic tests: advance it, then drive frames.
pub struct ManualClock(pub Arc<AtomicI64>);
impl ManualClock {
    pub fn new(start: i64) -> ManualClock { ManualClock(Arc::new(AtomicI64::new(start))) }
    pub fn now(&self) -> i64 { self.0.load(Ordering::Relaxed) }
    pub fn set(&self, ms: i64) { self.0.store(ms, Ordering::Relaxed); }
    pub fn advance(&self, ms: i64) { self.0.fetch_add(ms, Ordering::Relaxed); }
    /// The `TimeFn` for AnimDriver::new.
    pub fn time_fn(&self) -> TimeFn {
        let c = self.0.clone();
        Box::new(move || c.load(Ordering::Relaxed))
    }
}

/// Milliseconds since the Unix epoch (the default time source for the live kiosk).
pub fn now_ms() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64 }

/// The tween clock: fixed `step_ms` scheduling grid, tweens sorted by item for stable composition.
pub struct AnimDriver {
    now: TimeFn,
    step_ms: i64,
    tweens: Vec<Tween>,
    /// item index → the item's painted (transform-mapped) bounds at the previous paint_frame.
    /// Damage must always cover where the item was, not only where it goes: a rotating group
    /// leaves stale pixels outside the new bounds. Survives `clear` on purpose (the scene still
    /// shows the old frame); it only ever holds items the driver itself moved.
    last_xf: HashMap<usize, [f32; 4]>,
}

impl AnimDriver {
    /// `step_ms`: the fixed timestep the schedule grid uses (presentation cadence);
    /// `now`: the time source (ManualClock for tests, now_ms for the live loop).
    pub fn new(step_ms: i64, now: TimeFn) -> AnimDriver {
        AnimDriver { now, step_ms: step_ms.max(1), tweens: vec![], last_xf: HashMap::new() }
    }
    /// The live-loop driver: system clock.
    pub fn system(step_ms: i64) -> AnimDriver { AnimDriver::new(step_ms, Box::new(now_ms)) }

    pub fn add(&mut self, t: Tween) {
        self.tweens.push(t);
        self.tweens.sort_by_key(|t| t.item);
    }
    pub fn clear(&mut self) { self.tweens.clear(); }
    pub fn tweens(&self) -> &[Tween] { &self.tweens }

    pub fn now(&self) -> i64 { (self.now)() }
    pub fn step_ms(&self) -> i64 { self.step_ms }

    /// Anything still live? (Pending, active, or fill:none tweens not yet reaped.)
    pub fn active(&self) -> bool { !self.tweens.is_empty() }

    /// Every queued tween has reached its end at `now` (a sequence that is finished painting: its
    /// fill value stays applied for ever unless the owner reaps it). False when idle.
    pub fn all_ended(&self, now: i64) -> bool { !self.tweens.is_empty() && self.tweens.iter().all(|t| now >= t.end()) }

    /// FX7: re-point live tweens from `old` to `new`, positionally — a scene item that MOVED
    /// still plays the same role at its new index, so a running fade follows it instead of the
    /// item that took over the old slot (the eased value is a function of time, so nothing
    /// jumps; WebKit gets the same behaviour from persistent DOM nodes across a re-render).
    /// `last_xf` moves with the tween so the damage still covers where the item was painted.
    /// False when a live tween is NOT on one of `old` (or the lists disagree): the caller must
    /// then settle the sequence to its end state instead of guessing a new target.
    pub fn retarget(&mut self, old: &[usize], new: &[usize]) -> bool {
        if old.len() != new.len() || old.is_empty() { return false; }
        let map = |i: usize| old.iter().position(|&o| o == i).map(|k| new[k]);
        if self.tweens.iter().any(|t| map(t.item).is_none()) { return false; }
        for t in self.tweens.iter_mut() {
            t.item = map(t.item).unwrap_or(t.item);
        }
        let mut moved = HashMap::new();
        for (k, o) in old.iter().enumerate() {
            if let Some(b) = self.last_xf.remove(o) { moved.insert(new[k], b); }
        }
        self.last_xf.extend(moved);
        self.tweens.sort_by_key(|t| t.item);
        true
    }

    /// Drop fill:none tweens whose end has passed (their revert frames were painted at `now == end`).
    /// Pingpong loops are infinite: only their owner removing them stops them (CSS: the class goes away).
    fn reap(&mut self, now: i64) {
        self.tweens.retain(|t| !(now > t.end() && t.fill == Fill::None && !t.pingpong));
    }

    /// The next time the loop should wake (fixed grid tick / tween start / end for the final value),
    /// or None when idle — the main loop must then schedule no frames at all (no busy loop).
    pub fn next_wake(&self) -> Option<i64> {
        let now = self.now();
        let mut best: Option<i64> = None;
        let mut consider = |t: i64| { if t > now && best.is_none_or(|b| t < b) { best = Some(t) } };
        for tw in &self.tweens {
            let (b, e) = (tw.begin(), tw.end());
            if tw.pingpong {
                // infinite: the fixed grid anchored at begin keeps running until the owner removes it
                if now < b { consider(b.max(now + 1)); continue; }
                let k = (now - b) / self.step_ms + 1; // first grid tick strictly after now
                consider(b + k * self.step_ms);
                continue;
            }
            if now < b { consider(b.max(now + 1)); continue; } // pending: wake at active start
            if now < e {
                // fixed grid anchored at begin; always also hit the exact end (final eased value)
                let k = (now - b) / self.step_ms + 1; // first grid tick strictly after now
                consider(b + k * self.step_ms);
            }
            // the exact end is always the final scheduled tick, whatever the fill mode (the last
            // eased value for Forwards, the revert frame for None); nothing past it ever wakes
            consider(e);
        }
        best
    }

    /// Evaluate every tween at the clock's current time: build the animated scene variant and the
    /// damage = union of the touched items' painted bounds — the previous frame's bounds (this
    /// driver's record) ∪ this frame's bounds (transform-mapped) — merged with the standard
    /// damage merge gap. Does NOT repaint — the caller paints the rects through Replay::repaint
    /// (exact partial repaint) and presents them.
    /// Returns (animated scene, damage rects).
    pub fn paint_frame(&mut self, base: &Scene) -> (Scene, Vec<[i32; 4]>) {
        let (ov, rects) = self.paint_overlay(base);
        let mut scene = base.clone();
        for (i, it) in ov { scene.set_item(i, it); }
        (scene, rects)
    }

    /// FX103: [`paint_frame`](Self::paint_frame) without the scene clone — the animated variants
    /// as `(index, item)` in tween order (one entry per touched index, its FINAL chained value) plus
    /// the same damage. `paint_frame` is this plus `base.clone()` + `set_item` per entry, so the two
    /// cannot disagree; the message fade's cached path reads only the lane's items and clones the
    /// ~1100-item scene only when it has to fall back to `repaint`.
    pub fn paint_overlay(&mut self, base: &Scene) -> (Overlay, Vec<[i32; 4]>) {
        let now = self.now();
        self.reap(now); // drop fill:none tweens past their revert frame
        let mut ov: Vec<(usize, Arc<Item>)> = vec![];
        let mut bboxes: Vec<[f32; 4]> = vec![];
        let mut touched: Vec<usize> = vec![];
        let mut skipped = false;
        for tw in &self.tweens {
            // FX7 defence (not the fix: the refresh seam retargets the fade — refresh.rs): a tween
            // whose item no longer exists must never take the kiosk down. Skip it, say so once.
            let slot = ov.iter().rposition(|e| e.0 == tw.item);
            let cur = match slot {
                Some(k) => &ov[k].1,
                None => match base.items.get(tw.item) {
                    Some(c) => c,
                    None => {
                        if !skipped {
                            eprintln!("FADE skip: tween item {} is past the scene's {} items", tw.item, base.items.len());
                            skipped = true;
                        }
                        continue;
                    }
                },
            };
            // tweens on one item chain: each sees the previous tween's value (add order), so an
            // opacity + transform pair or a drift ∘ spin stack apply like composited CSS does
            let prev = self.last_xf.get(&tw.item).copied();
            let cur_bbox = cur.bbox;
            match tw.value_at(cur, now) {
                Some(item) => {
                    if let Some(p) = prev { bboxes.push(p); }
                    bboxes.push(cur_bbox); // the base variant (and any earlier chained variant)
                    if let Some(rep) = &tw.replace { bboxes.push(rep.bbox); }
                    bboxes.push(mapped_bbox(&item));
                    match slot { Some(k) => ov[k].1 = item, None => ov.push((tw.item, item)) }
                }
                // fill:none at its exact end: the one revert frame (the base item reappears);
                // reap (above) removes the tween for any `now` past the end
                None if now == tw.end() && tw.fill == Fill::None && !tw.pingpong => {
                    if let Some(p) = prev { bboxes.push(p); }
                    if let Some(b) = base.items.get(tw.item) { bboxes.push(b.bbox); }
                }
                None => {} // pending with fill none/backwards-free, or long finished: no damage
            }
            if touched.last() != Some(&tw.item) { touched.push(tw.item); }
        }
        for idx in touched {
            let b = match ov.iter().rposition(|e| e.0 == idx) { Some(k) => mapped_bbox(&ov[k].1), None => mapped_bbox(&base.items[idx]) };
            self.last_xf.insert(idx, b);
        }
        let rects: Vec<[i32; 4]> = bboxes.into_iter().filter_map(int_rect).collect();
        (ov, merge(rects, 8))
    }
}
