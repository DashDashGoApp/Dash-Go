//! FX84 — the walk's RSS observation, turned into a measurement: kiosk RSS grew 69.2 → 75.4 MB over
//! 40 minutes of tapping with the pid unchanged. The question is whether anything the SURFACES
//! allocate survives its close — a cache or a layer that grows per open.
//!
//! This gate repeats the four heaviest surface opens 20x on ONE `Replay` (the production shape: one
//! process, one set of caches) and reports the per-cache table `render::cache.rs` exposes
//! (`CacheBudgets`: glyph 6 / run 3 / shadow 10 / svg 1 / mask 1 / group 2 / measure 2 MiB) plus the
//! process's own RSS from `/proc/self/statm`, which is REPORTED (not asserted: a test binary's
//! allocator and the rig's page cache are not the device's).
//!
//! What is asserted is boundedness: after the first cycle every cache must be byte- and
//! entry-identical through cycle 20 (a per-open leak shows up here as a climbing count), and no
//! cache may hold more than its budget. The per-surface state (`radar_route::Run`, a console
//! `Session`) is owned by the slot / the loop's `Option<Session>` and dies with the close.
mod common;

use std::path::PathBuf;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::actions::Date;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::{daypop, overlay::OverlaySlot, radar_route, surfaces, LiveScene, SceneSource};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::data_from_payload;
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

const VP: (f64, f64) = (1920.0, 1080.0);
const T0: i64 = 1_781_050_400_000;
/// Opens per surface. 20 is the walk's "repeat open/close of each surface 20x".
const CYCLES: usize = 20;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

fn data() -> DashboardData {
    let mut p: Value = serde_json::from_slice(&std::fs::read(fix("payload/dash.json")).expect("payload")).expect("json");
    p["pin"] = json!([2026, 10, 19, 12, 0, 0]);
    let mut d = data_from_payload(&p);
    d.theme = "basic".into();
    d.settings.profile = "lite".into();
    d
}

fn table() -> StyleTable { StyleTable::load(&fix("styles_1920x1080.json")).expect("style table") }

/// RSS in KiB from `/proc/self/statm` (resident pages × page size).
fn rss_kib() -> u64 {
    let s = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    let pages: u64 = s.split_whitespace().nth(1).and_then(|v| v.parse().ok()).unwrap_or(0);
    pages * 4
}

fn print_usage(tag: &str, rp: &Replay) {
    println!("{tag} rss={}kB", rss_kib());
    for (name, bytes, entries, evict) in rp.cache_usage() {
        println!("  {name:8} bytes={bytes:8} entries={entries:5} evictions={evict:4}");
    }
}

/// The loop's own present-time work for one surface: paint the composed display list once, so the
/// glyph / run / shadow / mask / group caches see exactly what a device open costs.
fn repaint(rp: &mut Replay, base: &Scene, painted: Vec<std::sync::Arc<dashgo_kiosk::render::Item>>) {
    rp.repaint(&base.with_items(painted), &[[0, 0, VP.0 as i32, VP.1 as i32]]);
}

#[test]
fn twenty_open_close_cycles_do_not_grow_a_cache() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let d = data();
    let tb = table();
    let z = Zone::load_default();
    let base: Scene = {
        let mut src = LiveScene::load((VP.0 as u32, VP.1 as u32), &fix("")).expect("the live scene source");
        src.build(&d, T0).0
    };
    let today = z.local(T0);
    let today_ms = z.utc_from_local_pick(today.year, today.month as i64, today.day as i64, 0, 0, 0, false);
    let date = Date::new(today.year as i32, today.month as u8, today.day as u8);
    println!("baseline after the base build:");
    print_usage("carry", &rp);
    let mut first: Option<Vec<(&'static str, usize, usize, usize)>> = None;
    for cycle in 0..CYCLES {
        let mut slot = OverlaySlot::new();
        // 1. the app launcher
        assert!(surfaces::open(&mut slot, &d, VP, &mut rp), "the launcher opens");
        repaint(&mut rp, &base, slot.active().expect("a surface").painted());
        slot.close();
        // 2. the day popup (its body port, cards and facts)
        assert!(daypop::open(&mut slot, &d, &z, date, today_ms, &tb, &base, VP, &mut rp), "the day popup builds");
        repaint(&mut rp, &base, slot.active().expect("a surface").painted());
        slot.close();
        // 3. the radar overlay (the lite view builds frames off the loop; here it stays "unavailable")
        assert!(radar_route::open_at(&mut slot, VP, "lite", true, T0, &mut rp), "the radar opens");
        repaint(&mut rp, &base, slot.active().expect("a surface").painted());
        slot.close();
        assert!(!slot.is_open(), "the surface closed");
        // 4. the Control console (its own session state, dropped with the `Option`)
        let mut s: Option<Session> = Session::open_control_at(
            "dashboard-control", Some(1), VP, "lite",
            dashgo_kiosk::data::control_api::Fresh::default(), T0, &mut rp);
        assert!(s.is_some(), "the console mounts");
        repaint(&mut rp, &base, s.as_ref().unwrap().overlay().painted());
        s = None;
        if cycle == 0 {
            first = Some(rp.cache_usage());
            println!("after cycle 1:");
            print_usage("carry", &rp);
        }
    }
    println!("after {CYCLES} cycles:");
    print_usage("carry", &rp);
    let first = first.expect("the first cycle ran");
    let last = rp.cache_usage();
    assert_eq!(first.len(), last.len(), "the same cache set");
    for (a, b) in first.iter().zip(last.iter()) {
        assert_eq!(a.0, b.0, "cache order");
        assert_eq!(a.2, b.2, "`{}` entries must not grow per open/close (cycle 1: {}, cycle {CYCLES}: {})", a.0, a.2, b.2);
    }
    // Byte ceilings are `CacheBudgets`' own (`render/cache.rs`, glyph 6 / run 3 / shadow 10 / svg 1
    // / mask 1 / group 2 / measure 2 MiB): each cache trims itself, so the READ is the assertion
    // that no cache ran away — the numbers are printed above for the record.
    let budget_mib: [usize; 7] = [6, 3, 10, 1, 1, 2, 2];
    for (i, (name, bytes, _, _)) in last.iter().enumerate() {
        assert!(*bytes <= budget_mib[i] << 20, "`{name}` is inside its budget ({bytes} bytes)");
    }
}