//! FX82 gate — F23-3's deferral #1: a DATA ARRIVAL that flips a dock class must repaint the dock
//! controls (and the boxes they sit on) even though no other fingerprint input moved.
//!
//! 1.5.26 re-runs `dashboardFitController` on every settle (`dashboard-fit.js:186-209`), so a new
//! weather payload can move `#app` from `fit-dock-weather` to the plain layout — and
//! `dashboardFitSyncControls` (`:83-88`) rewrites the controls in the SAME pass. The native
//! sectioned builder instead rebuilds only the sections whose INPUT fingerprint moved, and the
//! resolved classes are the geometry pass's OUTPUT: F23-2 resolved them before the grid but did not
//! fold them into the fingerprints, so the `side` run (the `#sidebar`/`#agenda` boxes AND the
//! `#fitdocktabs` / `.fitdock-inline-toggle` controls) kept its old items — the stale toggle stayed
//! painted and stayed tappable, because a hit is an owner key in the painted display list.
//!
//! The flip used here is the one a payload can actually cause at a dock-eligible tier: `dense`'s
//! `dock_weather` follows `weather_too_short` (`weatherHeight < #wxnow.scrollHeight + 62`,
//! `dashboard-fit.js:147`), and `#wxnow` is the only class input that reads DATA. Dropping the two
//! `#wxnow` pill rows (a payload with no UV/AQI values) and a shorter description takes
//! `#wxnow.scrollHeight` from 233 to 168 px, which is below the 243 - 62 = 181 px the 1000x540
//! `#weather` pane can hold: `#app` loses `fit-dock-weather` (100 -> 000) with the viewport
//! untouched.
//!
//! RED on the base commit (checked: `git stash` the fold -> the first assertion below fails, the
//! toggle is still painted); mutation: delete the `fold(fps[..], cls_tag)` lines in
//! `sections_dock::resolve` and the same assertion fails.
use std::path::PathBuf;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::geomtype::GeomType;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::sections::DashboardBuilder;
use dashgo_kiosk::scene_build::{data_from_payload, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

const VP: (f64, f64) = (1000.0, 540.0);

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(rel) }
fn jsonf(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

/// The `#app` classes as `dashboardFitDockClassSignature`'s three characters.
fn sig(f: &dashgo_kiosk::layout::fit_dock::FitState) -> String {
    [f.dock_weather, f.dock_sidebar, f.stack].iter().map(|b| if *b { '1' } else { '0' }).collect()
}

/// Is a box item owned by `key` in the painted run?
fn painted(sc: &Scene, key: &str) -> bool {
    dashgo_kiosk::scene_build::box_items(sc).into_iter().any(|(o, _)| o == key)
}

fn app() -> &'static str { "html[0]>body[0]>div#app[4]" }
fn toggle_key() -> String {
    format!("{}>div#sidebar[0]>section#weather[1]>button.fitdock-inline-toggle#fitdock-weather-toggle[0]", app())
}
fn wx14_key() -> String { format!("{}>div#sidebar[0]>section#weather[1]>div#wx14[1]", app()) }

struct Env {
    z: Zone,
    table: StyleTable,
    rp: Replay,
    chrome: CalChrome,
    payload: Value,
}

impl Env {
    fn new() -> Env {
        let fdir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
        let payload = jsonf(&fix("visual/payload/dash.json"));
        let rp = Replay::new(load_faces(&fdir));
        let table = StyleTable::load(&fix("visual/styles_1024x600.json")).expect("style table");
        let geom = GeomType::from_settings(&data_from_payload(&payload).settings);
        let mut e = Env { z: Zone::load_named("America/Chicago"), table, rp, chrome: CalChrome { wrap: [0.0; 4], port: [0.0; 4], head_h: 0.0, snapback: false, row0_top: 0.0 }, payload };
        e.chrome = dashgo_kiosk::kiosk::grid::chrome_for(&e.table, &mut e.rp, VP.0, VP.1, &geom);
        e
    }

    /// One refresh with `payload`: (the built scene, the resolved classes, the dirty names).
    fn refresh(&mut self, b: &mut DashboardBuilder, payload: &Value) -> (Scene, String, Vec<&'static str>) {
        let data: DashboardData = data_from_payload(payload);
        let seam = DashScene::from_payload(payload);
        let clock = seam.clock(true);
        let (out, dirty) = b.refresh(&data, &seam, VP, "balanced", &clock, &self.z, &self.chrome, &self.table, &mut self.rp);
        let mut names: Vec<&'static str> = dirty.into_iter().map(|(n, _)| n).collect();
        names.sort_unstable();
        (out.scene, sig(&out.fit), names)
    }
}

/// The same payload with `#wxnow` short enough that the `dense` `#weather` pane fits it: no UV/AQI
/// pill rows and a one-line WMO description.
fn short_wx(p: &Value) -> Value {
    let mut p = p.clone();
    p["wx"]["daily"]["uv_index_max"] = json!([null]);
    p["aqi"] = json!({ "current": { "us_aqi": null } });
    p["wx"]["current"]["weather_code"] = json!(0);
    p
}

#[test]
fn a_data_arrival_that_flips_a_dock_class_repaints_the_controls() {
    let Ok(_) = std::env::var("DASHGO_KIOSK_FONTS") else { eprintln!("SKIP: DASHGO_KIOSK_FONTS unset"); return };
    let mut env = Env::new();
    let mut b = DashboardBuilder::new();
    let full = env.payload.clone();
    // Boot: the dense dock-weather state (100). `#wx14` is `display:none` and the inline toggle is
    // the only way into the forecast.
    let (sc, s0, _) = env.refresh(&mut b, &full);
    assert_eq!(s0, "100", "the shipped 1000x540 build docks the weather strip");
    assert!(painted(&sc, &toggle_key()), "the forecast toggle is painted in fit-dock-weather");
    assert!(!painted(&sc, &wx14_key()), "#wx14 is display:none under fit-dock-weather");

    // The arrival: same viewport, same settings, a shorter `#wxnow` — `weather_too_short` goes
    // false, so `#app` loses `fit-dock-weather` and `#wx14` comes back.
    let short = short_wx(&full);
    let (sc, s1, dirty) = env.refresh(&mut b, &short);
    assert_eq!(s1, "000", "the data arrival itself flips the classes (the gate is not vacuous)");
    assert!(dirty.contains(&"side"), "the `side` run (the column boxes + the dock controls) must rebuild: {dirty:?}");
    assert!(!painted(&sc, &toggle_key()),
        "the stale #fitdock-weather-toggle is still painted — 1.5.26 hides it in the same pass (dashboardFitSyncControls)");
    assert!(painted(&sc, &wx14_key()), "#wx14 must reappear once fit-dock-weather is gone");

    // ... and back again: the reverse arrival (a payload that trips `weather_too_short`) repaints
    // the toggle and hides the strip, with no viewport change either.
    let (sc, s2, dirty) = env.refresh(&mut b, &full);
    assert_eq!(s2, "100");
    assert!(dirty.contains(&"side"), "the reverse flip rebuilds `side` too: {dirty:?}");
    assert!(painted(&sc, &toggle_key()), "the toggle is painted again after the flip back");
    assert!(!painted(&sc, &wx14_key()));
}
