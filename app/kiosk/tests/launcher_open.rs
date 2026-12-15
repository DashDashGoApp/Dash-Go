//! F3g-launcher — the APP LAUNCHER TRIGGER: `Action::AppLauncher` (a tap on
//! `button.cb-launch#cblaunch`) builds the launcher over the frozen 1.5.26 registry, opens it in
//! the overlay slot, and the slot dismisses it on an outside tap and on its own close control.
//!
//! The tap is driven end to end minus X: the launch button is a display-list item, `actions::resolve`
//! turns its owner key into `Action::AppLauncher` exactly as the router's key arrives from a real
//! hit test, and `surfaces::dispatch` is the loop's own seam call (`frame.rs`) — so the build, the
//! rect read-back and the dismiss rules are the production ones.
//!
//! Non-vacuity rides inside the tests: an inside tap AWAY from the close box must NOT dismiss (so
//! `on_tap` is not closing on every inside hit), an OUTSIDE tap must (so the panel rect is not the
//! whole viewport), and the closed slot is asserted byte-identical to the base.
use std::cell::RefCell;
use std::sync::Arc;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::keys::KeyEvent;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture};
use dashgo_kiosk::kiosk::overlay::{compose_over, on_key, on_tap, OverlayKind, OverlaySlot};
use dashgo_kiosk::kiosk::regions;
use dashgo_kiosk::kiosk::surfaces;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{json, Value};

/// The replay, or None when the rig-local fonts are not configured (same posture as kiosk_loop).
fn replay() -> Option<RefCell<Replay>> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(RefCell::new(Replay::new(load_faces(&dir))))
}

fn box_item(owner: &str, r: [f64; 4]) -> Value {
    json!({
        "k": "b", "r": r, "owner": owner, "pos": 0, "op": 1,
        "bw": [0, 0, 0, 0], "rad": [0, 0, 0, 0],
        "bs": ["none", "none", "none", "none"],
        "bc": ["rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)"],
    })
}

/// The dashboard the launcher opens over: the body box plus three plain panel boxes.
fn base_scene() -> Scene {
    let items = vec![
        box_item("html>body[0]", [0.0, 0.0, 1024.0, 600.0]),
        box_item("html>body[0]>div.app[0]", [0.0, 0.0, 1024.0, 600.0]),
        box_item("html>body[0]>div.app[0]>div.cal[0]", [0.0, 0.0, 700.0, 600.0]),
    ];
    Scene::from_json(&json!({ "bodyBg": "rgb(10,10,13)", "items": items }))
}

/// The launcher button as the action table reads it (`boot.js:83 bindTap(cbButton, openAppLauncher)`).
const LAUNCH_KEY: &str = "html>body[0]>div.app[0]>section.has-app-launcher#compliment[0]>button.cb-launch#cblaunch[0]";

fn button_scene() -> Scene {
    Scene::from_json(&json!({
        "bodyBg": "rgb(10,10,13)",
        "items": vec![box_item(LAUNCH_KEY, [700.0, 520.0, 44.0, 44.0])],
    }))
}

/// Resolve the tap on the launch button and run the loop's seam. No style table is handed in: the
/// launcher paints from its own frozen registry + `app-launcher.css` constants, so the surface must
/// open on a `--scene` capture too. Returns the slot (open), the composed scene and the base.
fn open_launcher(rp: &mut Replay) -> (OverlaySlot, Scene, Scene) {
    let z = Zone::load_named("America/Chicago");
    let today = Date::new(2026, 11, 19);
    let data = DashboardData::default();
    let base = base_scene();
    let cur = button_scene();
    let action = actions::resolve(&cur, today, LAUNCH_KEY, TapGesture::Tap).expect("the launch button resolves");
    assert_eq!(action, Action::AppLauncher, "a tap on .cb-launch is the launcher action");
    let mut slot = OverlaySlot::new();
    let mut regs = regions::detect_scene(&base, &[]);
    let line = surfaces::dispatch(&action, &mut slot, &data, &z, today, None, &base, &cur, (1024.0, 600.0), &mut regs, rp);
    assert!(line.is_empty(), "the happy path prints nothing: {line:?}");
    let o = slot.active().expect("the slot is open");
    assert_eq!(o.kind(), OverlayKind::Launcher, "the slot holds a launcher");
    let [x, y, w, h] = o.rect();
    assert!(w > 200.0 && h > 200.0, "a real panel, got {:?}", o.rect());
    assert!(x >= 0.0 && y >= 0.0 && x + w <= 1024.0 && y + h <= 600.0, "the panel is on screen: {:?}", o.rect());
    let composed = compose_over(&base, &slot);
    (slot, composed, base)
}

