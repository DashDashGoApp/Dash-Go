//! FX78-4 — the blur-shadow cache's OCCUPANCY per surface, at the FX73 budget (12 MiB) and at the
//! trimmed one (`CacheBudgets::shadow_bytes`, 6 MiB).
//!
//! FX73 measured 5 entries / 8.30 MB held against a 12 MiB budget and proposed 6 MiB ("nothing evicts
//! today, so the budget is pure headroom"). The risk it named is the one this gate pins: an evicted
//! layer is rebuilt byte-identically, so a budget trim can never move a pixel — what it CAN do is make
//! a surface re-blur on every frame, which is a per-frame cost, not a one-off.
//!
//! For every shadow-carrying surface the gate builds the surface, then builds it AGAIN (identical
//! input) and asserts the repeat adds no entry and evicts nothing. That is the thrash test: a surface
//! whose own working set does not fit its budget evicts its own layers on every build, which shows up
//! here as a non-zero delta on the repeat.
//!
//! Printed per surface per budget: bytes / entries / evictions, so the 6-vs-12 numbers are in the
//! test output, not in a comment. Run:
//!   cargo test --release --test shadow_cache_occupancy -- --nocapture
mod common;

use std::path::PathBuf;

use dashgo_kiosk::data::calendars_api::Manage;
use dashgo_kiosk::data::control_api::{DoctorModel, Fresh, StatusModel};
use dashgo_kiosk::kiosk::apps::control::Tab;
use dashgo_kiosk::kiosk::apps::control_content::{Card, ContentState};
use dashgo_kiosk::render::{load_faces, CacheBudgets, Replay, Scene};
use dashgo_kiosk::scene_build::control::{self, ControlSpec};
use serde_json::Value;

const NOW: i64 = 1_797_000_000_000;

