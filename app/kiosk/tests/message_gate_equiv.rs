//! FX42-2 — the fit gate may judge lazily, but the PICK SEQUENCE may not move.
//!
//! The old rotation warmed the gate over the entire pool (`FitGate::warm` = one `lane_plan` per
//! entry, every rotation); the new one judges a candidate when `pick_next` offers it. The verdict
//! is a pure function of `(text, priority, lane box, tier, multiplier, face)`, so the two must
//! agree on every draw — and the painted items for a pick must be the plan the verdict produced
//! (`Lane::items_from_plan`) rather than a second planner run.
//!
//! `compare_replay` drives both gates in LOCKSTEP over the rotation loop's own shape (the pool
//! rebuilt per step exactly as `Rotator::rotate` does, one seeded `PickRng` per side, the same
//! injected clock and 46 s turns) for 200 steps x three seeds x both ladder multipliers (1.00
//! default, 1.08 at `messageTextSize: 1`), asserting per step: the chosen key, the whole
//! `PickTrace` (draws bit-exact, candidates, weights bit-exact, chosen index, attempts, fallback
//! flag, dropped keys), the persisted rotation document, and the `(hash, bbox)` of every painted
//! lane item.
use std::path::PathBuf;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::default_builtins;
use dashgo_kiosk::kiosk::msgfit::{FitGate, LaneGate};
use dashgo_kiosk::kiosk::msglane::Lane;
use dashgo_kiosk::kiosk::{LiveScene, SceneSource};
use dashgo_kiosk::messages::pick::Readable;
use dashgo_kiosk::messages::{assemble_comp_list, eligible_pool, PickRng, PoolPayloads, RotationState};
use dashgo_kiosk::render::{Replay, load_faces};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed_calendar::sb_fit;
use serde_json::{Value, json};

const T0: i64 = 1_781_000_000_000;
const TURN_MS: i64 = 46_000;
/// Steps per replay: long enough for the 50-entry history window and the 24-pick cooldown to
/// wrap several times.
const STEPS: usize = 200;
/// The device message that the lane calls unreadable (the gate's drop + fallback paths).
const XLONG: &str = "A synthetic compliment long enough to need a size under the readable two-line floor so the planner calls it unreadable, which is what the device message did";

fn fonts() -> Option<String> {
    match std::env::var("DASHGO_KIOSK_FONTS") {
        Ok(f) => Some(f),
        Err(_) => {
            eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
            None
        }
    }
}

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual")
}

fn zone() -> Zone {
    Zone::try_load_named("America/Chicago").expect("tz")
}

fn lane_at(vp: (u32, u32)) -> (Lane, [f64; 2]) {
    let mut src = LiveScene::load(vp, &fixtures()).expect("live scene source");
    let (sc, _) = src.build(&DashboardData::default(), T0);
    let tier = sb_fit(vp.0 as f64, vp.1 as f64);
    let lane = Lane::detect_scene(&sc, &tier).expect("the builder produces the compliment lane");
    let (w, h) = ((lane.rect[2] - lane.rect[0]) as f64, (lane.rect[3] - lane.rect[1]) as f64);
    (lane, [w, h])
}

/// The 248 catalog texts as a `compliments.json` of custom messages (the pool a device draws
/// from: the native kiosk's built-in list is always empty, `rotator.rs`), plus `extra`.
fn pool_doc(extra: &[&str]) -> Value {
    let mut msgs: Vec<Value> = default_builtins::ENTRIES
        .iter()
        .map(|e| {
            let v: Value = serde_json::from_str(e).expect("catalog row");
            json!({ "text": v["text"], "origin": "custom" })
        })
        .collect();
    for t in extra {
        msgs.push(json!({ "text": t, "origin": "custom" }));
    }
    json!({ "total": msgs.len(), "messages": msgs })
}

fn comp_of(doc: &Value) -> Vec<Value> {
    assemble_comp_list(
        &PoolPayloads { compliments: doc, message_cache: &json!({ "items": [] }), temp_messages: &json!([]), scheduled_messages: &json!([]) },
        &Value::Array(vec![]),
        T0 as f64,
        &zone(),
    )
}

/// The painted items of a lane as the pixel-relevant identity: content hash + bbox bits.
fn painted(l: &[std::sync::Arc<dashgo_kiosk::render::Item>]) -> Vec<(u64, [u32; 4])> {
    l.iter().map(|it| (it.hash, it.bbox.map(f32::to_bits))).collect()
}

/// One side of the lockstep replay.
struct Agent {
    state: RotationState,
    rng: PickRng,
    gate: FitGate,
}

