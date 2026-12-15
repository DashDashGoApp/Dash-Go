#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX26m — the measurement cache's OCCUPANCY under a full kiosk rotation.
//!
//! FX26m sends `Builder::push_text` (scene_build/mod.rs) through `Replay::measure_cached`, which is
//! the last shaping site in the shared builder: every section of the MAIN dashboard (calendar grid,
//! agenda, sidebar weather, chrome, message lane) and all six Control pages now insert into the
//! measurement cache (`render/cache.rs` `CacheBudgets::measure_bytes`; FX54 raised it 0.5 -> 1 MiB).
//! FX26e measured 368 entries / 275 KB / 0 evictions on the Calendars page alone; this gate measures
//! what the whole scene adds, because an eviction is only a cost but a THRASHING cache is a cost per
//! frame.
//!
//! FX54's assertions: a rotated text set (the twelve compliment messages) and the six closed Control
//! pages must each be absorbed WITHOUT an eviction. At the old 0.5 MiB budget both evicted on every
//! build (20-32 per message build, 3-7 per Control page) — the cache was thrashing inside its own
//! steady-state working set. `MEASURE_BUDGET` below is the constant they are written against.
//!
//! What is measured, on one `Replay` (the production shape: one process, reused caches):
//!   steady   identical builds back to back — every measurement must be a HIT (delta 0 entries)
//!   month    12 calendar months (month name, day numbers, week numbers all change)
//!   wx       6 weather payloads (temps, condition words, the 14-day strip)
//!   msgs     12 compliment-lane texts (the rotating `#comptext` run)
//!   theme    the themed style tables (colour-only: the key has no colour axis, so this is hits)
//!   control  all six Control pages closed, then the Calendars card open (FX26e's 8.8 ms arm)
//!
//! Printed per step: entries / bytes / budget bytes / evictions, and the entries each step ADDED.
//! The only assertion is non-vacuity plus the steady-state zero-delta (a per-frame miss would show
//! up there as entries climbing every build). Occupancy is reported, not forced.
mod common;

use std::path::PathBuf;

use dashgo_kiosk::data::calendars_api::Manage;
use dashgo_kiosk::data::control_api::{DoctorModel, Fresh, StatusModel};
use dashgo_kiosk::kiosk::apps::control::Tab;
use dashgo_kiosk::kiosk::apps::control_content::{Card, ContentState};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::control::{self, ControlSpec};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use dashgo_kiosk::visual::themepaint::{self, ThemedStyles};
use serde_json::Value;

const NOW: i64 = 1_797_000_000_000;
/// The measurement cache's byte budget (`CacheBudgets::measure_bytes`, render/cache.rs).
/// FX54: 1 MiB (was 512 KiB) — this gate is the witness that the union now fits.
/// FX74 (owner, Q74): 2 MiB, so the whole rotation incl. the Calendars manager is eviction-free.
const MEASURE_BUDGET: usize = 2 << 20;

fn kiosk(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel) }
fn vis(rel: &str) -> PathBuf { kiosk("fixtures/visual").join(rel) }

fn json(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

/// (entries, bytes, evictions) of the measurement cache.
fn usage(rp: &Replay) -> (usize, usize, usize) {
    let (_, bytes, entries, evictions) = rp.measure_cache_usage();
    (entries, bytes, evictions)
}

/// Print one rotation step: the cache's occupancy and what the step added/evicted.
fn step(rp: &Replay, label: &str, prev: (usize, usize, usize)) -> (usize, usize, usize) {
    let now = usage(rp);
    println!(
        "MEASCACHE {label:<26} entries {:>4} (+{:>3})  bytes {:>7} (+{:>6}) of {MEASURE_BUDGET}  evictions {:>3} (+{})",
        now.0, now.0 as i64 - prev.0 as i64, now.1, now.1 as i64 - prev.1 as i64, now.2, now.2 as i64 - prev.2 as i64
    );
    now
}

/// The measured app-shell seam (same derivation as tests/bench_dashboard.rs).
fn chrome_for(capture: &str) -> CalChrome {
    let fs = FeedScene::load(vis(capture).to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] }
}

