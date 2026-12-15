//! FX82 gate — the F23-2 stack/dock layout and the F23-3 dock CONTROLS proven TOGETHER.
//!
//! The two chunks were built in parallel against one base and merged without ever being tested
//! together: F23-2 reserves the `#fitdocktabs` width in the slim `#clock` strip
//! (`app/ui/css/dashboard/responsive.css:220-236`; `scene_build::clock_paint::tabs_w` feeding
//! `layout::sidebar_geom::clock_strip`) while F23-3 PLACES the pill and its two buttons from its own
//! geometry (`scene_build::fitdocksheet_ctl::control_boxes`, `margin-left:auto` inside the strip's
//! `gap:10px` flex row). If the two disagree the info block and the pill overlap or float apart, and
//! the toggles (`#fitdock-weather-toggle` inside `#weather`, `#fitdock-weather-compact` inside
//! `#agenda`) sit on boxes only one of them knows about.
//!
//! R0 = `fixtures/layout/dash_grid_<W>x<H>.json` (WebKitGTK 2.52.6 via `tools/capture/wk_dash_grid.py`,
//! synthetic content), which pins `#fitdocktabs`, its first button and BOTH toggles in every class
//! state at 1000x540 and 800x480 through the app's own apply path
//! (`dashboardFitApplyDockClasses` + `dashboardFitSyncControls`, `dashboard-fit.js:74-88,115-126`).
//! R1 = the NATIVE path:
//!  * the natural state through `build_dashboard` (the merged decision → grid → sidebar, F23-2);
//!  * every other state through `SideGeom::apply_dock_classes` (the same apply path the capture
//!    used) → `build_side_boxes`, the ONE run that paints the column boxes and the controls.
//!
//! Asserted per state:
//!  * each control's box matches the capture (structural edges <= 0.01 px; text-derived widths
//!    <= 1.0 px, the two label advances WebKit's shaper lands differently);
//!  * a control 1.5.26 hides (`display:none`, capture box 0x0) paints NO item;
//!  * the SEAM: `#fitclockinfo`'s right edge ends exactly `STRIP_GAP` + (pill width - reserved tab
//!    width) short of the pill's left edge, i.e. the strip's reservation and the painted pill are
//!    the same width — and the pill's right edge is the strip's own padding edge.
//!
//! Mutation (run, see the chunk report): dropping the `- c.clock_pad_x` from `control_boxes`' pill
//! x, or removing `tabs_w` from `clock_strip`'s reservation, fails the seam assertion; painting the
//! compact toggle in the `fit-stack` state fails the visibility assertions.
use std::path::PathBuf;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::geomtype::GeomType;
use dashgo_kiosk::layout::fit_dock::FitState;
use dashgo_kiosk::layout::sidebar_geom::clock_pad_x;
use dashgo_kiosk::layout::sidebar_geom::STRIP_GAP;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::sidebar::{build_sidebar_geom, sidebar_geom, SideIn};
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, sections_wx, Builder, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

/// One captured case of a grid fixture.
fn case(vp: &str, name: &str) -> Value {
    let f = json(&fix(&format!("layout/dash_grid_{vp}.json")));
    f["cases"].as_array().expect("cases").iter().find(|c| c["case"] == name)
        .unwrap_or_else(|| panic!("{vp}: no case {name}")).clone()
}

/// The captured border box `[x, y, w, h]` (`[0, 0, 0, 0]` = the node paints nothing).
fn cbox(c: &Value, k: &str) -> [f64; 4] {
    let b = &c["boxes"][k];
    assert!(!b.is_null(), "capture has no box {k}");
    ["x", "y", "w", "h"].map(|f| b[f].as_f64().unwrap_or(-1.0))
}

/// The painted `[x, y, w, h]` of the box item owned by `key`, if any.
fn rect(sc: &Scene, key: &str) -> Option<[f64; 4]> {
    dashgo_kiosk::scene_build::box_items(sc).into_iter()
        .find(|(o, _)| o == key)
        .map(|(_, r)| [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])
}

