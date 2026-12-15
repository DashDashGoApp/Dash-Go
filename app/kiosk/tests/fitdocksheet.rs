#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F23-3 GATE — the fit dock SHEET (`#fitdocksheet`) and its dock controls, against the committed
//! WebKit captures `fixtures/visual/scenes/docksheet{fc,wx,ag}{,0}_1000x540.json` (dense tier).
//!
//! What each test pins:
//! * the sheet's six boxes (root/panel/head/title/close/body) — the capture's `docksheetProbe`;
//! * the MOVED source's reflow (`div.wxday` 758x65, `#agendalist` 758x2225 at this viewport — the
//!   docked column's rows are 260x42.5, so a clone that kept the column's layout would fail here);
//! * the dock controls' VISIBILITY rules (`dashboardFitControls`, `dashboard-fit.js:115-126`) and
//!   their geometry (`fitdocktabs` / `fitdocktoggle` cropRects);
//! * every control pressing through the real route (`actions::resolve` -> `surfaces::dispatch`);
//! * Escape / `#fitdockclose` / the backdrop closing the sheet and ONLY the sheet;
//! * the move semantics: the sheet opens at the dock region's own `scrollTop`, and a row inside it
//!   resolves to the action its docked twin resolves to.
use std::cell::RefCell;
use std::path::PathBuf;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture};
use dashgo_kiosk::kiosk::overlay::{OverlayKind, OverlaySlot};
use dashgo_kiosk::kiosk::{overlay, regions, sheet_route, surfaces};
use dashgo_kiosk::render::{load_faces, Item, Replay, Scene};
use dashgo_kiosk::scene_build::fitdocksheet::{self as sheet, Kind};
use dashgo_kiosk::scene_build::fitdocksheet_ctl::{self, control_boxes, Controls};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard_docked, data_from_payload, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

const VP: (f64, f64) = (1000.0, 540.0);
const PIN: [i64; 6] = [2026, 10, 19, 12, 34, 56];

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}
fn json(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}
fn replay() -> Replay {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must point at the device font dir");
    Replay::new(load_faces(&dir))
}
fn table() -> StyleTable {
    StyleTable::load(&fix("styles_1024x600.json")).expect("S2 style table")
}
/// The dashboard data the kiosk would hold: the payload's weather/settings PLUS the events cache
/// its `dash.json` rows stand for (the live kiosk's `events.cache.json`; `data_from_payload` only
/// fills the weather half).
fn data() -> DashboardData {
    let pay = json(&fix("payload/dash.json"));
    let z = zone();
    let mut d = data_from_payload(&pay);
    let rows: Vec<dashgo_kiosk::data::model::CalendarEvent> = pay["events"].as_array().unwrap().iter().map(|e| {
        let dd = e["d"].as_i64().unwrap_or(0);
        let all_day = e["allDay"].as_bool().unwrap_or(false);
        let (h, mi) = if all_day { (0, 0) } else { (e["h"].as_i64().unwrap_or(0), e["mi"].as_i64().unwrap_or(0)) };
        let start = z.utc_from_local_pick(2026, 11, 19 + dd, h, mi, 0, false);
        let dur = e["dur"].as_i64().unwrap_or(60);
        let uid = e["uid"].as_str().unwrap_or("").to_string();
        dashgo_kiosk::data::model::CalendarEvent {
            id: uid.clone(), title: e["title"].as_str().unwrap_or("").into(), desc: String::new(),
            location: String::new(), start_ms: start,
            end_ms: (!all_day).then_some(start + dur * 60_000), all_day, uid,
            app_owner: e["owner"].as_str().unwrap_or("").into(), cal_name: "Test".into(),
            cal_color: "#8ab4d4".into(), cal_owner: "test".into(), raw: e.clone(),
        }
    }).collect();
    d.events = dashgo_kiosk::data::model::EventsCache { version: 1, generated_at: 0, window_start: 0, window_end: 0, events: rows, issues: Vec::new(), raw: pay };
    d
}
fn seam() -> DashScene {
    DashScene { pin: PIN, payload: json(&fix("payload/dash.json")) }
}
fn zone() -> Zone {
    Zone::load_named("America/Chicago")
}
fn today(z: &Zone) -> Date {
    let l = z.local(z.utc_from_local_pick(2026, 11, 19, 12, 0, 0, false));
    Date::new(l.year as i32, l.month as u8, l.day as u8)
}
fn chrome() -> CalChrome {
    CalChrome { wrap: [0.0, 0.0, VP.0 - 260.0 - 3.0, VP.1 - 99.0], port: [0.0, 45.0, VP.0 - 263.0, VP.1 - 144.0], head_h: 45.0, snapback: true, row0_top: 45.0 }
}

