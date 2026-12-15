// ChoreWheelSpin — the chore-wheel spin suite (matrix rows B07–B11, chore-wheel.js /
// chore-wheel.css at ca1f051) driven by the AnimDriver, no JS on the native side.
//
// What the web does (verified against the source):
//   B07  `#cwwheelsegments` rotate 0→target via a CSS TRANSITION armed by double-rAF:
//        `transition: transform 2450ms cubic-bezier(.12,.79,.14,1)`; the target angle is the JS
//        math `spinTargetDegrees(count, index) = 360*6 − (360/count)*(index+0.5)` (6 full turns,
//        landing the winner under the top pointer). Completion: `transitionend{transform}` or a
//        safety timer at 2450+300 = 2750 ms. Reduced motion: the spin is skipped entirely
//        (`armWheelSpin` → `finishWheelSpin`), the wheel renders already at the target angle.
//   B08  `.cw-wheel` (the frame box) drifts scale 1→1.018→1, `620ms ease-in-out infinite`.
//   B09  `.cw-wheel:before` (the pointer) jitters translateY(3px) rotate(−3deg), `180ms
//        steps(2,end) infinite`, transform-origin 50% 0 (its tip).
//   B10  `.cw-wheel-label` pulses opacity 1→.76 + scale 1→.96, `720ms ease-in-out infinite`.
//   B11  on finish, `.cw-wheel-complete .cw-wheel-label` pops scale(.9)/opacity .55 → identity,
//        `280ms ease-out both`, once.
//
// Native model: each animated element is a transform GROUP (render/group.rs): the segments, the
// wheel frame ring, the label (box + text as ONE two-item group, so the pulse's opacity is true
// group opacity), and the pointer. The parent `.cw-wheel` drift is expressed as a drift tween on
// every group (origin = the wheel center); a group's own animation tweens are added after its
/// drift tween, and the driver composes chained Tfx tweens in add order inner-to-outer: the
/// element's OWN transform is added first, its parent's drift tween is added after (screen =
/// parent(own(p)), exactly CSS transform composition on the stacking-tree path),
// which is exactly the CSS containing-block transform ∘ element transform composition.
//
// Deviations (deliberate, documented):
//   * The double-rAF arming delay (~2 frames between the stage reset and the transition) is not
//     modeled: the driver starts the transition on its first frame at `begin`. Visually identical
//     (the stage is rotate(0), which is the transition's starting value anyway).
//   * transitionend lands exactly at 2450 ms on the driver's fixed grid, so the 2750 ms safety
//     timer never has to fire; `FALLBACK_MS` is kept as the spec constant.
//   * CSS loops stop because the wheel element goes away on close; natively the owner removes the
//     tweens (`complete`), after which the driver schedules nothing (idle = zero wakeups).
use super::clock::{AnimDriver, Fill, Tween};
use super::easing::Easing;
use super::tfx::{Origin, Tfx};
use crate::render::{Item, Scene};
use std::sync::Arc;

/// Origin::At from a stored (x, y) pair.
fn at(p: (f32, f32)) -> Origin { Origin::At(p.0, p.1) }

/// B07 transition duration (WHEEL_SPIN_MS, chore-wheel.js).
pub const SPIN_MS: i64 = 2450;
/// B07 safety timer (WHEEL_SPIN_MS + 300, chore-wheel.js armWheelSpin); unused natively (header).
pub const FALLBACK_MS: i64 = SPIN_MS + 300;
/// The spin's presentation cadence (owner decision D29, gate T1(e)): the AnimDriver driving a
/// spin steps at 33 ms — 30 fps, the relaxed gate's grid — sampling the 2450 ms
/// cubic-bezier(.12,.79,.14,1) curve there, instead of the 16 ms grid fades use. 2450 is not a
/// multiple of 33, so the final spin frame comes from the driver's exact end tick (next_wake
/// always also schedules the tween end), which lands exactly on the target angle. Other
/// animations (message fades etc.) keep their own steps.
pub const SPIN_STEP_MS: i64 = 33;
/// B08 drift period (the pingpong tween's duration_ms is one leg = half of this).
pub const DRIFT_MS: i64 = 620;
/// B09 pointer period.
pub const POINTER_MS: i64 = 180;
/// B10 label pulse period.
pub const LABEL_MS: i64 = 720;
/// B11 result pop duration.
pub const POP_MS: i64 = 280;
/// B07 spin turns (WHEEL_SPIN_TURNS).
pub const SPIN_TURNS: f32 = 6.0;
pub const DRIFT_SCALE: f32 = 1.018;
pub const LABEL_PULSE_SCALE: f32 = 0.96;
pub const LABEL_PULSE_OPACITY: f32 = 0.76;
pub const POP_SCALE: f32 = 0.9;
pub const POP_OPACITY: f32 = 0.55;
pub const POINTER_Y: f32 = 3.0;
pub const POINTER_ROT: f32 = -3.0;

