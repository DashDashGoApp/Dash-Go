//! F8-apptap — a LAUNCHER TILE tap dispatches `AppOpen(id)`: the launcher closes and the app's
//! shell opens in its place (`launchDashboardApp`, `app-launcher.js:373-379`), and the shell keeps
//! the slot's own dismiss rules (close control / `Escape` / scrim tap).
//!
//! The tap is driven through the production seam: the launcher is opened by `surfaces::dispatch`
//! on `Action::AppLauncher` (as the loop does), the tile centre is read off the PAINTED tile box
//! (`button.app-launcher-tile[i]`), and the press goes through `surfaces::tap`.
//!
//! Non-vacuity / mutation: the same tile-centre press handed to the PRE-F8 path
//! (`overlay::on_tap`, which consumed every inside tap) must leave the launcher open — that is the
//! inert-tile bug this chunk removes, reproduced as a mutation that fails the F8 assertion.
use std::cell::RefCell;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::keys::KeyEvent;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture};
use dashgo_kiosk::kiosk::apps;
use dashgo_kiosk::kiosk::overlay::{compose_over, on_key, on_tap, OverlayKind, OverlaySlot};
use dashgo_kiosk::kiosk::regions;
use dashgo_kiosk::kiosk::surfaces;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{json, Value};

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

fn base_scene() -> Scene {
    Scene::from_json(&json!({ "bodyBg": "rgb(10,10,13)", "items": vec![
        box_item("html>body[0]", [0.0, 0.0, 1024.0, 600.0]),
        box_item("html>body[0]>div.app[0]", [0.0, 0.0, 1024.0, 600.0]),
    ]}))
}

const LAUNCH_KEY: &str = "html>body[0]>div.app[0]>section.has-app-launcher#compliment[0]>button.cb-launch#cblaunch[0]";
const VP: (f64, f64) = (1024.0, 600.0);

fn open_launcher(rp: &mut Replay) -> (OverlaySlot, Scene) {
    let z = Zone::load_named("America/Chicago");
    let today = Date::new(2026, 11, 19);
    let data = DashboardData::default();
    let base = base_scene();
    let cur = Scene::from_json(&json!({ "bodyBg": "rgb(10,10,13)", "items": vec![box_item(LAUNCH_KEY, [700.0, 520.0, 44.0, 44.0])] }));
    let a = actions::resolve(&cur, today, LAUNCH_KEY, TapGesture::Tap).expect("launch button resolves");
    assert_eq!(a, Action::AppLauncher);
    let mut slot = OverlaySlot::new();
    let mut regs = regions::detect_scene(&base, &[]);
    let line = surfaces::dispatch(&a, &mut slot, &data, &z, today, None, &base, &cur, VP, &mut regs, rp);
    assert!(line.is_empty(), "the launcher opened: {line:?}");
    assert_eq!(slot.active().expect("open").kind(), OverlayKind::Launcher);
    (slot, base)
}

/// The centre of the painted tile for `app_id` (read off the tile's own box, never a constant).
fn tile_centre(slot: &OverlaySlot, app_id: &str) -> (f64, f64) {
    let idx = apps::all().iter().position(|a| a.id == app_id).expect("registered id");
    let want = format!(">button.app-launcher-tile[{idx}]");
    let o = slot.active().expect("open");
    for it in o.items() {
        if it.owner.as_deref().is_some_and(|k| k.ends_with(&want)) {
            let (r, _, _, _) = it.box_geom().expect("tile is a box");
            return (r[0] as f64 + r[2] as f64 / 2.0, r[1] as f64 + r[3] as f64 / 2.0);
        }
    }
    panic!("no painted tile for {app_id}");
}

fn tap(slot: &mut OverlaySlot, x: f64, y: f64, rp: &mut Replay) -> bool {
    let z = Zone::load_named("America/Chicago");
    surfaces::tap(slot, x, y, &z, None, &base_scene(), VP, "balanced", rp)
}