/// The owner keys of the controls, exactly as `fitdocksheet_ctl::paint_controls` builds them.
fn ctl_keys(app: &str) -> [String; 4] {
    let sb = format!("{app}>div#sidebar[0]");
    let ag = format!("{sb}>section#agenda[0]");
    let w = format!("{sb}>section#weather[1]");
    let clock = format!("{ag}>div#clock[0]");
    [
        format!("{w}>button.fitdock-inline-toggle#fitdock-weather-toggle[0]"),
        format!("{ag}>button.fitdock-inline-toggle#fitdock-weather-compact[0]"),
        format!("{clock}>nav#fitdocktabs[0]"),
        format!("{clock}>nav#fitdocktabs[0]>button#fitdock-agenda-tab[0]"),
    ]
}

/// The `#fitclockinfo` box (the strip's info row the tab pill shares its line with).
fn info_key(app: &str) -> String {
    format!("{app}>div#sidebar[0]>section#agenda[0]>div#clock[0]>div#fitclockinfo[0]")
}

fn app_key() -> &'static str { "html[0]>body[0]>div#app[4]" }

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

    /// The NATURAL merged build: the plain grid from `chrome_for`, then `build_dashboard`, which
    /// resolves the dock classes from its own sidebar geometry and re-derives the grid (F23-2).
    fn natural(&mut self, vw: f64, vh: f64, profile: &str) -> Scene {
        let geom = GeomType::from_settings(&self.data.settings);
        let chrome = dashgo_kiosk::kiosk::grid::chrome_for(&self.table, &mut self.rp, vw, vh, &geom);
        let seam = DashScene::from_payload(&self.payload);
        let clock = seam.clock(true);
        let data = self.data.clone();
        build_dashboard(&data, &seam, (vw, vh), profile, &clock, &self.z, &chrome, &self.table, &mut self.rp).scene
    }

    /// The column painted for a FORCED class set: this pass's own geometry, then the app's apply
    /// path (`apply_dock_classes`), then the ONE run that paints the boxes and the controls.
    fn forced(&mut self, vw: f64, vh: f64, st: (bool, bool, bool)) -> (Scene, f64) {
        let seam = DashScene::from_payload(&self.payload);
        let clock = seam.clock(true);
        let events: Vec<Value> = self.payload["events"].as_array().cloned().unwrap_or_default();
        let day = seam.pinned_day();
        let app = app_key().to_string();
        // A local copy so the `SideIn` borrow does not hold `self` while the replay is used.
        let data = self.data.clone();
        let inp = SideIn {
            pinned_day: &day,
            events: &events,
            wx: &data.weather.raw,
            aqi: &data.aqi.raw,
            clock: &clock,
            ct: dashgo_kiosk::data::typography::ClockType::from_settings(&data.settings),
            wt: dashgo_kiosk::data::typography::WxType::from_settings(&data.settings),
            cal: dashgo_kiosk::data::caltype::CalType::from_settings(&data.settings),
            geom: GeomType::from_settings(&data.settings),
            icon_style: dashgo_kiosk::scene_build::icons::Style::parse(data.settings.weather_icon_style()),
            show_uv: data.settings.show_uv,
            show_aqi: data.settings.show_aqi,
            profile: &data.settings.profile,
        };
        let tree = sections_wx::weathered(&inp);
        let mut g = sidebar_geom(vw, vh, &self.z, 0, &inp, tree, &app, &mut self.rp);
        let tier = g.fit.tier.clone();
        g.apply_dock_classes(FitState {
            tier, dock_weather: st.0, dock_sidebar: st.1, stack: st.2,
            calendar_too_narrow: false, weather_too_short: false, agenda_too_short: false, sidebar_too_short: false,
        });
        let mut b = Builder::new(vw, vh);
        let mut missing = Vec::new();
        let mut fades = Vec::new();
        build_sidebar_geom(&g, &inp, &mut b, &self.table, &mut self.rp, &mut missing, &mut fades);
        let sc = Scene::from_json(&serde_json::json!({ "items": [] })).with_items(b.into_items());
        (sc, clock_pad_x(&g.ab.sz.fit))
    }
}