/// The exact JS angle math: spinTargetDegrees (chore-wheel.js; WHEEL_SPIN_TURNS = 6).
pub fn spin_target_degrees(count: usize, index: usize) -> f32 {
    SPIN_TURNS * 360.0 - (360.0 / count as f32) * (index as f32 + 0.5)
}

/// The same formula in JS's native precision (f64, op-for-op), for the C8a #49 replay gate.
/// The renderer consumes the f32 above; the content decision is the f64 number the web
/// serializes into `rotate(deg)`. Gate: tests/layout_chore_angles.rs (fixtures/layout/chore_angles.json).
pub fn spin_target_degrees_f64(count: usize, index: usize) -> f64 {
    360.0f64 * 6.0 - (360.0f64 / count as f64) * (index as f64 + 0.5)
}

/// JS `Number.prototype.toFixed(2)` for the small positive values the stop percentages take
/// (the C8a grid n=1..12 has no .xx5 ties; the replay gate pins that claim on every recorded
/// stop string). Half-up on positives matches toFixed's "choose the larger n" tie rule.
fn to_fixed2(x: f64) -> String {
    let r = (x * 100.0 + 0.5).floor();
    format!("{}.{:02}", (r / 100.0).floor() as i64, (r % 100.0) as i64)
}

/// `wheelBackground(candidates)` (chore-wheel.js:69-73) — the conic-gradient stop-string
/// decision as a function of candidate count (person identity never enters it).
/// Gate: tests/layout_chore_angles.rs against fixtures/layout/chore_angles.json.
pub fn wheel_background(count: usize) -> String {
    const COLORS: [&str; 6] = ["#7fc4c4", "#d9c074", "#8bb4d4", "#d99a9a", "#9a8fb0", "#cda76a"];
    if count == 0 {
        return "var(--card)".into();
    }
    let width = 100.0f64 / count as f64;
    let stops: Vec<String> = (0..count)
        .map(|i| {
            format!(
                "{} {}% {}%",
                COLORS[i % COLORS.len()],
                to_fixed2(i as f64 * width),
                to_fixed2((i as f64 + 1.0) * width)
            )
        })
        .collect();
    format!("conic-gradient({})", stops.join(","))
}

/// The B07 easing — the one non-stock curve, pinned in the parity test.
pub fn spin_easing() -> Easing { Easing::CubicBezier(0.12, 0.79, 0.14, 1.0) }

/// Item-index groups of the wheel (scene paint order). `label` is the box AND its text (one
/// two-item group); `ring` the `#cwwheel` border box; `pointer` the `:before` triangle;
/// `segments` the `#cwwheelsegments` disc. The label pair must be adjacent in paint order.
#[derive(Clone, Copy, Debug)]
pub struct WheelGroups {
    pub segments: usize,
    pub ring: usize,
    pub label: (usize, usize),
    pub pointer: usize,
}