/// The built dashboard at VP (no dock row: the shipped default).
fn dash(rp: &mut Replay) -> Scene {
    let d = data();
    let z = zone();
    let seam = seam();
    let clock = seam.clock(true);
    build_dashboard_docked(&d, &seam, VP, &d.settings.profile, &clock, &z, &chrome(), &table(), rp, None).scene
}

fn boxes(sc: &Scene) -> Vec<(String, [f64; 4])> {
    dashgo_kiosk::scene_build::box_items(sc).into_iter().map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect()
}

fn find<'a>(bs: &'a [(String, [f64; 4])], suffix: &str) -> Option<[f64; 4]> {
    bs.iter().find(|(o, _)| o.ends_with(suffix)).map(|(_, r)| *r)
}

fn close(a: [f64; 4], b: [f64; 4], tol: f64) -> bool {
    (0..4).all(|i| (a[i] - b[i]).abs() <= tol)
}

/// Open `kind` in `slot` exactly like the frame's dispatch does.
fn open(kind: Kind, slot: &mut OverlaySlot, rp: &mut Replay, regs: &mut [regions::Region]) -> Scene {
    let d = data();
    let z = zone();
    let base = dash(rp);
    let ok = sheet_route::open(kind, slot, regs, &d, &z, today(&z), VP, Some(&table()), &base, rp);
    assert!(ok, "the sheet must open with a style table");
    base
}

/// The sheet's painted items (what the slot presents).
fn sheet_items(slot: &OverlaySlot) -> Vec<std::sync::Arc<Item>> {
    slot.active().expect("the sheet is open").items().to_vec()
}

/// The sheet's items as a `Scene` (what the producer/gates read text boxes off).
fn base_scene(items: &[std::sync::Arc<Item>]) -> Scene {
    Scene::from_json(&json!({ "items": [] })).with_items(items.to_vec())
}

fn probe(cap: &Value, key: &str) -> [f64; 4] {
    let a = cap["docksheetProbe"][key].as_array().unwrap_or_else(|| panic!("probe {key}"));
    [a[0].as_f64().unwrap(), a[1].as_f64().unwrap(), a[2].as_f64().unwrap(), a[3].as_f64().unwrap()]
}

// ---- 1. the sheet's own box model ---------------------------------------------------------------

