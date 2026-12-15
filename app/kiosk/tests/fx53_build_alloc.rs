#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX53 — the per-build allocation + build-time witness for the FIVE surfaces this chunk measures:
//! the whole DASHBOARD, the Control Calendars MANAGER page, a DAY POPUP, the Lists app and the
//! chalkboard.
//!
//! Same instrument as FX43/FX47: a per-thread counting allocator (a COUNT is machine-independent —
//! the same number on the A53, so it is the cheapest device proxy) and a warm median-of-five wall
//! clock. Milliseconds on this rig understate the device 10-25x; counts do not.
//!
//! Each `measure` call runs the build once to warm the replay caches, then counts one build, then
//! times five. The surfaces are built through the production entry points only.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::Instant;

use dashgo_kiosk::data::calendars_api::Manage;
use dashgo_kiosk::data::control_api::{DoctorModel, Fresh, StatusModel};
use dashgo_kiosk::kiosk::apps::chalk::Chalk;
use dashgo_kiosk::kiosk::apps::control::Tab;
use dashgo_kiosk::kiosk::apps;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::appshell::{self, AppShellSpec};
use dashgo_kiosk::scene_build::control::{self, ControlSpec};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::lists_body::{self, Extra, View};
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

/// `(allocs, bytes, measures)` — `measures` is the thread's `measure_cached` call count for the
/// counted build (FX53: the item-2 axis; a cache hit is a hash lookup, a miss a shaping pass).
fn take() -> (usize, usize, u64) {
    (ALLOCS.with(|c| c.replace(0)), BYTES.with(|c| c.replace(0)), dashgo_kiosk::render::measure::measure_call_count())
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
fn measure<F: FnMut(&mut Replay)>(rp: &mut Replay, mut build: F) -> (usize, usize, u64, f64) {
    build(rp);
    let _ = take();
    dashgo_kiosk::render::measure::clear_measure_call_count();
    build(rp);
    let (a, b, calls) = take();
    let mut ms: Vec<f64> = Vec::with_capacity(5);
    for _ in 0..5 {
        let t = Instant::now();
        build(rp);
        ms.push(t.elapsed().as_secs_f64() * 1e3);
    }
    ms.sort_by(|x, y| x.partial_cmp(y).unwrap());
    (a, b, calls, ms[ms.len() / 2])
}

fn fonts() -> Option<String> {
    std::env::var("DASHGO_KIOSK_FONTS").ok()
}

/// The whole dashboard from the committed synthetic payload + V3 seam (the production shape).
#[test]
fn dashboard_build_allocation_and_ms() {
    let Some(dir) = fonts() else {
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
    let (a, b, calls, ms) = measure(&mut rp, |rp| {
        std::hint::black_box(build_dashboard(&data, &seam, (vw, vh), "lite", &clock, &z, &chrome, &table, rp));
    });
    println!("FX53 dashboard 1920x1080: {a} allocs, {b} bytes, {calls} measures, {ms:.2} ms");
    // Base 327fcc8, same build + counters: 77_598 allocs / 5_822_016 bytes / 1_743 cached measures /
    // 6.0 ms. After FX53 (reused salt buffer + the page-builder measures on the cache): 65_584 /
    // 5_164_347 / 2_569 / 3.7 ms.
    // integ-m61: FX79 wires the user's `weeksBelow` (default 10) into the live agenda, so the
    // default build now walks a 70-day horizon instead of the old constant 21 days: 65_692 ->
    // 66_709 allocs (+1.5 %), bytes 5.17 -> 5.23 MB, same 2_569 measures. The budget follows the
    // parity-correct work (FX75 alone: 65_692); recovering it is on the perf audit's list.
    // FX80's D52 agenda fix (Q16-Q18) then added ~1_650 allocs per build: 68_454 here. They were
    // pure allocator traffic, not geometry — `time_run` cloned the whole `PaintStyle` (ten
    // strings) only to change `font.size`, and `paint::ellipsize` built an owned `String` even
    // when the run fit. FX86 reuses the table's style whenever the per-tier clamp resolves to the
    // captured size (the base tier's no-op) and returns a borrowed `Cow` when nothing is cut:
    // 68_454 -> 66_559 allocs, 5_244_541 -> 5_218_164 bytes, measures 2_426 before and after, and
    // every pixel gate (oracle goldens, geom_prefs' byte-identical fold, the visual crops) is
    // unchanged.
    assert!(a < 67_000, "dashboard build allocated {a} (base 77_598)");
}

/// The Control Calendars page with the device's 14-row Manage-calendars card open.
fn counted_manager(rp: &mut Replay) -> (usize, usize, u64, f64) {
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
    let Some(dir) = fonts() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(load_faces(&dir));
    let (a, b, calls, ms) = counted_manager(&mut rp);
    println!("FX53 calendars manager 1024x600: {a} allocs, {b} bytes, {calls} measures, {ms:.2} ms");
    // Base: 49_939 allocs / 5_350_589 bytes / 2_045 measures / 2.5 ms; after: 47_564 / 5_128_855 /
    // 2_141 / 2.3 ms (the page is mostly BOXES, so item 1 is most of its saving).
    assert!(a < 48_000, "manager build allocated {a} (base 49_939)");
}

/// A DAY POPUP over the committed dashboard: the popup overlay built on a warm Replay.
#[test]
fn day_popup_build_allocation_and_ms() {
    let Some(dir) = fonts() else {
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
    let (a, b, calls, ms) = measure(&mut rp, |rp| {
        std::hint::black_box(build_popup_day(&model, &dt, &table, &base, rp));
    });
    println!("FX53 day popup 1024x600: {a} allocs, {b} bytes, {calls} measures, {ms:.2} ms");
    // Base: 4_745 allocs / 318_949 bytes / 46 measures / 0.52 ms; after: 3_042 / 200_799 / 143 /
    // 0.31 ms.
    assert!(a < 3_100, "day popup build allocated {a} (base 4_745)");
}

/// The To Do app: the shell plus its body (toolbar, four task rows, the people tools).
fn counted_lists(rp: &mut Replay) -> (usize, usize, u64, f64) {
    let v: serde_json::Value = json(&vis("payload/todo.json"));
    let tasks = dashgo_kiosk::data::todo_api::TaskCache::from_json(&v).tasks;
    let app = apps::by_id("todo").expect("todo is registered");
    let (vw, vh) = VP_SMALL;
    measure(rp, |rp| {
        let spec = AppShellSpec {
            id: app.root_id, root_classes: app.root_classes, root_idx: app.root_idx,
            panel_tag: app.panel_tag, panel_class: app.panel_class, head_tag: app.head_tag, head_class: app.head_class,
            close_tag: app.close_tag, close_classes: app.close_classes, close_id: app.close_id,
            body_tag: app.body_tag, body_class: app.body_class, title_id: app.title_id, status_id: app.status_id,
            title: app.shell_title, status: Some("To Do · Saved locally on this dashboard"),
            tabs_h: 0.0,
            body_line: None, tier: app.tier,
        };
        let shell = appshell::build(&spec, (vw, vh), "balanced", rp);
        let extra = Extra { panel: shell.panel, ..Extra::default() };
        let view = View {
            title: "To Do", origin: "local", sync_active: false, tasks: &tasks, show_completed: true,
            status: "To Do · Saved locally on this dashboard", prompt: None, extra: &extra,
        };
        std::hint::black_box(lists_body::build(&shell.body_key, shell.body, &view, None, rp));
    })
}

#[test]
fn lists_app_build_allocation_and_ms() {
    let Some(dir) = fonts() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(load_faces(&dir));
    let (a, b, calls, ms) = counted_lists(&mut rp);
    println!("FX53 lists app 1024x600: {a} allocs, {b} bytes, {calls} measures, {ms:.2} ms");
    // Base: 1_373 allocs / 115_724 bytes / 23 measures / 0.19 ms; after: 840 / 75_579 / 52 / 0.10 ms.
    assert!(a < 900, "lists app build allocated {a} (base 1_373)");
}

/// The chalkboard at 1920x1080 with the committed stroke payload.
#[test]
fn chalkboard_build_allocation_and_ms() {
    let Some(dir) = fonts() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(load_faces(&dir));
    let payload = json(&vis("payload/chalk.json"));
    let now_ms = payload["strokes"].as_array().map(|a| a.iter().filter_map(|s| s["expiresAt"].as_i64()).max().unwrap_or(0)).unwrap_or(0) + 1;
    let (vw, vh) = VP_DASH;
    let c = Chalk::open(Some(&payload), [0.0, 0.0, vw, vh], false, now_ms);
    let (a, b, calls, ms) = measure(&mut rp, |rp| {
        std::hint::black_box(dashgo_kiosk::scene_build::chalk::build(&c, vw, vh, "lite", rp));
    });
    println!("FX53 chalkboard 1920x1080: {a} allocs, {b} bytes, {calls} measures, {ms:.2} ms");
    // Base: 1_318 allocs / 93_610 bytes / 16 measures / 0.16 ms; after: 909 / 58_850 / 33 / 0.10 ms.
    assert!(a < 950, "chalkboard build allocated {a} (base 1_318)");
}