fn owners(slot: &OverlaySlot) -> Vec<String> {
    slot.active().unwrap().items().iter().filter_map(|i| i.owner.clone()).collect()
}

#[test]
fn a_launcher_tap_opens_the_launcher_above_the_dashboard() {
    let Some(rp) = replay() else { return };
    let (slot, composed, base) = open_launcher(&mut rp.borrow_mut());

    // The dashboard stays first and untouched, item for item (Arc identity: no rebuild, no re-order).
    let n = base.items.len();
    assert_eq!(composed.items.len(), base.items.len() + slot.active().unwrap().items().len());
    assert!(composed.items[..n].iter().zip(&base.items).all(|(a, b)| Arc::ptr_eq(a, b)), "the dashboard underneath is unchanged");

    // Every overlay item hangs off the launcher scrim, and the panel/head/grid are all painted.
    let ov = owners(&slot);
    assert!(ov.iter().all(|o| o.contains("applauncher") || o.contains("app-launcher")), "only launcher items are appended: {ov:?}");
    assert!(ov.iter().any(|o| o.ends_with("section.app-launcher-panel[0]")), "the panel box is built");
    assert!(ov.iter().filter(|o| o.ends_with("button.app-launcher-tile[0]") || o.contains("button.app-launcher-tile[")).count() >= 9, "the frozen registry's nine tiles are built");
    assert!(ov.iter().any(|o| o.contains("~t0") && o.contains("h2")), "the head title run is built");

    // The surface paints ON TOP: its items are the tail of the composed list, in the slot's order.
    let items = slot.active().unwrap().items();
    assert!(composed.items[n..].iter().zip(items).all(|(a, b)| Arc::ptr_eq(a, b)), "the tail is the overlay, in paint order");
    let tail_has_panel = composed.items[n..].iter().any(|i| i.owner.as_deref().is_some_and(|o| o.ends_with("section.app-launcher-panel[0]")));
    assert!(tail_has_panel, "the panel is above the dashboard");

    // The slot's tap-outside rect is the panel item's own painted box (read back, never guessed).
    let [px, py, pw, ph] = slot.active().unwrap().rect();
    let panel = composed.items[n..].iter().find(|i| i.owner.as_deref().is_some_and(|o| o.ends_with("section.app-launcher-panel[0]"))).expect("panel");
    let [x0, y0, x1, y1] = panel.bbox;
    assert!((px - x0 as f64).abs() < 0.01 && (py - y0 as f64).abs() < 0.01, "panel origin from the item: {px},{py} vs {x0},{y0}");
    assert!((pw - (x1 - x0) as f64).abs() < 0.01 && (ph - (y1 - y0) as f64).abs() < 0.01, "panel size from the item");

    // The dismiss control is the close button's own box, strictly inside the panel.
    let c = slot.active().unwrap().dismiss().expect("applauncherclose box");
    assert!(c[2] > 0.0 && c[3] > 0.0, "a real close box: {c:?}");
    assert!(c[0] >= px && c[1] >= py && c[0] + c[2] <= px + pw && c[1] + c[3] <= py + ph, "the close button sits inside the panel");
}

#[test]
fn an_outside_tap_closes_and_the_frame_returns_to_the_base() {
    let Some(rp) = replay() else { return };
    let (mut slot, _, base) = open_launcher(&mut rp.borrow_mut());
    assert!(on_tap(&mut slot, 2.0, 2.0), "a tap on the scrim is consumed (the dashboard never sees it)");
    assert!(!slot.is_open(), "the outside tap dismissed the launcher");
    // The fold witness: closed, the slot composes to the base frame byte for byte.
    assert!(compose_over(&base, &slot).same_as(&base), "back to the base frame, byte for byte");
}