/// A control's box against the capture. `tol` is the width tolerance: a toggle's box is structural
/// (exact), the pill and its buttons carry two label advances each (WebKit's shaper vs T2's).
/// A capture box of 0x0 means 1.5.26 hides the control in this state — nothing may be painted.
fn same(what: &str, got: Option<[f64; 4]>, want: [f64; 4], tol: f64) {
    if want[2] == 0.0 && want[3] == 0.0 {
        return absent(what, got, want);
    }
    let got = got.unwrap_or_else(|| panic!("{what}: nothing painted (capture {want:?})"));
    for i in [0usize, 1, 3] {
        assert!((got[i] - want[i]).abs() <= 0.01 + tol * f64::from(i == 0), "{what}: {got:?} != {want:?} (field {i})");
    }
    assert!((got[0] + got[2] - (want[0] + want[2])).abs() <= tol.max(0.01),
        "{what}: right edge {} vs capture {} ({got:?} / {want:?})", got[0] + got[2], want[0] + want[2]);
}

fn absent(what: &str, got: Option<[f64; 4]>, want: [f64; 4]) {
    assert!(want[2] == 0.0 && want[3] == 0.0, "{what}: the capture paints this control ({want:?})");
    assert!(got.is_none(), "{what}: painted {got:?} but 1.5.26 hides it in this state");
}

/// Every state of one viewport, against its captures.
fn check_state(vp: &str, vw: f64, _vh: f64, name: &str, sc: &Scene, pad_x: f64, cap: &Value) {
    let k = ctl_keys(app_key());
    let (fc, cp, pill, tab0) = (cbox(cap, "fitdock-weather-toggle"), cbox(cap, "fitdock-weather-compact"), cbox(cap, "fitdocktabs"), cbox(cap, "tabsButton"));
    let (f, c, p, t) = (rect(sc, &k[0]), rect(sc, &k[1]), rect(sc, &k[2]), rect(sc, &k[3]));
    // The two inline toggles: `width:100%`, `min-height:46px` — pure box model, exact.
    same(&format!("{vp} {name} #fitdock-weather-toggle"), f, fc, 0.0);
    same(&format!("{vp} {name} #fitdock-weather-compact"), c, cp, 0.0);
    // The pill and its first button: `margin-left:auto` + two 800 13px label advances.
    same(&format!("{vp} {name} #fitdocktabs"), p, pill, 1.0);
    same(&format!("{vp} {name} #fitdock-agenda-tab"), t, tab0, 1.0);
    if pill[2] > 0.0 {
        let pill = p.expect("the pill is painted");
        let tab = t.expect("the agenda tab is painted");
        // The pill is right-aligned to `#clock`'s horizontal padding and inset by its own 1 px
        // border + 5 px padding (`#fitdocktabs{padding:5px;border:1px}`, responsive.css:228-229).
        assert!((pill[0] + pill[2] - (vw - pad_x)).abs() <= 0.01, "{vp} {name}: pill right edge {} != vw - pad {pad_x}", pill[0] + pill[2]);
        assert!((tab[0] - (pill[0] + 6.0)).abs() <= 0.01, "{vp} {name}: the first tab starts 6 px into the pill");
        // THE SEAM: the strip's info row ends `STRIP_GAP` before the pill — because F23-2 reserved
        // exactly the width F23-3 paints (`clock_paint::tabs_w` == `control_boxes`' pill).
        let info = rect(sc, &info_key(app_key())).expect("#fitclockinfo is painted in the strip");
        let seat = pill[0] - STRIP_GAP;
        assert!((info[0] + info[2] - seat).abs() <= 0.02,
            "{vp} {name}: #fitclockinfo ends {} but the pill's row starts {seat} — the strip's reserved tab width is off by {}",
            info[0] + info[2], info[0] + info[2] - seat);
        // The second tab: the capture only dumps the first (`#fitdocktabs button`), so its right end
        // is the pill's inner edge and the 7 px gap is the CSS's own
        // (`#fitdocktabs{gap:7px}`).
        let w_key = format!("{}>button#fitdock-weather-tab[1]", k[2]);
        let w = rect(sc, &w_key).expect("the weather tab is painted");
        let want_right = pill[0] + pill[2] - 6.0;
        assert!((w[0] + w[2] - want_right).abs() <= 1.0, "{vp} {name}: weather tab right {} != pill inner edge {want_right}", w[0] + w[2]);
        assert!((w[0] - (tab[0] + tab[2] + 7.0)).abs() <= 1.0, "{vp} {name}: the tab gap is 7 px");
    }
}

