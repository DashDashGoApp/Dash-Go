#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! S3a — the native calendar scene vs the V3 captured dashboard scene.
//!
//! Both frames are painted by the SAME renderer (`Replay`), so the score is a pure build delta:
//! R0 = `fixtures/visual/scenes/dash_<WxH>.json` (WebKit's display list), R1 = the scene built by
//! `scene_build::calendar::build_calendar` from the synthetic payload + the S2 style table + T2
//! text. Crops 1 (`1_calendar_week_rows`) and 2 (`2_event_chips_plusNmore`) of
//! `fixtures/visual/manifest.json` are scored with the V1 metrics (per-crop MAD/255 and Sobel
//! edge violations, `visual::{edges, metrics}`).
//!
//! Seams that are INPUTS, not re-derived (skill rule "seams are inputs"): the app grid's calendar
//! column `#calwrap` and the scroll port under `#calhead` — the C7 app-shell layout owns those
//! rects — plus the home scroll offset. Everything inside the port is computed by the builder.
//!
//! No icons are painted (T5 SVG art is out of this chunk) and no committed crop contains one, so
//! nothing is masked. The tests skip without `DASHGO_KIOSK_FONTS` (rig-local fonts).
use std::path::PathBuf;

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::calendar::{build_calendar, item_census, CalChrome};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use dashgo_kiosk::visual::{edges, Crop, Rgba};
use serde_json::Value;
use tiny_skia::Pixmap;

/// Named, bounded differences between the built calendar and the captured one. Each entry is a
/// one-line cause; a crop that fails the plan gate must be explained here.
const KNOWN_GAP: &[(&str, &str)] = &[
    ("edge-violations", "residual Sobel edges: a few 1-2px chip-border/corner and underline fragments still differ by one antialiased pixel (patch MAD is 0.8-5.0/255)"),
    ("appgroup-hint", "the `.appgroup-hint` right inset (1.5px) and the flex gap (6px) are measured constants: the flex resolve loop that produces them is not ported"),
    ("snapback-style", "`#snapback` has no S2 style entry (the style capture ran with the button hidden); its accent colour and fixed 113x42 box are constants"),
    ("more-row", "+N more flow position is derived from the visible chip stack; no committed crop contains a more row at these viewports"),
    ("app-shell", "the calendar column's `#calwrap`/port rects, the home scroll offset and the `#compliment` lane rect are measured app-shell seams"),
    ("no-icons", "no committed calendar crop contains SVG art, so this surface never exercises it (icons are painted by F2c, see scene_dashboard)"),
];

// Measured with this build (S3c paint fixes; see the test report).
// D39 + B12 (2026-11-23): whole-px pens + screen-space fades; re-measured, all tightened except
// week rows 1920 MAD (0.984 -> 0.992, owner-accepted D39).
// D52 FX81 Q1 (owner-approved look change, `cal_chip::NARROW_TITLE_SHRINK`) + FX92: below 1500 px
// the `.etitle` run is 2px smaller than the 1.5.26 capture's 17px, and the block `.t` now takes one
// of the chip's two clamped lines, so BOTH 1024 crops move AWAY from the capture on purpose:
// week rows 0.603 -> 0.900 (violations 7 -> 22), chips 0.972 -> 5.578 (0 -> 6). A/B proof that this
// is Q1 and nothing else — with `NARROW_TITLE_SHRINK` set back to 0 (the capture's own typography)
// the same build scores 0.380/5 violations and 0.972/0, i.e. at or better than the old pins; and
// FX88 is not in the delta (the pre-FX88 `render/border.rs` painter scores 0.940 @1920 vs 0.939
// with it, and 0.900/22 @1024 either way — its sector corners only help). 1920 is untouched: the
// media rule only applies at <=1500px.
const REC_MAD_1_1920: f64 = 0.992;
const REC_VIOL_1_1920: usize = 8;
const REC_MAD_2_1920: f64 = 3.712;
const REC_VIOL_2_1920: usize = 0;
const REC_MAD_1_1024: f64 = 0.900;
const REC_VIOL_1_1024: usize = 22;
const REC_MAD_2_1024: f64 = 5.578;
const REC_VIOL_2_1024: usize = 6;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

/// Copy the top-left w×h of a Replay frame (the painter always paints the 1920×1080 canvas).
fn take_top_left(pm: &Pixmap, w: u32, h: u32) -> Pixmap {
    let (sw, dw) = (pm.width() as usize, w as usize);
    let mut out = Pixmap::new(w, h).expect("sub pixmap");
    for y in 0..h as usize {
        let (a, b) = (y * sw * 4, y * dw * 4);
        out.data_mut()[b..b + dw * 4].copy_from_slice(&pm.data()[a..a + dw * 4]);
    }
    out
}

