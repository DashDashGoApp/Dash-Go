#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F3b-1 — the sidebar CLOCK honours `clockTextSize` / `clockTextWeight` / `clockTextFont`
//! (1.5.26 parity, `settings-runtime.js:119-126` + `sidebar-weather-messages.css:8-14`).
//!
//! Asserts at 1920x1080 (`lite`) and 1024x600 (`balanced`):
//! (a) default settings paint a scene byte-identical to untouched settings (item content
//!     hashes equal — the same items, rects and fonts the pre-F3b-1 build produced);
//! (b) `clockTextSize 1, clockTextWeight 700, clockTextFont "readable"`: `#cdate` = 30px/700/
//!     readable stack; `#ctime>span.hm` = the raw CSS clamp `min(87, (sw-40)/4.3)` (CSS keeps
//!     the un-floored font-size — the capture table carries e.g. 79.069771; only the digits
//!     LINE BOX uses the LayoutUnit floor), weight 700; the `#clock` strip grows by exactly
//!     `normalBox(readable@30/700) - normalBox(default@28/600) + Δfloor(digits)`;
//! (c) `#agendalist` moves down by exactly the strip delta and shrinks by it (it is the agenda
//!     flex remainder minus the clock, `sidebar_geom.rs:17`), the agenda rows follow it, and
//!     the `#weather` box does NOT move (its height/position are flex fractions of `vh`,
//!     independent of the clock inside `#agenda`);
//! (d) a `clockTextWeight`-only change through `DashboardBuilder::refresh` dirties exactly the
//!     clock-dependent sections (`clock` + `agenda`) and nothing else.
use std::path::PathBuf;

