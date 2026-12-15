#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX47 — the per-item allocation + build-time witness for the three surfaces the chunk names:
//! the whole DASHBOARD, the Control Calendars MANAGER page and a DAY POPUP.
//!
//! Allocations are counted with the per-thread counting allocator `tests/fx43_build_alloc.rs`
//! established (a COUNT is machine-independent: the same number on the A53, so it is this chunk's
//! cheapest device proxy), and the same builds are timed (median of 5, warm caches) because the
//! chunk's two axes — heap traffic and parse/measure work — move independently. Milliseconds on
//! this rig understate the device ~10-25x; the counts do not.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::Instant;

use dashgo_kiosk::data::calendars_api::Manage;
use dashgo_kiosk::data::control_api::{DoctorModel, Fresh, StatusModel};
use dashgo_kiosk::kiosk::apps::control::Tab;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::control::{self, ControlSpec};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard, build_popup_day, data_from_payload, DashScene, DayText};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;

mod common;

thread_local! {
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
    static BYTES: Cell<usize> = const { Cell::new(0) };
}

fn count(bytes: usize) {
    ALLOCS.with(|c| c.set(c.get() + 1));
    BYTES.with(|c| c.set(c.get() + bytes));
}

/// A pass-through allocator that counts every request (alloc + realloc, not free).
struct Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        count(l.size());
        unsafe { System.alloc(l) }
    }

    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        count(l.size());
        unsafe { System.alloc_zeroed(l) }
    }

    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        count(new);
        unsafe { System.realloc(p, l, new) }
    }

    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

fn take() -> (usize, usize) {
    (ALLOCS.with(|c| c.replace(0)), BYTES.with(|c| c.replace(0)))
}

fn vis(rel: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}

fn json(p: &std::path::Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).expect("json")
}

const NOW: i64 = 1_797_000_000_000;
const VP_DASH: (f64, f64) = (1920.0, 1080.0);
const VP_SMALL: (f64, f64) = (1024.0, 600.0);

/// `#calwrap` + the scroll port under `#calhead`, off the captured dashboard scene (the seam
/// `tests/scene_dashboard.rs` and `tests/bench_dashboard.rs` use).
fn chrome_for(capture: &str) -> CalChrome {
    let fs = FeedScene::load(vis(capture).to_str().expect("utf-8 path"));
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] }
}

/// Counted + timed builds of one closure: `warm` runs it once (caches shaped), then the counted
/// build, then five timed builds.
fn measure<F: FnMut(&mut Replay)>(rp: &mut Replay, mut build: F) -> (usize, usize, f64) {
    build(rp);
    let _ = take();
    build(rp);
    let (a, b) = take();
    let mut ms: Vec<f64> = Vec::with_capacity(5);
    for _ in 0..5 {
        let t = Instant::now();
        build(rp);
        ms.push(t.elapsed().as_secs_f64() * 1e3);
    }
    ms.sort_by(|x, y| x.partial_cmp(y).unwrap());
    (a, b, ms[ms.len() / 2])
}

/// The whole dashboard from the committed synthetic payload + V3 seam (the production shape).
#[test]
fn dashboard_build_allocation_and_ms() {
    let Some(dir) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(load_faces(&dir));
    let table = StyleTable::load(&vis("styles_1920x1080.json")).expect("style table");
    let chrome = chrome_for("scenes/dash_1920x1080.json");
    let payload = json(&vis("payload/dash.json"));
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let z = Zone::load_named("America/Chicago");
    let (vw, vh) = VP_DASH;
    let (a, b, ms) = measure(&mut rp, |rp| {
        std::hint::black_box(build_dashboard(&data, &seam, (vw, vh), "lite", &clock, &z, &chrome, &table, rp));
    });
    println!("FX47 dashboard 1920x1080: {a} allocs, {b} bytes, {ms:.2} ms");
    // Base (82442f1), same build + counters: 79_781 allocs / 5_942_411 bytes / 6.19 ms. The
    // dashboard's paint styles come from the captured table (parsed at load), so the per-item
    // colour/pen work is this surface's only share of the chunk.
    assert!(a < 78_000, "dashboard build allocated {a}");
}

