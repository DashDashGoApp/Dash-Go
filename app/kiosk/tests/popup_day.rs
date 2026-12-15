#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F3f gate — the natively built DAY POPUP overlay vs the committed WebKit day scenes.
//!
//! Ground truth: `fixtures/visual/scenes/day_<WxH>.json` (dashboard + open popup, WebKitGTK
//! 2.52.6, pinned 2026-11-19; `payload/day.json`). The rust build is `build_dashboard` (the
//! dashboard, unchanged) + `build_popup_day` (this chunk's overlay) composited in that order.
//!
//! (a) Every captured popup-owned box that paints a rect (`>div.show#scrim` and below) has a
//!     built counterpart at the same owner key, within 1 px on all four edges. Matched/total and
//!     the worst per-edge delta are printed.
//! (b) The built frame is painted and scored against the committed PNG in the popup's own
//!     regions (panel, header, timeline grid) — per-region MAD is printed and bounded.
//! (c) Mutation proof: the same join FAILS when the hour step moves the grid (`gridHeightPx`
//!     += `hourPx`) and when the popup origin is shifted by 2 px.
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use dashgo_kiosk::layout::day_timeline::build_day_model;
use dashgo_kiosk::render::{load_faces, Item, Replay, Scene};
use dashgo_kiosk::scene_build::{box_items, build_dashboard, build_popup_day, data_from_payload, text_runs, DashScene, DayText, DayView, PopupDay};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::pin_today;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::metrics::{crop_mad, Crop, Rgba};
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;
use tiny_skia::Pixmap;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as scene_dashboard)");
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}

/// The dashboard the popup opens over: `build_dashboard` with the measured app-shell seam (the
/// same construction `tests/scene_dashboard.rs` / `tests/visual_gate.rs` use).
fn base_scene(vp: &str, profile: &str, table: &StyleTable, rp: &mut Replay) -> Scene {
    let payload = json(&fix("payload/dash.json"));
    let scene_file = fix(&format!("scenes/dash_{vp}.json"));
    let fs = FeedScene::load(scene_file.to_str().unwrap());
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let head_h = port[1] - wrap[1];
    let chrome = dashgo_kiosk::scene_build::keys::CalChrome { wrap, port, head_h, snapback: true, row0_top: port[1] };
    let (vw, vh) = (table.viewport[0] as f64, table.viewport[1] as f64);
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let z = Zone::load_named("America/Chicago");
    build_dashboard(&data, &seam, (vw, vh), profile, &clock, &z, &chrome, table, rp).scene
}

/// The C3 day model from the LIVE `{pin, day}` payload (the `feed_day` extraction), plus the day
/// object and the day's local midnight — the facts `build_popup_day` spells its text from.
fn day_model(vp: &str) -> (dashgo_kiosk::layout::day_timeline::DayModel, Value, i64) {
    let pay = json(&fix("payload/day.json"));
    let (vw, vh) = if vp == "1920x1080" { (1920.0, 1080.0) } else { (1024.0, 600.0) };
    let z = Zone::load_named("America/Chicago");
    let pin = pay["pin"].as_array().unwrap();
    let today = pin_today(&z, pin);
    let day = pay["day"].clone();
    let day_ms = z.add_days_ms(today, day["d"].as_i64().unwrap_or(0));
    let evs: Vec<(i64, Option<i64>, bool)> = day["events"].as_array().unwrap().iter()
        .map(|e| (e["startMs"].as_i64().unwrap(), e["endMs"].as_i64(), e["allDay"].as_bool().unwrap_or(false))).collect();
    (build_day_model(&z, day_ms, &evs, vw, vh), day, day_ms)
}

type Rect = [f64; 4];
type Map = HashMap<String, Rect>;
type TextMap = HashMap<String, (String, f32, f32)>;

/// The built box items of `sc` keyed by owner.
fn built_map(sc: &Scene) -> Map {
    box_items(sc).into_iter().map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect()
}

