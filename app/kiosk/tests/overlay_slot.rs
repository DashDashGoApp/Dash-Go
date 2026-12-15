//! F3g-overlay — the overlay SLOT: compose a surface over the base scene, dismiss on a tap outside
//! its panel or on Escape.
//!
//! The slot is a pure state holder: the caller opens it with an ALREADY-BUILT surface (items + panel
//! rect). These tests therefore build scenes from display-list JSON (`Scene::from_json`) instead of
//! running `scene_build` — the slot never looks inside an item.
//!
//! Non-vacuity: `prepended_fails_the_order_gate` runs the same order predicate on a scene that paints
//! the overlay BEFORE the base, and must see it fail. Without that, `order_ok` could be reading a
//! constant and every "the overlay paints on top" test above would be green for free.
use std::sync::Arc;

use dashgo_kiosk::input::keys::KeyEvent;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::overlay::{Overlay, OverlayKind, OverlaySlot, compose_over, on_key, on_tap};
use dashgo_kiosk::render::{Item, Scene};
use serde_json::{json, Value};

/// A synthetic dashboard display list: `n` opaque boxes, owners `<tag>#<i>`, in list order.
fn scene(n: usize, tag: &str) -> Scene {
    let items: Vec<Value> = (0..n)
        .map(|i| {
            json!({
                "k": "b",
                "r": [10.0 + i as f64, 10.0, 50.0, 20.0],
                "owner": format!("{tag}#{i}"),
                "pos": i,
                "op": 1,
                "bw": [0, 0, 0, 0],
                "rad": [0, 0, 0, 0],
                "bs": ["none", "none", "none", "none"],
                "bc": ["rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)"],
            })
        })
        .collect();
    Scene::from_json(&json!({ "bodyBg": "rgb(10,10,13)", "items": items }))
}

/// The panel rect every test uses (screen space, `[x, y, w, h]`).
const PANEL: [f64; 4] = [100.0, 100.0, 400.0, 300.0];

/// A built surface of `n` items plus its own copy of the list, for the assertions.
fn surface(kind: OverlayKind, n: usize, tag: &str) -> (Overlay, Vec<Arc<Item>>) {
    let s = scene(n, tag);
    (Overlay::new(kind, s.items.clone(), PANEL), s.items)
}

fn owners(s: &Scene) -> Vec<Option<String>> {
    s.items.iter().map(|i| i.owner.clone()).collect()
}

/// The gate: `c` is exactly the base's items in order, then exactly the surface's items in order.
/// Identity (`Arc::ptr_eq`) — not just equal owners — so a re-order or a clone-and-rewrite fails.
fn order_ok(c: &Scene, base: &Scene, ov: &[Arc<Item>]) -> bool {
    c.items.len() == base.items.len() + ov.len()
        && c.items[..base.items.len()].iter().zip(&base.items).all(|(a, b)| Arc::ptr_eq(a, b))
        && c.items[base.items.len()..].iter().zip(ov).all(|(a, b)| Arc::ptr_eq(a, b))
}

#[test]
fn closed_slot_returns_the_base_scene_unchanged() {
    let base = scene(5, "dash");
    let slot = OverlaySlot::new();
    assert!(!slot.is_open());
    assert!(slot.active().is_none());

    let out = compose_over(&base, &slot);
    // The regression gate: same count, same owners, same order (same Arcs).
    assert_eq!(out.items.len(), base.items.len());
    assert_eq!(owners(&out), owners(&base));
    assert!(out.items.iter().zip(&base.items).all(|(a, b)| Arc::ptr_eq(a, b)));
    assert!(out.same_as(&base));
}

