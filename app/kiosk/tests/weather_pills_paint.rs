#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX13 — the sidebar's UV/AQI pills must paint their CATEGORY colour and must keep every
//! wrapped line inside their own background box.
//!
//! Two separate defects, both visible on the device and both invisible to a display-list-only
//! gate (the boxes were right; the pixels and the line count were not):
//!
//! 1. `render/boxes.rs` painted a rounded box whose four sides are all on through the "uniform
//!    ring" branch with `bc[0]` on every side. A `.pill` is `bw=[1,1,1,4]` with
//!    `bc=[--line, --line, --line, <category>]` (`app/ui/css/dashboard/weather-alerts.css:59-69`),
//!    so the 4 px left edge — the ONLY thing that distinguishes the eleven categories — came out
//!    `--line` grey: a pixel search of the whole 1920x1080 frame found no pixel within 20 levels of
//!    any category colour.
//! 2. `scene_build::weather` wrapped the pill TEXT on the SHAPED mono advance (DM Mono 14 px =
//!    8.4 px/char) while `layout::sidebar_wx::wxnow_box` sized the box on WebKit's HINTED advance
//!    (8 px/char, `run_w` -> `cal_wrap::quantized_width`). At the live column width the two
//!    disagree by exactly one line for `UV 1 Low` / `UV 6 High` / `AQI 30 Good` (hinted 64 px ==
//!    64 px content; shaped 67.2 px > 64 px), so a 22 px pill painted two 18 px line boxes: the
//!    overflow line had no background of its own and landed on the pill 3 px below it. That is the
//!    owner's "the UV and AQI pills overlap and make them difficult to read".
//!
//! The same invariant — a wrapped run may never leave the background that owns it — is asserted
//! for the calendar's two-line event chips (`.ev` `-webkit-line-clamp:2`, `calendar.css:96-104`):
//! the chip box is `6 + 22 × min(lines,2)` tall (`cal_clamp`), so both title lines must sit inside
//! it. That leg already passes on the pre-fix build; it is here so a chip whose box stops
//! covering its second line can never ship again.
use std::path::PathBuf;

use dashgo_kiosk::render::scene::Scene;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::{
    box_items, build_dashboard, data_from_payload, parse_color, text_runs, DashScene,
};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}

/// `uvCategory` bands (`weather-now.js:1-8`) with the payload value that lands in each.
const UV: [(&str, f64); 5] = [("uv-low", 1.0), ("uv-mod", 4.4), ("uv-high", 6.4), ("uv-vhigh", 9.0), ("uv-ext", 11.5)];
/// `aqiCategory` bands (`weather-now.js:9-17`).
const AQI: [(&str, f64); 6] = [
    ("aqi-good", 30.0),
    ("aqi-mod", 75.0),
    ("aqi-usg", 130.0),
    ("aqi-unh", 175.0),
    ("aqi-vunh", 250.0),
    ("aqi-haz", 350.0),
];

/// `weather-alerts.css:64-69` — the category literals, verbatim (plain hex, no `var(--…)`).
const CAT_COLOR: [(&str, &str); 11] = [
    ("uv-low", "#6fbf6f"),
    ("uv-mod", "#e0c84f"),
    ("uv-high", "#e0883f"),
    ("uv-vhigh", "#d8503f"),
    ("uv-ext", "#b06fd8"),
    ("aqi-good", "#6fbf6f"),
    ("aqi-mod", "#e0c84f"),
    ("aqi-usg", "#e0883f"),
    ("aqi-unh", "#d8503f"),
    ("aqi-vunh", "#a05fc8"),
    ("aqi-haz", "#8f3f4f"),
];

/// `.pill` line box: `floor(1.3 × 14px)` = 18 (`sidebar_wx::wxnow_box`), padding+border 4.
const PILL_LH: f64 = 18.0;

struct Built {
    rp: Option<Replay>,
    out: dashgo_kiosk::scene_build::DashBuild,
}

