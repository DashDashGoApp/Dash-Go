//! FX16 (4) — the Control console's BUILD COST table, and the gate that keeps it there.
//!
//! Every page is built the way the console builds it (one `control::build` = one full recompose,
//! which is what a tap, a wheel notch and every drag motion event each pay for), with the page's
//! cards all closed and then with each card expanded. The measured cost is the MEDIAN of 5 builds
//! (the first build of a process is not representative: font state, glyph caches and the measurement
//! cache are cold).
//!
//! Budgets: 15 ms on the rig release build for a page (the device is ~6-8x slower, so this is the
//! ~100 ms a household can still feel as instant), 25 ms for the Calendars page with the device's
//! real 14-row manager document.
mod common;

use std::time::Instant;

use dashgo_kiosk::data::calendars_api::Manage;
use dashgo_kiosk::data::control_api::{DoctorModel, Fresh, StatusModel};
use dashgo_kiosk::kiosk::apps::control::Tab;
use dashgo_kiosk::kiosk::apps::control_content::{Card, ContentState};
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::control::{self, ControlSpec};
use dashgo_kiosk::scene_build::control_display::DisplayModel;

const NOW: i64 = 1_797_000_000_000;
const VP: (f64, f64) = (1920.0, 1080.0);
/// The rig budget for one page build.
const PAGE_MS: f64 = 15.0;
/// The Calendars page carries the device's 14-row manager document.
const CALS_MS: f64 = 25.0;

fn payload(name: &str) -> serde_json::Value {
    let p = format!("{}/fixtures/visual/payload/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_slice(&std::fs::read(p).expect("payload")).expect("json")
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

/// Time `n` builds of one page state and return `(median_ms, content_h, max_scroll)`.
fn time_page(rp: &mut Replay, page: &str, tab: Tab, open: Option<usize>, n: usize) -> (f64, f64, f64) {
    let cal = payload("controlcals");
    let disp = payload("controldisplay");
    let msg = payload("messages");
    let status = StatusModel::from_value(&cal["status"], &Fresh::default(), NOW);
    let doctor = DoctorModel::from_value(&cal["doctor"]);
    let manage: Manage = Manage::from_value(&common::device_manage());
    let themes: Vec<String> = disp["themes"]["themes"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let settings = dashgo_kiosk::data::model::Settings::from_value(&serde_json::json!({ "showSeconds": false }));
    let dm = DisplayModel {
        themes: &themes,
        current: disp["themes"]["current"].as_str().unwrap_or("basic"),
        base: disp["themes"]["base"].as_str().unwrap_or("basic"),
        seasonal: disp["themes"]["seasonal"].as_bool().unwrap_or(false),
        settings: &settings,
        // FX63-1: a capture renders a card WITH its body, so nothing is owed to the lane.
        owed: 0,
        // FX66-3: the capture is the picker's default (`calendar`) target.
        target: 0,
    };
    let mut cs = ContentState::default();
    let mut cards: [Card; 8] = Default::default();
    for (i, key) in [(0usize, "compliments"), (1, "temp"), (2, "sched"), (3, "birthdays"), (4, "celebrations"), (6, "sources")] {
        cards[i].data = Some(msg["msg"][key].clone());
    }
    cs.cards = cards;
    let cm = cs.model();
    let spec = ControlSpec {
        theme: "basic",
        tab,
        locked: false,
        status: Some(&status),
        doctor: Some(&doctor),
        msg: "",
        pin_notice: "",
        pad_display: "",
        status_open: open == Some(0),
        more_open: false,
        mapcache_details_open: false,
        health_open: open == Some(1),
        qa_open: open == Some(2),
        doctor_stamp: "2h ago",
        profile: "full",
        display_open: open.filter(|_| tab == Tab::Display),
        display: (tab == Tab::Display).then_some(&dm),
        content_open: open.filter(|_| tab == Tab::Content),
        content: (tab == Tab::Content).then_some(&cm),
        cal_open: open.filter(|_| tab == Tab::Calendars),
        cal: (tab == Tab::Calendars).then_some(&manage),
        cal_moon: None,
        cal_cache: None,
        cal_sched: None,
        cal_health: None,
        calvis: None,
        system_open: open.filter(|_| tab == Tab::System),
        system: None,
        settings_page: None,
        hsc_edit: None,
        scroll: 0.0,
        now_ms: NOW,
        vp: VP,
        weather: None,
        maps: None,
        settings: Some(&settings),
        muted_label: "",
        time_edit: None,
        time_value: "",
    };
    let mut ms = Vec::with_capacity(n);
    let mut last = control::build(&spec, VP, "full", rp); // warm the caches the way the console does
    for _ in 0..n {
        let t = Instant::now();
        last = control::build(&spec, VP, "full", rp);
        ms.push(t.elapsed().as_secs_f64() * 1e3);
    }
    let _ = page;
    (median(ms), last.content_h, last.max_scroll())
}

const PAGES: [(&str, Tab, usize, f64); 6] = [
    ("Overview", Tab::Overview, 3, PAGE_MS),
    ("Display", Tab::Display, 6, PAGE_MS),
    ("Calendars", Tab::Calendars, 6, CALS_MS),
    ("Messages", Tab::Content, 6, PAGE_MS),
    ("Settings", Tab::Settings, 5, PAGE_MS),
    ("System", Tab::System, 5, PAGE_MS),
];

#[test]
fn every_control_page_builds_inside_its_budget() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let mut worst: Vec<(String, f64)> = Vec::new();
    println!("FX16 build table (rig release, median of 5 builds, ms)");
    println!("{:<10} {:>10} {:>8} {:>10} {:>8}", "page", "closed", "open-at", "open", "content");
    for (name, tab, cards, budget) in PAGES {
        let (closed, ch, _) = time_page(&mut rp, name, tab, None, 5);
        let mut worst_open = (0.0f64, 0usize, 0.0f64);
        for i in 0..cards {
            let (ms, ch1, _) = time_page(&mut rp, name, tab, Some(i), 5);
            if ms > worst_open.0 {
                worst_open = (ms, i, ch1);
            }
        }
        println!("{name:<10} {closed:>10.1} {:>8} {:>10.1} {:>8.0}", worst_open.1, worst_open.0, worst_open.2.max(ch));
        let page_worst = closed.max(worst_open.0);
        worst.push((name.to_string(), page_worst));
        assert!(page_worst < budget, "{name}: worst build {page_worst:.1} ms must stay under {budget} ms");
    }
    println!("worst: {}", worst.iter().map(|(n, v)| format!("{n} {v:.1}ms")).collect::<Vec<_>>().join(", "));
}