#[test]
fn every_sheet_box_matches_the_webkit_capture() {
    let mut rp = replay();
    for (cap_name, kind) in [("docksheetfc", Kind::Forecast), ("docksheetwx", Kind::Weather), ("docksheetag", Kind::Agenda)] {
        let cap = json(&fix(&format!("scenes/{cap_name}_1000x540.json")));
        let base = dash(&mut rp);
        let (p, _) = sheet_route::build(kind, &data(), &zone(), today(&zone()), VP, &table(), &mut rp, &base, 0.0).expect("built");
        let g = p.geom;
        // `place-items:center` inside the padded grid: the panel is 760 x 496.796875 at 1000x540.
        for (name, got) in [("panel", g.panel), ("head", g.head), ("close", g.close), ("body", g.body)] {
            let want = probe(&cap, name);
            assert!(close(got, want, 0.6), "{cap_name}: {name} {got:?} != {want:?}");
        }
        // The title is a FLEX item (shrink-to-fit, so the capture's width is its text's), which the
        // glyph origin below pins exactly; its x/y/line box are the head's own.
        {
            let want = probe(&cap, "title");
            assert!((g.title[0] - want[0]).abs() <= 0.6 && (g.title[1] - want[1]).abs() <= 0.6
                && (g.title[3] - want[3]).abs() <= 0.6, "{cap_name}: title {g:?} vs {want:?}");
        }
        // The title's FIRST GLYPH is the run's own origin + its half-leading.
        let first = cap["items"].as_array().unwrap().iter().find(|i| {
            i.get("owner").and_then(Value::as_str).is_some_and(|o| o.ends_with("h2#fitdocktitle[0]~t0"))
        }).expect("the title run was captured");
        let g0 = &first["g"].as_array().unwrap()[0];
        let (gx, gy) = (g0[1].as_f64().unwrap(), g0[2].as_f64().unwrap());
        let runs = dashgo_kiosk::scene_build::text_runs(&Scene::from_json(&json!({ "items": [] })));
        let _ = runs;
        let sc = base_scene(&p.items);
        let title_run = dashgo_kiosk::scene_build::text_runs(&sc).into_iter()
            .find(|(o, _, _, _)| o.ends_with("h2#fitdocktitle[0]~t0")).expect("the native title run was painted");
        assert_eq!(title_run.1, kind.title(), "{cap_name}: the title text");
        assert!((title_run.2 as f64 - gx).abs() <= 0.6, "{cap_name}: title x {} != {gx}", title_run.2);
        assert!((title_run.3 as f64 - gy).abs() <= 0.6, "{cap_name}: title y {} != {gy}", title_run.3);
        // `#fitdockclose`'s glyph is centred in its 46 px box.
        let close_run = dashgo_kiosk::scene_build::text_runs(&sc).into_iter()
            .find(|(o, _, _, _)| o.ends_with("button#fitdockclose[0]~t0")).expect("close glyph");
        let g0 = &cap["items"].as_array().unwrap().iter().find(|i| {
            i.get("owner").and_then(Value::as_str).is_some_and(|o| o.ends_with("button#fitdockclose[0]~t0"))
        }).unwrap()["g"].as_array().unwrap()[0];
        assert!((close_run.2 as f64 - g0[1].as_f64().unwrap()).abs() <= 0.6, "{cap_name}: close glyph x");
        assert!((close_run.3 as f64 - g0[2].as_f64().unwrap()).abs() <= 0.6, "{cap_name}: close glyph y");
    }
}

// ---- 2. the moved source reflows to the body ------------------------------------------------

#[test]
fn the_moved_source_reflows_to_the_body_width() {
    let mut rp = replay();
    // fc: `#wx14`'s rows are the BODY's width (758) — the dock column's are 260 (the capture of the
    // docked state has 260x42.5 rows under `#app>#sidebar`).
    let cap = json(&fix("scenes/docksheetfc_1000x540.json"));
    let base = dash(&mut rp);
    let (p, _) = sheet_route::build(Kind::Forecast, &data(), &zone(), today(&zone()), VP, &table(), &mut rp, &base, 0.0).expect("built");
    let sc = base_scene(&p.items);
    let bs = dashgo_kiosk::scene_build::box_items(&sc);
    let row = bs.iter().find(|(o, _)| o.ends_with("div.wxday[0]")).map(|(_, r)| *r).expect("row 0");
    let want = {
        let it = cap["items"].as_array().unwrap().iter().find(|i| {
            i.get("owner").and_then(Value::as_str).is_some_and(|o| o.ends_with("div#wx14[0]>div.wxday[0]"))
        }).expect("captured row 0");
        let r = it["r"].as_array().unwrap();
        [r[0].as_f64().unwrap(), r[1].as_f64().unwrap(), r[2].as_f64().unwrap(), r[3].as_f64().unwrap()]
    };
    let row = [row[0] as f64, row[1] as f64, row[2] as f64, row[3] as f64];
    assert!(close(row, want, 0.6), "row0 {row:?} != {want:?} (the column's rows are 260x42.5)");
    // The FULL list: `dashboardFitWeatherDayLimit()` is 0 while the sheet is open, so the last day of
    // the payload is painted (the docked column stops at its 3-day preview).
    let last = p.items.iter().filter_map(|i| i.owner.as_deref()).filter(|o| o.contains("div.wxday[15]")).count();
    assert!(last > 0, "the 16th forecast day is missing: the sheet must not inherit the docked preview limit");
}