#[test]
fn inside_taps_are_consumed_and_the_close_control_dismisses() {
    let Some(rp) = replay() else { return };
    let (mut slot, _, _) = open_launcher(&mut rp.borrow_mut());
    let [x, y, w, h] = slot.active().unwrap().rect();
    let close = slot.active().unwrap().dismiss().expect("applauncherclose box");
    // NON-VACUITY: an inside tap away from the close box is swallowed and keeps the surface up.
    for (px, py) in [(x + w / 2.0, y + h / 2.0), (x + 4.0, y + h - 4.0)] {
        assert!(on_tap(&mut slot, px, py), "an inside tap is consumed at {px},{py}");
        assert!(slot.is_open(), "an inside tap must not dismiss at {px},{py}");
    }
    let (cx, cy) = (close[0] + close[2] / 2.0, close[1] + close[3] / 2.0);
    assert!(on_tap(&mut slot, cx, cy), "the close tap is consumed");
    assert!(!slot.is_open(), "a tap on .app-launcher-close dismisses the launcher");
}

#[test]
fn escape_closes_the_launcher() {
    let Some(rp) = replay() else { return };
    let (mut slot, _, base) = open_launcher(&mut rp.borrow_mut());
    let esc = InputEvent::Key { key: KeyEvent::synthetic("Escape"), down: true };
    assert!(on_key(&mut slot, &esc), "Escape is consumed while the launcher is open");
    assert!(!slot.is_open());
    assert!(compose_over(&base, &slot).same_as(&base));
}

/// The PIXELS, not just the lists: painting the composed scene really puts the surface over the
/// dashboard (the loop's open path is `compose_over` + a full damage repaint), and painting the
/// CLOSED slot's compose reproduces the base frame byte for byte (the fold witness at raster level).
#[test]
fn the_composed_scene_paints_the_launcher_over_the_dashboard() {
    let Some(rp) = replay() else { return };
    let (mut slot, composed, base) = open_launcher(&mut rp.borrow_mut());
    let [px, py, pw, ph] = slot.active().unwrap().rect();
    let mut rp = rp.borrow_mut();

    rp.paint(&base);
    let under = rp.pm.data().to_vec();
    rp.paint(&composed);
    let over = rp.pm.data().to_vec();
    let stride = rp.pm.width() as usize * 4;
    let mut changed = 0usize;
    for y in (py as usize + 2)..((py + ph) as usize - 2) {
        for x in (px as usize + 2)..((px + pw) as usize - 2) {
            let o = y * stride + x * 4;
            if under[o..o + 3] != over[o..o + 3] { changed += 1; }
        }
    }
    let area = ((pw as usize - 4) * (ph as usize - 4)).max(1);
    assert!(changed * 100 > area, "the launcher panel repaints its own area: {changed}/{area} px changed");

    // Closed slot, same paint: the frame is the base frame, pixel for pixel.
    slot.close();
    rp.paint(&compose_over(&base, &slot));
    assert!(rp.pm.data() == under.as_slice(), "a closed slot paints the base frame byte for byte");
}

/// The CALLER, not the function: `frame.rs` has exactly one action-seam call and it is this
/// module's — a behavioural test that calls `surfaces::dispatch` itself cannot see a caller that
/// reverts to `daypop::dispatch` (where `AppLauncher` is only an emitted line).
#[test]
fn the_frame_loop_routes_every_action_through_surfaces() {
    let src = include_str!("../src/kiosk/frame.rs");
    let calls: Vec<&str> = src.lines().filter(|l| l.contains("::dispatch(&a") || l.contains("::dispatch_app(&a")).collect();
    assert_eq!(calls.len(), 1, "one action seam in the loop: {calls:?}");
    // F22a: the loop calls `dispatch_app` (the same seam plus the open-app slot and control port).
    assert!(calls[0].contains("surfaces::dispatch"), "the loop must call surfaces::dispatch[_app], got: {}", calls[0].trim());
}