/// The Control Calendars page with the device's 14-row Manage-calendars card open.
fn counted_manager(rp: &mut Replay) -> (usize, usize, f64) {
    let cal = json(&vis("payload/controlcals.json"));
    let status = StatusModel::from_value(&cal["status"], &Fresh::default(), NOW);
    let doctor = DoctorModel::from_value(&cal["doctor"]);
    let manage: Manage = Manage::from_value(&common::device_manage());
    let settings = dashgo_kiosk::data::model::Settings::from_value(&serde_json::json!({ "showSeconds": false }));
    let vp = VP_SMALL;
    let spec = ControlSpec {
        theme: "basic", tab: Tab::Calendars, locked: false, status: Some(&status), doctor: Some(&doctor),
        msg: "", pin_notice: "", pad_display: "", status_open: false, more_open: false, mapcache_details_open: false, health_open: false,
        qa_open: false, doctor_stamp: "2h ago", profile: "full", display_open: None, display: None,
        content_open: None, content: None, cal_open: Some(0), cal: Some(&manage), cal_moon: None,
        cal_cache: None, cal_sched: None, cal_health: None, calvis: None, system_open: None, system: None,
        settings_page: None, hsc_edit: None, scroll: 0.0, now_ms: NOW, vp, weather: None, maps: None,
        settings: Some(&settings), muted_label: "", time_edit: None, time_value: "",
    };
    measure(rp, |rp| { std::hint::black_box(control::build(&spec, vp, "full", rp)); })
}

#[test]
fn calendars_manager_build_allocation_and_ms() {
    let Some(dir) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(load_faces(&dir));
    let (a, b, ms) = counted_manager(&mut rp);
    println!("FX47 calendars manager 1024x600: {a} allocs, {b} bytes, {ms:.2} ms");
    // Base (82442f1), same spec + counters: 70_336 allocs / 5_537_928 bytes / 3.01 ms; after
    // FX47's four items: 49_939 / 5_350_589 / 2.97 ms. The console BUILDS a `PaintStyle` per box
    // and per run, so it carries the colour parse and the `Cow` keyword strings.
    assert!(a < 50_200, "manager build allocated {a}");
}

/// A DAY POPUP over the committed dashboard: the popup overlay built on a warm Replay (the base
/// dashboard is measured by its own test, so its cost is not counted twice here).
#[test]
fn day_popup_build_allocation_and_ms() {
    let Some(dir) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(load_faces(&dir));
    let table = StyleTable::load(&vis("styles_1024x600.json")).expect("style table");
    let dash = json(&vis("payload/dash.json"));
    let data = data_from_payload(&dash);
    let seam = DashScene::from_payload(&dash);
    let clock = seam.clock(true);
    let z = Zone::load_named("America/Chicago");
    let chrome = chrome_for("scenes/dash_1024x600.json");
    let (vw, vh) = VP_SMALL;
    let base = build_dashboard(&data, &seam, (vw, vh), "balanced", &clock, &z, &chrome, &table, &mut rp).scene;
    let pay = json(&vis("payload/day.json"));
    let pin = pay["pin"].as_array().expect("pin");
    let today = dashgo_kiosk::visual::feed::pin_today(&z, pin);
    let day = pay["day"].clone();
    let day_ms = z.add_days_ms(today, day["d"].as_i64().unwrap_or(0));
    let evs: Vec<(i64, Option<i64>, bool)> = day["events"].as_array().expect("events").iter()
        .map(|e| (e["startMs"].as_i64().unwrap(), e["endMs"].as_i64(), e["allDay"].as_bool().unwrap_or(false))).collect();
    let model = dashgo_kiosk::layout::day_timeline::build_day_model(&z, day_ms, &evs, vw, vh);
    let dt = DayText::of(&day, day_ms, &z);
    let (a, b, ms) = measure(&mut rp, |rp| {
        std::hint::black_box(build_popup_day(&model, &dt, &table, &base, rp));
    });
    println!("FX47 day popup 1024x600: {a} allocs, {b} bytes, {ms:.2} ms");
    // Base (82442f1), same fixture: 5_921 allocs / 337_011 bytes / 0.56 ms; after FX47: 4_745.
    assert!(a < 4_800, "day popup build allocated {a}");
}