#[test]
fn the_agenda_source_reflows_to_the_body_width() {
    let mut rp = replay();
    let cap = json(&fix("scenes/docksheetag_1000x540.json"));
    let base = dash(&mut rp);
    let (p, _) = sheet_route::build(Kind::Agenda, &data(), &zone(), today(&zone()), VP, &table(), &mut rp, &base, 0.0).expect("built");
    let want = {
        let it = cap["items"].as_array().unwrap().iter().find(|i| {
            i.get("owner").and_then(Value::as_str).is_some_and(|o| o.ends_with("div.agday.today[0]"))
        }).expect("captured today block");
        let r = it["r"].as_array().unwrap();
        [r[0].as_f64().unwrap(), r[1].as_f64().unwrap(), r[2].as_f64().unwrap(), r[3].as_f64().unwrap()]
    };
    let sc = base_scene(&p.items);
    let bs = dashgo_kiosk::scene_build::box_items(&sc);
    let block = bs.iter().find(|(o, _)| o.ends_with("div.agday.today[0]")).map(|(_, r)| *r).expect("today block");
    let got = [block[0] as f64, block[1] as f64, block[2] as f64, block[3] as f64];
    // D52 (FX80) re-pin — `today block` h 218 -> 189. The capture's 218 is 1.5.26's DEAD-cascade
    // spacing (agenda_geom docs: pad 10/20/9, `.agev` margin-top 7, `.at`/`.end` at the static
    // 18/16 px); D52 Q16 makes the per-tier tokens live (dense: pad 7/13/7, margin-top
    // clamp(5px,.7vh,7px)=5) and Q16's font clamps resolve `.at`/`.end` to 15.2/13.12 px here.
    // The Q17 one-line label is NOT part of this delta: "TODAY · Thursday, Nov 19" is one line in
    // the capture too (its `.lbl` box is 24 px on both sides). The 29 px is exactly:
    //   pad_t 10->7 (-3), pad_b 9->7 (-2), 5 rows x margin-top 7->5 (-10), and the row heights
    //   the shorter time fonts produce: two `start+end` rows at_h 21+19=40 -> 18+16=34 (-6 each)
    //   and the one `start`-only row 21 -> max(18, title 19)=19 (-2). -3-2-10-6-6-2 = -29.
    let sizes = dashgo_kiosk::layout::calendar::agenda_geom::AgendaSizes::new("dense", VP.0, VP.1, 380.0, 0.0);
    let l = dashgo_kiosk::layout::calendar::agenda_geom::line122;
    let pad = (10.0 - sizes.agday_pad_t) + (9.0 - sizes.agday_pad_b) + 5.0 * (7.0 - sizes.row_margin_t);
    let timed = 2.0 * ((l(18.0) + l(16.0)) - (l(sizes.at_fs) + l(sizes.end_fs)));
    // The one `start`-only row: 1.5.26 21 px -> max(line122(at_fs)=18, title line 19) = 19.
    let one_line = l(18.0) - l(sizes.at_fs).max(l(sizes.title_fs));
    let delta = pad + timed + one_line;
    assert!((want[3] - got[3] - delta).abs() < 0.01,
        "the today block's shrink must be exactly D52's spacing+font terms: {} != {delta}", want[3] - got[3]);
    let want = [want[0], want[1], want[2], 189.0];
    assert!(close(got, want, 0.6), "today block {got:?} != {want:?}");
}

// ---- 3. the dock controls' visibility rules --------------------------------------------------

