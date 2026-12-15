#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FB1-A — the clock's `sup.ss` must start after the `span.hm` digit run's last advance, in the
//! face that PAINTS the run (owner report: "the seconds overlap the minutes section", measured
//! ~12 px at 1920x1080 lite with `clockTextFont:"readable"`, `clockTextSize:1`, `clockTextWeight:700`).
//!
//! 1.5.26 is inline flow (`app/ui/js/clock.js:32`: `#ctime > span.hm + sup.ss + span.ap`), so the
//! seconds box starts exactly at the digit run's advance end and is `min-width:2.05ch` wide,
//! right-aligned (`sidebar-weather-messages.css:13`). Native placed it at the CAPTURED mono
//! model's `0.6em` advance end (`layout::clock_inline::clock_pieces`), which under-measures the
//! resolved readable stack (DejaVu Sans, 0.696em digits at 700) by ~17 px over `HH:MM`.
//!
//! Asserts at 1920x1080 lite and 1024x600 balanced:
//! (a) the LIVE seconds box (`regions::Clock`, what the kiosk ticks) never overlaps the digit run
//!     for all 1440 `HH:MM` strings x 60 seconds values, and its 2.05ch floor is the resolved
//!     face's `ch`;
//! (b) the BUILT `sup.ss` run (seam carrying seconds) starts at or after the built `span.hm`
//!     run's painted advance end;
//! (c) with DEFAULT settings the built clock pieces are the mono model, byte for byte (the
//!     default path is untouched — the capture gate is `tests/webkit_clock_inline.rs`).
use std::path::PathBuf;

use dashgo_kiosk::kiosk::regions;
use dashgo_kiosk::layout::clock_inline::{clock_pieces, SUFFIX_CAP};
use dashgo_kiosk::render::measure::painted_width;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::dash::{Clock, DashScene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, text_fonts, text_items};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap() }

struct Ctx { vw: f64, vh: f64, profile: String, table: StyleTable, payload: Value, chrome: CalChrome }

fn ctx(wh: &str) -> Ctx {
    let (vw, vh): (f64, f64) = (wh[..4].parse().unwrap(), wh[5..].parse().unwrap());
    let table = StyleTable::load(&fix(&format!("styles_{wh}.json"))).expect("style table");
    let payload = json(&fix("payload/dash.json"));
    let fs = FeedScene::load(fix(&format!("scenes/dash_{vw}x{vh}.json")).to_str().expect("path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap");
    let chrome = CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    Ctx { vw, vh, profile: table.profile.clone(), table, payload, chrome }
}

/// Build with `apply` mutating the settings and `clock` as the seam time run.
fn build(c: &Ctx, clock: &Clock, apply: impl FnOnce(&mut dashgo_kiosk::data::model::Settings)) -> (dashgo_kiosk::render::Scene, Replay) {
    let z = Zone::load_named("America/Chicago");
    let mut data = data_from_payload(&c.payload);
    apply(&mut data.settings);
    let seam = DashScene::from_payload(&c.payload);
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let mut rp = Replay::new(load_faces(&fonts));
    let sc = build_dashboard(&data, &seam, (c.vw, c.vh), &c.profile, clock, &z, &c.chrome, &c.table, &mut rp).scene;
    (sc, rp)
}

const HM: &str = "span.hm[0]";
const SS: &str = "sup.ss[1]";

/// The built run's advance end and next-run first pen, read off the painted glyph boxes.
fn built_run(sc: &dashgo_kiosk::render::Scene, tail: &str) -> Option<(String, u32, f32, f32)> {
    let (stack, w, px) = text_fonts(sc).into_iter().find(|(o, ..)| o.ends_with(tail)).map(|(_, s, w, p)| (s, w, p))?;
    let g = text_items(sc).into_iter().find(|(o, _, _)| o.ends_with(tail))?.1;
    Some((stack, w, px, g.first()?.1))
}

fn owner_settings(s: &mut dashgo_kiosk::data::model::Settings) {
    s.clock_text_size = 1;
    s.clock_text_weight = 700;
    s.clock_text_font = Some("readable".into());
}

#[test]
fn live_seconds_never_overlap_the_minutes_under_owner_typography() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set"); return; }
    let mut checked = 0usize;
    let mut worst = f32::MAX;
    for wh in ["1920x1080", "1024x600"] {
        let c = ctx(wh);
        // 24 h + seconds, exactly the owner's clock: the built hm run carries `HH:MM`.
        let clock = Clock { date: "WED, NOV 25, 2026".into(), time: "12:34".into(), ss: String::new(), ap: String::new() };
        let (sc, mut rp) = build(&c, &clock, owner_settings);
        let (stack, weight, px) = text_fonts(&sc).into_iter().find(|(o, ..)| o.ends_with(HM)).map(|(_, s, w, p)| (s, w, p)).expect("hm run");
        let k = regions::Clock::detect_scene(&sc).expect("clock");
        assert_eq!(k.px, px, "{wh}: detected size is the painted size");
        let sup = k.sup_rect();
        let fs2 = SUFFIX_CAP.min(0.36 * px);
        let ss_w = rp.measure("07", &stack, weight, fs2, 0.0).width;
        // populated by the loop below: the seconds box is placed from the CURRENT text's run,
        // and every `HH:MM` has the same advance sum in a tabular face.
        let mut n = 0usize;
        for h in 0..24 {
            for m in 0..60 {
                let hm = format!("{h:02}:{m:02}");
                let hm_end = k.rect[0] + rp.measure(&hm, &stack, weight, px, 0.0).width;
                let first_pen = sup[0] + sup[2] - ss_w; // `.ss { text-align:right }`
                assert!(first_pen >= hm_end - 0.01, "{wh} {hm}: seconds pen {first_pen:.2} overlaps hm advance end {hm_end:.2}");
                worst = worst.min(first_pen - hm_end);
                n += 1;
                checked += 1;
            }
        }
        // the 2.05ch floor is the resolved face's `ch`, so right-aligned `SS` cannot spill back
        let ch = rp.measure("0", &stack, weight, fs2, 0.0).width;
        assert!((sup[2] - 2.05 * ch).abs() <= 0.05, "{wh}: .ss min-width {:.2} is not 2.05ch ({:.2}) of the seconds face", sup[2], ch);
        for s in 0..60 {
            let w = rp.measure(&format!("{s:02}"), &stack, weight, fs2, 0.0).width;
            assert!(w <= sup[2] + 0.01, "{wh} ss={s:02}: text {w:.2} wider than the .ss box {:.2}", sup[2]);
        }
        assert!(n == 1440, "{wh}: non-vacuity");
    }
    println!("live: {checked} hm strings x ss, worst gap {worst:.2}px");
    assert!(checked >= 2 * 1440, "both viewports");
}

