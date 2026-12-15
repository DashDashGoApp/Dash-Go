#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX53 item 2 — the measurement cache is a COST, never a LOOK, on every surface this chunk
//! converted (the dashboard, a day popup, the Lists app, the chalkboard, the Control Calendars
//! manager). The Control console's 30 units already carry the pixel-level form of this gate
//! (`tests/control_measure_cache.rs`: same display list AND same pixmap bytes, cold / warm /
//! dropped / polluted).
//!
//! Item 2 sent all 147 uncached page-builder `rp.measure` sites through `Replay::measure_cached`
//! (identical arguments, identical `TextMetrics`). The risk of a memo is a cache that ANSWERS
//! wrongly — a key that drops an axis (weight, px, letter-spacing, family) or a stale entry after a
//! `bold_adv` flip would move a box or a run. So every surface is built four ways and the display
//! LISTS must be identical (a list is what the painter consumes, so identical lists paint identical
//! pixels):
//!
//! 1. cold — a fresh Replay, empty measurement cache;
//! 2. after `drop_measurements()` — every entry rebuilt from the font data;
//! 3. warm — the cache the previous build filled (all hits);
//! 4. starved — `measure_bytes = 1`, so every insert is evicted immediately: a hit can never answer
//!    from a previous entry inside the build;
//! and a warm rebuild must ADD ZERO measurement entries for a page whose strings repeat — the
//! item-2 premise (a page rebuilds with the same text every frame/second/minute), printed per
//! surface together with the call count so the numbers are on record.
use std::sync::Arc;

use dashgo_kiosk::data::calendars_api::Manage;
use dashgo_kiosk::data::control_api::{DoctorModel, Fresh, StatusModel};
use dashgo_kiosk::kiosk::apps;
use dashgo_kiosk::kiosk::apps::chalk::Chalk;
use dashgo_kiosk::kiosk::apps::control::Tab;
use dashgo_kiosk::render::measure::measure_call_count;
use dashgo_kiosk::render::{load_faces, CacheBudgets, Item, Replay};
use dashgo_kiosk::scene_build::appshell::{self, AppShellSpec};
use dashgo_kiosk::scene_build::control::{self, ControlSpec};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::lists_body::{self, Extra, View};
use dashgo_kiosk::scene_build::{build_dashboard, build_popup_day, data_from_payload, DashScene, DayText};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

mod common;

const NOW: i64 = 1_797_000_000_000;
const VP_DASH: (f64, f64) = (1920.0, 1080.0);
const VP_SMALL: (f64, f64) = (1024.0, 600.0);

fn vis(rel: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}

fn json(p: &std::path::Path) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).expect("json")
}

fn fonts() -> Option<String> {
    std::env::var("DASHGO_KIOSK_FONTS").ok()
}

fn mix(h: &mut u64, v: u64) {
    *h ^= v;
    *h = h.wrapping_mul(0x100_0000_01b3);
}

/// Everything a build decides: the item list in paint order, each item's content hash (the salt
/// covers every painted field), its geometry, opacity, clip, transform and owner key.
fn digest(items: &[Arc<Item>]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    mix(&mut h, items.len() as u64);
    for it in items {
        mix(&mut h, it.hash);
        for v in it.bbox {
            mix(&mut h, v.to_bits() as u64);
        }
        // (`op`/`clip`/`kind` are crate-private; the content HASH covers every painted field, the
        // bbox covers the geometry the painter uses, and `xf`/`gop`/`owner` are public)
        for v in [it.gop, it.xf.sx, it.xf.ky, it.xf.kx, it.xf.sy, it.xf.tx, it.xf.ty] {
            mix(&mut h, v.to_bits() as u64);
        }
        for b in it.owner.as_deref().unwrap_or("").bytes() {
            mix(&mut h, b as u64);
        }
    }
    h
}

