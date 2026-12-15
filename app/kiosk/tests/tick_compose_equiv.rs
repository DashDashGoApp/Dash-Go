//! FX11 gate — the clock-tick fast path must present EXACTLY what the full compose presents.
//!
//! `frame_compose::clock_tick` edits the live presented scene in place instead of recomposing:
//! the clock item in place, the seconds/AM-PM tail, and (when a lane exists) the message splice.
//! This test drives a base scene through several ticks and, at every tick, compares the edited
//! scene item-for-item (content hash, paint order) against `compose_over(&compose(..), &closed)`
//! — the very call the slow path runs. A divergence in order, in the secs/ap tail, or in the
//! opacity pass fails here, not on the device.

use std::sync::Arc;

use dashgo_kiosk::kiosk::frame_compose::{TickCache, clock_tick};
use dashgo_kiosk::kiosk::overlay::{compose, compose_over, OverlaySlot};
use dashgo_kiosk::kiosk::regions::Clock;
use dashgo_kiosk::render::Scene;
use serde_json::json;

fn base_scene() -> Scene {
    // Three representative items: a plain box, the `span.hm` text run the Clock detects, and a
    // snapback button item that starts at op 1.0 — the away pass must have flattened it to 0.0
    // in BOTH paths for the scenes to agree (an unapplied opacity pass would show as a hash gap).
    Scene::from_json(&json!({ "bodyBg": "rgb(10,10,13)", "items": [
        { "k": "b", "op": 1.0, "pos": 1, "r": [100.0, 100.0, 60.0, 20.0], "rad": [0.0, 0.0, 0.0, 0.0],
          "bg": "rgb(255,0,0)", "bw": [0.0, 0.0, 0.0, 0.0], "bs": ["none", "none", "none", "none"],
          "bc": ["rgba(0,0,0,0)", "rgba(0,0,0,0)", "rgba(0,0,0,0)", "rgba(0,0,0,0)"], "owner": "plain:box" },
        { "k": "t", "op": 1.0, "pos": 1, "ff": "dm mono", "fw": "700", "fs": 34.0, "ls": 0.0,
          "c": "rgb(255,255,255)", "owner": "clock:span.hm",
          "g": [["7", 10.0, 10.0, 20.0, 40.0], [":", 30.0, 10.0, 20.0, 40.0], ["3", 50.0, 10.0, 20.0, 40.0],
                ["0", 70.0, 10.0, 20.0, 40.0], [" ", 90.0, 10.0, 10.0, 40.0], ["P", 100.0, 10.0, 20.0, 40.0],
                ["M", 120.0, 10.0, 20.0, 40.0]] },
        { "k": "b", "op": 1.0, "pos": 2, "r": [10.0, 500.0, 40.0, 40.0], "rad": [0.0, 0.0, 0.0, 0.0],
          "bg": "rgb(0,255,0)", "bw": [0.0, 0.0, 0.0, 0.0], "bs": ["none", "none", "none", "none"],
          "bc": ["rgba(0,0,0,0)", "rgba(0,0,0,0)", "rgba(0,0,0,0)", "rgba(0,0,0,0)"],
          "owner": "button.show#snapback~t1" },
    ] }))
}

fn hm_clock(sc: &Scene) -> Clock {
    Clock::detect_scene(sc).expect("the base scene carries a span.hm run")
}

#[test]
fn tick_edits_reproduce_the_full_compose() {
    let base = base_scene();
    let clock = hm_clock(&base);
    let ov = OverlaySlot::new();
    let mut tc = TickCache::default();

    // The first presented scene comes from the FULL path; the cache remembers it.
    let mut cur = compose_over(&compose(&base, &[], Some(&clock), "7:30", "41", "PM", &[], None), &ov);
    tc.note_compose(&cur, &base, &ov);
    let ptr_before = cur.items.as_ptr() as usize;

    // Ten ticks: every minute/second/AM-PM combination the fast path will really meet.
    let cases = [
        ("7:30", "42", "PM"), ("7:31", "00", "PM"), ("12:05", "59", "AM"), ("8:00", "", ""),
        ("11:59", "58", "PM"), ("7:30", "41", "PM"), ("7:30", "41", "X"), ("9:15", "33", "AM"),
        ("1:01", "01", "AM"), ("12:12", "12", "PM"),
    ];
    for (i, (t, s, a)) in cases.iter().enumerate() {
        let expected = compose_over(&compose(&base, &[], Some(&clock), t, s, a, &[], None), &ov);
        assert!(clock_tick(&mut tc, &mut cur, &base, Some(&clock), t, s, a, &[], None, &ov),
            "tick {i} ({t} {s} {a}) fell back to the slow path");
        assert_eq!(cur.items.len(), expected.items.len(), "tick {i} length diverged");
        for (j, (got, want)) in cur.items.iter().zip(&expected.items).enumerate() {
            assert_eq!(got.hash, want.hash, "tick {i} item {j} diverged (got op={} want op={})", got.opacity(), want.opacity());
        }
        assert_eq!(cur.items.as_ptr() as usize, ptr_before, "tick {i} reallocated the live vector");
    }
}

#[test]
fn staleness_falls_back_instead_of_presenting_a_stale_scene() {
    let base = base_scene();
    let clock = hm_clock(&base);
    let ov = OverlaySlot::new();
    let mut tc = TickCache::default();
    let mut cur = compose_over(&compose(&base, &[], Some(&clock), "7:30", "41", "PM", &[], None), &ov);
    tc.note_compose(&cur, &base, &ov);

    // A REBUILT base (new buffer) must force the slow path.
    let base2 = base_scene();
    assert!(!clock_tick(&mut tc, &mut cur, &base2, Some(&clock), "7:30", "42", "PM", &[], None, &ov));

    // A scene whose vector is shorter than the remembered base (a surface was folded in) likewise.
    let shrunk = base.with_items(cur.items[..2].to_vec());
    let mut cur2 = shrunk;
    assert!(!clock_tick(&mut tc, &mut cur2, &base, Some(&clock), "7:30", "42", "PM", &[], None, &ov));

    // No clock region: not our fast path's job.
    assert!(!clock_tick(&mut tc, &mut cur, &base, None, "7:30", "42", "PM", &[], None, &ov));

    // A stale item at the clock index (scene replaced wholesale by another full compose without
    // a note): the in-place edit still reproduces the full compose, so the note is what keeps the
    // cache honest — re-noting with the new base revives the fast path.
    let mut cur3 = compose_over(&compose(&base, &[], Some(&clock), "7:30", "41", "PM", &[], None), &ov);
    tc.note_compose(&cur3, &base, &ov);
    let lane_items: Vec<Arc<dashgo_kiosk::render::Item>> = Vec::new();
    assert!(clock_tick(&mut tc, &mut cur3, &base, Some(&clock), "7:31", "00", "PM", &lane_items, None, &ov));
}
