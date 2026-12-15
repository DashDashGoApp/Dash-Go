#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX43 — the per-build ALLOCATION witness for the scene-builder allocation chunk.
//!
//! The budget here is allocations, not milliseconds: the audit that opened this chunk measured one
//! Calendars-manager build at ~143 K allocations on the rig (6.2 MB of allocator traffic) and put
//! 25 % of them on `ShellTokens::clone`, 19 % on `control_style::style/font` and 13 % on
//! `Painter::boxy`'s style clone + border strings. Milliseconds on this rig understate the device
//! ~10-25x, but a COUNT is machine-independent: it is the same number on the A53, so this test is
//! the chunk's cheapest device proxy.
//!
//! Counted with a counting global allocator over the SAME spec `tests/control_build_ms.rs` times
//! (the device's 14-row manager document, the manager card open), at both committed viewports. The
//! numbers must not creep back: each assert names the site that owns the remaining traffic.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use dashgo_kiosk::data::calendars_api::Manage;
use dashgo_kiosk::data::control_api::{DoctorModel, Fresh, StatusModel};
use dashgo_kiosk::kiosk::apps::control::Tab;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::control::{self, ControlSpec};

mod common;

// PER THREAD: `cargo test` runs this file's tests in parallel threads, and a build on one thread
// must not be charged for a sibling test's allocations (FX26p's lesson, same shape).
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

const NOW: i64 = 1_797_000_000_000;