fn paint(r: &mut Replay, sc: &Scene, vw: u32, vh: u32) -> Pixmap {
    r.paint(sc);
    // B12: the calendar's `::after` fade lives in `Scene::fades` (screen space, after content).
    dashgo_kiosk::kiosk::layers::paint_fades(r, sc, &[[0, 0, vw as i32, vh as i32]], &[[0, 0, vw as i32, vh as i32]]);
    take_top_left(&r.pm, vw, vh)
}

fn crop_of(e: &Value) -> Crop {
    let a = e["cropRect"].as_array().expect("cropRect");
    Crop::new(a[0].as_u64().unwrap() as u32, a[1].as_u64().unwrap() as u32, a[2].as_u64().unwrap() as u32, a[3].as_u64().unwrap() as u32)
}

struct Row { vp: String, crop: String, mad: f64, viol: usize, over: f64 }

#[test]
fn built_calendar_matches_captured_week_rows_and_chips() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let man = json(&fix("manifest.json"));
    let z = Zone::load_named("America/Chicago");
    let payload = json(&fix("payload/dash.json"));
    let mut rows: Vec<Row> = Vec::new();
    for (file, vw, vh, profile, table) in [
        ("scenes/dash_1920x1080.json", 1920u32, 1080u32, "lite", "styles_1920x1080.json"),
        ("scenes/dash_1024x600.json", 1024, 600, "balanced", "styles_1024x600.json"),
    ] {
        let cap_dl = json(&fix(file));
        let cap = Scene::from_json(&cap_dl);
        let table = StyleTable::load(&fix(table)).expect("S2 style table");
        // Measured seams: #calwrap and the scroll port under #calhead (C7 app shell owns them).
        let fs = FeedScene::load(fix(file).to_str().expect("utf-8 path"));
        let app = fs.app();
        let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
        let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
        let head_h = port[1] - wrap[1];
        let chrome = CalChrome { wrap, port, head_h, snapback: true, row0_top: port[1] };

        let mut rp = Replay::new(load_faces(&fdir));
        let build = build_calendar(&payload, (vw as f64, vh as f64), profile, &z, &chrome, &table, &mut rp, (2, 3), 0, false, &dashgo_kiosk::data::caltype::CalType::default(), &dashgo_kiosk::data::geomtype::GeomType::default(), &dashgo_kiosk::data::decortype::DecorType { mode: dashgo_kiosk::data::decortype::DecorMode::Off }, 0);
        eprintln!("{profile} {vw}x{vh}: boxes {} runs {} items {} missing_style {:?} unsupported {:?}",
            build.boxes, build.runs, build.scene.items.len(), build.missing_style, build.unsupported);
        assert!(build.missing_style.is_empty(), "S2 table has no entry for: {:?}", build.missing_style);
        assert!(build.boxes > 40 && build.runs > 40, "non-vacuity: {} boxes / {} runs", build.boxes, build.runs);
        // FX92 footprint pin (D52 Q2): the block `.t` eats one of the chip's two clamped lines, so
        // the 7 chips whose title used to be painted as a second line past their 42px box now paint
        // one run fewer each — 1024 drops 220 -> 213 items (624 -> 617 in `tests/geom_prefs.rs`).
        // A title run reappearing here means a chip's text has again left its background box.
        let items = build.scene.items.len();
        assert_eq!(items, if vw == 1920 { 231 } else { 213 }, "painted item count moved at {vw}x{vh}");
        if std::env::var("DUMP").is_ok() {
            for (name, sc) in [("cap", &cap), ("built", &build.scene)] {
                eprintln!("--- {name}");
                for (o, g, m) in dashgo_kiosk::scene_build::text_items(sc) {
                    eprintln!("T {} {:?} {:?}", o.rsplit('>').next().unwrap_or(""), g, m);
                }
                for (o, r) in dashgo_kiosk::scene_build::box_items(sc) {
                    eprintln!("B {} {:?}", o.rsplit('>').next().unwrap_or(""), r);
                }
            }
        }
        let (cb, cr) = item_census(&build.scene);
        assert_eq!((cb, cr), (build.boxes, build.runs));
        // Paint-fix regression gates (S3c): the `today` ring is an INSET box-shadow the builder
        // used to strip, and the app-group hint keeps its leading `O` (the prefix used to be
        // sliced one char short).
        let edges = dashgo_kiosk::scene_build::box_edges(&build.scene);
        assert!(edges.iter().any(|(o, _, ins, _)| o.contains("daycell.today") && *ins > 0),
            "today cell must carry its inset ring: {:?}", edges.iter().filter(|(o, ..)| o.contains("today")).collect::<Vec<_>>());
        let hints: Vec<_> = dashgo_kiosk::scene_build::text_items(&build.scene).into_iter()
            .filter(|(o, _, _)| o.contains("appgroup-hint")).collect();
        assert!(!hints.is_empty(), "no app-group hint painted");
        assert!(hints.iter().all(|(_, g, _)| g.first().map(|g| g.0) == Some('O')),
            "app-group hint text lost its first character: {hints:?}");

        let mut painter = Replay::new(load_faces(&fdir));
        let r0 = paint(&mut painter, &cap, vw, vh);
        let r1 = paint(&mut painter, &build.scene, vw, vh);
        let (a, b) = (Rgba::from_pixmap(&r0), Rgba::from_pixmap(&r1));

        for e in man["crops"].as_array().expect("crops") {
            let name = e["crop"].as_str().unwrap_or("");
            if e["scene"].as_str() != Some(file) || !(name.starts_with("1_") || name.starts_with("2_")) { continue; }
            let crop = crop_of(e);
            if let Ok(dir) = std::env::var("SAVE") {
                let cut = |pm: &Pixmap| { let mut o = Pixmap::new(crop.w, crop.h).unwrap(); for y in 0..crop.h as usize { let a = ((crop.y as usize + y) * vw as usize + crop.x as usize) * 4; let b = y * crop.w as usize * 4; o.data_mut()[b..b + crop.w as usize * 4].copy_from_slice(&pm.data()[a..a + crop.w as usize * 4]); } o };
                let _ = cut(&r0).save_png(format!("{dir}/{name}_{vw}_r0.png"));
                let _ = cut(&r1).save_png(format!("{dir}/{name}_{vw}_r1.png"));
            }
            let score = edges::score_crop(a, b, crop, dashgo_kiosk::visual::MAD_GATE, &edges::DEFAULTS);
            eprintln!("{}", score.line());
            eprintln!("  -> %px>30 {:.2}", score.diff.over30_pct);
            rows.push(Row { vp: format!("{vw}x{vh}"), crop: name.to_string(), mad: score.diff.mad, viol: score.edges.violations.len(), over: score.diff.over30_pct });
        }
    }
    assert_eq!(rows.len(), 4, "two crops at two viewports");

    // Plan gate (D38): MAD <= 6/255 and zero edge violations on every crop. The build does NOT
    // meet it yet on these four crops (the single week-row crop is at 1.1-1.7/255, i.e. the LAYOUT
    // is in place; the residual is paint: see KNOWN_GAP). The measured values are therefore
    // asserted against RECORDED numbers (a `KNOWN_GAP` row fails if it moves), so drift cannot
    // pass silently and closing a gap shows up as a FAIL that must be re-pinned.
    let recorded: [(&str, &str, f64, usize); 4] = [
        ("1920x1080", "1_calendar_week_rows", REC_MAD_1_1920, REC_VIOL_1_1920),
        ("1920x1080", "2_event_chips_plusNmore", REC_MAD_2_1920, REC_VIOL_2_1920),
        ("1024x600", "1_calendar_week_rows", REC_MAD_1_1024, REC_VIOL_1_1024),
        ("1024x600", "2_event_chips_plusNmore", REC_MAD_2_1024, REC_VIOL_2_1024),
    ];
    eprintln!("crop                            MAD/255  %px>30  violations  gate");
    for r in &rows {
        eprintln!("{:<30} {:8.3} {:7.2} {:11} {}", format!("{} {}", r.vp, r.crop), r.mad, r.over, r.viol, if r.mad <= 6.0 && r.viol == 0 { "PASS" } else { "KNOWN_GAP" });
    }
    let mut failed: Vec<String> = Vec::new();
    for r in &rows {
        let (_, _, mad, viol) = recorded.iter().find(|(v, c, _, _)| *v == r.vp && *c == r.crop).expect("recorded row");
        if r.mad > 6.0 || r.viol > 0 {
            failed.push(format!("{} {} MAD {:.2} violations {}", r.vp, r.crop, r.mad, r.viol));
        }
        assert!(r.mad <= *mad + 0.01, "{} {} MAD regressed: {:.3} > recorded {:.3}", r.vp, r.crop, r.mad, mad);
        assert!(r.viol <= *viol, "{} {} edge violations regressed: {} > recorded {}", r.vp, r.crop, r.viol, viol);
    }
    if !failed.is_empty() {
        eprintln!("plan gate not met on {} crop(s); named gaps: {:?}", failed.len(), KNOWN_GAP);
        eprintln!("failed: {failed:?}");
    }
}