use dashgo_kiosk::data::typography::ClockType;
use dashgo_kiosk::layout::calendar::cal_wx_geom::FaceAt;
use dashgo_kiosk::layout::sidebar_geom::normal_box;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::sections::DashboardBuilder;
use dashgo_kiosk::scene_build::{box_items, build_dashboard, data_from_payload, text_fonts, text_items, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use dashgo_kiosk::render::scene::Scene;
use serde_json::Value;

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}
fn json(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

const CDATE: &str = "div#cdate[0]";
const HM: &str = "span.hm[0]";
const CLOCK: &str = "div#clock[0]";
const LIST: &str = "div#agendalist[1]";
const WEATHER: &str = "section#weather[1]";

/// The seam + style fixtures for one viewport, and the Chrome rect `build_dashboard` needs.
struct Ctx {
    vp: (f64, f64),
    profile: String,
    table: StyleTable,
    payload: Value,
    chrome: CalChrome,
}
fn ctx(wh: &str) -> Ctx {
    let (vw, vh): (f64, f64) = (wh[..4].parse().unwrap(), wh[5..].parse().unwrap());
    let table = StyleTable::load(&fix(&format!("styles_{wh}.json"))).expect("style table");
    let payload = json(&fix("payload/dash.json"));
    let fs = FeedScene::load(fix(&format!("scenes/dash_{vw}x{vh}.json")).to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let chrome = CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    Ctx { vp: (vw, vh), profile: table.profile.clone(), table, payload, chrome }
}

/// Build the dashboard with `apply` mutating the parsed settings before the build.
fn build(c: &Ctx, apply: impl FnOnce(&mut dashgo_kiosk::data::model::Settings)) -> Scene {
    let z = Zone::load_named("America/Chicago");
    let mut data = data_from_payload(&c.payload);
    apply(&mut data.settings);
    let seam = DashScene::from_payload(&c.payload);
    let clock = seam.clock(true);
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let mut rp = Replay::new(load_faces(&fonts));
    build_dashboard(&data, &seam, c.vp, &c.profile, &clock, &z, &c.chrome, &c.table, &mut rp).scene
}

/// The full item identity of a scene: every item's content hash, in paint order. Equal vectors
/// ⇔ byte-identical scenes (`Item::hash` covers all fields — `scene.rs:29-30`).
fn hashes(sc: &Scene) -> Vec<u64> {
    sc.items.iter().map(|it| it.hash).collect()
}

fn box_rect(sc: &Scene, tail: &str) -> [f32; 4] {
    box_items(sc).into_iter().find(|(o, _)| o.ends_with(tail)).unwrap_or_else(|| panic!("no box {tail}")).1
}
fn font_of(sc: &Scene, tail: &str) -> (String, u32, f32) {
    { let (o, stack, w, px) = text_fonts(sc).into_iter().find(|(o, ..)| o.ends_with(tail)).unwrap_or_else(|| panic!("no text run {tail}")); let _ = o; (stack, w, px) }
}
/// y of the top-most agenda row run (first glyph baseline of the list's text runs).
fn first_row_y(sc: &Scene) -> f32 {
    text_items(sc).iter().filter(|(o, _, _)| o.contains(LIST)).map(|(_, g, _)| g.iter().map(|(_, _, y)| *y).fold(f32::MAX, f32::min)).fold(f32::MAX, f32::min)
}

/// (a) Default settings (explicitly written or untouched) paint a byte-identical scene.
#[test]
fn defaults_paint_the_pre_f3b1_scene() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    for wh in ["1920x1080", "1024x600"] {
        let c = ctx(wh);
        let untouched = build(&c, |_| {});
        let explicit = build(&c, |s| {
            s.clock_text_size = 0;
            s.clock_text_weight = 600;
            s.clock_text_font = Some("default".into());
        });
        assert_eq!(hashes(&untouched), hashes(&explicit), "{wh}: explicit defaults must be byte-identical to untouched settings");
        // and the clock really carries the pinned defaults
        let (stack, w, px) = font_of(&untouched, CDATE);
        assert_eq!((w, px), (600, 28.0), "{wh}: default #cdate must be 600/28");
        assert!(stack.contains("Mono"), "{wh}: default clock stack is the mono preset: {stack}");
        println!("{wh} (a): {} items byte-identical, cdate 28px/600", untouched.items.len());
    }
}

/// (b)+(c) size 1 / weight 700 / readable at both viewports: fonts, strip arithmetic, moves.
#[test]
fn dev_device_clock_type_repaints_and_moves_the_agenda() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    for wh in ["1920x1080", "1024x600"] {
        let c = ctx(wh);
        let base = build(&c, |_| {});
        let new = build(&c, |s| {
            s.clock_text_size = 1;
            s.clock_text_weight = 700;
            s.clock_text_font = Some("readable".into());
        });
        let sw = box_rect(&base, "div#sidebar[0]")[2] as f64;

        // (b) the runs: readable stack, weight 700, the size-1 row of the CSS table.
        let (stack, w, px) = font_of(&new, CDATE);
        assert_eq!((w, px), (700, 30.0), "{wh}: #cdate must be 30px/700");
        assert!(stack.contains("Atkinson Hyperlegible"), "{wh}: readable stack must reach #cdate: {stack}");
        let raw = ((sw - 40.0) / 4.3).min(87.0); // min(87px, calc((--sidebarwidth - 40px)/4.3))
        let (hstack, hw, hpx) = font_of(&new, HM);
        assert_eq!(hw, 700, "{wh}: #ctime>span.hm weight");
        assert!((hpx as f64 - raw).abs() < 1e-3, "{wh}: hm font-size must be the raw CSS clamp {raw}, got {hpx}");
        assert!(hstack.contains("Atkinson Hyperlegible"), "{wh}: readable stack must reach #ctime: {hstack}");

        // (b) strip height: expected from the CSS arithmetic, independent of the crate's model.
        let fonts = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
        let mut rp = Replay::new(load_faces(&fonts));
        let mut nb = |stack: &str, weight: u32, px: f64| -> f64 {
            let m = rp.measure("X", stack, weight, px as f32, 0.0);
            normal_box(&FaceAt { adv: m.width, ascent: m.ascent, descent: m.descent, line_gap: m.line_gap })
        };
        let old_stack = ClockType::default().stack;
        let mut s = dashgo_kiosk::data::model::Settings::default();
        s.clock_text_size = 1;
        s.clock_text_weight = 700;
        s.clock_text_font = Some("readable".into());
        let new_stack = ClockType::from_settings(&s).stack;
        let digits_old = ((sw - 40.0) / 4.3).min(82.0).floor();
        let digits_new = ((sw - 40.0) / 4.3).min(87.0).floor();
        let want_delta = nb(&new_stack, 700, 30.0) - nb(&old_stack, 600, 28.0) + (digits_new - digits_old);
        let old_box = box_rect(&base, CLOCK);
        let new_box = box_rect(&new, CLOCK);
        println!("{wh} (b): sw={sw}, hm raw={raw:.3}, digits {digits_old}->{digits_new}, strip {:.3}->{:.3} (Δ {:.3}, want {:.3})", old_box[3], new_box[3], new_box[3] as f64 - old_box[3] as f64, want_delta);
        assert!((new_box[1] - old_box[1]).abs() < 1e-3, "{wh}: #clock top must not move");
        assert!((new_box[3] as f64 - old_box[3] as f64 - want_delta).abs() < 1e-3, "{wh}: strip delta must match the CSS arithmetic");
        // the #ctime box height follows the LayoutUnit-floored digits box (quirk Q2/Q4 model)
        assert!((box_rect(&new, "div#ctime[1]")[3] as f64 - digits_new).abs() < 1e-3, "{wh}: #ctime box = floor(clamped fs)");

        // (c) #agendalist = agenda remainder minus the clock: +Δ y, -Δ h; rows follow; weather fixed.
        let (ly, lh) = (box_rect(&base, LIST), box_rect(&new, LIST));
        println!("{wh} (c): agendalist y {:.3}->{:.3}, h {:.3}->{:.3}; weather y {:.3}->{:.3}", ly[1], lh[1], ly[3], lh[3], box_rect(&base, WEATHER)[1], box_rect(&new, WEATHER)[1]);
        assert!((lh[1] as f64 - ly[1] as f64 - want_delta).abs() < 1e-3, "{wh}: #agendalist y must move by the strip delta");
        assert!((lh[3] as f64 + want_delta - ly[3] as f64).abs() < 1e-3, "{wh}: #agendalist h must shrink by the strip delta");
        let row_move = first_row_y(&new) as f64 - first_row_y(&base) as f64;
        assert!((row_move - want_delta).abs() < 1e-2, "{wh}: the first agenda row must follow the strip (moved {row_move})");
        assert!((box_rect(&new, WEATHER)[1] - box_rect(&base, WEATHER)[1]).abs() < 1e-3, "{wh}: #weather must NOT move (flex fraction of vh, not clock-relative)");
    }
}