fn build(vp: (f64, f64), profile: &str, table: &StyleTable, rp: &mut Option<Replay>, uv: f64, aqi: f64) -> Built {
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("fonts");
    let mut payload: Value = serde_json::from_slice(&std::fs::read(fix("payload/dash.json")).expect("payload")).expect("json");
    payload["wx"]["daily"]["uv_index_max"][0] = json!(uv);
    payload["aqi"]["current"]["us_aqi"] = json!(aqi);
    let (vw, vh) = (vp.0 as u32, vp.1 as u32);
    let fs = FeedScene::load(fix(&format!("scenes/dash_{vw}x{vh}.json")).to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let chrome = dashgo_kiosk::scene_build::keys::CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let z = Zone::load_named("America/Chicago");
    let r = rp.get_or_insert_with(|| Replay::new(load_faces(&fonts)));
    let out = build_dashboard(&data, &seam, vp, profile, &clock, &z, &chrome, table, r);
    Built { rp: rp.take(), out }
}

/// The painted BOX of one pill.
fn pill_box(sc: &Scene, cat: &str) -> Option<[f32; 4]> {
    let needle = format!(">span.pill.{cat}[");
    box_items(sc).into_iter().find(|(o, _)| o.contains(&needle)).map(|(_, r)| r)
}

/// Every painted TEXT run owned by `owner`, as (text, x, y) in f64.
fn runs_of<'a>(runs: &'a [(String, String, f32, f32)], owner: &str) -> Vec<(&'a str, f64, f64)> {
    runs.iter().filter(|(o, ..)| o == owner).map(|(_, t, x, y)| (t.as_str(), *x as f64, *y as f64)).collect()
}

/// A scene rect (`f32`) as f64.
fn r64(r: [f32; 4]) -> [f64; 4] {
    [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64]
}

fn rgb3(s: &str) -> [i32; 3] {
    let c = parse_color(s);
    [c[0].round() as i32, c[1].round() as i32, c[2].round() as i32]
}

/// `(x, y)` pixel of a painted frame.
fn px(pm: &tiny_skia::Pixmap, x: f64, y: f64) -> [i32; 3] {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let (xi, yi) = ((x.floor() as usize).min(w - 1), (y.floor() as usize).min(h - 1));
    let i = (yi * w + xi) * 4;
    let d = pm.data();
    [d[i] as i32, d[i + 1] as i32, d[i + 2] as i32]
}

fn near(a: [i32; 3], b: [i32; 3], tol: i32) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= tol)
}

/// The 4 px left edge of every UV and AQI pill is its category colour
/// (`weather-alerts.css:64-69`), while the other three 1 px sides stay `--line` (`:59-63`) —
/// i.e. the rounded ring is painted PER SIDE, not once in `bc[0]`.
#[test]
fn every_pill_paints_its_category_colour_on_the_left_edge() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let line = {
        let t = StyleTable::load(&fix("styles_1920x1080.json")).expect("style table");
        rgb3(t.vars.get("--line").map(String::as_str).unwrap_or("rgb(67, 69, 79)"))
    };
    let mut fails: Vec<String> = Vec::new();
    let mut cases = 0usize;
    for (wh, profile) in [("1920x1080", "lite"), ("1024x600", "balanced")] {
        let (vw, vh) = (wh[..4].parse::<f64>().unwrap(), wh[5..].parse::<f64>().unwrap());
        let table = StyleTable::load(&fix(&format!("styles_{wh}.json"))).expect("style table");
        let mut rp: Option<Replay> = None;
        for (cat, v) in UV.iter().map(|(c, v)| (*c, *v)).chain(AQI.iter().map(|(c, v)| (*c, *v))) {
            // Keep the OTHER pill at a captured category so the pair stays the shipped two-pill row.
            let (uv, aqi) = if cat.starts_with("uv") { (v, 75.0) } else { (6.4, v) };
            let mut b = build((vw, vh), profile, &table, &mut rp, uv, aqi);
            cases += 1;
            let Some(r) = pill_box(&b.out.scene, cat).map(r64) else {
                fails.push(format!("{wh} {profile} {cat}: no painted pill box"));
                continue;
            };
            let mut painter = b.rp.take().expect("replay");
            painter.paint(&b.out.scene);
            let want = rgb3(CAT_COLOR.iter().find(|(c, _)| *c == cat).map(|(_, v)| *v).unwrap());
            // Every one of the 4 left-edge pixels, sampled at mid-height (past any corner arc).
            let ymid = r[1] + r[3] / 2.0;
            for k in 0..4 {
                let got = px(&painter.pm, r[0] + k as f64 + 0.5, ymid);
                if !near(got, want, 3) {
                    fails.push(format!("{wh} {profile} {cat}: border-left pixel {k} = {got:?}, want {want:?}"));
                }
            }
            // The 1 px RIGHT side must stay `--line` (the per-side split, not a full ring).
            let right = px(&painter.pm, r[0] + r[2] - 0.5, ymid);
            if near(right, want, 12) || !near(right, line, 40) {
                fails.push(format!("{wh} {profile} {cat}: border-right = {right:?}, want --line {line:?}"));
            }
            // ...and the corner radius is still honoured: the box corner is page, not border.
            let corner = px(&painter.pm, r[0] + 0.5, r[1] + 0.5);
            if near(corner, want, 24) || near(corner, line, 12) {
                fails.push(format!("{wh} {profile} {cat}: corner {corner:?} is painted (radius lost)"));
            }
            rp = Some(painter);
        }
    }
    assert!(fails.is_empty(), "{} of {cases} pill paints failed:\n  {}", fails.len(), fails.join("\n  "));
}