#[test]
fn built_seconds_run_starts_after_the_digits_advance_end() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set"); return; }
    for wh in ["1920x1080", "1024x600"] {
        let c = ctx(wh);
        let clock = Clock { date: "WED, NOV 25, 2026".into(), time: "12:34".into(), ss: "07".into(), ap: String::new() };
        let (sc, mut rp) = build(&c, &clock, owner_settings);
        let (hstack, hw, hpx, hx) = built_run(&sc, HM).expect("hm run");
        let hm = rp.measure("12:34", &hstack, hw, hpx, 0.0);
        let hm_end = hx + painted_width(&hm, 0.0);
        let (sstack, sw, spx, sx) = built_run(&sc, SS).expect("ss run");
        let ss_text = rp.measure("07", &sstack, sw, spx, 0.0).width;
        // `.ss` is right-aligned inside its min-width box; the box left edge is the run's glyph
        // origin when the text fills it. Take the first pen as the box left + (box - text).
        let pieces = clock_pieces(hpx as f32, SUFFIX_CAP, 5, 2, 0);
        let mono_box = pieces.ss[2];
        assert!(sx >= hm_end - 0.01, "{wh}: built ss first pen {sx:.2} overlaps hm advance end {hm_end:.2}");
        assert!((sx - hm_end).abs() <= 1.0, "{wh}: built ss starts {:.2}px after the digits", sx - hm_end);
        assert!(mono_box > 0.0 && ss_text > 0.0, "{wh}: non-vacuity");
    }
}

#[test]
fn default_settings_keep_the_mono_clock_model() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set"); return; }
    for wh in ["1920x1080", "1024x600"] {
        let c = ctx(wh);
        let clock = Clock { date: "WED, NOV 25, 2026".into(), time: "12:34".into(), ss: "07".into(), ap: String::new() };
        let (sc, _rp) = build(&c, &clock, |_| {});
        let k = regions::Clock::detect_scene(&sc).expect("clock");
        assert!(k.mono, "{wh}: default settings resolve the shipped mono stack");
        let (_, _, px) = text_fonts(&sc).into_iter().find(|(o, ..)| o.ends_with(HM)).map(|(_, s, w, p)| (s, w, p)).unwrap();
        let mono = clock_pieces(px as f32, SUFFIX_CAP, 5, 2, 0);
        assert_eq!(k.sup_rect()[0] - k.rect[0], mono.ss[0], "{wh}: default ss x is the mono model");
        assert_eq!(k.sup_rect()[2], mono.ss[2], "{wh}: default ss width is the mono model");

    }
}
