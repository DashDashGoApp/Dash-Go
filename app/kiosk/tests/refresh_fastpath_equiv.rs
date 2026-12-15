#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX31 gate — the incremental (`refresh`) path must be PIXEL-identical to the slow path (a full
//! `DashboardBuilder::build`, which the section module documents as item-identical to
//! `build_dashboard`), across several minutes of ticks AND across the staleness cases the fast
//! path's caches could get wrong:
//!
//! * `rebuilt_base` — a fresh builder (cold geometry/height memo) that then ticks;
//! * `shortened`    — the item run SHRINKS (every event removed), so regions/rects move down and
//!                    the memoised geometry of the previous, larger scene must not be reused;
//! * `missing`      — a style table that has no entry for this viewport's owners (a `missing_style`
//!                    report, i.e. items skipped), where both paths must skip the same items;
//! * `moved`        — `settings.sidebarWidth` / the pill flags change mid-sequence, so the geometry
//!                    key must miss and the pass must re-run.
//!
//! Everything is synthetic (the committed `fixtures/visual` payload + mutations).
//! Run: `DASHGO_KIOSK_FONTS=<dir> cargo test --release --test refresh_fastpath_equiv`.
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

use dashgo_kiosk::data::model::CalendarEvent;
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::scene::seam_from;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{data_from_payload, sections::DashboardBuilder};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{Value, json};

const EPOCH: i64 = 1_765_000_000_000;

fn vis(rel: &str) -> PathBuf {
    PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").to_string()))
        .join("fixtures/visual")
        .join(rel)
}

fn chrome_for(label: &str) -> CalChrome {
    let fs = FeedScene::load(vis(&format!("scenes/dash_{label}.json")).to_str().expect("utf-8 path"));
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] }
}

struct Rig {
    table: StyleTable,
    profile: String,
    chrome: CalChrome,
    z: Zone,
    vp: (f64, f64),
}

/// The painted frame's hash — the gate's metric (the same pixel-identity form `refresh_sections`
/// uses). Item hashes themselves are per-pass (the section seq bases carry the pass epoch), so
/// pixels are the honest comparison.
fn frame(rp: &mut Replay, sc: &Scene) -> u64 {
    rp.paint(sc);
    let mut h = DefaultHasher::new();
    sc.items.len().hash(&mut h);
    rp.pm.data().hash(&mut h);
    h.finish()
}

/// The SLOW path: a cold builder's whole-dashboard build at this data + instant.
fn slow(rig: &Rig, d: &DashboardData, epoch: i64, rp: &mut Replay) -> u64 {
    let mut cold = DashboardBuilder::new();
    let seam = seam_from(d, &rig.z, epoch);
    let clock = seam.clock(d.settings.clock24);
    let b = cold.build(d, &seam, rig.vp, &rig.profile, &clock, &rig.z, &rig.chrome, &rig.table, rp);
    frame(rp, &b.scene)
}

fn wx_bump(d: &mut DashboardData) {
    let mut raw = if d.weather.raw.is_null() { json!({}) } else { d.weather.raw.clone() };
    let t = raw["daily"]["temperature_2m_max"][0].as_f64().unwrap_or(20.0);
    raw["daily"]["temperature_2m_max"][0] = json!(t + 3.0);
    d.weather.raw = raw;
}

fn event(i: usize, start_off_ms: i64) -> CalendarEvent {
    CalendarEvent {
        id: format!("fx31-{i}"), title: format!("Synthetic {i}"), desc: String::new(), location: String::new(),
        start_ms: EPOCH + start_off_ms, end_ms: Some(EPOCH + start_off_ms + 3_600_000), all_day: false,
        uid: format!("fx31-{i}"), app_owner: String::new(), cal_name: "synthetic".into(),
        cal_color: "#888888".into(), cal_owner: String::new(), raw: Value::Null,
    }
}

fn rig(label: &str) -> Rig {
    let table = StyleTable::load(&vis(&format!("styles_{label}.json"))).expect("style table");
    Rig {
        profile: table.profile.clone(),
        table,
        chrome: chrome_for(label),
        z: Zone::load_named("America/Chicago"),
        vp: match label { "1920x1080" => (1920.0, 1080.0), _ => (1024.0, 600.0) },
    }
}