fn payload(name: &str) -> serde_json::Value {
    let p = format!("{}/fixtures/visual/payload/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_slice(&std::fs::read(p).expect("payload")).expect("json")
}

/// One `control::build` of the Calendars page with card `open` expanded, counted.
///
/// `warm` runs once so the glyph/measure caches hold what the console's own build leaves there (the
/// first build of a process pays cold shaping); the counted build is the steady-state one, which is
/// what a drag flush, a notch or a tab switch pays.
fn counted_build(rp: &mut Replay, vp: (f64, f64), open: Option<usize>, warm: bool) -> (usize, usize) {
    let cal = payload("controlcals");
    let status = StatusModel::from_value(&cal["status"], &Fresh::default(), NOW);
    let doctor = DoctorModel::from_value(&cal["doctor"]);
    let manage: Manage = Manage::from_value(&common::device_manage());
    let settings = dashgo_kiosk::data::model::Settings::from_value(&serde_json::json!({ "showSeconds": false }));
    let spec = ControlSpec {
        theme: "basic",
        tab: Tab::Calendars,
        locked: false,
        status: Some(&status),
        doctor: Some(&doctor),
        msg: "",
        pin_notice: "",
        pad_display: "",
        status_open: false,
        more_open: false,
        mapcache_details_open: false,
        health_open: false,
        qa_open: false,
        doctor_stamp: "2h ago",
        profile: "full",
        display_open: None,
        display: None,
        content_open: None,
        content: None,
        cal_open: open,
        cal: Some(&manage),
        cal_moon: None,
        cal_cache: None,
        cal_sched: None,
        cal_health: None,
        calvis: None,
        system_open: None,
        system: None,
        settings_page: None,
        hsc_edit: None,
        scroll: 0.0,
        now_ms: NOW,
        vp,
        weather: None,
        maps: None,
        settings: Some(&settings),
        muted_label: "",
        time_edit: None,
        time_value: "",
    };
    if warm {
        let _ = control::build(&spec, vp, "full", rp);
    }
    let _ = take();
    let built = control::build(&spec, vp, "full", rp);
    let n = take();
    std::hint::black_box(&built);
    n
}

/// One event POPUP build (card P4's surface) over the same synthetic frame `tests/popup_event.rs`
/// uses, counted: the description is the long one a household writes, which is where the
/// uncached wrap probe cost the most.
fn counted_popup(rp: &mut Replay, warm: bool) -> (usize, usize) {
    let table = dashgo_kiosk::visual::styles::StyleTable::parse(
        r#"{"viewport":{"w":1280,"h":800},"profile":"base","engine":"webkit-2.52.6","elements":[],"signatures":{},"ambiguousBaseSignatures":0}"#,
    ).expect("table");
    let bc = serde_json::json!(["rgb(232, 232, 234)", "rgb(232, 232, 234)", "rgb(232, 232, 234)", "rgb(232, 232, 234)"]);
    let base = dashgo_kiosk::render::Scene::from_json(&serde_json::json!({
        "bodyBg": "rgb(10, 10, 13)",
        "items": [{ "k": "b", "owner": "html.profile-lite[0]>body[0]", "zp": [], "o": 0, "z": 0, "pos": 0, "op": 1,
            "clip": [0, 0, 1280, 800], "r": [0, 0, 1280, 800], "bg": "rgb(10, 10, 13)",
            "bw": [0, 0, 0, 0], "bs": ["none", "none", "none", "none"], "bc": bc, "rad": [0, 0, 0, 0] }]
    }));
    let zone = dashgo_kiosk::time::tz::Zone::load_named("America/Chicago");
    let start = zone.utc_from_local_pick(2026, 11, 25, 9, 0, 0, false);
    let desc = "The technician will meet you at the side gate, so please leave it unlocked from eight \
                o'clock and move the blue bin off the drive. Bring the signed service sheet, the \
                warranty card and the photographs of the leaking valve from last winter.";
    let facts = dashgo_kiosk::scene_build::EventFacts {
        title: "Boiler service and valve replacement".into(),
        start_ms: start,
        end_ms: Some(start + 90 * 60_000),
        all_day: false,
        location: "Rear utility room, side gate".into(),
        description: desc.into(),
        calendar: "Household maintenance".into(),
        writeback: false,
        writeback_recurring: false,
        writeback_pin: false,
        writeback_note: None,
        writeback_input: None,
    };
    if warm {
        let _ = dashgo_kiosk::scene_build::build_popup_event(&facts, &zone, &table, &base, rp);
    }
    let _ = take();
    let built = dashgo_kiosk::scene_build::build_popup_event(&facts, &zone, &table, &base, rp);
    let n = take();
    std::hint::black_box(&built);
    n
}

/// The chunk's headline count: the manager card open, at the viewport the audit measured.
#[test]
fn cal_manager_build_allocation_budget() {
    let Some(dir) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(load_faces(&dir));
    // `Some(0)` = the Manage calendars card (the 14-row device document).
    let (a1024, b1024) = counted_build(&mut rp, (1024.0, 600.0), Some(0), true);
    let (a1920, b1920) = counted_build(&mut rp, (1920.0, 1080.0), Some(0), false);
    let (closed, _) = counted_build(&mut rp, (1024.0, 600.0), None, false);
    println!("FX43 allocations, one Calendars build (device 14-row manager document)");
    println!("  1024x600 manager open : {a1024:>7} allocs  {:>8} bytes", b1024);
    println!("  1920x1080 manager open: {a1920:>7} allocs  {:>8} bytes", b1920);
    println!("  1024x600 cards closed : {closed:>7} allocs");
    // The budget RATCHETS down with each item of the chunk (a count, so it is device-true):
    // base 143 678 / 150 285 -> Arc<ShellTokens> 105 135 / 111 742 -> boxy scratch style +
    // cached glyph probe 78 235 / 84 842 -> precomputed row identities 76 081 / 82 688 -> one
    // style copy per box/run at most 72 133 / 79 097.
    assert!(a1024 < 76_000, "1024x600 manager-open build allocated {a1024}");
    assert!(a1920 < 83_000, "1920x1080 manager-open build allocated {a1920}");
    assert!(closed < 3_200, "cards-closed build allocated {closed}");
}

/// Card P6/P7's surface: one CALENDAR build from the committed dashboard payload and style table
/// (the same fixtures `tests/bench_refresh.rs` times), counted over a warm cache.
fn counted_calendar(rp: &mut Replay, label: &str, vp: (f64, f64), warm: bool) -> (usize, usize) {
    let vis = |rel: &str| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel);
    let table = dashgo_kiosk::visual::styles::StyleTable::load(&vis(&format!("styles_{label}.json"))).expect("style table");
    let fs = dashgo_kiosk::visual::feed::Scene::load(vis(&format!("scenes/dash_{label}.json")).to_str().expect("utf-8"));
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let chrome = dashgo_kiosk::scene_build::keys::CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    let payload: serde_json::Value = serde_json::from_slice(&std::fs::read(vis("payload/dash.json")).expect("payload")).expect("json");
    let data = dashgo_kiosk::scene_build::data_from_payload(&payload);
    let z = dashgo_kiosk::time::tz::Zone::load_named("America/Chicago");
    let (geom, decor, evt) = (
        dashgo_kiosk::data::geomtype::GeomType::from_settings(&data.settings),
        dashgo_kiosk::data::decortype::DecorType::from_settings(&data.settings),
        dashgo_kiosk::data::caltype::CalType::from_settings(&data.settings),
    );
    let (mut cells, mut wraps) = (dashgo_kiosk::scene_build::calcell::CellCache::new(), dashgo_kiosk::layout::calendar::cal_wrap_cache::WrapCache::new());
    let build = |cells: &mut dashgo_kiosk::scene_build::calcell::CellCache,
                 wraps: &mut dashgo_kiosk::layout::calendar::cal_wrap_cache::WrapCache,
                 rp: &mut Replay| {
        dashgo_kiosk::scene_build::calendar::build_calendar_trimmed(
            &payload, vp, &table.profile, &z, &chrome, &table, rp, data.settings.calendar_weeks(),
            data.settings.first_day_of_week, data.settings.show_iso_week_numbers, &evt, &geom, &decor, 0, 0.0,
            cells, wraps,
        )
    };
    if warm {
        let _ = build(&mut cells, &mut wraps, rp);
    }
    let _ = take();
    let built = build(&mut cells, &mut wraps, rp);
    let n = take();
    std::hint::black_box(&built);
    n
}

/// Card P6/P7's gate: the calendar build from the committed dashboard fixtures.
#[test]
fn calendar_build_allocation_budget() {
    let Some(dir) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(load_faces(&dir));
    let (a, b) = counted_calendar(&mut rp, "1024x600", (1024.0, 600.0), true);
    println!("FX43 allocations, one calendar build (1024x600, warm cell+wrap caches): {a} allocs, {b} bytes");
    // Before this item: 66 898 allocs / 3 270 814 bytes — every chip's clamp re-shaped its title
    // through the uncached measure and every cell deep-cloned its event JSON. After: 10 349 / 628 505.
    assert!(a < 20_000, "calendar build allocated {a}");
}

/// Card P4's surface: one event popup whose description wraps to several lines. The wrap probe is
/// the same one the Control console's own wrap was fixed through (FX16), so the count is the gate.
#[test]
fn event_popup_build_allocation_budget() {
    let Some(dir) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(load_faces(&dir));
    let (a, b) = counted_popup(&mut rp, true);
    println!("FX43 allocations, one long-description event popup (1280x800): {a} allocs, {b} bytes");
    // Before: 8 550 allocs / 605 935 bytes (the wrap probe shaped every growing candidate line).
    // After routing the wrap through the measurement memo: 3 405 / 215 434.
    assert!(a < 5_000, "event popup build allocated {a}");
}
