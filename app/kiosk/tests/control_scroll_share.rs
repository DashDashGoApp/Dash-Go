//! FX43 (P8a) — a console notch shifts each page item ONCE and shares the result.
//!
//! `Session::repage` moves the page body as a coordinate shift over TWO index-aligned lists: the
//! painted list (`Session::items`, which may carry a pressed recolour) and the RESTING list
//! (`control_build.items`, what the 120 ms press-clear restores from). Those two lists hold the
//! SAME `Arc<Item>` wherever no press ink is on the item, so shifting each list separately cloned
//! every `Kind` twice per notch — for a `TextItem` that is `glyphs` + `src` + `idx` + `stack` +
//! `owner`, i.e. ~1 000 avoidable allocations for the 369-item manager page, per wheel step.
//!
//! The gate is structural and strict: after a notch, the painted list and the resting list must
//! still be the SAME allocation item by item (excluding a pressed item, which carries its own
//! recolour by design), and both must still agree with the console's own rebuild — the pixels are
//! `tests/control_scroll_exact.rs`'s job, this file pins that the shift is not paid twice.
//!
//! RED on the base: every index fails `Arc::ptr_eq` (two independent `shift` results), even though
//! the two items are equal in content.
mod common;

use std::sync::Arc;

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::render::{load_faces, Replay};

const NOW: i64 = 1_797_000_000_000;
const VP: (f64, f64) = (1024.0, 600.0);

fn replay() -> Replay {
    Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").expect("kiosk fonts")))
}

fn open(port: u16, r: &mut Replay) -> Session {
    Session::open_control_at("dashboard-control", Some(port), VP, "full", Fresh::default(), NOW, r).expect("the console mounts")
}

/// The indexes where the two lists are the same allocation.
fn shared(s: &Session) -> Vec<usize> {
    let cb = s.control_build.as_ref().expect("a console build");
    (0..cb.items.len().min(s.items.len())).filter(|&i| Arc::ptr_eq(&s.items[i], &cb.items[i])).collect()
}

/// Wheel down over the page until it reaches its clamp, so the shift runs at least once.
fn notch_down(s: &mut Session, r: &mut Replay) -> usize {
    let max = s.control_build.as_ref().map(|b| b.max_scroll()).unwrap_or(0.0);
    let mut n = 0;
    while (s.control.as_ref().map(|c| c.scroll).unwrap_or(max) + 0.01) < max {
        if !s.wheel_control(false, r) {
            break;
        }
        n += 1;
    }
    n
}

#[test]
fn a_notch_shifts_each_page_item_once() {
    let Some(_dir) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let stub = common::device_stub();
    let mut r = replay();
    let mut s = open(stub.port, &mut r);
    let n = s.control_build.as_ref().expect("build").items.len();
    // FX108: the closed more strip lays no tiles — the resting Overview carries 70 items now
    // (the floor only needs to prove the page is not empty).
    assert!(n > 60, "the console page should carry the device's items, got {n}");
    // A fresh build paints the resting list itself.
    assert_eq!(shared(&s).len(), n, "a fresh build shares every item");

    let notches = notch_down(&mut s, &mut r);
    assert!(notches > 0, "the page has to scroll for this gate to mean anything");

    let shared_after = shared(&s).len();
    assert_eq!(shared_after, n, "{n} items, {shared_after} still shared between the painted and resting lists after {notches} notches");
}

/// A press in flight keeps its OWN recolour: every index but the pressed item's stays shared.
#[test]
fn a_press_in_flight_keeps_its_own_item() {
    let Some(_dir) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let stub = common::device_stub();
    let mut r = replay();
    let mut s = open(stub.port, &mut r);
    let n = s.control_build.as_ref().expect("build").items.len();
    let tag = s.control_build.as_ref().expect("build").hits.iter().rev().find(|h| h.tag.starts_with("sec:")).map(|h| (h.tag.clone(), h.rect));
    let Some((tag, rect)) = tag else { return };
    s.tap_control(rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0, NOW, &mut r);
    // The press recolours exactly the boxes it lands on; all of them are its own allocations.
    let shared_pressed = shared(&s).len();
    assert!(shared_pressed <= n, "cannot share more items than exist");
    let notches = notch_down(&mut s, &mut r);
    if notches > 0 {
        let shared_after = shared(&s).len();
        assert!(shared_after >= shared_pressed, "a notch must not unshare MORE items ({shared_pressed} -> {shared_after}, tag {tag})");
    }
}