/// One surface: cold, dropped, warm and starved builds must agree, and the warm rebuild must be all
/// hits (zero new entries). Prints the numbers so the record is non-vacuous.
fn assert_cache_is_invisible<F: FnMut(&mut Replay) -> Vec<Arc<Item>>>(rp: &mut Replay, what: &str, mut build: F) -> u64 {
    let cold = digest(&build(rp));
    let (_, bytes_cold, entries_cold, evict_cold) = rp.measure_cache_usage();
    rp.drop_measurements();
    let rebuilt = digest(&build(rp));
    let entries_before = rp.measure_cache_usage().2;
    let calls_before = measure_call_count();
    let warm = digest(&build(rp));
    let added = rp.measure_cache_usage().2.saturating_sub(entries_before);
    let calls = measure_call_count() - calls_before;
    let mut budgets = CacheBudgets::default();
    budgets.measure_bytes = 1;
    rp.set_cache_budgets(budgets);
    let starved = digest(&build(rp));
    let starved_entries = rp.measure_cache_usage().2;
    rp.set_cache_budgets(CacheBudgets::default());
    assert_eq!(cold, rebuilt, "{what}: drop_measurements moved the scene");
    assert_eq!(cold, warm, "{what}: the warm cache answered differently");
    assert_eq!(cold, starved, "{what}: with every entry evicted the scene moved");
    assert_eq!(added, 0, "{what}: a repeat build added {added} measurement entries (not a repeated key)");
    assert!(calls > 0, "{what}: the build made no cached measure calls at all");
    assert!(entries_cold > 0, "{what}: the cold build cached no measurements");
    assert!(starved_entries <= 1, "{what}: a 1-byte budget kept {starved_entries} entries");
    println!("FX53 {what}: digest {cold:#018x}, {entries_cold} measure entries cold ({bytes_cold} B of 524288, {evict_cold} evictions), {calls} cached calls on the repeat build, +{added} entries");
    cold
}

fn chrome_for(capture: &str) -> CalChrome {
    let fs = FeedScene::load(vis(capture).to_str().expect("utf-8 path"));
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] }
}

#[test]
fn dashboard_is_cache_invisible() {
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
    assert_cache_is_invisible(&mut rp, "dashboard", |rp| {
        build_dashboard(&data, &seam, (vw, vh), "lite", &clock, &z, &chrome, &table, rp).scene.items
    });
}

#[test]
fn day_popup_is_cache_invisible() {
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
    assert_cache_is_invisible(&mut rp, "day popup", |rp| {
        build_popup_day(&model, &dt, &table, &base, rp).items
    });
}

#[test]
fn lists_app_is_cache_invisible() {
    let Some(dir) = fonts() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(load_faces(&dir));
    let v = json(&vis("payload/todo.json"));
    let tasks = dashgo_kiosk::data::todo_api::TaskCache::from_json(&v).tasks;
    let app = apps::by_id("todo").expect("todo is registered");
    let (vw, vh) = VP_SMALL;
    assert_cache_is_invisible(&mut rp, "lists app", |rp| {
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
        let body = lists_body::build(&shell.body_key, shell.body, &view, None, rp);
        shell.items.into_iter().chain(body.items).collect()
    });
}

#[test]
fn chalkboard_is_cache_invisible() {
    let Some(dir) = fonts() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(load_faces(&dir));
    let payload = json(&vis("payload/chalk.json"));
    let now_ms = payload["strokes"].as_array().map(|a| a.iter().filter_map(|s| s["expiresAt"].as_i64()).max().unwrap_or(0)).unwrap_or(0) + 1;
    let (vw, vh) = VP_DASH;
    let c = Chalk::open(Some(&payload), [0.0, 0.0, vw, vh], false, now_ms);
    assert_cache_is_invisible(&mut rp, "chalkboard", |rp| {
        dashgo_kiosk::scene_build::chalk::build(&c, vw, vh, "lite", rp).items
    });
}

/// The Control Calendars manager — the surface item 2's example names (a button label measured per
/// button per row).
#[test]
fn calendars_manager_is_cache_invisible() {
    let Some(dir) = fonts() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(load_faces(&dir));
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
    assert_cache_is_invisible(&mut rp, "calendars manager", |rp| control::build(&spec, vp, "full", rp).items);
}