#[test]
fn the_dock_controls_follow_the_visibility_rules() {
    let table = table();
    let rows = table.vars.len();
    let _ = rows;
    // The capture's docked column (1000x540): the forecast toggle is the whole way in, and this
    // build reaches that state by MEASUREMENT (dense + a short weather box).
    let mut rp = replay();
    let sc = dash(&mut rp);
    let bs = boxes(&sc);
    let cap = json(&fix("scenes/docksheetfc0_1000x540.json"));
    let toggle = find(&bs, "button.fitdock-inline-toggle#fitdock-weather-toggle[0]").expect("the forecast toggle is painted");
    let want = cap["cropRects"]["fitdocktoggle"].as_array().unwrap();
    let want = [want[0].as_f64().unwrap(), want[1].as_f64().unwrap(), want[2].as_f64().unwrap(), want[3].as_f64().unwrap()];
    assert!(close(toggle, want, 0.6), "toggle {toggle:?} != {want:?}");
    // ... and the compact toggle / the tab pill are NOT painted in that state.
    assert!(find(&bs, "button.fitdock-inline-toggle#fitdock-weather-compact[0]").is_none());
    assert!(find(&bs, "nav#fitdocktabs[0]").is_none());
    // The 5x-8.5 px `y` residual of the tab pill is WebKit's own half-LU centring; its right edge,
    // height and each button's box are exact (they are what a finger hits).
    for (classes, fc, cp, tabs) in [
        (dashgo_kiosk::layout::sidebar_geom::Classes { dock_weather: true, dock_sidebar: false, stack: false }, true, false, false),
        (dashgo_kiosk::layout::sidebar_geom::Classes { dock_weather: true, dock_sidebar: true, stack: false }, false, true, false),
        (dashgo_kiosk::layout::sidebar_geom::Classes { dock_weather: true, dock_sidebar: true, stack: true }, false, false, true),
        (dashgo_kiosk::layout::sidebar_geom::Classes::NONE, false, false, false),
    ] {
        let c = Controls {
            classes, clock: [0.0, 0.0, VP.0, 118.0], clock_ch: 118.0, clock_pad_t: 12.0, clock_pad_b: 14.0, clock_pad_x: 13.0,
            col_x: 740.0, sw: 260.0, agenda_bottom: 540.0, weather_top: 298.0, vw: VP.0,
            clock_key: "c", ag_key: "a", w_key: "w",
        };
        let mut rp2 = replay();
        let mut m = |t: &str, w: u32, px: f64| -> f64 { rp2.measure_cached(t, sheet::SANS, w, px as f32, 0.0).width as f64 };
        let b = control_boxes(&c, &mut m);
        assert_eq!(b.forecast[2] > 0.0, fc, "{classes:?}: forecast toggle");
        assert_eq!(b.compact[2] > 0.0, cp, "{classes:?}: compact toggle");
        assert_eq!(b.pill[2] > 0.0, tabs, "{classes:?}: tab pill");
        if tabs {
            let cap = json(&fix("scenes/docksheetag0_1000x540.json"));
            let rects = cap["cropRects"]["fitdocktabs"].as_array().unwrap();
            let want = [rects[0].as_f64().unwrap(), rects[1].as_f64().unwrap(), rects[2].as_f64().unwrap(), rects[3].as_f64().unwrap()];
            // The pill's right edge and height are exact; `y` is WebKit's half-LU centring (32.5).
            assert!((b.pill[0] + b.pill[2] - (want[0] + want[2])).abs() <= 0.6, "pill right edge {:?} vs {want:?}", b.pill);
            assert!((b.pill[3] - want[3]).abs() <= 0.6, "pill height {:?} vs {want:?}", b.pill);
            assert!((b.pill[1] - want[1]).abs() <= 2.0, "pill y {:?} vs {want:?} (half-LU centring)", b.pill);
            let btns = cap["fitdocktabsProbe"]["buttons"].as_array().unwrap();
            for (i, got) in [b.agenda_tab, b.weather_tab].iter().enumerate() {
                let r: Vec<f64> = btns[i].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
                // 1 px: the button's width is its LABEL's advance, and WebKit's hinted run is
                // 0.35 px narrower than T2's shaped one at this weight/size (the glyph origin test
                // above pins the sheet's own runs to 0.6 px).
                assert!(((got[0] + got[2]) - (r[0] + r[2])).abs() <= 1.0, "tab {i} right edge: {got:?} vs {r:?}");
                assert!((got[3] - r[3]).abs() <= 0.6, "tab {i} height: {got:?} vs {r:?}");
            }
        }
    }
    // `fitdocksheet_ctl::paint` is the one entry the sidebar run calls.
    let _: fn(&dashgo_kiosk::scene_build::sidebar::SideGeom, &mut dashgo_kiosk::scene_build::Builder, &StyleTable, &mut Replay, f64) -> usize = fitdocksheet_ctl::paint;
}

// ---- 4. every control presses through the real route ------------------------------------------

