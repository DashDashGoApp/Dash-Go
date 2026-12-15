#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F18b gate — the day popup's writeback `+ Add event` row vs a committed WebKit capture.
//!
//! Ground truth: `fixtures/visual/scenes/dayw_1920x1080.json` — `payload/dayw.json` (the same six
//! timed rows as `day.json` plus a stubbed writeback registry with two writable calendars), opened
//! on the lite tier (List) with the row mounted. `calendarWritebackMountDayAdd`
//! (`calendar-writeback.js:165-170`) inserts
//! `div.calendar-writeback-day-add` as `.dt-popup-session`'s FIRST child, so every box below it —
//! the sticky `.dt-viewbar`, the list and every card — moves down by the row's height (58 px,
//! `day_boxes::day_add_h`), and the panel grows with it.
//!
//! The join is `tests/popup_list_capture.rs`'s: owner-keyed boxes within 1 px per edge, text runs
//! with an identical string within 1.5 px of the first glyph's origin. Three mutations prove the
//! gate bites: the SAME build with `writeback=false` (the row, and the shift it causes, is the
//! difference), a 2 px box shift and a 2 px text shift.
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use dashgo_kiosk::layout::day_timeline::build_day_model;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{box_items, build_dashboard, build_popup_day_wb, data_from_payload, text_runs, DashScene, DayText};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::pin_today;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as popup_day)");
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}

fn base_scene(vp: &str, profile: &str, table: &StyleTable, rp: &mut Replay) -> Scene {
    let payload = json(&fix("payload/dash.json"));
    let fs = FeedScene::load(fix(&format!("scenes/dash_{vp}.json")).to_str().unwrap());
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

type Rect = [f64; 4];
type Map = HashMap<String, Rect>;
type TextMap = HashMap<String, (String, f32, f32)>;

fn built_map(sc: &Scene) -> Map {
    box_items(sc).into_iter().map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect()
}
fn text_map(sc: &Scene) -> TextMap {
    text_runs(sc).into_iter().map(|(o, s, x, y)| (o, (s, x, y))).collect()
}

/// Every captured popup box (boxes are joined as soon as the capture paints one).
fn box_join(cap: &Value, built: &Map) -> (usize, usize, f64, Vec<String>) {
    let (mut total, mut matched, mut worst, mut misses) = (0, 0, 0.0f64, Vec::new());
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if !o.contains("div.daytimelinepop#pop[0]") || it["k"].as_str() != Some("b") {
            continue;
        }
        let Some(r) = it["r"].as_array() else { continue };
        let c: Vec<f64> = r.iter().map(|x| x.as_f64().unwrap()).collect();
        total += 1;
        match built.get(o) {
            Some(b) => {
                let d = (0..4).map(|i| (b[i] - c[i]).abs()).fold(0.0f64, f64::max);
                worst = worst.max(d);
                if d <= 1.0 {
                    matched += 1;
                } else {
                    misses.push(format!("{o}: webkit {c:?} vs built {b:?} (maxd {d:.3})"));
                }
            }
            None => misses.push(format!("{o}: no built item")),
        }
    }
    (matched, total, worst, misses)
}

/// Captured text runs are joined when the leaf is a run the popup spells itself — the header, the
/// view toggle and each list card's title/time — plus the writeback row's own `+ Add event`.
fn text_owner(o: &str) -> bool {
    let leaf = o.rsplit('>').next().unwrap_or(o);
    o.contains("div.daytimelinepop#pop[0]")
        && ["div#poptitle", "div#popwhen", "button#popclose", "div.dt-list-title", "div.dt-list-time", "button.dt-viewbtn", "button.calendar-writeback-btn.primary"]
            .iter()
            .any(|w| leaf.starts_with(&format!("{w}[")))
}

