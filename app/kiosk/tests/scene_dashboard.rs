#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! S3b — the WHOLE dashboard built natively vs the V3 captured dashboard scene.
//!
//! R0 = `fixtures/visual/scenes/dash_<WxH>.json` (WebKit's display list); R1 =
//! `scene_build::build_dashboard` from S1's typed data + the V3 chip/pin seam + the S2 style
//! table + T2 text. Both are painted by the same renderer, so the score is a pure build delta.
//!
//! Scored: crops 3 (`3_agenda_list`) and 4 (`4_sidebar_nowwx_14day`) at both viewports, plus the
//! full frame. Weather/SVG icon art is T5 (not painted by this chunk), so every captured SVG
//! rect is masked out of the comparison; the mask list is derived from the capture itself.
//!
//! Also asserted: every painted owner inside the sidebar/agenda regions of the capture has a
//! built counterpart (names, not pixels) — a silent drop fails the test.
use std::collections::HashSet;
use std::path::PathBuf;

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::metrics::{crop_mad_masked, Crop};
use dashgo_kiosk::visual::styles::StyleTable;
use dashgo_kiosk::visual::{edges, Rgba};
use serde_json::Value;
use tiny_skia::Pixmap;

/// Named, bounded differences between the built dashboard and the captured one. A failing row
/// must be explained here (one line each).
const KNOWN_GAP: &[(&str, &str)] = &[
    ("sun-times", "CLOSED by F3: `#sunrise`/`#sunset` are built (`data::sunfmt` + `layout::chromepill`); the capture carries the boot en dash because its payload had no sun times, the build shows the live `↑ —` fallback — same lane, same x/y (gated in `tests/f3_small_gaps.rs`)"),
    ("comptext", "the compliment message lane is hidden in the V3 capture (`Math.random` feed, frozen off in captures), so no text is built"),
    ("clock-year", "the clock date is DATA (the pinned time), not derived: a payload/time mismatch shows up as a whole-run difference in crop 3"),
    ("mono-advance", "EVERY built box rect equals the capture (a `DIFF=1` run prints only the pills above), so the residual MAD on crops 3/4 is glyph ink: WebKit snapped mono advances to whole CSS px, the painter uses shaped sub-pixel advances, and 18 px mono rows accumulate ~1 px by the end of a run"),
    ("text-baseline", "text runs are placed by half-leading inside their CSS line box, not on WebKit's per-span ink rectangles: single runs differ by up to 1px"),
    ("pills", "the `.wxpills` column sits 1.19 px right of the capture: the `.big` run's max-content width uses the raw seam advance, so the pill row (the first paintable box after it; `.meta` is transparent) inherits the difference"),
    ("clockpad", "`#clock`'s horizontal padding is a per-tier MEASURED constant (20/16/13/12 px), not a token `SbSizes` exposes"),
    ("calendar", "the calendar surface is S3a's (unchanged); its own gaps (inset today ring, chip colours) also appear in the full frame"),
    ("app-shell", "the app grid's column/port rects, the home scroll offset and the compliment lane box are measured app-shell seams"),
];

