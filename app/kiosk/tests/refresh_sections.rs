#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! G2 — the section-refresh correctness gate.
//!
//! Every incremental refresh must be INDISTINGUISHABLE from the full path it replaces:
//! * the spliced scene renders byte-identical to `build_dashboard` for the same data
//!   (pixel hash of the painted frame), across a series of synthetic refresh sequences;
//! * the scroll layers of the refreshed scene are byte-identical (per layer) to layers built
//!   from the full-build scene, a partial rebuild with clean flags moves the old pixmaps
//!   through without touching a pixel, and rebuilding a dirty layer reproduces it exactly;
//! * a no-change refresh reports ZERO dirty sections (the loop then paints zero damage and
//!   rebuilds zero layers).
//!
//! All payloads are the sanitized fixtures (`fixtures/visual/payload/dash.json`) plus synthetic
//! mutations — never household or device data.
use std::path::PathBuf;

use dashgo_kiosk::data::model::CalendarEvent;
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::layers;
use dashgo_kiosk::kiosk::regions;
use dashgo_kiosk::kiosk::scene::seam_from;
use dashgo_kiosk::render::{Replay, Scene, load_faces};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, sections::DashboardBuilder};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{Value, json};

const VP: (f64, f64) = (1024.0, 600.0);
const LABEL: &str = "1024x600";
/// Fixed wall clock: every pin/day derivation in this test is deterministic.
const EPOCH: i64 = 1_765_000_000_000;

fn vis(rel: &str) -> PathBuf {
    PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").to_string())).join("fixtures/visual").join(rel)
}

/// The measured app-shell seam (same derivation as tests/scene_dashboard.rs).
fn chrome_for() -> CalChrome {
    let fs = FeedScene::load(vis(&format!("scenes/dash_{LABEL}.json")).to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] }
}

/// FNV-1a over the painted pixels: two frames pass iff every byte matches.
fn pm_hash(rp: &Replay) -> u64 {
    // Hash only the frame window: `paint` clears/paints the scene rect, and the surrounding
    // canvas can carry pixels from a previous layer build. (Stride from the pm's own width.)
    let (pw, _ph) = (rp.pm.width() as usize, rp.pm.height());
    let (fw, fh) = (VP.0 as usize, VP.1 as usize);
    let d = rp.pm.data();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for y in 0..fh {
        let row = &d[y * pw * 4..y * pw * 4 + fw * 4];
        for &b in row { h ^= b as u64; h = h.wrapping_mul(0x100_0000_01b3); }
    }
    h
}

/// One full paint + pixel hash (the byte-identity unit).
fn frame_hash(rp: &mut Replay, sc: &Scene) -> u64 {
    rp.paint(sc);
    pm_hash(rp)
}

fn layer_hashes(rp: &mut Replay, sc: &Scene, regs: &[regions::Region]) -> Vec<u64> {
    layers::build(sc, regs, rp).v.iter().map(|l| l.fingerprint()).collect()
}