fn kiosk(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel) }
fn vis(rel: &str) -> PathBuf { kiosk("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

/// `(bytes, entries, evictions)` of the blur-shadow cache.
fn shadow(rp: &Replay) -> (usize, usize, usize) {
    let (_, b, e, ev) = rp.cache_usage().into_iter().find(|(n, _, _, _)| *n == "shadow").expect("the shadow cache is one of the reported caches");
    (b, e, ev)
}

/// The three captured overlays, as `tests/bench.rs` composes them (an overlay on top of the page).
fn overlays() -> Vec<(&'static str, Scene)> {
    let load = |s: &str| -> Value { serde_json::from_slice(&std::fs::read(kiosk(&format!("fixtures/{s}.json"))).expect("fixture")).expect("json") };
    let base = load("main");
    let mut out = Vec::new();
    for (name, f) in [("day", "day"), ("launcher", "menu"), ("keyboard", "osk")] {
        let ov = load(f);
        let mut n = base.clone();
        let top: Vec<Value> = ov["items"].as_array().expect("items").iter()
            .filter(|it| it["zp"].as_array().and_then(|a| a.first()).and_then(|v| v.as_i64()).unwrap_or(0) >= 95)
            .cloned().collect();
        n["items"].as_array_mut().expect("items").extend(top);
        out.push((name, Scene::from_json(&n)));
    }
    out
}

/// One Control page build with the given card open (the shape `tests/measure_cache_occupancy.rs` uses;
/// the console's 55 px panel blur is the second-biggest shadow consumer).
fn control_page(tab: Tab, open: Option<usize>, rp: &mut Replay) {
    let cal = json(&vis("payload/controlcals.json"));
    let status = StatusModel::from_value(&cal["status"], &Fresh::default(), NOW);
    let doctor = DoctorModel::from_value(&cal["doctor"]);
    let manage: Manage = Manage::from_value(&common::device_manage());
    let settings = dashgo_kiosk::data::model::Settings::from_value(&serde_json::json!({ "showSeconds": false }));
    let msg = json(&vis("payload/messages.json"));
    let mut cs = ContentState::default();
    let mut cards: [Card; 8] = Default::default();
    for (i, key) in [(0usize, "compliments"), (1, "temp"), (2, "sched"), (3, "birthdays"), (4, "celebrations"), (6, "sources")] {
        cards[i].data = Some(msg["msg"][key].clone());
    }
    cs.cards = cards;
    let cm = cs.model();
    let spec = ControlSpec {
        theme: "basic", tab, locked: false, status: Some(&status), doctor: Some(&doctor), msg: "", pin_notice: "",
        pad_display: "", status_open: open == Some(0), more_open: false, mapcache_details_open: false, health_open: open == Some(1), qa_open: open == Some(2),
        doctor_stamp: "2h ago", profile: "full", display_open: open.filter(|_| tab == Tab::Display), display: None,
        content_open: open.filter(|_| tab == Tab::Content), content: (tab == Tab::Content).then_some(&cm),
        cal_open: open.filter(|_| tab == Tab::Calendars), cal: (tab == Tab::Calendars).then_some(&manage),
        cal_moon: None, cal_cache: None, cal_sched: None, cal_health: None, calvis: None,
        system_open: open.filter(|_| tab == Tab::System), system: None, settings_page: None, hsc_edit: None,
        scroll: 0.0, now_ms: NOW, vp: (1920.0, 1080.0), weather: None, maps: None, settings: Some(&settings),
        muted_label: "", time_edit: None, time_value: "",
    };
    control::build(&spec, (1920.0, 1080.0), "full", rp);
}

/// Build `build` three times on `rp` and return `(before, after_first, after_repeat)` occupancy.
fn cycle(rp: &mut Replay, build: &mut dyn FnMut(&mut Replay)) -> ((usize, usize, usize), (usize, usize, usize), (usize, usize, usize)) {
    let before = shadow(rp);
    build(rp);
    let first = shadow(rp);
    build(rp);
    (before, first, shadow(rp))
}

fn measure(shadow_bytes: usize, label: &str) -> (usize, usize) {
    let fdir = std::env::var("DASHGO_KIOSK_FONTS").expect("fonts");
    let mut rp = Replay::with_budgets(load_faces(&fdir), CacheBudgets { shadow_bytes, ..Default::default() });
    let main = Scene::from_json(&serde_json::from_slice::<Value>(&std::fs::read(kiosk("fixtures/main.json")).expect("main")).expect("json"));
    rp.paint(&main);
    let ovs = overlays();
    let mut thrash = 0;
    // Every shadow carrier, twice over: the second pass is the "surface switch" wave, and the THIRD
    // build of each surface (the repeat inside `cycle`) must be free.
    for _pass in 0..2 {
        for (name, ov) in &ovs {
            let (b, f, a) = cycle(&mut rp, &mut |r: &mut Replay| {
                r.update(&main, ov);
                r.update(ov, &main);
            });
            report(label, name, b, f, a, &mut thrash);
        }
        for (name, tab, open) in [("control overview", Tab::Overview, None), ("control messages", Tab::Content, Some(0)), ("control calendars", Tab::Calendars, Some(3))] {
            let (b, f, a) = cycle(&mut rp, &mut |r: &mut Replay| control_page(tab, open, r));
            report(label, name, b, f, a, &mut thrash);
        }
    }
    (thrash, shadow(&rp).2)
}

fn report(label: &str, name: &str, b: (usize, usize, usize), f: (usize, usize, usize), a: (usize, usize, usize), thrash: &mut usize) {
    println!(
        "SHADOWCACHE {label:<7} {name:<19} bytes {:>9} entries {:>2} evictions {:>4} (+{:<3} on repeat, +{} entries)",
        a.0, a.1, a.2, a.2 - f.2, a.1 - f.1
    );
    let _ = (b, f);
    if a.2 != f.2 || a.1 != f.1 {
        *thrash += 1;
    }
}

/// FX78-4: at the shipped budget no surface may re-blur on a repeat, and at the trimmed budget the same
/// must hold — otherwise the trim is a per-frame cost and the smallest non-thrashing budget is reported.
#[test]
fn no_surface_thrashes_the_shadow_cache_at_the_fx78_budget() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let fx73 = 12 << 20;
    let fx78 = CacheBudgets::default().shadow_bytes;
    println!("SHADOWCACHE budgets: FX73 {fx73} B, FX78 (default) {fx78} B");
    // The sweep: every candidate budget, so "the smallest one that does not thrash" is a measured
    // answer rather than a preference.
    let mut swept: Vec<(usize, usize, usize)> = Vec::new();
    for mib in [12usize, 10, 9, 8, 6] {
        let (thrash, evictions) = measure(mib << 20, &format!("{mib}MiB"));
        println!("SHADOWCACHE SWEEP {mib:>3} MiB  thrashing surfaces {thrash}  evictions {evictions}");
        swept.push((mib, thrash, evictions));
        if mib == 12 {
            assert_eq!(thrash, 0, "non-vacuity: the FX73 budget was the measured no-thrash reference");
        }
    }
    let at_12 = measure(fx73, "12 MiB");
    let at_new = measure(fx78, "new");
    let _ = (at_12, at_new);
    let smallest = swept.iter().filter(|(_, th, _)| *th == 0).map(|(mib, _, _)| *mib).min().expect("some budget admits the working set");
    // Non-vacuity of "smallest": one MiB less than the chosen budget must actually thrash, or the
    // sweep is measuring nothing.
    let below = swept.iter().find(|(mib, _, _)| *mib == smallest - 1).expect("the sweep steps by 1 MiB near the boundary");
    assert!(below.1 > 0, "{below:?}: the budget below the chosen one must thrash, or the trim is not measured");
    assert_eq!(smallest << 20, fx78, "the default must be the SMALLEST swept budget with no thrashing surface (swept: {swept:?})");
    assert_eq!(at_new.0, 0, "the default shadow budget must absorb every surface's own working set: a repeat may not evict");
    assert!(fx78 < fx73, "the trim has to be a real trim ({fx78} vs {fx73})");
}