/// The structural join: every captured popup box that paints a rect, matched by owner key.
/// Returns (matched, total, worst per-edge delta, misses).
fn join(cap: &Value, built: &Map) -> (usize, usize, f64, Vec<String>) {
    let mut total = 0;
    let mut matched = 0;
    let mut worst: f64 = 0.0;
    let mut misses = Vec::new();
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if !o.contains(">div.show#scrim") || it["k"].as_str() != Some("b") { continue; }
        let Some(r) = it["r"].as_array() else { continue };
        let c: Vec<f64> = r.iter().map(|x| x.as_f64().unwrap()).collect();
        total += 1;
        match built.get(o) {
            Some(b) => {
                let d = (0..4).map(|i| (b[i] - c[i]).abs()).fold(0.0f64, f64::max);
                worst = worst.max(d);
                if d <= 1.0 { matched += 1; } else { misses.push(format!("{o}: webkit {c:?} vs built {b:?} (maxd {d:.3})")); }
            }
            None => misses.push(format!("{o}: no built item")),
        }
    }
    (matched, total, worst, misses)
}

fn take_top_left(pm: &Pixmap, w: u32, h: u32) -> Pixmap {
    let (sw, dw) = (pm.width() as usize, w as usize);
    let mut out = Pixmap::new(w, h).expect("sub pixmap");
    for y in 0..h as usize {
        let (a, b) = (y * sw * 4, y * dw * 4);
        out.data_mut()[b..b + dw * 4].copy_from_slice(&pm.data()[a..a + dw * 4]);
    }
    out
}

fn region(r: Rect, vw: u32, vh: u32) -> Crop {
    let x = r[0].max(0.0) as u32;
    let y = r[1].max(0.0) as u32;
    let w = (r[2].min(vw as f64 - r[0].max(0.0))).max(1.0) as u32;
    let h = (r[3].min(vh as f64 - r[1].max(0.0))).max(1.0) as u32;
    Crop::new(x, y, w, h)
}

/// The scene/PNG stem for a captured unit at `vp` — `_base` for the 1920x1080 Balanced witnesses.
fn stem(unit: &str, vp: &str) -> String {
    if vp == "1920x1080" { format!("{unit}_{vp}_base") } else { format!("{unit}_{vp}") }
}