/// The section names a refresh dirtied, sorted (the fingerprint contract under test).
fn dirty_names(dirty: &[(&'static str, [f32; 4])]) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = dirty.iter().map(|(n, _)| *n).collect();
    v.sort_unstable();
    v
}

/// A synthetic weather arrival: one daily high moves (the calendar chips paint daily temps too,
/// so the honest contract is that BOTH `calendar` and `weather` are dirty and nothing else).
fn wx_bump(data: &mut DashboardData) {
    let mut raw = if data.weather.raw.is_null() { json!({}) } else { data.weather.raw.clone() };
    let n = raw["daily"]["temperature_2m_max"].as_array().map(|a| a.len()).unwrap_or(0);
    assert!(n > 1, "fixture must carry a daily forecast");
    let t = raw["daily"]["temperature_2m_max"][0].as_f64().unwrap_or(20.0);
    raw["daily"]["temperature_2m_max"][0] = json!(t + 7.0);
    data.weather.raw = raw;
}

/// A synthetic one-event arrival: one more typed event on the pinned day (feeds the calendar's
/// chip rows AND the agenda list; nothing else reads events).
fn one_event(data: &mut DashboardData) {
    data.events.events.push(CalendarEvent {
        id: "g2-probe".into(), title: "G2 synthetic probe".into(), desc: String::new(), location: String::new(),
        start_ms: EPOCH, end_ms: Some(EPOCH + 3_600_000), all_day: false, uid: "g2-probe-1".into(),
        app_owner: String::new(), cal_name: "synthetic".into(), cal_color: "#888888".into(), cal_owner: String::new(),
        raw: Value::Null,
    });
}

#[test]
fn section_refresh_matches_full_build() {
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    let z = Zone::load_named("America/Chicago");
    let payload = serde_json::from_slice::<Value>(&std::fs::read(vis("payload/dash.json")).expect("payload fixture")).expect("payload json");
    let base = data_from_payload(&payload);
    let table = StyleTable::load(&vis(&format!("styles_{LABEL}.json"))).expect("style table");
    let chrome = chrome_for();
    let profile = table.profile.clone();

    // `inc` is the kiosk: build once at boot, then refresh. Two Replays prove the incremental
    // pixels match the full path even with independent raster caches.
    let mut inc = DashboardBuilder::new();
    let mut rp_full = Replay::new(load_faces(&fonts));
    let mut rp_inc = Replay::new(load_faces(&fonts));

    let mut check = |seq: &str, data: &mut DashboardData| -> Vec<&'static str> {
        let seam = seam_from(data, &z, EPOCH);
        let clock = seam.clock(data.settings.clock24);
        // Reference: the whole-page build, freshly painted on its own Replay.
        let full = build_dashboard(data, &seam, VP, &profile, &clock, &z, &chrome, &table, &mut rp_full).scene;
        let want_px = frame_hash(&mut rp_full, &full);
        // Incremental: this state through the kiosk's builder.
        let (out, dirty) = inc.refresh(data, &seam, VP, &profile, &clock, &z, &chrome, &table, &mut rp_inc);
        assert_eq!(out.scene.items.len(), full.items.len(), "{seq}: item count differs");
        let got_px = frame_hash(&mut rp_inc, &out.scene);
        assert_eq!(got_px, want_px, "{seq}: incremental scene renders different pixels than the full rebuild");
        // Scroll layers of the refreshed scene = layers of the full scene, byte for byte.
        let regs = regions::detect_scene(&out.scene, &[]);
        assert_eq!(layer_hashes(&mut rp_inc, &out.scene, &regs), layer_hashes(&mut rp_inc, &full, &regs), "{seq}: layer content differs");
        dirty_names(&dirty)
    };

    // 1) first refresh after boot: everything is dirty (fingerprints unset).
    let mut d = base.clone();
    let boot = check("boot", &mut d);
    assert!(boot.len() >= 6, "boot refresh must dirty (nearly) every section: {boot:?}");
    // 2) no change: zero dirty = zero damage rects, and the loop rebuilds zero layers.
    assert_eq!(check("no-change", &mut d), Vec::<&str>::new(), "no-change refresh must dirty nothing");
    // 3) weather-only arrival.
    wx_bump(&mut d);
    let names = check("weather", &mut d);
    assert_eq!(names, ["calendar", "weather"], "a weather arrival dirties calendar chips + weather only");
    // 4) message-lane-only arrival (the pool the rotator rotates).
    d.messages.compliment_texts = vec!["G2 synthetic compliment, second pool.".into()];
    assert_eq!(check("message", &mut d), ["lane"], "a message-pool change must dirty the lane only");
    // 5) one event added.
    one_event(&mut d);
    assert_eq!(check("event", &mut d), ["agenda", "calendar"], "one added event dirties agenda + calendar chips only");
    // 6) a settings change that moves several sections at once.
    d.settings.clock24 = !d.settings.clock24;
    d.settings.weeks_below = if d.settings.weeks_below == 16 { 12 } else { 16 };
    if let Some(m) = d.settings.raw.as_object_mut() {
        m.insert("weatherIconStyle".into(), json!("outline"));
    }
    let names = check("settings", &mut d);
    for n in ["calendar", "clock", "weather"] {
        assert!(names.contains(&n), "settings change must dirty {n}, got {names:?}");
    }
    assert!(!names.contains(&"lane"), "the lane must not follow a settings change: {names:?}");
    // ...and it is still pixel-identical (check() asserted that on every step, this one too).
}

#[test]
fn partial_layer_rebuild_moves_clean_layers() {
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    let z = Zone::load_named("America/Chicago");
    let payload = serde_json::from_slice::<Value>(&std::fs::read(vis("payload/dash.json")).expect("payload fixture")).expect("payload json");
    let mut d = data_from_payload(&payload);
    let table = StyleTable::load(&vis(&format!("styles_{LABEL}.json"))).expect("style table");
    let chrome = chrome_for();
    let mut rp = Replay::new(load_faces(&fonts));
    let seam = seam_from(&d, &z, EPOCH);
    let clock = seam.clock(d.settings.clock24);
    let scene = build_dashboard(&d, &seam, VP, &table.profile, &clock, &z, &chrome, &table, &mut rp).scene;
    let regs = regions::detect_scene(&scene, &[]);
    assert!(regs.len() >= 2, "fixture must expose both scroll regions");
    let want = layer_hashes(&mut rp, &scene, &regs);
    assert_eq!(want.len(), regs.len());
    // Clean flags move every pixmap through byte-for-byte (the no-change refresh shape).
    let all = layers::build(&scene, &regs, &mut rp);
    let kept = layers::rebuild_partial(&scene, &regs, all, &vec![false; regs.len()], &mut rp);
    let got = kept.v.iter().map(|l| l.fingerprint()).collect::<Vec<_>>();
    assert_eq!(got, want, "clean-flagged layers must be byte-identical (moved through untouched)");
    // Rebuilding the calendar layer (others clean) reproduces the full-build bytes exactly —
    // the partial path is a cost win, never a content difference.
    let mut flags = vec![false; regs.len()];
    for (i, g) in regs.iter().enumerate() { if g.name == "calendar" { flags[i] = true; } }
    assert!(flags.iter().any(|b| *b), "a calendar scroll region must exist");
    let part = layers::rebuild_partial(&scene, &regs, kept, &flags, &mut rp);
    let got = part.v.iter().map(|l| l.fingerprint()).collect::<Vec<_>>();
    assert_eq!(got, want, "dirty-flagged rebuild must still be byte-identical to a full layer build");
    // One added event moves a scroll layer's bytes (the agenda row; the calendar chip too when
    // the pinned day is inside the calendar window)... (A
    // weather bump would not: the fixture's forecast dates are not inside the pinned calendar
    // window, so no chip shows the bumped high.)
    one_event(&mut d);
    let seam2 = seam_from(&d, &z, EPOCH);
    let clock2 = seam2.clock(d.settings.clock24);
    let scene2 = build_dashboard(&d, &seam2, VP, &table.profile, &clock2, &z, &chrome, &table, &mut rp).scene;
    let regs2 = regions::detect_scene(&scene2, &[]);
    let want2 = layer_hashes(&mut rp, &scene2, &regs2);
    assert_ne!(want2, want, "an event was added, so a scroll layer's bytes must change");
    // ...and the partial path reaches those exact bytes with the agenda layer moved through.
    // An event arrival dirties BOTH sections that own a scroll region (calendar + agenda: the
    // fingerprint contract above), so both layers are flagged — exactly what the loop does.
    let mut flags = vec![false; regs2.len()];
    for (i, g) in regs2.iter().enumerate() { if g.name == "calendar" || g.name == "agenda" { flags[i] = true; } }
    let part = layers::rebuild_partial(&scene2, &regs2, part, &flags, &mut rp);
    let got = part.v.iter().map(|l| l.fingerprint()).collect::<Vec<_>>();
    assert_eq!(got, want2, "partial rebuild after an event arrival = full layer build, byte for byte");
}

#[test]
fn weather_arrival_rebuilds_the_wx14_strip_layer() {
    // The frozen-forecast regression (dev device, 2026-12-05): the strip's scroll REGION is named
    // `wx14` while the SECTION that owns its rows is `weather`. The loop's layer flags derive
    // from the dirty section names — without the `regions::section_of` mapping a weather arrival
    // never re-rasterizes the strip's layer, and `paint_damage` keeps blitting the boot-time
    // raster over the fresh rows: the on-screen forecast freezes at the kiosk's boot day while
    // every other section (clock, agenda, calendar, current conditions) updates normally.
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    let z = Zone::load_named("America/Chicago");
    let payload = serde_json::from_slice::<Value>(&std::fs::read(vis("payload/dash.json")).expect("payload fixture")).expect("payload json");
    let mut d = data_from_payload(&payload);
    let table = StyleTable::load(&vis(&format!("styles_{LABEL}.json"))).expect("style table");
    let chrome = chrome_for();
    let mut rp = Replay::new(load_faces(&fonts));
    let seam = seam_from(&d, &z, EPOCH);
    let clock = seam.clock(d.settings.clock24);
    let scene = build_dashboard(&d, &seam, VP, &table.profile, &clock, &z, &chrome, &table, &mut rp).scene;
    let regs = regions::detect_scene(&scene, &[]);
    let wi = regs.iter().position(|g| g.name == "wx14").expect("the fixture's daily rows must expose the wx14 strip region");
    // A weather arrival dirties `calendar` + `weather` (the contract section_refresh_matches_full_build
    // pins) — the loop's flag expression must still flag the wx14 REGION through the mapping.
    let names = ["calendar", "weather"];
    let flags = regions::layer_flags(&names, &regs);
    assert!(flags[wi], "a weather arrival must flag the wx14 strip layer (region `wx14` <- section `weather`)");
    // The pre-fix expression (raw region name vs dirty section names) must still MISS the strip —
    // that miss is the bug this test pins; if a future refactor makes it harmless, revisit here.
    let naive: Vec<bool> = regs.iter().map(|g| names.contains(&g.name)).collect();
    assert!(!naive[wi], "the naive region-name comparison must not flag the strip (the frozen-forecast bug)");
    // Byte identity end to end: after a weather bump the mapped-flag partial rebuild must equal a
    // full layer build of the changed scene (the strip layer re-rasterized from the fresh rows),
    // while the naive flags would carry the stale strip through — the frozen forecast, byte for byte.
    wx_bump(&mut d);
    let seam2 = seam_from(&d, &z, EPOCH);
    let clock2 = seam2.clock(d.settings.clock24);
    let scene2 = build_dashboard(&d, &seam2, VP, &table.profile, &clock2, &z, &chrome, &table, &mut rp).scene;
    let regs2 = regions::detect_scene(&scene2, &[]);
    let want2 = layer_hashes(&mut rp, &scene2, &regs2);
    let wi2 = regs2.iter().position(|g| g.name == "wx14").expect("the wx14 region survives the weather bump");
    let flags2 = regions::layer_flags(&names, &regs2);
    assert!(flags2[wi2], "the mapping must flag the strip on the changed scene too");
    let old = layers::build(&scene, &regs, &mut rp);
    let part = layers::rebuild_partial(&scene2, &regs2, old, &flags2, &mut rp);
    let got = part.v.iter().map(|l| l.fingerprint()).collect::<Vec<_>>();
    assert_eq!(got, want2, "weather-arrival partial rebuild (strip flagged via the mapping) must equal a full layer build");
    let naive2: Vec<bool> = regs2.iter().map(|g| names.contains(&g.name)).collect();
    let old2 = layers::build(&scene, &regs, &mut rp);
    let part_naive = layers::rebuild_partial(&scene2, &regs2, old2, &naive2, &mut rp);
    let got_naive = part_naive.v.iter().map(|l| l.fingerprint()).collect::<Vec<_>>();
    assert_ne!(got_naive, want2, "carrying the stale strip layer (naive flags) must differ from the full build — the frozen forecast");
}