#[test]
fn the_dock_controls_land_where_1_5_26_puts_them_in_every_state() {
    let Ok(_) = std::env::var("DASHGO_KIOSK_FONTS") else { eprintln!("SKIP: DASHGO_KIOSK_FONTS unset"); return };
    let mut env = Env::new();
    // (viewport, the captured case, the class set it pins, natural?)
    let cases: [(&str, f64, f64, &str, (bool, bool, bool), bool); 8] = [
        ("1000x540", 1000.0, 540.0, "bal-000", (false, false, false), false),
        ("1000x540", 1000.0, 540.0, "bal-100", (true, false, false), false),
        ("1000x540", 1000.0, 540.0, "bal-110", (true, true, false), false),
        ("1000x540", 1000.0, 540.0, "bal-111", (true, true, true), false),
        ("800x480", 800.0, 480.0, "bal-000", (false, false, false), false),
        ("800x480", 800.0, 480.0, "bal-100", (true, false, false), false),
        ("800x480", 800.0, 480.0, "bal-110", (true, true, false), false),
        ("800x480", 800.0, 480.0, "bal-111", (true, true, true), false),
    ];
    for (vp, vw, vh, name, st, _) in cases {
        let cap = case(vp, name);
        let (sc, pad_x) = env.forced(vw, vh, st);
        check_state(vp, vw, vh, name, &sc, pad_x, &cap);
    }
    // The NATURAL merged path (the decision, not the apply seam): 100 at 1000x540, 111 at 800x480.
    for (vp, vw, vh, classes) in [("1000x540", 1000.0, 540.0, (true, false, false)), ("800x480", 800.0, 480.0, (true, true, true))] {
        let cap = case(vp, "bal-natural");
        let sc = env.natural(vw, vh, "balanced");
        let pad_x = clock_pad_x(if vw >= 860.0 { "dense" } else { "min" });
        check_state(vp, vw, vh, "bal-natural", &sc, pad_x, &cap);
        // ... and the natural state IS the class set the seam was forced with.
        let k = ctl_keys(app_key());
        assert_eq!(rect(&sc, &k[2]).is_some(), classes.2, "{vp}: the pill's visibility follows fit-stack");
    }
}

/// The states 1.5.26 hides must paint nothing: a hidden control has no owner key, so it cannot be
/// tapped either (`kiosk::actions` resolves owner keys). This is the other half of the gate — the
/// boxes above would also pass if the build painted a stray 0-width button.
#[test]
fn the_hidden_controls_paint_nothing() {
    let Ok(_) = std::env::var("DASHGO_KIOSK_FONTS") else { eprintln!("SKIP: DASHGO_KIOSK_FONTS unset"); return };
    let mut env = Env::new();
    for (vp, vw, vh) in [("1000x540", 1000.0, 540.0), ("800x480", 800.0, 480.0)] {
        for (name, st) in [("bal-000", (false, false, false)), ("bal-100", (true, false, false)), ("bal-110", (true, true, false)), ("bal-111", (true, true, true))] {
            let cap = case(vp, name);
            let (sc, _) = env.forced(vw, vh, st);
            let k = ctl_keys(app_key());
            for (i, key) in ["fitdock-weather-toggle", "fitdock-weather-compact", "fitdocktabs", "tabsButton"].iter().enumerate() {
                let want = cbox(&cap, key);
                if want[2] == 0.0 && want[3] == 0.0 {
                    absent(&format!("{vp} {name} {key}"), rect(&sc, &k[i]), want);
                }
            }
        }
    }
}