/// Replay the rotation loop's pick step 200 times down BOTH gates and compare everything.
/// Returns the lazy gate (for the judgement-count assertions) and the pick sequence.
fn compare_replay(rp: &mut Replay, lane: &Lane, comp: &[Value], mult: f64, seed: u32) -> (Vec<String>, u64, u64, u64) {
    let mut e = Agent { state: RotationState::empty(), rng: PickRng::new(seed), gate: FitGate::new() };
    let mut l = Agent { state: RotationState::empty(), rng: PickRng::new(seed), gate: FitGate::new() };
    let mut eager_judged = 0u64;
    let mut first_lazy = 0u64;
    // the catalog's `when`/holiday selectors make the eligible pool size vary by hour
    let mut seen = 0u64;
    let mut first_eager = 0u64;
    let mut picks = Vec::new();
    for step in 0..STEPS {
        let now = (T0 + step as i64 * TURN_MS) as f64;
        let pool = eligible_pool(comp, &Value::Array(vec![]), &[], now, &zone());
        assert!(!pool.is_empty(), "step {step}: the pool must never be empty");
        seen += pool.len() as u64;

        // OLD: warm every entry, then draw against the warmed memo.
        e.gate.warm(rp, lane, &pool, mult);
        eager_judged = e.gate.judged();
        let old = dashgo_kiosk::messages::pick_next(&mut e.state, &pool, now, &mut e.rng, &mut e.gate);

        // NEW: judge on offer.
        let before = l.gate.judged();
        let new = {
            let mut g = LaneGate::new(&mut *rp, lane, mult, &l.gate);
            dashgo_kiosk::messages::pick_next(&mut l.state, &pool, now, &mut l.rng, &mut g)
        };
        if step == 0 {
            first_lazy = l.gate.judged() - before;
            first_eager = eager_judged;
        }

        let ctx = format!("seed {seed} x{mult} step {step}");
        assert_eq!(new.choice.as_ref().map(|c| c.key.clone()), old.choice.as_ref().map(|c| c.key.clone()), "{ctx}: chosen key");
        assert_eq!(new.trace.candidates, old.trace.candidates, "{ctx}: candidate list");
        assert_eq!(new.trace.chosen_index, old.trace.chosen_index, "{ctx}: chosen index");
        assert_eq!(new.trace.attempts, old.trace.attempts, "{ctx}: attempts");
        assert_eq!(new.trace.used_fallback, old.trace.used_fallback, "{ctx}: fallback flag");
        assert_eq!(new.trace.dropped, old.trace.dropped, "{ctx}: dropped keys");
        assert_eq!(new.trace.draws.len(), old.trace.draws.len(), "{ctx}: draw count");
        for (i, (a, b)) in new.trace.draws.iter().zip(old.trace.draws.iter()).enumerate() {
            assert_eq!(a.to_bits(), b.to_bits(), "{ctx}: draw[{i}]");
        }
        assert_eq!(new.trace.weights.len(), old.trace.weights.len(), "{ctx}: weight count");
        for (i, (a, b)) in new.trace.weights.iter().zip(old.trace.weights.iter()).enumerate() {
            assert_eq!(a.to_bits(), b.to_bits(), "{ctx}: weight[{i}]");
        }
        assert_eq!(l.state.to_rotation_json(), e.state.to_rotation_json(), "{ctx}: persisted history");
        assert_eq!(l.state.to_prefs_json(), e.state.to_prefs_json(), "{ctx}: persisted prefs");
        assert_eq!(l.state.unreadable, e.state.unreadable, "{ctx}: COMP_UNREADABLE");

        // the painted items: the memoised plan vs the planner's own second run
        if let Some(item) = new.choice.as_ref() {
            let memo = match l.gate.plan(&item.text, item.priority) {
                Some(Some(plan)) => painted(&lane.items_from_plan(plan)),
                other => {
                    assert!(other.is_some(), "{ctx}: the picked item was never judged");
                    painted(&lane.items_plan(rp, &item.text, item.priority, mult))
                }
            };
            let direct = painted(&lane.items_plan(rp, &item.text, item.priority, mult));
            assert_eq!(memo, direct, "{ctx}: painted items");
            picks.push(item.text.clone());
        }
    }
    let lazy_judged = l.gate.judged();
    // both gates memoise across rotations, so they converge on the same distinct verdict set;
    // the difference is WHERE the work happens (all of it in rotation #1) and how many memo
    // lookups each rotation pays.
    assert!(eager_judged >= STEPS as u64, "the eager path judged {eager_judged} distinct texts over {STEPS} rotations");
    assert!(lazy_judged <= eager_judged, "the lazy gate ran the planner more often than the eager one ({lazy_judged} vs {eager_judged})");
    assert!(seen > (STEPS as u64) * 200, "each rotation offers the whole pool ({seen} entries over {STEPS} rotations)");
    (picks, lazy_judged, first_lazy, first_eager)
}

#[test]
fn the_lazy_gate_picks_exactly_what_the_eager_gate_picked() {
    let Some(fdir) = fonts() else { return };
    let (lane, _) = lane_at((1920, 1080));
    let mut rp = Replay::new(load_faces(&fdir));
    let comp = comp_of(&pool_doc(&[XLONG]));
    let mut runs = 0;
    for mult in [1.0f64, 1.08] {
        for seed in [1u32, 7, 0xDEAD_BEEF] {
            let (picks, lazy_judged, first, first_eager) = compare_replay(&mut rp, &lane, &comp, mult, seed);
            assert_eq!(picks.len(), STEPS);
            assert!(lazy_judged <= 250, "x{mult} seed {seed}: the lazy gate ran the planner {lazy_judged} times for {STEPS} rotations");
            assert!(first <= 6, "x{mult} seed {seed}: the first rotation judged {first} items");
            // the boot stall the old path paid: the whole pool fitted before the first draw
            assert!(first_eager >= 240, "x{mult} seed {seed}: the eager first rotation judged only {first_eager}");
            println!("seed {seed} x{mult}: first rotation eager={first_eager} lazy={first} planner runs; {STEPS} rotations lazy total={lazy_judged}");
            runs += 1;
        }
    }
    assert_eq!(runs, 6, "both multipliers x three seeds");
}

