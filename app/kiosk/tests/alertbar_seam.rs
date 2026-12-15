//! R7-alertbar seam — a tap on the banner's text opens the merged alert popup
//! (`kiosk::alertpop::open`), a tap on HIDE docks the bar, and a tap on the docked tab un-docks it.
//! These are the three press behaviours `settings-alerts.js:102-127` defines; without them the
//! popup this chunk exists to reach has no trigger on the device.
//!
//! The tap geometry is the painter's own read-back (the `.abtxt`/`.abdock`/`#alerttab` boxes), never
//! re-derived here — the same posture `daypop`/`surfaces` take for `#pop`.
use std::cell::RefCell;
use std::path::PathBuf;

use dashgo_kiosk::data::alerts::Alert;
use dashgo_kiosk::kiosk::alertbar::AlertBar;
use dashgo_kiosk::kiosk::{OverlayKind, OverlaySlot};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::alertbar::Mode;
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::json;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

fn replay() -> RefCell<Replay> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must point at the dev device font dir");
    RefCell::new(Replay::new(load_faces(&dir)))
}

fn base() -> Scene {
    // The banner only reads the viewport + body root off `base`; an empty scene falls back to the
    // style table's viewport (the `popup_alert_seam` posture).
    Scene::from_json(&json!({ "bodyBg": "rgb(10,10,13)", "items": [] }))
}

fn severe(now: &Zone) -> Alert {
    Alert {
        event: "Severe Thunderstorm Warning".into(),
        severity: "severe".into(),
        area: "Sample County".into(),
        headline: "Damaging wind gusts expected.".into(),
        desc: "Move indoors.".into(),
        instruction: String::new(),
        ends_ms: Some(now.utc_from_local_pick(2026, 11, 19, 17, 0, 0, false)),
    }
}

#[test]
fn banner_text_opens_the_popup_and_hide_docks_and_the_tab_undocks() {
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let rp = replay();
    let z = Zone::load_named("America/Chicago");
    let now = z.utc_from_local_pick(2026, 11, 19, 12, 34, 56, false);
    let scene = base();
    let mut bar = AlertBar::with_alerts(vec![severe(&z)]);
    let mut slot = OverlaySlot::new();

    // 1. BAR mode: the banner is up, and a press on its TEXT is the popup trigger (`:118`).
    let mounted = { let mut r = rp.borrow_mut(); bar.mounted(&scene, now, &z, &table, &mut r) }.expect("banner mounts");
    assert!(mounted.items.len() > scene.items.len(), "the banner is appended on top of the dashboard");
    assert_eq!(bar.mode(now), Mode::Bar);
    let text = bar.text_box().expect("the banner paints a text box");
    let (x, y) = (text[0] + 4.0, text[1] + 4.0);
    let consumed = { let mut r = rp.borrow_mut(); bar.tap(&mut slot, x, y, now, &z, Some(&table), &scene, &mut r) };
    assert!(consumed, "a press inside the banner text is ours");
    let o = slot.active().expect("the alert popup is open");
    assert_eq!(o.kind(), OverlayKind::AlertPopup);
    // It REPLACES (there is no back stack) and its own close box dismisses, exactly as the merged
    // popup does — see tests/popup_alert_seam.rs.
    let panel = o.rect();
    assert!(o.on_close(panel[0] + panel[2] - 40.0, panel[1] + 20.0), "#popclose dismisses");
    slot.close();

    // 2. HIDE (`:119-125`): `alertsDocked=true`, rank = the highest active rank => DOCKED.
    let dock = bar.dock_box().expect("the banner paints a HIDE button");
    let (dx, dy) = (dock[0] + 2.0, dock[1] + 2.0);
    let consumed = { let mut r = rp.borrow_mut(); bar.tap(&mut slot, dx, dy, now, &z, Some(&table), &scene, &mut r) };
    assert!(consumed, "a press on HIDE is ours");
    assert!(slot.active().is_none(), "HIDE does not open anything");
    assert_eq!(bar.mode(now), Mode::Docked);
    assert_eq!((bar.display.docked, bar.display.docked_rank), (true, 3), "docked at the severe rank");

    // The docked build paints ONLY the tab, and its text box is the undock target (`:106`).
    { let mut r = rp.borrow_mut(); bar.mounted(&scene, now, &z, &table, &mut r) }.expect("tab mounts");
    assert!(bar.tab_box().is_some() && bar.dock_box().is_none(), "docked: the tab, not the banner");
    let tab = bar.text_box().expect("the tab's own label is its box");
    let (tx, ty) = (tab[0] + 2.0, tab[1] + 2.0);
    let consumed = { let mut r = rp.borrow_mut(); bar.tap(&mut slot, tx, ty, now, &z, Some(&table), &scene, &mut r) };
    assert!(consumed, "a press on the tab is ours");
    assert_eq!(bar.mode(now), Mode::Bar, "the tab un-docks");
    assert!(slot.active().is_none(), "the tab does not open the popup");

    // 3. A press that lands on neither surface is NOT ours (the dashboard keeps it).
    let consumed = { let mut r = rp.borrow_mut(); bar.tap(&mut slot, 400.0, 700.0, now, &z, Some(&table), &scene, &mut r) };
    assert!(!consumed, "a press on the dashboard belongs to the dashboard");
}

#[test]
fn no_alerts_means_no_surfaces_and_no_presses() {
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let rp = replay();
    let z = Zone::load_named("America/Chicago");
    let scene = base();
    let mut bar = AlertBar::default();
    let mut slot = OverlaySlot::new();
    let built = { let mut r = rp.borrow_mut(); bar.mounted(&scene, 0, &z, &table, &mut r) };
    assert!(built.is_none(), "no alerts paints nothing");
    let consumed = { let mut r = rp.borrow_mut(); bar.tap(&mut slot, 20.0, 10.0, 0, &z, Some(&table), &scene, &mut r) };
    assert!(!consumed, "with no banner there is no press to consume");
}