/// The `#app` classes the natural build resolves ARE the ones the capture recorded — the grid and
/// the controls must never be resolved from two different states.
#[test]
fn the_natural_state_is_the_captured_one() {
    let Ok(_) = std::env::var("DASHGO_KIOSK_FONTS") else { eprintln!("SKIP: DASHGO_KIOSK_FONTS unset"); return };
    let mut env = Env::new();
    for (vp, vw, vh, want) in [("1000x540", 1000.0, 540.0, "100"), ("800x480", 800.0, 480.0, "111")] {
        let geom = GeomType::from_settings(&env.data.settings);
        let chrome = dashgo_kiosk::kiosk::grid::chrome_for(&env.table, &mut env.rp, vw, vh, &geom);
        let seam = DashScene::from_payload(&env.payload);
        let clock = seam.clock(true);
        let out = build_dashboard(&env.data.clone(), &seam, (vw, vh), "balanced", &clock, &env.z, &chrome, &env.table, &mut env.rp);
        let sig: String = [out.fit.dock_weather, out.fit.dock_sidebar, out.fit.stack].iter().map(|b| if *b { '1' } else { '0' }).collect();
        assert_eq!(sig, want, "{vp}: the resolved classes");
        let cap = case(vp, "bal-natural");
        assert_eq!(cap["appClass"].as_str().unwrap_or("").contains("fit-stack"), want == "111", "{vp}: the capture's own classes");
    }
    let _ = CalChrome { wrap: [0.0; 4], port: [0.0; 4], head_h: 0.0, snapback: false, row0_top: 0.0 };
}

/// The MERGE property the parallel chunks could not see: a control must be the TOPMOST item under
/// the finger, because a press resolves against the painted list (`regions::hit` -> the owner key ->
/// `actions::resolve`). F23-3 painted all six controls on the `side` run, i.e. BEFORE the `clock`,
/// `agenda` and `weather` runs drew the boxes they sit on — so at 1000x540 the forecast toggle was
/// UNDER `section#weather`'s own background and a press there resolved to `section#weather` and
/// opened nothing. Each control now paints on the run that paints its 1.5.26 parent (`index.html:33-43`).
#[test]
fn every_control_is_the_topmost_item_under_the_finger() {
    use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture};
    use dashgo_kiosk::kiosk::regions;
    let Ok(_) = std::env::var("DASHGO_KIOSK_FONTS") else { eprintln!("SKIP: DASHGO_KIOSK_FONTS unset"); return };
    let mut env = Env::new();
    let k = ctl_keys(app_key());
    // (viewport, class set, the control's owner key, the action it must resolve to)
    let cases: [(f64, f64, (bool, bool, bool), &str); 3] = [
        (1000.0, 540.0, (true, false, false), "Forecast"),
        (1000.0, 540.0, (true, true, false), "Weather"),
        (800.0, 480.0, (true, true, true), "Agenda"),
    ];
    for (vw, vh, st, want) in cases {
        let (sc, _) = env.forced(vw, vh, st);
        let key = match st {
            (true, false, false) => &k[0],
            (true, true, false) => &k[1],
            _ => &k[3],
        };
        let r = rect(&sc, key).unwrap_or_else(|| panic!("{vw}x{vh} {st:?}: {key} is painted"));
        let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        let hit = regions::hit(&sc, x, y).unwrap_or_else(|| panic!("{vw}x{vh} {st:?}: nothing under the control"));
        assert!(hit.contains(key), "{vw}x{vh} {st:?}: the press lands on {hit}, not the control {key}");
        let got = actions::resolve(&sc, Date::new(2026, 11, 19), &hit, TapGesture::Tap);
        let want = match want {
            "Forecast" => Action::FitDockSheet { kind: dashgo_kiosk::scene_build::FitDockKind::Forecast },
            "Weather" => Action::FitDockSheet { kind: dashgo_kiosk::scene_build::FitDockKind::Weather },
            _ => Action::FitDockSheet { kind: dashgo_kiosk::scene_build::FitDockKind::Agenda },
        };
        assert_eq!(got, Some(want), "{vw}x{vh} {st:?}: the press on {key} opens the sheet");
    }
}
