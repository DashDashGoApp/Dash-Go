//! F23-2 gate — the `#app` GRID at the two dock-eligible tiers: `fit-dock-weather` (dense) and
//! `fit-stack` (min), plus the lite blank state and the `fit-dock-sidebar` box model.
//!
//! R0 = `fixtures/layout/dash_grid_<W>H.json` (WebKitGTK 2.52.6, `tools/capture/wk_dash_grid.py`
//! via `capture_dash_grid.sh`, geometry-only dump of the REAL app with synthetic content). Each
//! fixture is one viewport with the app's own natural decision plus every class state pinned
//! through the app's own apply path (`dashboardFitApplyDockClasses` + `dashboardFitSyncControls`).
//! R1 = the NATIVE path: `kiosk::grid::chrome_for` (the plain grid) → `build_dashboard`, which
//! resolves the dock/stack classes from its own sidebar geometry and re-derives the grid
//! (`fit-stack` replaces the template, `responsive.css:214-218`).
//!
//! Asserted per case:
//!  * the resolved classes equal the captured `#app` classes (the decision itself);
//!  * `#calwrap` / `#clock` / `#fitclockinfo` / `#cdate` / `#ctime` / `.hm` / `#compliment` boxes
//!    match the capture (structural <= 0.5 px; text-derived widths <= 1.5 px — the same split the
//!    `layout_*` gates use);
//!  * a `display:none` / `display:contents` node paints NO item in the build (the capture's own
//!    computed `display` is the oracle).
//!
//! Mutation covered by the last test: `layout::app_grid::dock_eligible` widened to include `base`
//! makes a `base` measure with a short weather pane / overflowing sidebar dock — the captured
//! `base` state is class-free and `#calwrap` never moves there.
use std::path::PathBuf;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::geomtype::GeomType;
use dashgo_kiosk::layout::fit_dock::{fit_state, FitState};
use dashgo_kiosk::layout::sidebar_geom::Classes;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

/// One captured case of a grid fixture.
fn case(vp: &str, name: &str) -> Value {
    let f = json(&fix(&format!("layout/dash_grid_{vp}.json")));
    f["cases"].as_array().expect("cases").iter().find(|c| c["case"] == name).unwrap_or_else(|| panic!("{vp}: no case {name}")).clone()
}

/// A captured border box `[x, y, w, h]`.
fn cbox(c: &Value, k: &str) -> [f64; 4] {
    let b = &c["boxes"][k];
    assert!(!b.is_null(), "capture has no box {k}");
    ["x", "y", "w", "h"].map(|f| b[f].as_f64().unwrap_or(-1.0))
}

/// The built item's display-list bbox for an owner key (a box, or `~t0` for its run).
/// `None` = not painted at all (`display:none` / `display:contents`).
fn item(sc_env: &dashgo_kiosk::render::Scene, key: &str) -> Option<[f64; 4]> {
    let t0 = format!("{key}~t0");
    let hit = sc_env.items.iter().find(|i| i.owner.as_deref().is_some_and(|o| o == key || o == t0))?;
    Some(hit.bbox.map(f64::from))
}

/// The captured `#app` classes as a three-flag signature (the `dashboardFitDockClassSignature`
/// order: dock-weather, dock-sidebar, stack).
fn class_sig(f: &FitState) -> String {
    [f.dock_weather, f.dock_sidebar, f.stack].iter().map(|b| if *b { '1' } else { '0' }).collect()
}

/// The captured `#app` class list as the same signature.
fn cap_sig(c: &Value) -> String {
    let s = c["appClass"].as_str().unwrap_or("");
    [s.contains("fit-dock-weather"), s.contains("fit-dock-sidebar"), s.contains("fit-stack")]
        .iter().map(|b| if *b { '1' } else { '0' }).collect()
}

/// The build inputs shared by the cases.
struct Env {
    z: Zone,
    payload: Value,
    data: DashboardData,
    table: StyleTable,
    rp: Replay,
}

impl Env {
    fn new() -> Env {
        let fdir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
        let payload = json(&fix("visual/payload/dash.json"));
        Env {
            z: Zone::load_named("America/Chicago"),
            data: data_from_payload(&payload),
            table: StyleTable::load(&fix("visual/styles_1024x600.json")).expect("style table"),
            rp: Replay::new(load_faces(&fdir)),
            payload,
        }
    }

