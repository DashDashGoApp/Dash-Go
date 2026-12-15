//! F27 — `weatherAlerts.enabled` is honoured on the paint path.
//!
//! 1.5.26 gates the whole alert feed in `loadAlerts` (`settings-alerts.js:35-41`):
//! `if(!cfg || !cfg.enabled){ ALERTS=[]; …paint…; return; }` — the bar and the docked tab then take
//! `alertDisplayMode`'s `"hidden"` branch (`:71`). The native loader feeds the bar from
//! `data::weather_alerts::gated_active` (`kiosk/refresh.rs`), so the SAME payload with the flag off
//! must mount NOTHING, and with the flag on must mount the banner.
//!
//! Mutation the test bites: dropping the `enabled` gate in `gated_active` (the off case mounts a
//! banner) or inverting it (the on case paints nothing — the non-vacuity half).
use std::cell::RefCell;
use std::path::PathBuf;

use dashgo_kiosk::data::weather_alerts::{enabled, gated_active};
use dashgo_kiosk::kiosk::alertbar::AlertBar;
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
    Scene::from_json(&json!({ "bodyBg": "rgb(10,10,13)", "items": [] }))
}

/// The server-document alert subset (`data/weather_alerts.rs`'s module docs).
fn weather() -> serde_json::Value {
    json!({ "alerts": [
        { "event": "Severe Thunderstorm Warning", "severity": "Severe", "areaDesc": "Sample County",
          "headline": "Damaging wind gusts expected.", "description": "Move indoors.",
          "ends": "2026-11-19T23:00:00Z" }
    ] })
}

#[test]
fn the_flag_is_the_js_truthiness_of_cfg_enabled() {
    // `CONFIG.weatherAlerts` = defaults spread with the saved object (`settings-runtime.js:279`), so
    // no saved object (or a non-object) leaves the shipped `enabled:true`; an object decides by the
    // JS truthiness of its own `enabled`, with an absent key keeping the default.
    assert!(enabled(&json!({})), "defaults stand when nothing is saved");
    assert!(enabled(&json!({ "weatherAlerts": {} })), "absent enabled keeps the default");
    assert!(enabled(&json!({ "weatherAlerts": "on" })), "a non-object cannot overwrite the defaults");
    assert!(!enabled(&json!({ "weatherAlerts": { "enabled": null } })), "a saved null overwrites it");
    assert!(!enabled(&json!({ "weatherAlerts": { "enabled": false } })));
    assert!(!enabled(&json!({ "weatherAlerts": { "enabled": 0 } })));
    assert!(!enabled(&json!({ "weatherAlerts": { "enabled": "" } })));
    // …and the shipped default (`config-defaults.js:64`) is ON.
    assert!(enabled(&json!({ "weatherAlerts": { "enabled": true, "refreshMinutes": 5 } })));
    assert!(enabled(&json!({ "weatherAlerts": { "enabled": 1 } })));
}

#[test]
fn flag_off_mounts_no_bar_and_flag_on_mounts_the_banner() {
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let rp = replay();
    let z = Zone::load_named("America/Chicago");
    let now = z.utc_from_local_pick(2026, 11, 19, 12, 34, 56, false);
    let scene = base();

    // OFF — the exact production path: `gated_active` returns an empty list.
    let off = gated_active(&json!({ "weatherAlerts": { "enabled": false } }), &weather(), now);
    assert!(off.is_empty(), "the gate drops every alert");
    let mut bar = AlertBar::with_alerts(off);
    let mounted = { let mut r = rp.borrow_mut(); bar.mounted(&scene, now, &z, &table, &mut r) };
    assert!(mounted.is_none(), "no banner and no docked tab while the flag is off");
    assert_eq!(bar.mode(now), Mode::Hidden);

    // ON — non-vacuity: the same payload paints the banner, so the assertion above is not inert.
    let on = gated_active(&json!({ "weatherAlerts": { "enabled": true } }), &weather(), now);
    assert_eq!(on.len(), 1, "the alert survives filtering when the flag is on");
    let mut bar = AlertBar::with_alerts(on);
    let mounted = { let mut r = rp.borrow_mut(); bar.mounted(&scene, now, &z, &table, &mut r) };
    assert!(mounted.is_some(), "the banner mounts when the flag is on");
    assert_eq!(bar.mode(now), Mode::Bar);
}