#[test]
fn day_popup_builds_from_live_payload_and_matches_the_capture() {
    for (vp, profile, table_file, vw, vh) in [
        ("1920x1080", "balanced", "styles_1920x1080.json", 1920u32, 1080u32),
        ("1024x600", "balanced", "styles_1024x600.json", 1024, 600),
    ] {
        let table = StyleTable::load(&fix(table_file)).expect("S2 style table");
        let rp = replay();
        let base = base_scene(vp, profile, &table, &mut rp.borrow_mut());
        let (model, day, day_ms) = day_model(vp);
        let z = Zone::load_named("America/Chicago");
        let dt = DayText::of(&day, day_ms, &z);
        assert!(model.timeline.is_some(), "{vp}: the day payload must stage a timeline");
        let pop = {
            let mut rp = rp.borrow_mut();
            build_popup_day(&model, &dt, &table, &base, &mut rp)
        };
        // The committed captures are TIMELINE surfaces (taken before 1.5.26's tier-dependent
        // `initial`, `day-popup.js:145`, which now opens the lite tier's timed day on the List), so
        // the parity gate joins THAT view, not whichever one the tier presents first.
        let mut items = base.items.clone();
        items.extend(timeline_view(&pop).iter().cloned());
        let full = base.with_items(items);
        let built = built_map(&full);
        let in_pop = |o: &&String| o.contains("div.daytimelinepop#pop[0]");
        let tboxes = built.keys().filter(in_pop).count();
        let truns = text_map(&full).keys().filter(in_pop).count();
        assert!(tboxes >= 20, "{vp}: non-vacuity — only {tboxes} popup boxes");
        assert!(truns >= 8, "{vp}: non-vacuity — only {truns} popup text runs");

        // OT5-3: the 1920x1080 witness is the BALANCED twin (OT0's `day_1920x1080_base`), which is
        // also the view D52 presents first — the Timeline.
        let cap = json(&fix(&format!("scenes/{}.json", stem("day", vp))));
        let (matched, total, worst, misses) = join(&cap, &built);
        println!("{vp}: popup boxes {matched}/{total} matched, worst edge delta {worst:.3} px, {truns} runs");
        assert!(total >= 22, "{vp}: only {total} captured popup boxes — join vacuous");
        assert_eq!(matched, total, "{vp}: popup box join misses:\n{}", misses.join("\n"));

        // (b) The TEXT join: every captured popup-owned text run (`#poptitle`, `#popwhen`, and the
        // cards' `div.dt-event-title` / `div.dt-event-time`) must exist at the same owner key with
        // the capture's string EXACTLY and its origin within 1 px.
        let texts = text_map(&full);
        let (mt, tt, wt, tmiss) = text_join(&cap, &texts);
        println!("{vp}: popup text {mt}/{tt} matched, worst origin delta {wt:.3} px");
        assert!(tt >= 10, "{vp}: only {tt} captured popup text runs — text join vacuous");
        assert_eq!(mt, tt, "{vp}: popup text join misses:\n{}", tmiss.join("\n"));

        // Region MAD over the popup's own rects, built frame vs the committed PNG.
        let png = Pixmap::load_png(&fix(&format!("png/{}.png", stem("day", vp)))).expect("day PNG");
        let mut r = rp.borrow_mut();
        r.paint(&full);
        dashgo_kiosk::kiosk::layers::paint_fades(&mut r, &full, &[[0, 0, vw as i32, vh as i32]], &[[0, 0, vw as i32, vh as i32]]);
        let got = take_top_left(&r.pm, vw, vh);
        let cap_px = Rgba::from_pixmap(&png);
        let a = Rgba::from_pixmap(&got);
        let panel = find_rect(&built, "div.daytimelinepop#pop[0]");
        let head = find_rect(&built, "div#pophead[0]");
        // FX88: `#pop.daytimelinepop{overflow:hidden}` clips the head to the panel's 14 px top
        // corners; the painter's clip masks are RECTANGLES, so the head itself must carry the inner
        // radius (14 - the 1 px `--line` border) or its square top paints over the arc.
        let head_rad = full.items.iter()
            .find(|i| i.owner.as_deref().is_some_and(|o| o.ends_with(">div#pophead[0]")))
            .and_then(|i| i.box_geom()).map(|g| g.1);
        assert_eq!(head_rad, Some([13.0, 13.0, 0.0, 0.0]), "{vp}: #pophead must carry the panel's inner top radius");
        let grid = find_rect(&built, "div.dt-grid[0]");
        for (name, rr) in [("panel", panel), ("header", head), ("timeline", grid)] {
            let Some(rr) = rr else { continue };
            let c = region(rr, vw, vh).clamp(vw as usize, vh as usize);
            let d = crop_mad(cap_px, a, c);
            println!("{vp}/{name}: region {c:?} MAD {:.3} ({} px, {:.2}% > 30)", d.mad, d.pixels, d.over30_pct);
            assert!(d.mad < 25.0, "{vp}/{name}: popup region MAD {:.3} exceeds the gate", d.mad);
        }
        drop(r);

        // (c) Mutation proof 1 — the hour step: grow the grid by one hour step (61 px) and the
        // same join must reject it.
        let mut bad = model.clone();
        if let Some(t) = bad.timeline.as_mut() {
            t.grid_height_px += t.hour_px as f64;
        }
        let pop_bad = { let mut rp = rp.borrow_mut(); build_popup_day(&bad, &dt, &table, &base, &mut rp) };
        let mut items = base.items.clone();
        items.extend(timeline_view(&pop_bad).iter().cloned());
        let (m2, t2, _, _) = join(&cap, &built_map(&base.with_items(items)));
        assert!(m2 < t2, "{vp}: an hour-step change did not fail the gate ({m2}/{t2})");
        println!("{vp}: hour-step mutation rejected ({m2}/{t2} matched)");

        // (c) Mutation proof 2 — the popup origin: shift every built popup box 2 px right.
        let shifted: Map = built.iter().map(|(o, r)| (o.clone(), [r[0] + 2.0, r[1], r[2], r[3]])).collect();
        let (m3, t3, _, _) = join(&cap, &shifted);
        assert!(m3 < t3, "{vp}: a 2 px origin shift did not fail the gate ({m3}/{t3})");
        println!("{vp}: origin mutation rejected ({m3}/{t3} matched)");

        // (c) Mutation proof 3a — the title FORMAT: drop the weekday from the `#poptitle` run
        // (`"Thursday, November 19"` → `"November 19"`). The text join must reject the string.
        let mut narrowed = texts.clone();
        let title_key = narrowed.keys().find(|k| k.ends_with(">div#poptitle[0]~t0")).cloned().expect("poptitle run");
        let (s, x, y) = narrowed[&title_key].clone();
        let short = s.split_once(", ").map(|(_, rest)| rest.to_string()).unwrap_or(s);
        narrowed.insert(title_key, (short, x, y));
        let (m4, t4, _, _) = text_join(&cap, &narrowed);
        assert!(m4 < t4, "{vp}: a dropped weekday did not fail the text gate ({m4}/{t4})");
        println!("{vp}: title-format mutation rejected ({m4}/{t4} matched)");

        // (c) Mutation proof 3b — the text ORIGIN: shift every run 2 px and the text join must fail.
        let moved: TextMap = texts.iter().map(|(o, (s, x, y))| (o.clone(), (s.clone(), x + 2.0, *y))).collect();
        let (m5, t5, _, _) = text_join(&cap, &moved);
        assert!(m5 < t5, "{vp}: a 2 px text shift did not fail the gate ({m5}/{t5})");
        println!("{vp}: text-origin mutation rejected ({m5}/{t5} matched)");
    }
}