/// The themed table `kiosk/scene.rs` hands every build for `theme` (`ThemedStyles::ensure`), built
/// from the same fixtures the popup theme gate reads (`tests/f25_6_lightpop_theme.rs`).
fn themed(vp: &str, theme: &str) -> StyleTable {
    let styles = std::fs::read_to_string(vis(&format!("styles_{vp}.json"))).expect("styles");
    let slots = std::fs::read_to_string(kiosk(&format!("fixtures/themes/slots_{vp}.json"))).expect("slots");
    let fx = themepaint::ThemeFixtures::load(&kiosk("fixtures/themes/basic_palette.json")).expect("palette");
    let mut ts = ThemedStyles::new(styles, slots, fx).expect("themed styles");
    if theme != "basic" { ts.ensure(theme).expect("theme resolves"); }
    ts.table
}

fn dashboard(payload: &Value, vw: u32, vh: u32, profile: &str, table: &StyleTable, chrome: &CalChrome, z: &Zone, rp: &mut Replay) -> Scene {
    let data = data_from_payload(payload);
    let seam = DashScene::from_payload(payload);
    let clock = seam.clock(true);
    build_dashboard(&data, &seam, (vw as f64, vh as f64), profile, &clock, z, chrome, table, rp).scene
}

/// One Control page build with the given card open (the shape `tests/control_build_ms.rs` measures).
fn control_page(tab: Tab, open: Option<usize>, rp: &mut Replay) -> usize {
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
        display: None,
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
        vp: (1920.0, 1080.0),
        weather: None,
        maps: None,
        settings: Some(&settings),
        muted_label: "",
        time_edit: None,
        time_value: "",
    };
    control::build(&spec, (1920.0, 1080.0), "full", rp).items.len()
}

