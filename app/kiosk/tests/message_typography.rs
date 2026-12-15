#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F3b-3 — the rotating MESSAGE lane honours `messageTextWeight` / `messageTextFont`
//! (1.5.26 parity: `settings-runtime.js:154-157` writes `--dash-message-font` (the area-Message
//! stack) and `--dash-message-weight` (the validated weight, defaults `:17,64,70`: 800 /
//! allowed 600-700-800/850/900), consumed by `sidebar-weather-messages.css:125-126` `#comptext`).
//! The SIZE is already owned by `lite_fit::typography_multiplier` (untouched here).
//!
//! Asserts at 1920x1080 (`lite`) and 1024x600 (`balanced`):
//! (a) default settings (explicitly written or untouched) paint a byte-identical scene, with the
//!     `#comptext` runs on the pinned 800 weight;
//! (b) `messageTextWeight 900, messageTextFont "readable"`: EVERY `#comptext` value item paints
//!     at weight 900 on the readable SANS stack;
//! (c) a `messageTextWeight`-only change through `DashboardBuilder::refresh` dirties exactly the
//!     `lane` section;
//! (d) `kiosk::msglane::Lane::detect_scene` on the (b) scene copies the resolved face: weight 900
//!     on the readable stack, so the live lane refits with the same typography.
use std::path::PathBuf;

use dashgo_kiosk::data::model::{Messages, Settings};
use dashgo_kiosk::data::typography::MsgType;
use dashgo_kiosk::kiosk::msglane::Lane;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::sections::DashboardBuilder;
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, value_fonts, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::feed_calendar::sb_fit;
use dashgo_kiosk::visual::styles::StyleTable;
use dashgo_kiosk::render::scene::Scene;
use serde_json::{json, Value};

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}
fn jsonf(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

/// The seam + style fixtures for one viewport, and the Chrome rect `build_dashboard` needs.
struct Ctx {
    vp: (f64, f64),
    profile: String,
    table: StyleTable,
    payload: Value,
    chrome: CalChrome,
}
fn ctx(wh: &str) -> Ctx {
    let (vw, vh): (f64, f64) = (wh[..4].parse().unwrap(), wh[5..].parse().unwrap());
    let table = StyleTable::load(&fix(&format!("styles_{wh}.json"))).expect("style table");
    let payload = jsonf(&fix("payload/dash.json"));
    let fs = FeedScene::load(fix(&format!("scenes/dash_{vw}x{vh}.json")).to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let chrome = CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    Ctx { vp: (vw, vh), profile: table.profile.clone(), table, payload, chrome }
}

/// `messageTextWeight`/`messageTextFont` have no `Settings` field (`model.rs` is at its line
/// budget), so a device sends them in the settings JSON — `MsgType::from_settings` reads them
/// from `Settings.raw` exactly like `settings-runtime.js` does.
fn raw_set(s: &mut Settings, k: &str, v: Value) {
    if !s.raw.is_object() {
        s.raw = json!({});
    }
    s.raw.as_object_mut().expect("settings object").insert(k.into(), v);
}

fn touch(s: &mut Settings) {
    raw_set(s, "messageTextWeight", json!(900));
    raw_set(s, "messageTextFont", json!("readable"));
}

/// Synthetic lane content: one multi-line-capable compliment so `#comptext` paints real text.
fn synthetic_messages() -> Messages {
    Messages::compliments_from_value(&json!({
        "total": 1,
        "messages": [{"text": "A synthetic compliment long enough to wrap across two lane lines on both viewports", "origin": "custom"}],
    }))
}

/// Build the dashboard with `apply` mutating the parsed settings before the build.
fn build(c: &Ctx, apply: impl FnOnce(&mut Settings)) -> Scene {
    let z = Zone::load_named("America/Chicago");
    let mut data = data_from_payload(&c.payload);
    data.messages = synthetic_messages();
    apply(&mut data.settings);
    let seam = DashScene::from_payload(&c.payload);
    let clock = seam.clock(true);
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let mut rp = Replay::new(load_faces(&fonts));
    build_dashboard(&data, &seam, c.vp, &c.profile, &clock, &z, &c.chrome, &c.table, &mut rp).scene
}

/// The full item identity of a scene: every item's content hash, in paint order.
fn hashes(sc: &Scene) -> Vec<u64> {
    sc.items.iter().map(|it| it.hash).collect()
}

/// Every `#comptext` lane run: `(stack, weight)` of its value item, paint order.
fn comp_fonts(sc: &Scene) -> Vec<(String, u32)> {
    value_fonts(sc).into_iter().filter(|(o, ..)| o.contains("#comptext[1]>")).map(|(_, s, w, _)| (s, w)).collect()
}

/// (a) Default settings (explicitly written or untouched) paint a byte-identical scene, on the
/// pinned 800 weight.
#[test]
fn defaults_paint_the_pre_f3b3_scene() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    for wh in ["1920x1080", "1024x600"] {
        let c = ctx(wh);
        let untouched = build(&c, |_| {});
        let explicit = build(&c, |s| {
            raw_set(s, "messageTextWeight", json!(800));
            raw_set(s, "messageTextFont", json!("default"));
        });
        assert_eq!(hashes(&untouched), hashes(&explicit), "{wh}: explicit defaults must be byte-identical to untouched settings");
        let cf = comp_fonts(&untouched);
        assert!(!cf.is_empty(), "{wh}: the builder paints the #comptext lane");
        assert!(cf.iter().all(|(_, w)| *w == 800), "{wh}: every default #comptext run is on the pinned 800 weight: {cf:?}");
        println!("{wh} (a): {} items byte-identical, {} #comptext runs all at weight 800", untouched.items.len(), cf.len());
    }
}

/// (b) weight 900 / readable: every `#comptext` run on the resolved weight and stack.
#[test]
fn message_type_repaints_the_lane() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let d = MsgType::default();
    let mut s = Settings::default();
    touch(&mut s);
    let t = MsgType::from_settings(&s);
    assert_eq!(t.weight, 900, "900 is in the allowed list (settings-runtime.js:64)");
    assert_ne!(t.stack, d.stack, "readable must replace the message stack");
    assert!(t.stack.contains("Atkinson Hyperlegible"), "the readable preset's sans stack: {}", t.stack);
    for wh in ["1920x1080", "1024x600"] {
        let c = ctx(wh);
        let new = build(&c, touch);
        let cf = comp_fonts(&new);
        assert!(!cf.is_empty(), "{wh}: the builder paints the #comptext lane");
        assert!(cf.iter().all(|(_, w)| *w == 900), "{wh}: every #comptext run must move to weight 900: {cf:?}");
        assert!(cf.iter().all(|(s, _)| s.contains("Atkinson Hyperlegible")), "{wh}: every #comptext run must be on the readable stack: {cf:?}");
        println!("{wh} (b): {} #comptext runs, all weight 900 on the readable sans stack", cf.len());
    }
}