#[test]
fn every_dock_control_opens_its_source() {
    let mut rp = replay();
    for (token, want) in [
        ("button.fitdock-inline-toggle#fitdock-weather-toggle[0]", Kind::Forecast),
        ("button.fitdock-inline-toggle#fitdock-weather-compact[0]", Kind::Weather),
        ("nav#fitdocktabs[0]>button#fitdock-agenda-tab[0]", Kind::Agenda),
        ("nav#fitdocktabs[0]>button#fitdock-weather-tab[1]", Kind::Weather),
    ] {
        let key = format!("html[0]>body[0]>div#app[4]>div#sidebar[0]>section#weather[1]>{token}");
        let a = actions::resolve(&Scene::from_json(&json!({ "items": [] })), Date::new(2026, 11, 19), &key, TapGesture::Tap)
            .unwrap_or_else(|| panic!("{token} resolves"));
        assert_eq!(a, Action::FitDockSheet { kind: want }, "{token}");
        let mut slot = OverlaySlot::new();
        let mut regs: Vec<regions::Region> = Vec::new();
        let line = surfaces::dispatch(&a, &mut slot, &data(), &zone(), Date::new(2026, 11, 19), Some(&table()), &dash(&mut rp), &dash(&mut rp), VP, &mut regs, &mut rp);
        assert!(line.is_empty(), "{token}: the dispatch is executed, not emitted");
        let o = slot.active().expect("a surface opened");
        assert_eq!(o.kind(), OverlayKind::FitDockSheet);
        let src = sheet::source_key(want);
        assert!(sheet_items(&slot).iter().any(|i| i.owner.as_deref().is_some_and(|o| o.starts_with(&src))),
            "{token}: the moved source is painted under {src}");
    }
    // `#fitdockclose` resolves to its own action and closes the surface.
    let key = format!("{}>button#fitdockclose[0]", sheet::head_key());
    assert_eq!(actions::resolve(&Scene::from_json(&json!({ "items": [] })), Date::new(2026, 11, 19), &key, TapGesture::Tap), Some(Action::FitDockSheetClose));
}

// ---- 5. Escape / close / backdrop -----------------------------------------------------------

#[test]
fn escape_closes_the_sheet_and_nothing_else() {
    let mut rp = replay();
    let mut regs: Vec<regions::Region> = Vec::new();
    let mut slot = OverlaySlot::new();
    let base = open(Kind::Agenda, &mut slot, &mut rp, &mut regs);
    assert!(slot.is_open());
    let before = base.items.len();
    let ev = dashgo_kiosk::input::xevents::InputEvent::Key {
        key: dashgo_kiosk::input::keys::KeyEvent::synthetic("Escape"),
        down: true,
    };
    assert!(overlay::on_key(&mut slot, &ev), "Escape is consumed by the open sheet");
    assert!(!slot.is_open(), "Escape closed the sheet");
    // ... and the dashboard is exactly the frame it was: the slot closing is not a dashboard edit.
    assert_eq!(base.items.len(), before);
    // Escape with nothing open does nothing (it must not, say, close a Control overlay from here).
    assert!(!overlay::on_key(&mut slot, &ev), "a closed slot ignores Escape");
}

#[test]
fn the_close_button_and_the_backdrop_close_the_sheet() {
    let mut rp = replay();
    for (x, y, what) in [(840.0, 64.0, "the close button"), (40.0, 520.0, "the backdrop")] {
        let mut regs: Vec<regions::Region> = Vec::new();
        let mut slot = OverlaySlot::new();
        open(Kind::Forecast, &mut slot, &mut rp, &mut regs);
        assert!(slot.is_open(), "{what}: open");
        let consumed = overlay::on_tap(&mut slot, x, y);
        assert!(consumed, "{what}: the press is consumed");
        assert!(!slot.is_open(), "{what}: closed");
    }
    // An inside tap that is not a control keeps the sheet up.
    let mut regs: Vec<regions::Region> = Vec::new();
    let mut slot = OverlaySlot::new();
    open(Kind::Forecast, &mut slot, &mut rp, &mut regs);
    assert!(overlay::on_tap(&mut slot, 500.0, 300.0));
    assert!(slot.is_open(), "an inside tap does not dismiss");
}

// ---- 6. the MOVE: scroll offset + handler identity ------------------------------------------