/// The built text runs of `sc` keyed by owner: `(string, origin x, origin y)`.
fn text_map(sc: &Scene) -> TextMap {
    text_runs(sc).into_iter().map(|(o, s, x, y)| (o, (s, x, y))).collect()
}

/// A captured text item is popup TEXT (not chrome) when its owner leaf is one of the four runs the
/// day popup spells from the payload. Calendar-name spans (`div.dt-card-cal>span`) are excluded:
/// the payload carries no `cal` object, so they have no source string.
fn popup_text_owner(o: &str) -> bool {
    let leaf = o.rsplit('>').next().unwrap_or(o);
    o.contains("div.daytimelinepop#pop[0]")
        && ["div#poptitle", "div#popwhen", "div.dt-event-title", "div.dt-event-time"]
            .iter().any(|w| leaf.starts_with(&format!("{w}[")))
}

/// The text join: (matched, total, worst origin delta, misses).
fn text_join(cap: &Value, built: &TextMap) -> (usize, usize, f64, Vec<String>) {
    let (mut total, mut matched, mut worst, mut misses) = (0, 0, 0.0f64, Vec::new());
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if it["k"].as_str() != Some("t") || !popup_text_owner(o) { continue; }
        let want = it["s"].as_str().unwrap_or("");
        let first = it["g"].as_array().and_then(|g| g.first()).expect("glyph run");
        let (cx, cy) = (first[1].as_f64().unwrap(), first[2].as_f64().unwrap());
        total += 1;
        match built.get(o) {
            Some((s, bx, by)) => {
                let (dx, dy) = ((bx - cx as f32).abs() as f64, (by - cy as f32).abs() as f64);
                let d = dx.max(dy);
                worst = worst.max(d);
                if s != want {
                    misses.push(format!("{o}: webkit {want:?} vs built {s:?}"));
                } else if d > 1.0 {
                    misses.push(format!("{o}: origin webkit ({cx}, {cy}) vs built ({bx}, {by}) (maxd {d:.3})"));
                } else {
                    matched += 1;
                }
            }
            None => misses.push(format!("{o}: no built text item for {want:?}")),
        }
    }
    (matched, total, worst, misses)
}

fn find_rect(m: &Map, suffix: &str) -> Option<Rect> {
    let want = format!(">{suffix}");
    m.iter().find(|(k, _)| k.ends_with(&want)).map(|(_, r)| *r)
}

/// The TIMELINE view's items from a build — what the committed `day_<WxH>` captures show.
fn timeline_view(pop: &PopupDay) -> Vec<Arc<Item>> {
    pop.views
        .iter()
        .find(|v| v.view == DayView::Timeline)
        .expect("the payload day stages a timeline view")
        .items
        .clone()
}