    /// The native build at `(vw, vh)` through the live seam: the PLAIN grid from `chrome_for`,
    /// then `build_dashboard`, which resolves the dock/stack classes from its own sidebar geometry
    /// and re-derives the grid when the stack applies.
    fn build(&mut self, vw: f64, vh: f64, profile: &str) -> dashgo_kiosk::scene_build::DashBuild {
        let geom = GeomType::from_settings(&self.data.settings);
        let chrome = dashgo_kiosk::kiosk::grid::chrome_for(&self.table, &mut self.rp, vw, vh, &geom);
        let seam = DashScene::from_payload(&self.payload);
        let clock = seam.clock(true);
        let data = self.data.clone();
        build_dashboard(&data, &seam, (vw, vh), profile, &clock, &self.z, &chrome, &self.table, &mut self.rp)
    }
}

/// `items::push_box`'s contract: the bbox is `[x-1, y-1, x+w+1, y+h+1]` clipped to the frame.
fn want_bbox(r: [f64; 4], vw: f64, vh: f64) -> [f64; 4] {
    [(r[0] - 1.0).max(0.0), (r[1] - 1.0).max(0.0), (r[0] + r[2] + 1.0).min(vw), (r[1] + r[3] + 1.0).min(vh)]
}

/// A BOX: the display list's painted bounds must equal the captured border box + its margin
/// exactly (no tolerance: this is the item contract, not a model).
fn same_box(what: &str, sc: &dashgo_kiosk::render::Scene, key: &str, want: [f64; 4], vp: (f64, f64)) {
    let got = item(sc, key).unwrap_or_else(|| panic!("{what}: nothing painted for {key}"));
    let w = want_bbox(want, vp.0, vp.1);
    for i in 0..4 {
        assert!((got[i] - w[i]).abs() <= 0.01, "{what}: bbox {got:?} != capture {want:?} + margin {w:?} (field {i})");
    }
}

/// A BOX whose WIDTH is text-driven: the three other edges are the item contract, the width is
/// allowed `wtol` (the `#fitclockinfo` row ends where the reserved `#fitdocktabs` width ends, i.e.
/// two label advances in the sans face — WebKit's shaper lands `Weather` ~0.7 px wider than T2's).
fn same_box_w(what: &str, sc: &dashgo_kiosk::render::Scene, key: &str, want: [f64; 4], vp: (f64, f64), wtol: f64) {
    let got = item(sc, key).unwrap_or_else(|| panic!("{what}: nothing painted for {key}"));
    let w = want_bbox(want, vp.0, vp.1);
    for i in [0usize, 1, 3] {
        assert!((got[i] - w[i]).abs() <= 0.01, "{what}: bbox {got:?} != capture {want:?} + margin {w:?} (field {i})");
    }
    assert!((got[2] - w[2]).abs() <= wtol, "{what}: width {} vs capture {} (off {:.2} > {wtol})", got[2] - got[0], want[2], (got[2] - w[2]).abs());
}

/// A TEXT RUN: `items::push_text_measured` pads the glyph union by `max(font-size, 8)` on every
/// side (the painter's anti-aliasing envelope), so the run's box edges are recovered from the
/// UNCLAMPED right/bottom edges (`bbox[2] - pad`, `bbox[3] - pad`) and the clamped left/top ones.
/// 1.5 px — the text-class tolerance the `layout_*` gates use.
fn same_ink(what: &str, sc: &dashgo_kiosk::render::Scene, key: &str, want: [f64; 4], pad: f64) {
    let b = item(sc, key).unwrap_or_else(|| panic!("{what}: nothing painted for {key}"));
    let (right, bottom) = (b[2] - pad, b[3] - pad);
    let (left, top) = (b[0] + pad, b[1] + pad);
    let near = |a: f64, b: f64| (a - b).abs() <= 1.5;
    assert!(near(right, want[0] + want[2]), "{what}: run right {right} vs capture {} (box {want:?})", want[0] + want[2]);
    assert!(near(bottom, want[1] + want[3]), "{what}: run bottom {bottom} vs capture {} (box {want:?})", want[1] + want[3]);
    assert!(near(left, want[0]) || b[0] == 0.0, "{what}: run left {left} vs capture {} (box {want:?})", want[0]);
    assert!(near(top, want[1]) || b[1] == 0.0, "{what}: run top {top} vs capture {} (box {want:?})", want[1]);
}