#[test]
fn the_sheet_opens_at_the_dock_regions_own_scroll_offset() {
    let mut rp = replay();
    // The docked 14-day region, scrolled to 96 px by the frame's own scroller. (In the dock-weather
    // state the strip is `display:none`, so the region is built here the way `layers`/`regions` own
    // it — the node's scrollTop survives being hidden, which is why the sheet inherits it.)
    let base = dash(&mut rp);
    let mut sc = dashgo_kiosk::input::scroller::Scroller::new(1100.0, 196.0);
    sc.scroll_to(96.0, false);
    assert!((sc.top() - 96.0).abs() < 0.5, "the fixture scrolled: {}", sc.top());
    let regs0 = vec![regions::Region { name: "wx14", owner: "div#wx14", rect: [740.0, 344.0, 1000.0, 540.0], content_h: 1100.0, scroller: sc }];
    let mut slot = OverlaySlot::new();
    let d = data();
    let z = zone();
    assert_eq!(sheet_route::dock_scroll_top(&regs0, Kind::Forecast), 96.0, "the carry-in reads the region's own scrollTop");
    let ok = sheet_route::open(Kind::Forecast, &mut slot, &regs0, &d, &z, today(&z), VP, Some(&table()), &base, &mut rp);
    assert!(ok);
    let o = slot.active().unwrap();
    let sc = o.scroll().expect("the 14-day list is taller than the body: it keeps a scroll port");
    assert!((sc.offset as f64 - 96.0).abs() < 0.5, "the sheet opened at {} — a CLONE would open at 0", sc.offset);
    // The moved rows paint SHIFTED by that offset (the same picture, one scroll down): the built
    // row sits at the body's top edge, the presented one 96 px above it.
    let painted = o.painted();
    let y_of = |items: &[std::sync::Arc<Item>]| -> f64 {
        let sc = base_scene(items);
        dashgo_kiosk::scene_build::box_items(&sc).into_iter()
            .find(|(o, _)| o.ends_with("div.wxday[0]")).map(|(_, r)| r[1] as f64).expect("row 0")
    };
    let (built_y, painted_y) = (y_of(&sheet_items(&slot)), y_of(&painted));
    assert!((built_y - painted_y - 96.0).abs() < 0.6, "the body is painted at scrollTop 96 ({built_y} -> {painted_y})");
    // And the dock region itself kept its offset: closing the sheet returns to the same place.
    assert!((regs0[0].scroller.top() - 96.0).abs() < 0.5);
}

#[test]
fn a_row_in_the_sheet_resolves_to_its_docked_twins_action() {
    let mut rp = replay();
    let mut regs: Vec<regions::Region> = Vec::new();
    let mut slot = OverlaySlot::new();
    let d = data();
    let z = zone();
    // The AGENDA sheet (stack): its rows are the same `div.agev` rows the docked list paints.
    let base = open(Kind::Agenda, &mut slot, &mut rp, &mut regs);
    let items = sheet_items(&slot);
    let row = items.iter().find(|i| i.owner.as_deref().is_some_and(|o| o.contains("div.agev"))).expect("a moved agenda row");
    let key = row.owner.clone().unwrap();
    let sheet_scene = base.with_items(items.clone());
    let in_sheet = actions::resolve_in_sheet(&sheet_scene, &key).expect("the sheet row resolves");
    // The same row key WITHOUT the sheet path resolves to the same action (the docked row).
    let docked_key = key.split("div#fitdockbody[").nth(1).and_then(|s| s.split_once(">div#agendalist[0]>")).map(|(_, t)| t.to_string());
    let docked = docked_key.map(|t| format!("html[0]>body[0]>div#app[4]>div#sidebar[0]>section#agenda[0]>div#agendalist[1]>{t}"));
    if let Some(k) = docked {
        let twin = actions::resolve(&base, today(&z), &k, TapGesture::Tap);
        assert_eq!(Some(in_sheet.clone()), twin, "the sheet row and its docked twin must open the same popup");
    }
    match &in_sheet {
        Action::AgendaEventPopup { uid, .. } => assert!(!uid.is_empty(), "the row carries its event's uid"),
        other => panic!("expected an agenda event popup, got {other:?}"),
    }
    // The press itself: a release on that row is routed to `sheet_route::rows` and opens the popup.
    let c = [((row.bbox[0] + row.bbox[2]) / 2.0) as f64, ((row.bbox[1] + row.bbox[3]) / 2.0) as f64];
    // (row 0's box, clamped into the sheet body)
    let consumed = sheet_route::rows(&mut slot, c[0].clamp(122.0, 878.0), c[1].clamp(101.0, 523.0), &base, &d, &z, Some(&table()), &mut rp);
    assert!(consumed, "the row press is consumed");
    let trimmed = !slot.is_open();
    let _ = trimmed; // the slot may now hold the event popup: the sheet was replaced, as 1.5.26 does
}