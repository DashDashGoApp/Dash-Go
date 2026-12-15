#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! 2.0.0 multi-day gate: span bars and the event lists they push down, against WebKit.
//!
//! Ground truth: `fixtures/visual/scenes/dashspan_1920x1080_base.json`, captured from the 1.5.26 UI
//! in WebKitGTK 2.52.6 at 1920x1080 balanced (`tools/capture/capture_scenes.sh dashspan` with
//! `DASHGO_SCENE_PROFILE=balanced DASHGO_SCENE_SUFFIX=_base`) over `payload/dashspan.json`: the dash
//! payload plus seven multi-day events — an all-day span crossing a week boundary, a timed span with
//! start/end times, three stacked lanes, a fourth overlapping span that 1.5.26 demotes back to the
//! day cells, and an out-of-month `.other` bar.
//!
//! Before this gate the native port had two holes nothing caught (no captured dash scene carried a
//! multi-day event): an all-day span drew only its first day, and a crossed cell's chips painted
//! OVER the bars instead of starting under the span stack (`--cell-span-offset`). Every on-screen
//! span bar, chip and `+N more` row must land within 1 px of WebKit's, with the same bar titles.
use std::path::PathBuf;

use dashgo_kiosk::data::model::Settings;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::{box_items, build_dashboard, data_from_payload, text_runs, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json_at(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

/// Owner key from `body` down, with every `~tag` decoration dropped (`div.spanbar[0]~c5`).
fn bare(o: &str) -> String {
    let body = o.split_once('>').map(|(_, r)| r).unwrap_or(o);
    body.split('>').map(|s| s.split('~').next().unwrap()).collect::<Vec<_>>().join(">")
}
fn kind(o: &str) -> Option<&'static str> {
    let b = bare(o);
    if !b.contains("weekrow") { return None }
    let last = b.rsplit('>').next().unwrap_or("");
    let cls: Vec<&str> = last.split('[').next().unwrap_or("").split('.').collect();
    if cls.contains(&"spanbar") { Some("SPAN") }
    else if cls.contains(&"ev") && !b.contains("spanbar") { Some("EV") }
    else if cls.contains(&"more") { Some("MORE") }
    else { None }
}

#[derive(Debug, Clone)]
struct Rec { kind: &'static str, r: [f64; 4], text: String }

/// SPAN/EV/MORE records whose box starts on screen (WebKit's capture holds the viewport only).
fn records(boxes: &[(String, [f64; 4])], texts: &[(String, String)], vh: f64) -> Vec<Rec> {
    let mut out: Vec<Rec> = boxes.iter().filter_map(|(o, r)| {
        let k = kind(o)?;
        if r[1] >= vh { return None }
        let bo = bare(o);
        let text: Vec<&str> = texts.iter().filter(|(to, _)| { let b = bare(to); b == bo || b.starts_with(&format!("{bo}>")) }).map(|(_, s)| s.as_str()).collect();
        Some(Rec { kind: k, r: *r, text: text.concat() })
    }).collect();
    out.sort_by(|a, b| a.r[1].total_cmp(&b.r[1]).then(a.r[0].total_cmp(&b.r[0])).then(a.kind.cmp(b.kind)));
    out
}

fn native(payload: &Value, cap: &str, table: &StyleTable) -> (Vec<(String, [f64; 4])>, Vec<(String, String)>) {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must point at the dev device font dir");
    let mut rp = Replay::new(load_faces(&dir));
    let fs = FeedScene::load(cap);
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let chrome = dashgo_kiosk::scene_build::keys::CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    let mut data = data_from_payload(payload);
    data.settings = Settings::from_value(&json!({ "clock24": true, "firstDayOfWeek": 0, "showIsoWeekNumbers": false, "weeksAbove": 2, "weeksBelow": 3 }));
    let seam = DashScene::from_payload(payload);
    let clock = seam.clock(true);
    let z = Zone::load_named("America/Chicago");
    let (vw, vh) = (table.viewport[0] as f64, table.viewport[1] as f64);
    let sc = build_dashboard(&data, &seam, (vw, vh), "lite", &clock, &z, &chrome, table, &mut rp).scene;
    let b = box_items(&sc).into_iter().map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect();
    let t = text_runs(&sc).into_iter().map(|(o, s, _, _)| (o, s)).collect();
    (b, t)
}

#[test]
fn multi_day_spans_and_pushed_chips_match_webkit() {
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let payload = json_at(&fix("payload/dashspan.json"));
    let cap_path = fix("scenes/dashspan_1920x1080_base.json");
    let cap = json_at(&cap_path);
    let vh = table.viewport[1] as f64;

    let items = cap["items"].as_array().unwrap();
    let cb: Vec<(String, [f64; 4])> = items.iter().filter(|it| it["k"] == "b").filter_map(|it| {
        let r: Vec<f64> = it["r"].as_array()?.iter().filter_map(Value::as_f64).collect();
        Some((it["owner"].as_str()?.to_string(), [r[0], r[1], r[2], r[3]]))
    }).collect();
    let ct: Vec<(String, String)> = items.iter().filter(|it| it["k"] == "t")
        .filter_map(|it| Some((it["owner"].as_str()?.to_string(), it["s"].as_str()?.to_string()))).collect();
    let want = records(&cb, &ct, vh);
    let (nb, nt) = native(&payload, cap_path.to_str().unwrap(), &table);
    let got = records(&nb, &nt, vh);

    // Non-vacuity: the capture carries the bars this gate exists for.
    let spans: Vec<&Rec> = want.iter().filter(|r| r.kind == "SPAN").collect();
    assert!(spans.len() >= 8, "capture holds {} span bars, expected the 8 on-screen segments", spans.len());
    assert!(spans.iter().any(|s| s.text.contains("Ski Trip")), "the out-of-month bar is in the capture");

    let mut miss = Vec::new();
    for w in &want {
        let hit = got.iter().find(|g| g.kind == w.kind && (0..4).all(|i| (g.r[i] - w.r[i]).abs() <= 1.0));
        match hit {
            Some(g) if w.kind != "SPAN" || g.text.chars().filter(|c| c.is_alphanumeric()).collect::<String>()
                == w.text.chars().filter(|c| c.is_alphanumeric()).collect::<String>() => {}
            Some(g) => miss.push(format!("{} {:?}: webkit text {:?} vs native {:?}", w.kind, w.r, w.text, g.text)),
            None => miss.push(format!("{} {:?} {:?}: no native box within 1 px", w.kind, w.r, w.text)),
        }
    }
    for g in &got {
        if !want.iter().any(|w| w.kind == g.kind && (0..4).all(|i| (g.r[i] - w.r[i]).abs() <= 1.0)) {
            miss.push(format!("{} {:?} {:?}: native-only box", g.kind, g.r, g.text));
        }
    }
    println!("dashspan: {} webkit records ({} span bars), {} native", want.len(), spans.len(), got.len());
    assert!(miss.is_empty(), "multi-day parity misses:\n{}", miss.join("\n"));
}