fn root(profile: &str) -> String {
    let html = if profile == "lite" { "html.profile-lite[0]" } else { "html[0]" };
    format!("{html}>body[0]>div#app[4]")
}

/// The grid nodes this chunk owns, by owner key, for the built scene.
struct Keys {
    calwrap: String,
    clock: String,
    info: String,
    cdate: String,
    ctime: String,
    hm: String,
    compliment: String,
    sidebar: String,
    agenda: String,
    agendalist: String,
    weather: String,
    wxnow: String,
}

fn keys(profile: &str) -> Keys {
    let app = root(profile);
    let sb = format!("{app}>div#sidebar[0]");
    let ag = format!("{sb}>section#agenda[0]");
    let w = format!("{sb}>section#weather[1]");
    let clock = format!("{ag}>div#clock[0]");
    let info = format!("{clock}>div#fitclockinfo[0]");
    let ctime = format!("{info}>div#ctime[1]");
    Keys {
        calwrap: format!("{app}>section#calwrap[0]"),
        clock,
        info: info.clone(),
        cdate: format!("{info}>div#cdate[0]"),
        ctime: ctime.clone(),
        hm: format!("{ctime}>span.hm[0]"),
        compliment: format!("{app}>section.has-app-launcher#compliment[1]"),
        sidebar: sb,
        agenda: ag.clone(),
        agendalist: format!("{ag}>div#agendalist[1]"),
        weather: w.clone(),
        wxnow: format!("{w}>div#wxnow[0]"),
    }
}

#[test]
fn dense_dock_weather_grid_matches_webkit() {
    let Ok(_) = std::env::var("DASHGO_KIOSK_FONTS") else { eprintln!("SKIP: DASHGO_KIOSK_FONTS unset"); return };
    let mut env = Env::new();
    let (vw, vh) = (1000.0, 540.0);
    let out = env.build(vw, vh, "balanced");
    let cap = case("1000x540", "bal-natural");
    assert_eq!(class_sig(&out.fit), cap_sig(&cap), "dense classes (capture says {:?})", cap["appClass"]);
    assert_eq!(class_sig(&out.fit), "100", "dense: the natural state must be dock-weather only");
    let k = keys("balanced");
    let vp = (vw, vh);
    same_box("#calwrap (dock-weather: plain two-column grid)", &out.scene, &k.calwrap, cbox(&cap, "calwrap"), vp);
    same_box("#clock (sidebar cell)", &out.scene, &k.clock, cbox(&cap, "clock"), vp);
    same_box("#compliment lane", &out.scene, &k.compliment, cbox(&cap, "compliment"), vp);
    same_box("#sidebar still a flex column", &out.scene, &k.sidebar, cbox(&cap, "sidebar"), vp);
    // `#wx14{display:none}` under fit-dock-weather (responsive.css:205): no item, and `#weather`
    // is still there with `#wxnow` in it.
    for (key, name) in [(&k.weather, "#weather"), (&k.wxnow, "#wxnow")] {
        assert!(item(&out.scene, key).is_some(), "{name} must paint in the dock-weather state");
    }
    let wx14 = format!("{}>div#wx14[1]", k.weather);
    assert!(item(&out.scene, &wx14).is_none(), "#wx14 must not paint under fit-dock-weather");
}