/// The verdicts themselves, item by item, over the whole catalog at both viewports: asking the
/// lazy gate one item at a time must answer exactly what a warm-all pass answered — and the plan
/// it memoises for the paint must be the planner's own answer.
#[test]
fn every_catalog_verdict_matches_the_eager_pass() {
    let Some(fdir) = fonts() else { return };
    let mut rp = Replay::new(load_faces(&fdir));
    let comp = comp_of(&pool_doc(&[]));
    for vp in [(1920u32, 1080u32), (1024, 600)] {
        let (lane, [w, h]) = lane_at(vp);
        for mult in [1.0f64, 1.08] {
            let pool = eligible_pool(&comp, &Value::Array(vec![]), &[], T0 as f64, &zone());
            let mut eager = FitGate::new();
            eager.warm(&mut rp, &lane, &pool, mult);
            let lazy = FitGate::new();
            for it in &pool {
                let want = eager.readable(it);
                let got = lazy.judge(&mut rp, &lane, &it.text, it.priority, mult);
                assert_eq!(got, want, "{vp:?} x{mult} {:?}: verdict", it.text);
                let direct = dashgo_kiosk::scene_build::msgtext::lane_plan(&mut rp, &it.text, &lane.face, w, h, it.priority, mult);
                assert_eq!(lazy.plan(&it.text, it.priority), Some(direct), "{vp:?} x{mult} {:?}: memoised plan", it.text);
            }
            assert_eq!(lazy.judged(), pool.len() as u64, "each item judged exactly once");
        }
    }
}

/// The painted items for a pick come from the verdict's plan and are the items `items_plan`
/// would build by re-running the planner — the pixel-identity half of the change.
#[test]
fn the_painted_items_are_the_verdict_plan() {
    let Some(fdir) = fonts() else { return };
    let mut rp = Replay::new(load_faces(&fdir));
    let (lane, [w, h]) = lane_at((1920, 1080));
    let gate = FitGate::new();
    for mult in [1.0f64, 1.08] {
        for text in [
            "You make hard days feel lighter just by showing up the way you always do, and everyone around you notices it.",
            "Nicely done",
            XLONG,
        ] {
            let ok = gate.judge(&mut rp, &lane, text, false, mult);
            assert_eq!(ok, dashgo_kiosk::scene_build::msgtext::lane_plan(&mut rp, text, &lane.face, w, h, false, mult).is_some());
            match gate.plan(text, false) {
                Some(Some(plan)) => {
                    let memo = painted(&lane.items_from_plan(plan));
                    let direct = painted(&lane.items_plan(&mut rp, text, false, mult));
                    assert_eq!(memo, direct, "x{mult} {text:?}: the reused plan paints different items");
                    assert_eq!(memo.len(), 2, "the lane always emits its fixed slot pair");
                }
                Some(None) => {
                    // unreadable: the lane keeps the legacy wrap, exactly as `items_plan` does
                    let a = painted(&lane.items_plan(&mut rp, text, false, mult));
                    let b = painted(&lane.items(&mut rp, text));
                    assert_eq!(a, b, "x{mult} {text:?}: the unreadable fallback must not move");
                }
                None => panic!("x{mult} {text:?}: judged but not memoised"),
            }
        }
    }
}

/// The contract the brief names: an unchanged pool state does no extra planner work. One message
/// matched by the cooldown still draws 50 times, on ONE planner run.
#[test]
fn a_repeated_item_is_judged_once() {
    let Some(fdir) = fonts() else { return };
    let mut rp = Replay::new(load_faces(&fdir));
    let (lane, _) = lane_at((1920, 1080));
    let comp = comp_of(&pool_doc(&["One single message."]));
    let mut state = RotationState::empty();
    let mut rng = PickRng::new(3);
    let gate = FitGate::new();
    let text = "One single message.";
    let one: Vec<Value> = comp.iter().filter(|c| c["text"] == text).cloned().collect();
    assert_eq!(one.len(), 1, "the one-message pool");
    for step in 0..50 {
        let now = (T0 + step as i64 * TURN_MS) as f64;
        let pool = eligible_pool(&one, &Value::Array(vec![]), &[], now, &zone());
        let mut g = LaneGate::new(&mut rp, &lane, 1.0, &gate);
        let o = dashgo_kiosk::messages::pick_next(&mut state, &pool, now, &mut rng, &mut g);
        assert!(o.choice.is_some(), "step {step}");
    }
    assert_eq!(gate.judged(), 1, "50 rotations of one message = one planner run");
}
