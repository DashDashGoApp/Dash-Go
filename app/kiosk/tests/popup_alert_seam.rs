//! R7 seam — `kiosk::alertpop::open` puts the alert popup in the ONE overlay slot and it behaves
//! like every other popup there: it replaces what the slot held, its panel hit-tests, its
//! `#popclose` box dismisses, and a tap on the panel body is NOT a dismiss (taps fire on press;
//! `showAlertPopup` closes on `#popclose` or on `#scrim` itself only, `popup-overlays.js:190-192`).
//!
//! The data model half is exercised here too: `data::alerts::active_alerts` is what feeds
//! `alertpop::open`, so a filter regression cannot hide behind a hand-built `Alert`.
use std::cell::RefCell;

use dashgo_kiosk::data::alerts::{active_alerts, Alert};
use dashgo_kiosk::kiosk::{alertpop, OverlayKind, OverlaySlot};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};
use std::path::PathBuf;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json_fix(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap() }

fn replay() -> RefCell<Replay> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must point at the dev device font dir");
    RefCell::new(Replay::new(load_faces(&dir)))
}

fn empty_base() -> Scene {
    // The alert popup only reads the viewport + body owner root off `base`; an empty scene falls
    // back to the style table's viewport, so this test needs no dashboard build.
    Scene::from_json(&json!({ "bodyBg": "rgb(10,10,13)", "items": [] }))
}

#[test]
fn alert_popup_opens_replaces_and_dismisses() {
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let rp = replay();
    let z = Zone::load_named("America/Chicago");
    let base = empty_base();
    let now = z.utc_from_local_pick(2026, 11, 19, 12, 34, 56, false);
    let ends = z.utc_from_local_pick(2026, 11, 19, 17, 0, 0, false);
    let a = Alert {
        event: "Severe Thunderstorm Warning".into(),
        headline: "Damaging wind gusts expected.".into(),
        desc: "Move indoors.".into(),
        instruction: String::new(),
        area: "Sample County".into(),
        severity: "severe".into(),
        ends_ms: Some(ends),
    };
    let mut slot = OverlaySlot::new();
    let ok = { let mut r = rp.borrow_mut(); alertpop::open(&mut slot, &a, now, &z, Some(&table), &base, &mut r) };
    assert!(ok, "the seam opened the popup");
    let o = slot.active().expect("slot holds the alert popup");
    assert_eq!(o.kind(), OverlayKind::AlertPopup);
    let panel = o.rect();
    assert!(panel[2] > 400.0 && panel[2] <= 560.0, "panel width comes from `min(88vw,560px)`: {panel:?}");
    // Inside the panel is a hit; the surface's own close box is the only dismiss.
    assert!(o.hit(panel[0] + panel[2] / 2.0, panel[1] + 20.0));
    assert!(o.on_close(panel[0] + panel[2] - 40.0, panel[1] + 20.0), "#popclose dismisses");
    assert!(!o.on_close(panel[0] + panel[2] / 2.0, panel[1] + panel[3] - 10.0), "the body is not a dismiss target");

    // A second open REPLACES (1.5.26 has no back stack: `setPopupMode("")` re-fills the one panel).
    let ok2 = { let mut r = rp.borrow_mut(); alertpop::open(&mut slot, &a, now, &z, Some(&table), &base, &mut r) };
    assert!(ok2);
    assert_eq!(slot.active().expect("still open").kind(), OverlayKind::AlertPopup);

    // No style table ⇒ nothing is opened (the caller keeps its own emitted line).
    let mut s2 = OverlaySlot::new();
    let ok3 = { let mut r = rp.borrow_mut(); alertpop::open(&mut s2, &a, now, &z, None, &base, &mut r) };
    assert!(!ok3 && s2.active().is_none(), "no table, no popup");
}

#[test]
fn the_model_feeds_the_seam() {
    // The NWS shape `activeAlerts` consumes (`settings-alerts.js:12-31`), then the seam paints it.
    let z = Zone::load_named("America/Chicago");
    let now = z.utc_from_local_pick(2026, 11, 19, 12, 34, 56, false);
    let features = vec![json!({"properties": {
        "event": "Flash Flood Watch", "severity": "Moderate", "areaDesc": "Example River Valley",
        "headline": "Heavy rain may cause flooding overnight.", "description": "Runoff can fill low crossings.",
        "ends": "2026-11-20T04:00:00-06:00"
    }})];
    let alerts = active_alerts(&features, now, "minor");
    assert_eq!(alerts.len(), 1);
    let a = &alerts[0];
    assert_eq!(a.severity, "moderate", "the model keeps the JS's lower case; the popup re-capitalises");
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let rp = replay();
    let base = empty_base();
    let mut slot = OverlaySlot::new();
    let ok = { let mut r = rp.borrow_mut(); alertpop::open(&mut slot, a, now, &z, Some(&table), &base, &mut r) };
    assert!(ok);
    let items = slot.active().unwrap().items().to_vec();
    let full = base.with_items(items);
    let when: String = dashgo_kiosk::scene_build::text_runs(&full)
        .into_iter()
        .map(|(_, s, _, _)| s)
        .find(|s| s.contains("until"))
        .expect("#popwhen run");
    assert_eq!(when, "Moderate \u{b7} until Fri, Nov 20 04:00");
}