#[test]
fn min_stack_grid_matches_webkit() {
    let Ok(_) = std::env::var("DASHGO_KIOSK_FONTS") else { eprintln!("SKIP: DASHGO_KIOSK_FONTS unset"); return };
    let mut env = Env::new();
    let (vw, vh) = (800.0, 480.0);
    let out = env.build(vw, vh, "balanced");
    let cap = case("800x480", "bal-natural");
    assert_eq!(class_sig(&out.fit), cap_sig(&cap), "min classes (capture says {:?})", cap["appClass"]);
    assert_eq!(class_sig(&out.fit), "111", "min: the natural state must be the full stack");
    let k = keys("balanced");
    let vp = (vw, vh);
    // The strip + the full-width calendar row + the lane.
    same_box("#calwrap (stack: full width under the strip)", &out.scene, &k.calwrap, cbox(&cap, "calwrap"), vp);
    same_box("#clock (stack: full-width top strip)", &out.scene, &k.clock, cbox(&cap, "clock"), vp);
    same_box("#compliment lane (stack: full width)", &out.scene, &k.compliment, cbox(&cap, "compliment"), vp);
    // The strip's inner row: `#fitclockinfo`, the date and the digits on one baseline.
    same_box_w("#fitclockinfo (strip row)", &out.scene, &k.info, cbox(&cap, "fitclockinfo"), vp, 2.0);
    same_box("#ctime (strip: digits + seconds + the .ap margin)", &out.scene, &k.ctime, cbox(&cap, "ctime"), vp);
    same_ink(".hm (digits)", &out.scene, &k.hm, cbox(&cap, "hm"), 82.0);
    // `#cdate` paints no box (a transparent div: only its run is in the display list) — its box
    // is gated through that run, and its WIDTH through `#ctime.x` above (= pad + cdate + 10).
    same_ink("#cdate (date run)", &out.scene, &k.cdate, cbox(&cap, "cdate"), 28.0);
    // `display:contents` on #sidebar/#agenda and display:none on #agendalist/#weather/#wx14.
    for (key, name) in [(&k.sidebar, "#sidebar"), (&k.agenda, "#agenda"), (&k.agendalist, "#agendalist"), (&k.weather, "#weather"), (&k.wxnow, "#wxnow")] {
        assert!(item(&out.scene, key).is_none(), "{name} must not paint under fit-stack (capture display {:?})",
            cap["display"][name.trim_start_matches('#')]);
    }
}

/// D52 (OT5-1): the Lite BLANK STATE is gone. `dashboardFitBlankState` used to clear every dock flag
/// on a `profile-lite` config, so the dev device painted the plain stacked column at every dock
/// viewport; with one Balanced tier the measured decision runs on every device, and a `lite` name
/// now lands on the very state the Balanced capture records. The capture's own `lite` case (`000`)
/// is the witness for what the kiosk no longer paints.
#[test]
fn the_lite_blank_state_is_gone_and_every_name_takes_the_measured_state() {
    let Ok(_) = std::env::var("DASHGO_KIOSK_FONTS") else { eprintln!("SKIP: DASHGO_KIOSK_FONTS unset"); return };
    let mut env = Env::new();
    for (vp, vw, vh) in [("1000x540", 1000.0, 540.0), ("800x480", 800.0, 480.0)] {
        let lite_named = env.build(vw, vh, "lite");
        let balanced = env.build(vw, vh, "balanced");
        let cap = case(vp, "bal-natural");
        let flipped = case(vp, "lite");
        let sig = class_sig(&lite_named.fit);
        assert_eq!(sig, class_sig(&balanced.fit), "{vp}: the profile name must not move the layout (D52)");
        assert_eq!(sig, cap_sig(&cap), "{vp}: a `lite` config paints the Balanced natural state");
        assert_eq!(cap_sig(&flipped), "000", "{vp}: the capture's lite phase is the class-free blank state");
        assert_ne!(sig, "000", "{vp}: the blank state must no longer be reachable");
        let k = keys("balanced");
        let caps = (vw, vh);
        same_box(&format!("{vp} #calwrap (measured state)"), &lite_named.scene, &k.calwrap, cbox(&cap, "calwrap"), caps);
        same_box(&format!("{vp} #clock"), &lite_named.scene, &k.clock, cbox(&cap, "clock"), caps);
        if sig == "111" {
            // `fit-stack` makes `#sidebar`/`#agenda` `display:contents` (responsive.css:219) and
            // `#weather` `display:none` (`:227`): both boxes stop existing, exactly as the min-tier
            // gate asserts.
            assert!(item(&lite_named.scene, &k.sidebar).is_none(), "{vp}: #sidebar must flatten under fit-stack");
            assert!(item(&lite_named.scene, &k.weather).is_none(), "{vp}: #weather must hide under fit-stack");
        } else {
            same_box(&format!("{vp} #sidebar"), &lite_named.scene, &k.sidebar, cbox(&cap, "sidebar"), caps);
            assert!(item(&lite_named.scene, &k.weather).is_some(), "{vp}: #weather paints in the measured state");
        }
    }
}