/// A wrapped pill's TEXT must never leave its own background box, the two pills must never
/// intersect, and a two-line event chip's title must stay inside the chip box.
#[test]
fn wrapped_text_never_leaves_its_background_box() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    // The value pairs bracket every band boundary that changes the pill's line count at the
    // live column width (`UV 1 Low` / `UV 6 High` / `AQI 30 Good` are the 1-line cases the
    // pre-fix painter drew as two).
    let pairs = [(2.8, 60.0), (1.0, 30.0), (6.4, 75.0), (9.0, 130.0), (11.5, 350.0), (4.4, 175.0), (7.5, 250.0)];
    let mut fails: Vec<String> = Vec::new();
    let mut pill_cases = 0usize;
    let mut chip_cases = 0usize;
    for (wh, profile) in [("1920x1080", "lite"), ("1024x600", "balanced")] {
        let (vw, vh) = (wh[..4].parse::<f64>().unwrap(), wh[5..].parse::<f64>().unwrap());
        let table = StyleTable::load(&fix(&format!("styles_{wh}.json"))).expect("style table");
        let mut rp: Option<Replay> = None;
        for (uv, aqi) in pairs {
            let b = build((vw, vh), profile, &table, &mut rp, uv, aqi);
            let sc = &b.out.scene;
            let runs = text_runs(sc);
            let mut rects: Vec<[f64; 4]> = Vec::new();
            for (o, r) in box_items(sc) {
                if !o.contains(">span.pill.") {
                    continue;
                }
                pill_cases += 1;
                let cat = o.rsplit('>').next().unwrap_or("").trim_end_matches(|c: char| c.is_ascii_digit() || c == '[' || c == ']');
                let r = r64(r);
                let cap = (((r[3] - 4.0) / PILL_LH).floor().max(1.0)) as usize;
                let lines = runs_of(&runs, &o);
                if lines.len() > cap {
                    fails.push(format!("{wh} {profile} {cat} uv={uv} aqi={aqi}: {} painted lines in a {}-line box {:?}", lines.len(), cap, r));
                }
                for (t, x, y) in &lines {
                    if *y + PILL_LH > r[1] + r[3] + 0.6 {
                        fails.push(format!("{wh} {profile} {cat}: line {t:?} at y={y} leaves its box {:?}", r));
                    }
                    if *x < r[0] || *x > r[0] + r[2] {
                        fails.push(format!("{wh} {profile} {cat}: line {t:?} at x={x} leaves its box {:?}", r));
                    }
                }
                rects.push(r);
            }
            // The two pills never intersect (row gap 3, `weather-alerts.css:58`).
            if rects.len() == 2 {
                let (a, b2) = (rects[0], rects[1]);
                let overlap = (a[0] < b2[0] + b2[2]) && (b2[0] < a[0] + a[2]) && (a[1] < b2[1] + b2[3]) && (b2[1] < a[1] + a[3]);
                if overlap {
                    fails.push(format!("{wh} {profile} uv={uv} aqi={aqi}: pills intersect {a:?} / {b2:?}"));
                }
            }
            // Two-line event chip: every `.etitle` line stays inside the chip box
            // (`.ev` clamp 2, `calendar.css:96-104`; `cal_clamp` gives it `6 + 22 × lines`).
            for (o, r) in box_items(sc) {
                if !o.contains("div.ev[") {
                    continue;
                }
                let r = r64(r);
                let lines: Vec<(String, f64, f64)> = runs
                    .iter()
                    .filter(|(ro, ..)| ro.starts_with(o.as_str()) && ro.contains("span.etitle"))
                    .map(|(_, t, x, y)| (t.clone(), *x as f64, *y as f64))
                    .collect();
                if lines.len() < 2 {
                    continue;
                }
                chip_cases += 1;
                for (t, x, y) in &lines {
                    if *y + 16.0 > r[1] + r[3] + 0.6 {
                        fails.push(format!("{wh} {profile} chip {o}: line {t:?} at y={y} leaves its box {:?}", r));
                    }
                    if *x < r[0] || *x > r[0] + r[2] {
                        fails.push(format!("{wh} {profile} chip {o}: line {t:?} at x={x} leaves its box {:?}", r));
                    }
                }
            }
        }
    }
    assert!(pill_cases > 20 && chip_cases > 6, "non-vacuity: {pill_cases} pills, {chip_cases} two-line chips");
    assert!(fails.is_empty(), "{} of {} pill / {} chip cases failed:\n  {}", fails.len(), pill_cases, chip_cases, fails.join("\n  "));
}