#[test]
fn a_tile_tap_closes_the_launcher_and_opens_the_app_shell() {
    let Some(rp) = replay() else { eprintln!("SKIP: DASHGO_KIOSK_FONTS"); return; };
    let mut rp = rp.borrow_mut();
    for app_id in ["chalkboard", "todo", "maintenance", "dashboard-control"] {
        let (mut slot, _base) = open_launcher(&mut rp);
        let (x, y) = tile_centre(&slot, app_id);
        assert!(tap(&mut slot, x, y, &mut rp), "{app_id}: the tile tap is consumed");
        let o = slot.active().expect("the app shell replaced the launcher");
        assert_eq!(o.kind(), OverlayKind::App, "{app_id}: the slot holds the app shell");
        let app = apps::by_id(app_id).unwrap();
        let title = o.items().iter().any(|i| {
            i.owner.as_deref().is_some_and(|k| k.contains(app.title_id) && k.ends_with("~t0"))
        });
        assert!(title, "{app_id}: the shell paints {}'s own title run", app.title_id);
        assert!(!o.items().iter().any(|i| i.owner.as_deref().is_some_and(|k| k.contains("app-launcher"))), "{app_id}: the launcher is gone");
    }
}

#[test]
fn the_pre_f8_path_swallowed_the_tile_tap_mutation() {
    let Some(rp) = replay() else { eprintln!("SKIP: fonts"); return; };
    let mut rp = rp.borrow_mut();
    let (mut slot, _base) = open_launcher(&mut rp);
    let (x, y) = tile_centre(&slot, "maintenance");
    // MUTATION: the pre-F8 seam — `overlay::on_tap` alone — consumes the inside tap and changes
    // nothing, i.e. every tile is inert. This is the bug; the F8 assertion above must be the only
    // thing that distinguishes them.
    assert!(on_tap(&mut slot, x, y), "the old seam still consumes the tap");
    assert_eq!(slot.active().expect("open").kind(), OverlayKind::Launcher, "MUTATION INERT: the old path opened an app");
}

#[test]
fn the_shell_closes_on_its_close_control_escape_and_the_scrim() {
    let Some(rp) = replay() else { eprintln!("SKIP: fonts"); return; };
    let mut rp = rp.borrow_mut();
    // close control
    let (mut slot, base) = open_launcher(&mut rp);
    let (x, y) = tile_centre(&slot, "maintenance");
    assert!(tap(&mut slot, x, y, &mut rp));
    let close = slot.active().unwrap().dismiss().expect("the shell's close box");
    let (cx, cy) = (close[0] + close[2] / 2.0, close[1] + close[3] / 2.0);
    // NON-VACUITY: an inside tap away from the close box is swallowed, surface stays up.
    let [px, py, pw, ph] = slot.active().unwrap().rect();
    assert!(tap(&mut slot, px + pw / 2.0, py + ph - 8.0, &mut rp), "inside tap consumed");
    assert!(slot.is_open(), "an inside tap must not dismiss the app shell");
    assert!(tap(&mut slot, cx, cy, &mut rp), "close tap consumed");
    assert!(!slot.is_open(), "the close control dismisses the app shell");
    assert!(compose_over(&base, &slot).same_as(&base), "closed: the frame folds back byte for byte");

    // Escape
    let (mut slot, _) = open_launcher(&mut rp);
    let (x, y) = tile_centre(&slot, "routines");
    assert!(tap(&mut slot, x, y, &mut rp));
    let esc = InputEvent::Key { key: KeyEvent::synthetic("Escape"), down: true };
    assert!(on_key(&mut slot, &esc), "Escape is consumed while the shell is open");
    assert!(!slot.is_open(), "Escape closes the app shell");

    // scrim: outside the panel
    let (mut slot, _) = open_launcher(&mut rp);
    let (x, y) = tile_centre(&slot, "family-board");
    assert!(tap(&mut slot, x, y, &mut rp));
    assert!(tap(&mut slot, 3.0, 3.0, &mut rp), "a scrim tap is consumed");
    assert!(!slot.is_open(), "a tap on the app scrim closes the shell");
}

#[test]
fn the_launchers_own_close_and_scrim_still_work() {
    let Some(rp) = replay() else { eprintln!("SKIP: fonts"); return; };
    let mut rp = rp.borrow_mut();
    // its close control
    let (mut slot, _) = open_launcher(&mut rp);
    let c = slot.active().unwrap().dismiss().expect("applauncherclose");
    assert!(tap(&mut slot, c[0] + c[2] / 2.0, c[1] + c[3] / 2.0, &mut rp));
    assert!(!slot.is_open(), "the launcher's own close still dismisses it");
    // its scrim (a tap outside the panel, INSIDE a tile-free area)
    let (mut slot, _) = open_launcher(&mut rp);
    assert!(tap(&mut slot, 2.0, 2.0, &mut rp));
    assert!(!slot.is_open(), "the launcher's scrim still dismisses it");
}