/// Transform origins in canvas coords, from the CSS boxes (the caller reads them off the display
/// list's `r` rects: wheel center = #cwwheel center; label center = .cw-wheel-label center;
/// pointer pivot = `transform-origin:50% 0` = the triangle's top-center).
#[derive(Clone, Copy, Debug)]
pub struct WheelGeom {
    pub wheel_center: (f32, f32),
    pub label_center: (f32, f32),
    pub pointer_pivot: (f32, f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpinPhase { Idle, Spinning, Complete }

/// One spin's tween choreography. `begin` adds the suite; `complete` (at the spin's exact end
/// tick) swaps it for the revert + result-pop suite; afterwards next_wake() is None (idle).
pub struct ChoreWheelSpin {
    groups: WheelGroups,
    geom: WheelGeom,
    phase: SpinPhase,
    spin_end: i64,
    target_deg: f32,
}

impl ChoreWheelSpin {
    pub fn new(groups: WheelGroups, geom: WheelGeom) -> ChoreWheelSpin {
        ChoreWheelSpin { groups, geom, phase: SpinPhase::Idle, spin_end: 0, target_deg: 0.0 }
    }
    pub fn phase(&self) -> SpinPhase { self.phase }
    pub fn target_deg(&self) -> f32 { self.target_deg }
    pub fn spin_end(&self) -> i64 { self.spin_end }

    fn label(&self) -> [usize; 2] { [self.groups.label.0, self.groups.label.1] }
    fn all(&self) -> Vec<usize> {
        let mut v = vec![self.groups.segments, self.groups.ring, self.groups.pointer];
        v.extend(self.label());
        v
    }

    /// Arm the spin at `now`: B07 transition (rotate 0→target on the segments) plus the B08–B10
    /// loops (drift on every group, pointer jitter, label pulse). Reduced motion: NO tweens —
    /// the caller paints `result_scene` once and the wheel is already at the target angle.
    pub fn begin(&mut self, drv: &mut AnimDriver, now: i64, count: usize, winner_index: usize, reduced_motion: bool) {
        assert_eq!(self.phase, SpinPhase::Idle, "spin already begun");
        assert!(count >= 2, "the wheel needs at least two eligible people to spin");
        self.target_deg = spin_target_degrees(count, winner_index);
        self.spin_end = now + SPIN_MS;
        if reduced_motion {
            self.phase = SpinPhase::Complete; // web: armWheelSpin → finishWheelSpin directly
            return;
        }
        self.phase = SpinPhase::Spinning;
        let g = self.groups;
        let drift = |i: usize, now: i64| Tween::transform(i, Tfx::scale(1.0), Tfx::scale(DRIFT_SCALE), at(self.geom.wheel_center), now, DRIFT_MS / 2, Easing::EaseInOut).with_pingpong();

        // segments: B07 rotate (own center), then the parent drift composed on top (add order)
        drv.add(Tween::transform(g.segments, Tfx::ID, Tfx::rotate_deg(self.target_deg), Origin::CENTER, now, SPIN_MS, spin_easing()));
        drv.add(drift(g.segments, now));
        drv.add(drift(g.ring, now));
        // label: its own pulse (scale about the label center + true group opacity), then the
        // parent drift — tweens are added inner-to-outer (later add composes on top, CSS parent ∘ child)
        for i in self.label() {
            drv.add(Tween::transform(i, Tfx::scale(1.0), Tfx::scale(LABEL_PULSE_SCALE), at(self.geom.label_center), now, LABEL_MS / 2, Easing::EaseInOut).with_pingpong());
            drv.add(Tween::group_opacity(i, 1.0, LABEL_PULSE_OPACITY, now, LABEL_MS / 2, Easing::EaseInOut).with_pingpong());
            drv.add(drift(i, now));
        }
        // pointer: the steps(2,end) jitter about its tip (transform-origin:50% 0), then parent drift
        drv.add(Tween::transform(g.pointer, Tfx::ID, Tfx { ty: POINTER_Y, rot: POINTER_ROT, ..Tfx::ID }, at(self.geom.pointer_pivot), now, POINTER_MS / 2, Easing::Steps(2, super::easing::Jump::End)).with_pingpong());
        drv.add(drift(g.pointer, now));
    }

    /// The spin is over (call exactly once, at the frame at/after `spin_end()` — the driver's
    /// grid always hits that tick): drop the loops, restore the static geometry in ONE revert
    /// frame (fill:none zero-duration identity tweens, whose damage covers where each group was),
    /// hold the segments at the target angle, and run the B11 label pop.
    pub fn complete(&mut self, drv: &mut AnimDriver, now: i64) {
        assert_eq!(self.phase, SpinPhase::Spinning, "complete without a spinning wheel");
        self.phase = SpinPhase::Complete;
        drv.clear();
        // one-frame revert of every group back to its static placement (prev-bounds damage included)
        for i in self.all() {
            drv.add(Tween::transform(i, Tfx::ID, Tfx::ID, Origin::CENTER, now, 0, Easing::Linear).with_fill(Fill::None));
        }
        // segments keep the result angle (web: the inline rotate(target) stays on the element);
        // static and identity groups keep painting their bounds through the pop — a bounded,
        // correct over-inclusion (the pop damage already covers the wheel disc anyway)
        drv.add(Tween::transform(self.groups.segments, Tfx::rotate_deg(self.target_deg), Tfx::rotate_deg(self.target_deg), Origin::CENTER, now, 0, Easing::Linear));
        // B11 result pop: scale(.9)/opacity .55 → identity, 280 ms ease-out, once (fill: both)
        for i in self.label() {
            drv.add(Tween::transform(i, Tfx::scale(POP_SCALE), Tfx::ID, at(self.geom.label_center), now, POP_MS, Easing::EaseOut).with_fill(Fill::Both));
            drv.add(Tween::group_opacity(i, POP_OPACITY, 1.0, now, POP_MS, Easing::EaseOut).with_fill(Fill::Both));
        }
    }
}

/// The static completion state (what the web renders at `phase:"complete"`): segments rotated to
/// the target, everything else identity. The reduced-motion skip paints exactly this once.
pub fn result_scene(base: &Scene, groups: &WheelGroups, target_deg: f32) -> Scene {
    let mut items: Vec<Arc<Item>> = base.items.clone();
    let seg = &items[groups.segments];
    items[groups.segments] = Arc::new(seg.with_xf(Tfx::rotate_deg(target_deg).matrix(Origin::CENTER, seg.bbox)));
    base.with_items(items)
}

/// Identify the wheel groups and their CSS-box origins directly from a raw display-list dump
/// (the exact `r` rects, which Item keeps only in shadow-padded bbox form; `r` is [x, y, w, h]).
/// Anchors are the two elements the dumper carries an id for — `cwwheel` (the ring/frame box) and
/// `cwwheelsegments` — the other two are anonymous in the dump, so they are found geometrically
/// against the ring: the pointer is the small box centered over the wheel's top edge (the
/// `:before` triangle hangs above the frame), the label the smallest centered square box (the
/// `.cw-wheel-label` disc; `inset:34%` makes it a third of the wheel at the same center), paired
/// with the text item painted immediately after it (the one-group pulse). None if no complete
/// wheel — the wheel only exists in chore-wheel scenes. Open question: have the dumper carry the
/// pseudo/label ids so this can be id-only.
pub fn wheel_from_dl(dl: &serde_json::Value) -> Option<(WheelGroups, WheelGeom)> {
    let items = dl.get("items")?.as_array()?;
    let rect = |it: &serde_json::Value| -> Option<[f32; 4]> {
        let r = it.get("r")?.as_array()?;
        Some([r[0].as_f64()? as f32, r[1].as_f64()? as f32, r[2].as_f64()? as f32, r[3].as_f64()? as f32]) // x, y, w, h
    };
    let kind = |it: &serde_json::Value, want: &str| it.get("k").and_then(|v| v.as_str()) == Some(want);
    let found = |id: &str| -> Option<(usize, [f32; 4])> {
        items.iter().enumerate()
            .find(|(_, it)| it.get("id").and_then(|v| v.as_str()) == Some(id) && kind(it, "b"))
            .and_then(|(i, it)| rect(it).map(|r| (i, r)))
    };
    let (seg, _seg_r) = found("cwwheelsegments")?;
    let (ring, ring_r) = found("cwwheel")?;
    let (rcx, rcy) = (ring_r[0] + ring_r[2] / 2.0, ring_r[1] + ring_r[3] / 2.0);
    let center_of = |r: [f32; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    // pointer: the only box above the wheel, horizontally centered on it, much smaller than it
    let ptrs: Vec<(usize, [f32; 4])> = items.iter().enumerate()
        .filter(|(i, it)| kind(it, "b") && *i != ring && *i != seg)
        .filter_map(|(i, it)| rect(it).map(|r| (i, r)))
        .filter(|(_, r)| r[1] + r[3] <= ring_r[1] + ring_r[3] / 4.0 // bottom in the wheel's top quarter
            && r[1] < ring_r[1] && r[2] < ring_r[2] / 4.0 && r[3] < ring_r[3] / 4.0
            && (center_of(*r).0 - rcx).abs() < 0.5) // horizontally centered on the wheel
        .collect();
    if ptrs.len() != 1 { return None; }
    let (ptr, ptr_r) = ptrs[0];
    // label: smallest square box sharing the wheel's center; its text paints right after the box
    let mut cands: Vec<(usize, f32)> = items.iter().enumerate()
        .filter(|(i, it)| kind(it, "b") && *i != ring && *i != seg)
        .filter_map(|(i, it)| rect(it).map(|r| (i, r)))
        .filter(|(_, r)| (r[2] - r[3]).abs() < 0.1 // square
            && ((center_of(*r)).0 - rcx).abs() < 0.5 && ((center_of(*r)).1 - rcy).abs() < 0.5
            && r[2] < ring_r[2] / 2.0)
        .map(|(i, r)| (i, r[2]))
        .collect();
    cands.sort_by(|a, b| a.1.total_cmp(&b.1));
    let (lb, _) = *cands.first()?;
    let lt = lb + 1;
    if !kind(&items[lt], "t") { return None; } // the pulse is ONE group: box and text adjacent
    let geom = WheelGeom {
        wheel_center: (rcx, rcy),                     // .cw-wheel: transform-origin 50% 50%
        label_center: center_of(rect(&items[lb])?),    // .cw-wheel-label: 50% 50% of its box
        pointer_pivot: (ptr_r[0] + ptr_r[2] / 2.0, ptr_r[1]), // transform-origin:50% 0 (the tip)
    };
    Some((WheelGroups { segments: seg, ring, label: (lb, lt), pointer: ptr }, geom))
}

/// Paint-order index of the first animated wheel group: the backdrop (render/backdrop.rs) caches
/// items[0..from); the wheel's groups all live at or after `from`.
pub fn spin_backdrop_from(g: &WheelGroups) -> usize {
    [g.segments, g.ring, g.label.0, g.pointer].into_iter().min().unwrap()
}

/// The spin's worst-case damage rect: the disc around the wheel centre containing the rotated
/// bounds of every animated group at every spin frame — B07 rotates the segments about their own
/// centre (isometry), B08 drift scales every group about the wheel centre by at most DRIFT_SCALE,
/// B10 pulses the label by scale ≤ 1 about the label centre (shrinks), B09 jitters the pointer
/// about its tip plus a 3 px translate. Damage comes from `scene::mapped_bbox`, which maps the
/// bbox inflated by the group layer MARGIN (8) and adds a 2 px bilinear/AA ring — both folded in.
/// Pass to `Replay::set_backdrop` once per spin so no frame pays a rebuild (1 px float slack left).
pub fn spin_backdrop_rect(scene: &Scene, g: &WheelGroups, geom: &WheelGeom) -> [i32; 4] {
    let (cx, cy) = geom.wheel_center;
    const LAYER_PAD: f32 = 8.0; // render::group::MARGIN (mapped_bbox inflates before mapping)
    const AA_RING: f32 = 2.0;   // render::scene::mapped_bbox post-map pad for sampling taps
    let dist = |x: f32, y: f32| ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
    let pivot_r = |b: [f32; 4], p: (f32, f32)| -> f32 {
        let e = [b[0] - LAYER_PAD, b[1] - LAYER_PAD, b[2] + LAYER_PAD, b[3] + LAYER_PAD];
        [(e[0], e[1]), (e[2], e[1]), (e[0], e[3]), (e[2], e[3])].into_iter()
            .map(|(x, y)| ((x - p.0).powi(2) + (y - p.1).powi(2)).sqrt())
            .fold(0.0f32, f32::max)
    };
    let center = |b: [f32; 4]| ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
    let mut r = 0.0f32;
    let seg_b = scene.items[g.segments].bbox;
    let sp = center(seg_b); // B07: Origin::CENTER of the segments box
    r = r.max(pivot_r(seg_b, sp) + dist(sp.0, sp.1));
    r = r.max(pivot_r(scene.items[g.ring].bbox, (cx, cy))); // ring: drift only
    let lc = geom.label_center;
    for i in [g.label.0, g.label.1] { r = r.max(pivot_r(scene.items[i].bbox, lc) + dist(lc.0, lc.1)); }
    let pp = geom.pointer_pivot;
    r = r.max(pivot_r(scene.items[g.pointer].bbox, pp) + POINTER_Y + dist(pp.0, pp.1));
    r = r * DRIFT_SCALE + AA_RING + 1.0;
    [(cx - r).floor() as i32, (cy - r).floor() as i32, (cx + r).ceil() as i32, (cy + r).ceil() as i32]
}

/// `wheel_from_dl` for a parsed scene: Scene::from_json re-sorts items by stacking key, so raw
/// json indices must be mapped into paint order via each item's content hash (single-item scene
/// trick, same as tests/tween.rs). Fails if the label pair would not stay adjacent after the
/// re-sort — the pulse needs them as one group.
pub fn wheel_groups(dl: &serde_json::Value, scene: &Scene) -> Option<(WheelGroups, WheelGeom)> {
    let (g, geom) = wheel_from_dl(dl)?;
    let items = dl.get("items")?.as_array()?;
    let map = |i: usize| -> Option<usize> {
        let one = Scene::from_json(&serde_json::json!({ "items": [&items[i]] }));
        let h = one.items[0].hash;
        scene.items.iter().position(|it| it.hash == h)
    };
    let (segments, ring, pointer) = (map(g.segments)?, map(g.ring)?, map(g.pointer)?);
    let (lb, lt) = (map(g.label.0)?, map(g.label.1)?);
    if lb + 1 != lt { return None; }
    Some((WheelGroups { segments, ring, label: (lb, lt), pointer }, geom))
}
