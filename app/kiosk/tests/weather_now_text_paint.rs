#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! Soak 2026-12-08 (P1) — the `#wxnow` meta column must paint the HUMIDITY row with the
//! humidity text, and the feels/wind metric tokens exactly ONCE each.
//!
//! The bug: `scene_build::weather::now_text` selected the hum node with an ANY-token class
//! match (`sub`), which hit the metrics wrapper `span.sub.wx-current-metrics` first and
//! `txt()`-concatenated feels+sep+wind into the humidity row — the device showed
//! `Feels 22° / · 4 mph / Feels 22°·4 mph` and no humidity at all (soak still
//! 1796738666.png). The box geometry was always right (the layout side used the exact
//! match), so every box test passed while the painted text was wrong. A display-list-only
//! gate cannot see this; the painted TEXT must be asserted.
//!
//! GATE RULE: this test SKIPs (and proves nothing) without `DASHGO_KIOSK_FONTS`. The
//! fixround gate runs it WITH the fonts set and requires zero `SKIP:` in the output;
//! the font-free unit tests in `src/scene_build/weather.rs` cover the no-fonts case.
use std::path::PathBuf;

use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, text_runs, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}

struct Built {
    rp: Option<Replay>,
    out: dashgo_kiosk::scene_build::DashBuild,
}

fn build(vp: (f64, f64), profile: &str, table: &StyleTable, rp: &mut Option<Replay>) -> Built {
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("fonts");
    let payload: Value = serde_json::from_slice(&std::fs::read(fix("payload/dash.json")).expect("payload")).expect("json");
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

/// Strip whitespace and U+00A0 so the JS nbsp-joined tokens compare cleanly.
fn norm(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace() && *c != '\u{a0}').collect()
}

#[test]
fn hum_row_paints_humidity_and_metrics_paint_once() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let mut fails: Vec<String> = Vec::new();
    for (wh, profile) in [("1920x1080", "lite"), ("1024x600", "balanced")] {
        let (vw, vh) = (wh[..4].parse::<f64>().unwrap(), wh[5..].parse::<f64>().unwrap());
        let table = StyleTable::load(&fix(&format!("styles_{wh}.json"))).expect("style table");
        let mut rp: Option<Replay> = None;
        let b = build((vw, vh), profile, &table, &mut rp);
        let runs = text_runs(&b.out.scene);
        let in_meta = |o: &str| o.contains("div.meta[2]");
        // The humidity row: `span.sub[1]` under the meta column (owner key from
        // build_wxnow's hum_key). It must paint the humidity text, NOT the feels+wind
        // concatenation. Payload: relative_humidity_2m = 58.
        let hum: String = runs.iter()
            .filter(|(o, ..)| in_meta(o) && o.ends_with(">span.sub[1]"))
            .map(|(_, t, ..)| norm(t))
            .collect();
        if hum != norm("58% humidity") {
            fails.push(format!("{wh}: hum row painted {hum:?}, want {:?} (the P1 bug paints feels+wind here)", norm("58% humidity")));
        }
        let all: Vec<String> = runs.iter().filter(|(o, ..)| in_meta(o)).map(|(_, t, ..)| norm(t)).collect();
        let count = |needle: &str| all.iter().filter(|t| t.contains(needle)).count();
        if count("Feels") != 1 {
            fails.push(format!("{wh}: 'Feels' painted {}x in the meta column, want exactly 1", count("Feels")));
        }
        if count("mph") != 1 {
            fails.push(format!("{wh}: 'mph' painted {}x in the meta column, want exactly 1", count("mph")));
        }
        if let Some(run) = all.iter().find(|t| t.contains("Feels") && t.contains("mph")) {
            fails.push(format!("{wh}: a meta run concatenates feels+wind: {run:?}"));
        }
    }
    assert!(fails.is_empty(), "{}", fails.join("\n"));
}