/// (c) a message-weight-only change refreshes the lane section and nothing else.
#[test]
fn weight_change_dirties_only_the_lane_section() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let wh = "1920x1080";
    let c = ctx(wh);
    let z = Zone::load_named("America/Chicago");
    let mut data = data_from_payload(&c.payload);
    data.messages = synthetic_messages();
    let seam = DashScene::from_payload(&c.payload);
    let clock = seam.clock(true);
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&fonts));
    let mut inc = DashboardBuilder::new();
    macro_rules! names {
        () => {{
            let (_out, dirty) = inc.refresh(&data, &seam, c.vp, &c.profile, &clock, &z, &c.chrome, &c.table, &mut rp);
            let mut v: Vec<&'static str> = dirty.iter().map(|(n, _)| *n).collect();
            v.sort_unstable();
            v
        }};
    }
    let boot = names!();
    assert!(boot.contains(&"lane"), "boot refresh dirties (nearly) everything: {boot:?}");
    let none = names!();
    assert!(none.is_empty(), "no-change refresh must dirty nothing: {none:?}");
    raw_set(&mut data.settings, "messageTextWeight", json!(900));
    let after = names!();
    println!("(c): messageTextWeight-only dirty = {after:?}");
    assert_eq!(after, vec!["lane"], "a messageTextWeight change must dirty exactly the lane section");
}

/// (d) the live lane inherits the resolved face from the built scene (its face is COPIED from
/// the first `#comptext` item, so the F3b-3 paint fix propagates to every rotation refit).
#[test]
fn detect_scene_copies_the_resolved_face() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let wh = "1920x1080";
    let c = ctx(wh);
    let new = build(&c, touch);
    let tier = sb_fit(c.vp.0, c.vp.1);
    let lane = Lane::detect_scene(&new, &tier).expect("the builder produces the compliment lane");
    assert_eq!(lane.face.weight, 900, "the live lane face inherits the resolved weight");
    assert!(lane.face.family.contains("Atkinson Hyperlegible"), "the live lane face inherits the readable stack: {}", lane.face.family);
    println!("(d): detect_scene face = weight {}, family starts {:?}...", lane.face.weight, &lane.face.family[..40.min(lane.face.family.len())]);
}