/// `fit-dock-sidebar` (110): unreachable through the decision at either dock tier (`dense` needs
/// `agenda/sidebar too short` below vh 467, `min` always stacks), so the capture pins it through
/// the app's apply path and this gates the BOX MODEL it produces: `#weather` display:none,
/// `#agenda` takes the whole column, `#agendalist` loses the 46 px compact toggle.
#[test]
fn dock_sidebar_box_model_matches_webkit() {
    let Ok(_) = std::env::var("DASHGO_KIOSK_FONTS") else { eprintln!("SKIP: DASHGO_KIOSK_FONTS unset"); return };
    let cap = case("1000x540", "bal-110");
    assert_eq!(cap_sig(&cap), "110", "capture case is the dock-sidebar state");
    let c = Classes { dock_weather: true, dock_sidebar: true, stack: false };
    assert!(c.weather_hidden() && !c.flattened() && !c.agendalist_hidden(), "110 hides #weather only");
    assert_eq!(c.compact_toggle(), 46.0, "the compact toggle's reserved height");
    // The row flow the capture proves: agenda = the whole column, agendalist = agenda - clock - 46.
    let clock = cbox(&cap, "clock");
    let agenda = cbox(&cap, "agenda");
    let list = cbox(&cap, "agendalist");
    assert!((agenda[1] - 0.0).abs() < 0.5 && (agenda[3] - 540.0).abs() < 0.5, "#agenda fills the column: {agenda:?}");
    assert!((list[1] - clock[3]).abs() < 0.5, "#agendalist starts under the clock: {list:?} clock {clock:?}");
    assert!((list[3] - (agenda[3] - clock[3] - 46.0)).abs() < 0.5, "#agendalist loses the 46 px toggle: {list:?}");
    assert_eq!(cbox(&cap, "weather"), [0.0, 0.0, 0.0, 0.0], "#weather is display:none");
}

/// Mutation gate: `dock_eligible` must be `dense || min` and nothing else. Widening it to `base`
/// (the chunk's mutation) makes this `base` measure — a short weather pane over an overflowing
/// sidebar, exactly the shape `fit_dock_cases.mjs` records for base — dock, and the base dashboard
/// would leave its captured `000` grid.
#[test]
fn base_tier_never_docks() {
    use dashgo_kiosk::layout::fit_dock::{measure_from_raw, tier_of};
    use serde_json::json;
    // A base viewport whose sidebar overflows and whose weather pane is far shorter than #wxnow+62.
    let m = measure_from_raw(&json!({
        "pres": {"calwrap": true, "sidebar": true, "agenda": true, "weather": true, "clock": true, "wxnow": true},
        "calWidth": 1537.0, "sidebarClient": 1080.0, "sidebarScroll": 1200.0,
        "agendaClient": 594.0, "weatherClient": 120.0, "clockScroll": 166.0, "wxnowScroll": 300.0
    }));
    assert_eq!(tier_of(1920.0, 1080.0), "base");
    let st = fit_state("base", &m);
    assert_eq!(class_sig(&st), "000", "base is NOT dock-eligible: no dock/stack class may ever reach #app");
    assert!(!st.calendar_too_narrow, "the base calendar column is 218 px wide");
    // The same measure DOES dock at the small tiers (so the assertion above is not vacuous):
    // the overflowing sidebar trips `measuredOverflow`, which dock-weather alone is enough for
    // (dense) and which also docks the sidebar.
    assert_eq!(class_sig(&fit_state("dense", &m)), "110");
    assert_eq!(class_sig(&fit_state("min", &m)), "110");
    // ... and a short weather pane with no overflow is the dense `100` state the capture pins.
    let short = measure_from_raw(&json!({
        "pres": {"calwrap": true, "sidebar": true, "agenda": true, "weather": true, "clock": true, "wxnow": true},
        "calWidth": 737.0, "sidebarClient": 540.0, "sidebarScroll": 540.0,
        "agendaClient": 297.0, "weatherClient": 242.0, "clockScroll": 118.0, "wxnowScroll": 233.0
    }));
    assert_eq!(class_sig(&fit_state("dense", &short)), "100");
    assert_eq!(class_sig(&fit_state("base", &short)), "000");
}