/// (d) a weight-only change refreshes the clock-dependent sections and nothing else.
#[test]
fn weight_change_dirties_only_clock_dependent_sections() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let wh = "1920x1080";
    let c = ctx(wh);
    let z = Zone::load_named("America/Chicago");
    let mut data = data_from_payload(&c.payload);
    let seam = DashScene::from_payload(&c.payload);
    let clock = seam.clock(true);
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&fonts));
    let mut inc = DashboardBuilder::new();
    macro_rules! names {
        () => {{
            let (_out, dirty) = inc.refresh(&data, &seam, c.vp, &c.profile, &clock, &z, &c.chrome, &c.table, &mut rp);
            let mut v: Vec<&'static str> = dirty.iter().map(|(n, _)| *n).collect();
            v.sort_unstable();
            v
        }};
    }
    let boot = names!();
    assert!(boot.contains(&"clock"), "boot refresh dirties (nearly) everything: {boot:?}");
    let none = names!();
    assert!(none.is_empty(), "no-change refresh must dirty nothing: {none:?}");
    data.settings.clock_text_weight = 800;
    let after = names!();
    println!("(d): weight-only dirty = {after:?}");
    assert!(after.contains(&"clock"), "a clockTextWeight change must dirty the clock section");
    assert!(after.contains(&"agenda"), "…and the agenda (its #agendalist box sits under #clock, so its items move)");
    for n in &after {
        assert!(matches!(*n, "clock" | "agenda"), "weight-only change must not dirty `{n}`: {after:?}");
    }
}