// Measured with this build (see the test report; a regression fails, closing a gap re-pins).
const REC: [(&str, &str, f64, usize); 6] = [
    // OT5-3 witness change: these three 1920 rows were measured against the LITE frame
    // (5.535 / 3.070 / 1.686, 14 / 12 / 36) and are re-measured against the BALANCED twin, which is
    // the frame the one-tier kiosk paints (the build is unchanged: `REC` is the only number that
    // moved, and the region proof below still bounds every delta). Measured: 6.116 / 3.622 / 1.730.
    // 2.1.2 re-pin, 6.116 -> 8.315 (edge 14 -> 32): titles stop after the two lines WebKit shows. The
    // reference here is the replayed text LIST, which keeps the lines `-webkit-line-clamp` hides, so
    // dropping them reads as a loss. Against WebKit's screenshot (`WEBKIT-PNG` above) the crop
    // improves, 9.032 -> 5.954, and `AGENDA-REGION` shows nothing outside the agenda moved.
    ("1920x1080", "3_agenda_list", 8.315, 32),
    ("1920x1080", "4_sidebar_nowwx_14day", 3.622, 19),
    ("1920x1080", "full_frame", 1.956, 53),
    // D52 (FX80 Q16-Q18 + FX81 Q1/Q2/Q9) re-pin, 3.110 -> 13.829 (edge 6 -> 89): the agenda
    // section is exactly this crop, and the fix deliberately re-flows every block there, so both
    // the MAD and every added edge violation are inside the region it owns. The region proof below
    // (`AGENDA-REGION`) keeps every pixel OUTSIDE the agenda section and outside FX81's chip boxes
    // at the old outside bounds (1024x600: MAD 1.876 vs old 2.054; 19 violations vs old 25).
    ("1024x600", "3_agenda_list", 13.829, 89),
    // B12+D39 re-measured; this row rose 4.106 -> 4.495 vs the CAPTURED list only: the balanced-tier #wx14/#agendalist fade is a
    // CSS mask the capture cannot carry; vs WebKit's screenshot the fade improves this crop
    // (5.453 -> 4.693, asserted above).
    ("1024x600", "4_sidebar_nowwx_14day", 4.495, 8),
    // D52 re-pin, 2.247 -> 4.468. Same disjoint-region decomposition as the crop row above:
    // agenda section 3.110 -> 13.829 (FX80) and FX81's chip interiors (measured footprint
    // x403-676, y412-484) carry the whole rise — outside both regions measures 1.876, under the
    // old outside bound 2.054 that follows from the two D39 rows. The `AGENDA-REGION` assertion
    // fails if anything else moves, so this number cannot absorb a new delta.
    ("1024x600", "full_frame", 4.468, 128),
];

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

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
    // B12: compose like kiosk::frame — the scroll-edge fades live in `Scene::fades` (screen-space,
    // painted after the content), exactly as WebKit pins them to the pane, not to the scroller.
    dashgo_kiosk::kiosk::layers::paint_fades(r, sc, &[[0, 0, vw as i32, vh as i32]], &[[0, 0, vw as i32, vh as i32]]);
    take_top_left(&r.pm, vw, vh)
}

fn crop_of(e: &Value) -> Crop {
    let a = e["cropRect"].as_array().expect("cropRect");
    Crop::new(a[0].as_u64().unwrap() as u32, a[1].as_u64().unwrap() as u32, a[2].as_u64().unwrap() as u32, a[3].as_u64().unwrap() as u32)
}

/// Captured SVG rects (T5 art) → a full-image mask (true = score this pixel).
fn mask_rects(rects: &[[f64; 4]], vw: u32, vh: u32) -> Vec<bool> {
    let mut mask = vec![true; (vw * vh) as usize];
    for r in rects {
        let x0 = r[0].floor().max(0.0) as usize;
        let y0 = r[1].floor().max(0.0) as usize;
        let x1 = ((r[0] + r[2]).ceil().max(0.0) as usize).min(vw as usize);
        let y1 = ((r[1] + r[3]).ceil().max(0.0) as usize).min(vh as usize);
        for y in y0..y1 {
            for x in x0..x1 {
                mask[y * vw as usize + x] = false;
            }
        }
    }
    mask
}

fn icon_mask(cap: &Value, vw: u32, vh: u32) -> (Vec<bool>, Vec<[f64; 4]>) {
    let mut rects: Vec<[f64; 4]> = Vec::new();
    for it in cap["items"].as_array().into_iter().flatten() {
        if it["k"].as_str() != Some("s") {
            continue;
        }
        let Some(r) = it["r"].as_array() else { continue };
        let v: Vec<f64> = r.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect();
        if v.len() == 4 {
            rects.push([v[0], v[1], v[2], v[3]]);
        }
    }
    (mask_rects(&rects, vw, vh), rects)
}

/// Element identity for the capture comparison: the text-run suffix (`~t0`) and the event-uid mark
/// (`~e…`, `scene_build::evuid`) are data, not element identity, so a box and its run compare by
/// element and the captured (unmarked) owners match the built (marked) ones.
fn norm(o: &str) -> String {
    let o = dashgo_kiosk::scene_build::evuid::unmark(o);
    o.rsplit_once("~t").map(|(a, _)| a.to_string()).unwrap_or_else(|| o.to_string())
}

struct Row { vp: String, crop: String, mad: f64, viol: usize, over: f64 }