fn text_join(cap: &Value, built: &TextMap) -> (usize, usize, f64, Vec<String>) {
    let (mut total, mut matched, mut worst, mut misses) = (0, 0, 0.0f64, Vec::new());
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if it["k"].as_str() != Some("t") || !text_owner(o) {
            continue;
        }
        let want = it["s"].as_str().unwrap_or("");
        let first = it["g"].as_array().and_then(|g| g.first()).expect("glyph run");
        let (cx, cy) = (first[1].as_f64().unwrap(), first[2].as_f64().unwrap());
        total += 1;
        match built.get(o) {
            Some((s, bx, by)) => {
                let d = ((bx - cx as f32).abs() as f64).max((by - cy as f32).abs() as f64);
                worst = worst.max(d);
                if s != want {
                    misses.push(format!("{o}: webkit {want:?} vs built {s:?}"));
                } else if d > 1.5 {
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

fn build_capture(writeback: bool) -> (Value, Scene) {
    let vp = "1920x1080";
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let rp = replay();
    let base = base_scene(vp, "lite", &table, &mut rp.borrow_mut());
    let pay = json(&fix("payload/dayw.json"));
    let (model, day, day_ms) = {
        let z = Zone::load_named("America/Chicago");
        let pin = pay["pin"].as_array().unwrap();
        let today = pin_today(&z, pin);
        let day = pay["day"].clone();
        let day_ms = z.add_days_ms(today, day["d"].as_i64().unwrap_or(0));
        let evs: Vec<(i64, Option<i64>, bool)> = day["events"].as_array().unwrap().iter()
            .map(|e| (e["startMs"].as_i64().unwrap(), e["endMs"].as_i64(), e["allDay"].as_bool().unwrap_or(false)))
            .collect();
        (build_day_model(&z, day_ms, &evs, 1920.0, 1080.0), day, day_ms)
    };
    let z = Zone::load_named("America/Chicago");
    let dt = DayText::of(&day, day_ms, &z);
    let pop = {
        let mut r = rp.borrow_mut();
        build_popup_day_wb(&model, &dt, &table, &base, &mut r, writeback)
    };
    let mut items = base.items.clone();
    items.extend(pop.views.iter().find(|v| v.items.iter().any(|i| i.owner.as_deref().is_some_and(|o| o.contains("dt-list")))).map(|v| v.items.clone()).unwrap_or_default());
    // OT5-3: the 1920x1080 witness is the Balanced twin (`dayw_1920x1080_base`).
    (json(&fix("scenes/dayw_1920x1080_base.json")), base.with_items(items))
}

#[test]
fn day_popup_add_event_row_matches_the_capture() {
    let (cap, full) = build_capture(true);
    let built = built_map(&full);
    let texts = text_map(&full);
    let pboxes = built.keys().filter(|o| o.contains("div.daytimelinepop#pop[0]")).count();
    assert!(pboxes >= 20, "non-vacuity — only {pboxes} popup boxes");

    // The row's own box: `#popbody > .dt-popup-session > .calendar-writeback-day-add` (first child).
    assert!(
        built.keys().any(|o| o.contains("div.dt-popup-session[0]>div.calendar-writeback-day-add[0]>button.calendar-writeback-btn.primary[0]")),
        "the writeback row is painted inside .dt-popup-session, before the viewbar"
    );

    let (m, t, w, misses) = box_join(&cap, &built);
    println!("dayw: popup boxes {m}/{t} matched, worst edge delta {w:.3} px");
    assert!(t >= 15, "only {t} captured popup boxes — join vacuous");
    assert_eq!(m, t, "dayw: popup box join misses:\n{}", misses.join("\n"));

    let (mt, tt, wt, tmiss) = text_join(&cap, &texts);
    println!("dayw: popup text {mt}/{tt} matched, worst origin delta {wt:.3} px");
    assert!(tt >= 10, "only {tt} captured popup text runs — text join vacuous");
    assert_eq!(mt, tt, "dayw: popup text join misses:\n{}", tmiss.join("\n"));

    // Mutation 1 — the row's INSET: the same build without the writeback row shifts everything
    // below the session's top edge up by 58 px, so the join must fail. That is the positive proof
    // that the joined geometry is the shifted one and not the plain day popup.
    let (_, plain) = build_capture(false);
    let (m1, t1, _, _) = box_join(&cap, &built_map(&plain));
    println!("dayw: writeback=false mutation rejected ({m1}/{t1} matched)");
    assert!(m1 < t1, "removing the + Add event row did not fail the gate ({m1}/{t1})");

    // Mutation 2 — a 2 px box shift.
    let shifted: Map = built.iter().map(|(o, r)| (o.clone(), [r[0] + 2.0, r[1], r[2], r[3]])).collect();
    let (m2, t2, _, _) = box_join(&cap, &shifted);
    assert!(m2 < t2, "a 2 px box shift did not fail the gate ({m2}/{t2})");

    // Mutation 3 — a 2 px text shift.
    let moved: TextMap = texts.iter().map(|(o, (s, x, y))| (o.clone(), (s.clone(), x + 2.0, *y))).collect();
    let (m3, t3, _, _) = text_join(&cap, &moved);
    assert!(m3 < t3, "a 2 px text shift did not fail the text gate ({m3}/{t3})");
}