#[test]
fn each_kind_paints_after_the_base() {
    let base = scene(5, "dash");
    let (bx, by) = (base.items.len(), &base);
    for (kind, tag) in [(OverlayKind::DayPopup, "pop"), (OverlayKind::Launcher, "launch"), (OverlayKind::Osk, "osk")] {
        let mut slot = OverlaySlot::new();
        let (o, ov) = surface(kind, 3, tag);
        assert_eq!(o.kind(), kind);
        assert_eq!(o.rect(), PANEL);
        slot.open(o);
        assert!(slot.is_open());

        let out = compose_over(&base, &slot);
        assert_eq!(out.items.len(), by.items.len() + ov.len(), "{tag}: base + overlay item count");
        assert!(order_ok(&out, by, &ov), "{tag}: base items first, then the surface's, in order");
        // ... and the surface's LAST item really sits behind the base's LAST item in paint order.
        let last_ov = out.items.last().expect("composed").owner.clone();
        let last_base = out.items[bx - 1].owner.clone();
        assert_eq!(last_ov, Some(format!("{tag}#2")));
        assert_eq!(last_base, Some("dash#4".to_string()));
        assert_eq!(out.items[bx].owner, Some(format!("{tag}#0")), "{tag}: overlay starts right after the base");
    }
}

#[test]
fn tap_outside_closes_and_is_consumed() {
    let mut slot = OverlaySlot::new();
    slot.open(surface(OverlayKind::Launcher, 2, "launch").0);
    // Outside the panel (right of it): closes, consumed.
    assert!(on_tap(&mut slot, 900.0, 500.0));
    assert!(!slot.is_open());
    // A closed slot consumes nothing and leaves the slot closed.
    assert!(!on_tap(&mut slot, 900.0, 500.0));
    assert!(!slot.is_open());
}

#[test]
fn tap_inside_is_consumed_but_keeps_the_surface_open() {
    let mut slot = OverlaySlot::new();
    slot.open(surface(OverlayKind::DayPopup, 2, "pop").0);
    let [x, y, w, h] = PANEL;
    for (px, py) in [(x + 1.0, y + 1.0), (x + w / 2.0, y + h / 2.0), (x + w - 0.5, y + h - 0.5)] {
        assert!(on_tap(&mut slot, px, py), "inside tap is consumed at {px},{py}");
        assert!(slot.is_open(), "inside tap must not close at {px},{py}");
    }
    // The far edge is outside the half-open rect, like every other rect test in the kiosk.
    assert!(on_tap(&mut slot, x + w, y + h / 2.0));
    assert!(!slot.is_open());
}

#[test]
fn escape_closes_and_other_keys_do_not() {
    let mut slot = OverlaySlot::new();
    let esc = InputEvent::Key { key: KeyEvent::synthetic("Escape"), down: true };
    // Closed: Escape is not consumed and nothing changes.
    assert!(!on_key(&mut slot, &esc));
    assert!(!slot.is_open());

    slot.open(surface(OverlayKind::Osk, 2, "osk").0);
    for other in ["a", "Enter", "Backspace", "Tab"] {
        let ev = InputEvent::Key { key: KeyEvent::synthetic(other), down: true };
        assert!(!on_key(&mut slot, &ev), "{other} is not the overlay's key");
        assert!(slot.is_open(), "{other} must not close the surface");
    }
    // A non-key event is ignored too.
    assert!(!on_key(&mut slot, &InputEvent::PointerDown { button: 1, x: 120.0, y: 120.0, t_ms: 0 }));
    assert!(slot.is_open());

    assert!(on_key(&mut slot, &esc), "Escape closes an open surface");
    assert!(!slot.is_open());
}

#[test]
fn prepended_fails_the_order_gate() {
    let base = scene(5, "dash");
    let (o, ov) = surface(OverlayKind::DayPopup, 3, "pop");
    let mut slot = OverlaySlot::new();
    slot.open(o);
    assert!(order_ok(&compose_over(&base, &slot), &base, &ov), "the real compose paints over the base");

    // MUTATION: the surface's items before the base's — the gate must reject it.
    let mut pre: Vec<Arc<Item>> = ov.clone();
    pre.extend(base.items.iter().cloned());
    let bad = base.with_items(pre);
    assert_eq!(bad.items.len(), base.items.len() + ov.len(), "same count ...");
    assert!(!order_ok(&bad, &base, &ov), "... but the order gate must fail");
    assert_eq!(bad.items.last().and_then(|i| i.owner.clone()), Some("dash#4".to_string()));
    assert_ne!(bad.items.last().and_then(|i| i.owner.clone()), ov.last().and_then(|i| i.owner.clone()));
}