#[test]
fn the_measurement_cache_survives_a_full_rotation() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let rp = &mut Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").unwrap()));
    let z = Zone::load_named("America/Chicago");
    let base = json(&vis("payload/dash.json"));
    let (vp, profile) = ("1920x1080", "lite");
    let table = themed(vp, "basic");
    let chrome = chrome_for("scenes/dash_1920x1080.json");

    // --- 1) steady state: an identical build must be ALL HITS (no per-frame growth).
    let mut sc = dashboard(&base, 1920, 1080, profile, &table, &chrome, &z, rp);
    let mut prev = step(rp, "cold build", (0, 0, 0));
    for i in 0..8 {
        sc = dashboard(&base, 1920, 1080, profile, &table, &chrome, &z, rp);
        prev = step(rp, &format!("same build #{i}"), prev);
    }
    let steady = usage(rp);
    assert_eq!(steady.0, prev.0, "an identical rebuild must add no measurement entries");
    assert!(!sc.items.is_empty(), "the build must paint (non-vacuity)");
    let hits_entries = steady.0;
    assert!(hits_entries > 200, "the main scene must actually use the cache: {hits_entries} entries");

    // --- 2) twelve calendar months: the widest text churn the dashboard has.
    for m0 in 0..12 {
        let mut p = base.clone();
        p["pin"][1] = serde_json::json!(((10 + m0) % 12) as i64); // start at November, wrap a year
        p["pin"][0] = serde_json::json!((2026 + (10 + m0) / 12) as i64);
        sc = dashboard(&p, 1920, 1080, profile, &table, &chrome, &z, rp);
        prev = step(rp, &format!("month {m0}"), prev);
    }
    assert!(!sc.items.is_empty());

    // --- 3) six weather payloads (the 14-day strip is the widest run set on the sidebar).
    let wx0 = base["wx"].clone();
    for i in 0..6 {
        let mut p = base.clone();
        let mut wx = wx0.clone();
        if let Some(cur) = wx.get_mut("current") {
            cur["temp"] = serde_json::json!(41 + i * 7);
            cur["condition"] = serde_json::json!(["Clear", "Cloudy", "Rain", "Snow", "Fog", "Windy"][i]);
        }
        p["wx"] = wx;
        sc = dashboard(&p, 1920, 1080, profile, &table, &chrome, &z, rp);
        prev = step(rp, &format!("wx {i}"), prev);
    }
    assert!(!sc.items.is_empty());

    // --- 4) twelve compliment-lane messages (the rotating `#comptext` run).
    let ev0 = usage(rp).2;
    for i in 0..12 {
        let p = base.clone();
        let mut data = data_from_payload(&p);
        data.messages.compliment_texts = vec![format!("Synthetic compliment line {i} for the lane")];
        let seam = DashScene::from_payload(&p);
        let clock = seam.clock(true);
        sc = build_dashboard(&data, &seam, (1920.0, 1080.0), profile, &clock, &z, &chrome, &table, rp).scene;
        prev = step(rp, &format!("message {i}"), prev);
    }
    // FX54: the rotating lane adds ~20 entries per text. At 0.5 MiB every one of those builds also
    // EVICTED 20-32 entries (measured: 250 over the loop), i.e. the dashboard's own working set no
    // longer fit and each new compliment re-shaped what the previous two frames had paid for.
    assert_eq!(usage(rp).2 - ev0, 0, "the twelve rotating messages must be absorbed without an eviction: {} bytes of budget", MEASURE_BUDGET);
    assert!(!sc.items.is_empty());

    // --- 5) theme switch: the themed tables differ in COLOUR, which is not a measurement axis.
    for theme in ["paper", "softmorning", "daylight", "basic"] {
        let t = themed(vp, theme);
        sc = dashboard(&base, 1920, 1080, profile, &t, &chrome, &z, rp);
        prev = step(rp, &format!("theme {theme}"), prev);
    }
    assert!(!sc.items.is_empty());

    // --- 6) the Control console on the SAME Replay: six pages closed, then the Calendars card
    //        open (FX26e's 8.8 ms arm) — this is where FX26e measured the 275 KB peak.
    let ev1 = usage(rp).2;
    for (name, tab) in [("overview", Tab::Overview), ("display", Tab::Display), ("calendars", Tab::Calendars),
                        ("messages", Tab::Content), ("settings", Tab::Settings), ("system", Tab::System)] {
        control_page(tab, None, rp);
        prev = step(rp, &format!("control {name} closed"), prev);
    }
    // FX54: the six closed Control pages are 3-7 entries each. At 0.5 MiB each page evicted what it
    // added (3-7 per page); at 1 MiB they land on top of the dashboard's set with nothing evicted.
    assert_eq!(usage(rp).2 - ev1, 0, "the six closed Control pages must not evict (dashboard set + control set must co-reside)");
    for open in 0..6 {
        control_page(Tab::Calendars, Some(open), rp);
        prev = step(rp, &format!("control calendars open {open}"), prev);
    }

    // --- 6b) the PEAK probe: a repeated identical build of each open Calendars state. If the
    //         surface's own working set fits, every repeat is all hits (+0 entries, +0 evictions);
    //         a per-frame miss (entries/evictions climbing every repeat) is cache THRASH.
    for open in 0..6 {
        for k in 0..3 {
            control_page(Tab::Calendars, Some(open), rp);
            prev = step(rp, &format!("calendars open {open} rep {k}"), prev);
        }
    }

    // Steady state again after the rotation: the FIRST rebuild may reshape runs the Control pages
    // evicted (one wave, the surface-switch cost); the second and third must be all hits.
    dashboard(&base, 1920, 1080, profile, &table, &chrome, &z, rp);
    prev = step(rp, "same build again #0", prev);
    for i in 1..4 {
        dashboard(&base, 1920, 1080, profile, &table, &chrome, &z, rp);
        prev = step(rp, &format!("same build again #{i}"), prev);
    }
    let warm = usage(rp);
    dashboard(&base, 1920, 1080, profile, &table, &chrome, &z, rp);
    let after = step(rp, "warm repeat", warm);
    let end = usage(rp);
    println!(
        "MEASCACHE PEAK entries {} bytes {} of {}  evictions {}",
        end.0, end.1, MEASURE_BUDGET, end.2
    );
    // The dashboard + six Control pages + the Calendars manager's card states are ~1.07 MiB together
    // (measured with an unconstrained 4 MiB budget: peak 1 123 648 B). At 1 MiB that overshot the 7/8
    // trim point (896 KiB) and evicted ~414 entries per rotation (Q74); at 2 MiB (trim 1.75 MiB) the
    // WHOLE rotation must be eviction-free.
    assert_eq!(end.2, 0, "Q74: the full rotation (incl. the open Calendars manager) must not evict at {MEASURE_BUDGET} B");
    assert!(end.1 <= MEASURE_BUDGET * 7 / 8, "peak {} B must stay under the 7/8 trim point", end.1);
    // On-device the other gate: a REPEATED identical build is all hits, no per-frame reshape.
    assert_eq!(after, warm, "a repeated identical rebuild must add no entries and evict nothing");
}