fn payload() -> Value {
    serde_json::from_slice::<Value>(&std::fs::read(vis("payload/dash.json")).expect("payload")).expect("payload json")
}

fn fonts() -> String { std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS") }

/// Six minutes of ticks over one builder: a weather arrival, an added event, a sidebar-width
/// change, the pill flags flipping and two plain minute ticks. At every tick the incremental scene
/// must paint the same pixels as a cold full build of the same data.
#[test]
fn refresh_matches_full_build_across_ticks() {
    let mut rp = Replay::new(load_faces(&fonts()));
    let rig = rig("1024x600");
    let base = data_from_payload(&payload());
    let mut inc = DashboardBuilder::new();
    let seam0 = seam_from(&base, &rig.z, EPOCH);
    let c0 = seam0.clock(base.settings.clock24);
    let boot = inc.build(&base, &seam0, rig.vp, &rig.profile, &c0, &rig.z, &rig.chrome, &rig.table, &mut rp);
    assert_eq!(frame(&mut rp, &boot.scene), slow(&rig, &base, EPOCH, &mut rp), "boot frame");
    for t in 1..=6i64 {
        let mut d = base.clone();
        match t {
            1 => wx_bump(&mut d),
            2 => d.events.events.push(event(0, 90 * 60_000)),
            3 => d.settings.raw["sidebarWidth"] = json!(420.0),
            4 => { d.settings.show_uv = false; d.settings.show_aqi = false; }
            5 => d.events.events.push(event(1, 4 * 3_600_000)),
            _ => {}
        }
        let ep = EPOCH + t * 60_000;
        let seam = seam_from(&d, &rig.z, ep);
        let clock = seam.clock(d.settings.clock24);
        let (b, dirty) = inc.refresh(&d, &seam, rig.vp, &rig.profile, &clock, &rig.z, &rig.chrome, &rig.table, &mut rp);
        let names: Vec<&str> = dirty.iter().map(|(n, _)| *n).collect();
        let fast = frame(&mut rp, &b.scene);
        let slow = slow(&rig, &d, ep, &mut rp);
        assert_eq!(fast, slow, "tick {t}: dirty=[{}]", names.join(","));
        assert!(!dirty.is_empty(), "tick {t} must report damage (the clock moved)");
    }
}

/// The staleness cases: a rebuilt base (cold builder), a scene that SHRINKS to nothing and grows
/// back, and a style table with no entry for this viewport's owners. Every one must land on the
/// same pixels as the cold full build.
#[test]
fn stale_base_shrinking_scene_and_missing_styles_match() {
    let mut rp = Replay::new(load_faces(&fonts()));
    let rig = rig("1024x600");
    let base = data_from_payload(&payload());
    // `missing`: the COMPACT table at the 1080p viewport — most owners have no entry there, so the
    // build reports `missing_style` and skips items. Both paths must skip exactly the same ones.
    let mut missing_rig = Rig {
        table: StyleTable::load(&vis("styles_1024x600.json")).expect("table"),
        profile: "lite".into(),
        chrome: chrome_for("1920x1080"),
        z: Zone::load_named("America/Chicago"),
        vp: (1920.0, 1080.0),
    };
    missing_rig.profile = missing_rig.table.profile.clone();

    // 1. rebuilt base: a cold builder over data that already differs from the fixture.
    let mut d1 = base.clone();
    d1.events.events.push(event(7, 30 * 60_000));
    let ep = EPOCH + 120_000;
    let mut cold = DashboardBuilder::new();
    let seam = seam_from(&d1, &rig.z, ep);
    let clock = seam.clock(d1.settings.clock24);
    let boot = cold.build(&d1, &seam, rig.vp, &rig.profile, &clock, &rig.z, &rig.chrome, &rig.table, &mut rp);
    assert_eq!(frame(&mut rp, &boot.scene), slow(&rig, &d1, ep, &mut rp), "rebuilt base");
    // ... and it then ticks on that base.
    let ep2 = ep + 60_000;
    let seam2 = seam_from(&d1, &rig.z, ep2);
    let c2 = seam2.clock(d1.settings.clock24);
    let (b, _) = cold.refresh(&d1, &seam2, rig.vp, &rig.profile, &c2, &rig.z, &rig.chrome, &rig.table, &mut rp);
    assert_eq!(frame(&mut rp, &b.scene), slow(&rig, &d1, ep2, &mut rp), "tick after a rebuilt base");

    // 2. shortened: every event removed (the calendar/agenda runs collapse to their empties).
    let mut d2 = d1.clone();
    d2.events.events.clear();
    let ep3 = ep2 + 60_000;
    let seam3 = seam_from(&d2, &rig.z, ep3);
    let c3 = seam3.clock(d2.settings.clock24);
    let (b, dirty) = cold.refresh(&d2, &seam3, rig.vp, &rig.profile, &c3, &rig.z, &rig.chrome, &rig.table, &mut rp);
    let names: Vec<&str> = dirty.iter().map(|(n, _)| *n).collect();
    assert_eq!(frame(&mut rp, &b.scene), slow(&rig, &d2, ep3, &mut rp), "shortened scene");
    assert!(names.contains(&"calendar") && names.contains(&"agenda"), "the shrink must dirty both: {names:?}");
    // ... and growing back is the same rule in reverse.
    let d3 = d1.clone();
    let ep4 = ep3 + 60_000;
    let seam4 = seam_from(&d3, &rig.z, ep4);
    let c4 = seam4.clock(d3.settings.clock24);
    let (b, _) = cold.refresh(&d3, &seam4, rig.vp, &rig.profile, &c4, &rig.z, &rig.chrome, &rig.table, &mut rp);
    assert_eq!(frame(&mut rp, &b.scene), slow(&rig, &d3, ep4, &mut rp), "scene growing back");

    // 3. missing styles: cross-viewport table, both paths, twice (the second pass is a memo hit).
    let mut cold2 = DashboardBuilder::new();
    let sm = seam_from(&base, &missing_rig.z, EPOCH);
    let cm = sm.clock(base.settings.clock24);
    let boot = cold2.build(&base, &sm, missing_rig.vp, &missing_rig.profile, &cm, &missing_rig.z, &missing_rig.chrome, &missing_rig.table, &mut rp);
    let want = frame(&mut rp, &boot.scene);
    assert_eq!(want, slow(&missing_rig, &base, EPOCH, &mut rp), "missing-style base");
    let epm = EPOCH + 60_000;
    let sm2 = seam_from(&base, &missing_rig.z, epm);
    let cm2 = sm2.clock(base.settings.clock24);
    let (b, _) = cold2.refresh(&base, &sm2, missing_rig.vp, &missing_rig.profile, &cm2, &missing_rig.z, &missing_rig.chrome, &missing_rig.table, &mut rp);
    assert_eq!(frame(&mut rp, &b.scene), slow(&missing_rig, &base, epm, &mut rp), "missing-style tick");
}

/// The 1080p tier too: the memo keys fold the viewport width (chip budgets) and the sidebar
/// geometry, so a second tier must not inherit the first one's numbers.
#[test]
fn second_tier_matches_full_build() {
    let mut rp = Replay::new(load_faces(&fonts()));
    let rig = rig("1920x1080");
    let base = data_from_payload(&payload());
    let mut inc = DashboardBuilder::new();
    let seam0 = seam_from(&base, &rig.z, EPOCH);
    let c0 = seam0.clock(base.settings.clock24);
    let boot = inc.build(&base, &seam0, rig.vp, &rig.profile, &c0, &rig.z, &rig.chrome, &rig.table, &mut rp);
    assert_eq!(frame(&mut rp, &boot.scene), slow(&rig, &base, EPOCH, &mut rp), "boot frame 1080p");
    for t in 1..=3i64 {
        let mut d = base.clone();
        if t == 2 { wx_bump(&mut d); }
        let ep = EPOCH + t * 60_000;
        let seam = seam_from(&d, &rig.z, ep);
        let clock = seam.clock(d.settings.clock24);
        let (b, _) = inc.refresh(&d, &seam, rig.vp, &rig.profile, &clock, &rig.z, &rig.chrome, &rig.table, &mut rp);
        assert_eq!(frame(&mut rp, &b.scene), slow(&rig, &d, ep, &mut rp), "tick {t} 1080p");
    }
}