#[test]
fn built_dashboard_matches_captured_sidebar_agenda_and_frame() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let z = Zone::load_named("America/Chicago");
    let payload = json(&fix("payload/dash.json"));
    // OT5-3: the 1920 witness is the Balanced twin, whose crops are registered in
    // `manifest_base.json`; the 1024 capture (already Balanced) is in `manifest.json`. Read BOTH so
    // a row's crops are found whichever manifest recorded them.
    let mans = [json(&fix("manifest.json")), json(&fix("manifest_base.json"))];
    let mut rows: Vec<Row> = Vec::new();
    for (file, vw, vh, profile, table) in [
        // OT5-3: the 1920x1080 witness is the BALANCED twin.
        ("scenes/dash_1920x1080_base.json", 1920u32, 1080u32, "balanced", "styles_1920x1080.json"),
        ("scenes/dash_1024x600.json", 1024, 600, "balanced", "styles_1024x600.json"),
    ] {
        let cap_dl = json(&fix(file));
        let cap = Scene::from_json(&cap_dl);
        let table = StyleTable::load(&fix(table)).expect("S2 style table");
        // Measured app-shell seam: #calwrap and the scroll port under #calhead.
        let fs = FeedScene::load(fix(file).to_str().expect("utf-8 path"));
        let app_path = fs.app();
        let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
        let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
        let head_h = port[1] - wrap[1];
        let chrome = dashgo_kiosk::scene_build::keys::CalChrome { wrap, port, head_h, snapback: true, row0_top: port[1] };

        let data = data_from_payload(&payload);
        let seam = DashScene::from_payload(&payload);
        let clock = seam.clock(true);
        let mut rp = Replay::new(load_faces(&fdir));
        let build = build_dashboard(&data, &seam, (vw as f64, vh as f64), profile, &clock, &z, &chrome, &table, &mut rp);
        eprintln!("{profile} {vw}x{vh}: boxes {} runs {} items {} missing_style {:?} unsupported {:?}",
            build.boxes, build.runs, build.scene.items.len(), build.missing_style, build.unsupported);
        assert!(build.missing_style.is_empty(), "S2 table has no entry for: {:?}", build.missing_style);
        assert!(build.boxes > 100 && build.runs > 200, "non-vacuity: {} boxes / {} runs", build.boxes, build.runs);

        // Every painted owner in the capture's sidebar/agenda regions must have a built
        // counterpart (SVG art and the hidden compliment text are the named exceptions).
        // B12: compositor fades are in `Scene::fades`, not the item list (they never ride a
        // scroll layer) — they count as built counterparts for their capture owners.
        let mut built: HashSet<String> = build.scene.items.iter().filter_map(|i| i.owner.as_deref().map(norm)).collect();
        built.extend(dashgo_kiosk::scene_build::fades::fade_boxes(&build.scene).into_iter().map(|(o, _, _)| norm(&o)));
        let mut missing_owners: Vec<String> = Vec::new();
        let mut checked = 0usize;
        for it in cap_dl["items"].as_array().into_iter().flatten() {
            let Some(o) = it["owner"].as_str() else { continue };
            let in_region = o.contains("div#sidebar") || o.contains("section#agenda") || o.contains("#compliment");
            let k = it["k"].as_str().unwrap_or("");
            if !in_region || !(k == "b" || k == "t") {
                continue;
            }
            checked += 1;
            let n = norm(o);
            if !built.contains(&n) && !n.contains("svg") && !n.contains("comptext") && !n.contains("suntimes") {
                missing_owners.push(n);
            }
        }
        eprintln!("owner coverage: {checked} painted owners checked, {} without a counterpart", missing_owners.len());
        assert!(checked > 100, "non-vacuity: only {checked} painted owners in the sidebar/agenda regions");
        assert!(missing_owners.is_empty(), "painted owners with no built counterpart: {missing_owners:?}");

        if std::env::var("DIFF").is_ok() {
            use std::collections::HashMap;
            let mut capr: HashMap<String, [f64; 4]> = HashMap::new();
            for it in cap_dl["items"].as_array().into_iter().flatten() {
                if it["k"].as_str() != Some("b") { continue; }
                let Some(o) = it["owner"].as_str() else { continue };
                let Some(r) = it["r"].as_array() else { continue };
                let v: Vec<f64> = r.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect();
                if v.len() == 4 { capr.insert(norm(o), [v[0], v[1], v[2], v[3]]); }
            }
            for (o, r) in dashgo_kiosk::scene_build::box_items(&build.scene) {
                let n = norm(&o);
                if let Some(c) = capr.get(&n) {
                    let d: Vec<String> = (0..4).map(|i| format!("{:+.2}", r[i] as f64 - c[i])).collect();
                    if d.iter().any(|x| x.trim_start_matches(['+', '-', '0', '.']).trim() != "") {
                        eprintln!("D {} {}", n.rsplit('>').next().unwrap_or(""), d.join(" "));
                    }
                }
            }
        }
        // G4: every built `#wx14` row rect (row box + `.ic` icon slot) equals the capture
        // within 1 px at both viewports. Row boxes always agreed; the built `.ic` slots sat at
        // a doubled pitch until the feed stopped re-adding `row.rect.y` to kids that are
        // `#wx14`-relative (scene_build/weather.rs). Named gap `wx14-row-pitch` is removed.
        {
            let rid = |o: &str| -> usize {
                match o.rfind("div.wxday[") {
                    Some(i) => o[i + 10..].split(']').next().unwrap_or("999").parse().unwrap_or(999),
                    None => 999,
                }
            };
            let seg_of = |o: &str| o.rsplit('>').next().unwrap_or("").to_string();
            let arr4 = |v: &Value| -> [f64; 4] {
                let a = v.as_array().unwrap();
                [a[0].as_f64().unwrap(), a[1].as_f64().unwrap(), a[2].as_f64().unwrap(), a[3].as_f64().unwrap()]
            };
            let within1 = |a: &[f64; 4], b: &[f64; 4]| (0..4).all(|j| (a[j] - b[j]).abs() <= 1.0);
            let mut brows: std::collections::BTreeMap<usize, [f64; 4]> = Default::default();
            for (o, r) in dashgo_kiosk::scene_build::box_items(&build.scene) {
                if seg_of(&o).starts_with("div.wxday[") {
                    brows.insert(rid(&o), [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64]);
                }
            }
            let mut bic: Vec<[f64; 4]> = dashgo_kiosk::scene_build::svg_items(&build.scene)
                .into_iter()
                .filter(|(o, _)| o.contains("div.wxday[") && o.contains("div.ic["))
                .map(|(_, r)| [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])
                .collect();
            bic.sort_by(|a, b| a[1].total_cmp(&b[1]));
            let mut crows: std::collections::BTreeMap<usize, [f64; 4]> = Default::default();
            let mut cics: Vec<[f64; 4]> = Vec::new();
            for it in cap_dl["items"].as_array().unwrap() {
                let Some(o) = it["owner"].as_str() else { continue };
                if !o.contains("div.wxday[") {
                    continue;
                }
                let k = it["k"].as_str().unwrap_or("");
                let seg = seg_of(o);
                if k == "b" && seg.starts_with("div.wxday[") {
                    crows.insert(rid(o), arr4(&it["r"]));
                }
                if k == "s" {
                    cics.push(arr4(&it["r"]));
                }
            }
            assert!(!crows.is_empty() && !cics.is_empty(), "{vw}: capture has no #wx14 rows/icons");
            for (i, c) in &crows {
                let g = brows.get(i).unwrap_or_else(|| panic!("{vw}: built row {i} missing"));
                assert!(within1(g, c), "{vw}: built row {i} {g:?} != captured {c:?}");
            }
            cics.sort_by(|a, b| a[1].total_cmp(&b[1]));
            // FX4: the build now carries EVERY row's icon (the scroll layer needs the rows below the
            // fold); the capture's display list records only on-screen elements, so join the built
            // icons that start inside the viewport against it — every captured one must match —
            // and require the rest to sit below the fold (tests/fx4_wx14_icons.rs owns "every row").
            let (on, off): (Vec<[f64; 4]>, Vec<[f64; 4]>) = bic.iter().partition(|r| r[1] < vh as f64);
            assert!(off.iter().all(|r| r[1] >= vh as f64), "{vw}: an off-screen built icon starts above the fold");
            let bic = on;
            assert_eq!(bic.len(), cics.len(), "{vw}: built on-screen wx14 icon count {} != captured {} ({bic:?} vs {cics:?})", bic.len(), cics.len());
            for (i, (g, c)) in bic.iter().zip(cics.iter()).enumerate() {
                assert!(within1(g, c), "{vw}: built wx14 .ic slot {i} {g:?} != captured {c:?}");
            }
        }
        // F2c: every captured icon rect now has a built SVG item. The mask covers only art the
        // build does not paint, and the assert below names it, so a regression cannot hide.
        let art = dashgo_kiosk::scene_build::svg_items(&build.scene);
        let (_, icons) = icon_mask(&cap_dl, vw, vh);
        let unbuilt: Vec<[f64; 4]> = icons.iter().copied()
            .filter(|r| !art.iter().any(|(_, b)| {
                // position within 0.6 px (grid/LU rounding), size within 0.02 px (a wrong size
                // would re-rasterize the art at the wrong scale)
                (0..2).all(|i| (b[i] as f64 - r[i]).abs() <= 0.6) && (2..4).all(|i| (b[i] as f64 - r[i]).abs() <= 0.02)
            }))
            .collect();
        let mask = mask_rects(&unbuilt, vw, vh);
        eprintln!("icons: {} captured rect(s), {} built svg item(s), {} unmasked", icons.len(), art.len(), icons.len() - unbuilt.len());
        // Nothing may stay masked except art the build legitimately does not paint: the moon
        // disc — 1.5.26 paints it at its own `Date.now()`
        // (weather-moon.js:4-6), so the capture's phase (its ids read `mp4266`) is not the
        // payload's pinned instant.
        let is_moon = |r: &[f64; 4]| r[2] >= 84.0 && r[3] >= 84.0;
        assert!(unbuilt.iter().all(|r| is_moon(r)), "unexpected icon rects without built art: {unbuilt:?}");
        assert!(unbuilt.iter().filter(|r| is_moon(r)).count() <= 1, "only one moon disc may be masked: {unbuilt:?}");
        let mut painter = Replay::new(load_faces(&fdir));
        let r0 = paint(&mut painter, &cap, vw, vh);
        let r1 = paint(&mut painter, &build.scene, vw, vh);
        let (a, b) = (Rgba::from_pixmap(&r0), Rgba::from_pixmap(&r1));

        let mut crops: Vec<(String, Crop)> = vec![("full_frame".into(), Crop::new(0, 0, vw, vh))];
        for man in &mans {
            for e in man["crops"].as_array().expect("crops") {
                let name = e["crop"].as_str().unwrap_or("");
                if e["scene"].as_str() == Some(file) && (name.starts_with("3_") || name.starts_with("4_")) {
                    crops.push((name.to_string(), crop_of(e)));
                }
            }
        }
        assert_eq!(crops.len(), 3, "two named crops + the full frame");
        for (name, crop) in &crops {
            let (name, crop) = (name.as_str(), *crop);
            if let Ok(dir) = std::env::var("SAVE") {
                let cut = |pm: &Pixmap| {
                    let mut o = Pixmap::new(crop.w, crop.h).unwrap();
                    for y in 0..crop.h as usize {
                        let a = ((crop.y as usize + y) * vw as usize + crop.x as usize) * 4;
                        let bb = y * crop.w as usize * 4;
                        o.data_mut()[bb..bb + crop.w as usize * 4].copy_from_slice(&pm.data()[a..a + crop.w as usize * 4]);
                    }
                    o
                };
                let _ = cut(&r0).save_png(format!("{dir}/{name}_{vw}_r0.png"));
                let _ = cut(&r1).save_png(format!("{dir}/{name}_{vw}_r1.png"));
            }
            // B12: the captured display list (r0) cannot carry a CSS `mask-image`, so a correct mask
            // fade raises r0-vs-r1 MAD. The arbiter for the fades is WebKit's own screenshot: the
            // built frame WITH its fades must be closer to it than the same frame without them.
            {
                let png = Pixmap::load_png(fix(&format!("png/dash_{vw}x{vh}.png"))).expect("WebKit screenshot fixture");
                let wpm = take_top_left(&png, vw, vh);
                let w = Rgba::from_pixmap(&wpm);
                let mut p2 = Replay::new(load_faces(&fdir));
                p2.paint(&build.scene);
                let nofade = take_top_left(&p2.pm, vw, vh);
                let nf = Rgba::from_pixmap(&nofade);
                let (with_f, without_f) = (crop_mad_masked(b, w.clone(), crop, &mask).mad, crop_mad_masked(nf, w, crop, &mask).mad);
                eprintln!("WEBKIT-PNG {name} {vw}: built+fades {with_f:.3} vs built-no-fades {without_f:.3}");
                assert!(with_f + 0.02 < without_f, "{name} {vw}: fades must move the built frame toward WebKit's pixels ({with_f:.3} vs no-fade {without_f:.3})");
            }
            let diff = crop_mad_masked(a, b, crop, &mask);
            // D52 region proof. Two owner-approved look fixes moved the dashboard's pixels and the
            // full frame is the sum of disjoint regions, so the rise is provable per region.
            // The record is D39's (all six rows re-measured together), where `3_agenda_list` IS
            // `section#agenda` (the crop rect equals the captured section box at both viewports):
            //   old_full * n_all = old_agenda * n_in + old_outside * (n_all - n_in)
            // gives the OLD outside-agenda MAD exactly, with no rebuild.
            //   * agenda section      -> FX80 (D52 Q16-Q18, re-pinned above): 3.110 -> 13.829.
            //   * captured `.ev` chip boxes -> FX81 (D52 Q1/Q2/Q9): the ≤1500 px title shrink, the
            //     blocked `.t` and the `+N more` size move glyphs inside the chips only (measured
            //     footprint at 1024x600: x403-676, y412-484, the last week row's chips).
            //   * everything else     -> must still hold the OLD outside-agenda bound.
            // A rebuild of the tree WITHOUT FX81 (its src reverted) measures outside 1.915 at
            // 1024x600 — under the old 2.054 — so FX80 alone never leaves the agenda section, and
            // the whole excess is FX81's declared chip delta.
            if name == "full_frame" {
                let ag = crops.iter().find(|(n, _)| n.starts_with("3_")).map(|(_, c)| *c).expect("the agenda crop");
                let (mut m_in, mut m_out) = (mask.clone(), mask.clone());
                for y in 0..vh as usize {
                    for x in 0..vw as usize {
                        let inside = x >= ag.x as usize && x < (ag.x + ag.w) as usize
                            && y >= ag.y as usize && y < (ag.y + ag.h) as usize;
                        if inside { m_out[y * vw as usize + x] = false } else { m_in[y * vw as usize + x] = false }
                    }
                }
                let d_in = crop_mad_masked(a, b, ag, &m_in);
                let d_out = crop_mad_masked(a, b, crop, &m_out);
                let mut m_chipfree = m_out.clone();
                let mut chips: Vec<[f64; 4]> = Vec::new();
                for it in cap_dl["items"].as_array().into_iter().flatten() {
                    let Some(o) = it["owner"].as_str() else { continue };
                    if it["k"].as_str() != Some("b") || !(o.contains("div.ev[") || o.contains("div.ev.appcalgroup[")) {
                        continue;
                    }
                    let Some(r) = it["r"].as_array() else { continue };
                    let v: Vec<u32> = r.iter().map(|x| x.as_f64().unwrap_or(0.0).max(0.0) as u32).collect();
                    if v.len() != 4 { continue }
                    chips.push([v[0] as f64, v[1] as f64, (v[0] + v[2]) as f64, (v[1] + v[3]) as f64]);
                    for y in v[1]..(v[1] + v[3]).min(vh) {
                        for x in v[0]..(v[0] + v[2]).min(vw) {
                            m_chipfree[(y * vw + x) as usize] = false;
                        }
                    }
                }
                let d_chipfree = crop_mad_masked(a, b, crop, &m_chipfree);
                let (old_full, old_ag, old_viol) = if vw == 1024 { (2.247, 3.110, 25) } else { (1.716, 5.535, 36) };
                let (n_all, n_in) = (diff.pixels as f64, d_in.pixels as f64);
                let old_out = (old_full * n_all - old_ag * n_in) / (n_all - n_in);
                eprintln!("AGENDA-REGION {vw}x{vh}: agenda {:.3} ({:.0} px) / outside {:.3} ({} px) / outside-minus-chips {:.3} ({} px); old outside {old_out:.3}",
                    d_in.mad, d_in.pixels as f64, d_out.mad, d_out.pixels, d_chipfree.mad, d_chipfree.pixels);
                assert!(d_chipfree.mad <= old_out + 0.01,
                    "{vw}x{vh}: a pixel outside the agenda section and FX81's chip boxes moved: {:.3} > old {old_out:.3}",
                    d_chipfree.mad);
                // The same split for the edge gate: every violation the D52 re-flow adds must sit
                // INSIDE the agenda section, so the rest of the frame keeps its old count.
                let sc = edges::score_crop(a, b, crop, dashgo_kiosk::visual::MAD_GATE, &edges::DEFAULTS);
                let inside_ag = |v: &edges::Violation| {
                    let cx = v.bbox.x as f64 + v.bbox.w as f64 / 2.0;
                    let cy = v.bbox.y as f64 + v.bbox.h as f64 / 2.0;
                    cx >= ag.x as f64 && cx < (ag.x + ag.w) as f64 && cy >= ag.y as f64 && cy < (ag.y + ag.h) as f64
                };
                let in_ag = sc.edges.violations.iter().filter(|v| inside_ag(v)).count();
                let in_chip = sc.edges.violations.iter().filter(|v| {
                    let (x0, y0) = (v.bbox.x as f64, v.bbox.y as f64);
                    let (x1, y1) = (x0 + v.bbox.w as f64, y0 + v.bbox.h as f64);
                    chips.iter().any(|c| x0 < c[2] && x1 > c[0] && y0 < c[3] && y1 > c[1])
                }).count();
                eprintln!("AGENDA-REGION {vw}x{vh}: edge violations {} total, {in_ag} in the agenda section, {in_chip} in chip boxes",
                    sc.edges.violations.len());
                assert!(sc.edges.violations.len() - in_ag - in_chip <= old_viol,
                    "{vw}x{vh}: {} edge violation(s) outside the agenda section and the chip boxes, old bound {old_viol}",
                    sc.edges.violations.len() - in_ag - in_chip);
            }
            let score = edges::score_crop(a, b, crop, dashgo_kiosk::visual::MAD_GATE, &edges::DEFAULTS);
            // Edge violations inside a masked icon rect are T5 art, not layout drift.
            let viol = score.edges.violations.iter().filter(|v| {
                !icons.iter().any(|r| {
                    let (x0, y0) = (r[0], r[1]);
                    let (x1, y1) = (r[0] + r[2], r[1] + r[3]);
                    let (vx0, vy0) = (v.bbox.x as f64, v.bbox.y as f64);
                    let (vx1, vy1) = (vx0 + v.bbox.w as f64, vy0 + v.bbox.h as f64);
                    vx0 < x1 && vx1 > x0 && vy0 < y1 && vy1 > y0
                })
            }).count();
            eprintln!("{} {} MAD {:.3} %px>30 {:.2} violations {} (masked-art-free)", name, format!("{vw}x{vh}"), diff.mad, diff.over30_pct, viol);
            rows.push(Row { vp: format!("{vw}x{vh}"), crop: name.to_string(), mad: diff.mad, viol, over: diff.over30_pct });
        }
    }
    assert_eq!(rows.len(), 6, "three crops at two viewports");

    eprintln!("crop                                        MAD/255  %px>30  violations  gate");
    for r in &rows {
        eprintln!("{:<42} {:8.3} {:7.2} {:11} {}", format!("{} {}", r.vp, r.crop), r.mad, r.over, r.viol, if r.mad <= 6.0 && r.viol == 0 { "PASS" } else { "KNOWN_GAP" });
    }
    for r in &rows {
        let (_, _, mad, viol) = REC.iter().find(|(v, c, _, _)| *v == r.vp && *c == r.crop).expect("recorded row");
        assert!(r.mad <= *mad + 0.01, "{} {} MAD regressed: {:.3} > recorded {:.3}", r.vp, r.crop, r.mad, mad);
        assert!(r.viol <= *viol, "{} {} edge violations regressed: {} > recorded {}", r.vp, r.crop, r.viol, viol);
    }
    let failed: Vec<String> = rows.iter().filter(|r| r.mad > 6.0 || r.viol > 0).map(|r| format!("{} {}", r.vp, r.crop)).collect();
    if !failed.is_empty() {
        eprintln!("plan gate not met on {} crop(s) (named gaps: {:?})", failed.len(), KNOWN_GAP.iter().map(|(k, _)| *k).collect::<Vec<_>>());
    }
}
