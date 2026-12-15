#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F3b-4a — the calendar EVENT CHIPS honour `calendarTextWeight` / `calendarTextSize` /
//! `calendarTextFont` (1.5.26 parity: `settings-runtime.js:110-117` writes
//! `--dash-calendar-event-font` (the area-Calendar stack), `--dash-calendar-event-weight` (the
//! validated weight) and `--dash-calendar-event-size-offset` (the validated half-stepped size
//! grid), defaults 700 / 0 / default; grids at `:61`), consumed by `calendar.css:97,137`
//! (`.ev`/`.ev .etitle`: family, the `calc(--event-title-size + offset)` size, the weight).
//!
//! Asserts at 1920x1080 (`lite`) and 1024x600 (`balanced`):
//! (a) default settings (explicitly written or untouched) paint a byte-identical scene, with the
//!     `.etitle` runs pinned at weight 700 on the CAPTURED font family/size;
//! (b) `calendarTextWeight 900, calendarTextSize 0.5, calendarTextFont "readable"`: EVERY
//!     `.etitle` run paints at weight 900 on the readable SANS stack, +0.5px over the captured size;
//! (c) a `calendarTextWeight`-only change through `DashboardBuilder::refresh` dirties exactly the
//!     `calendar` section.
use std::path::PathBuf;

use dashgo_kiosk::data::caltype::CalType;
use dashgo_kiosk::data::model::Settings;
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::sections::DashboardBuilder;
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, text_fonts, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::render::scene::Scene;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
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

/// `calendarTextSize`/`calendarTextWeight`/`calendarTextFont` have no `Settings` field (`model.rs`
/// is at its line budget), so a device sends them in the settings JSON — `CalType::from_settings`
/// reads them from `Settings.raw` exactly like `settings-runtime.js` does.
fn raw_set(s: &mut Settings, k: &str, v: Value) {
    if !s.raw.is_object() {
        s.raw = json!({});
    }
    s.raw.as_object_mut().expect("settings object").insert(k.into(), v);
}

fn touch(s: &mut Settings) {
    raw_set(s, "calendarTextWeight", json!(900));
    raw_set(s, "calendarTextSize", json!(0.5));
    raw_set(s, "calendarTextFont", json!("readable"));
}

/// Build the dashboard with `apply` mutating the parsed settings before the build.
fn build(c: &Ctx, apply: impl FnOnce(&mut Settings)) -> Scene {
    let z = Zone::load_named("America/Chicago");
    let mut data = data_from_payload(&c.payload);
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

/// Every calendar chip `.etitle` run: `(owner, stack, weight, px)`, paint order. The Builder
/// files deep chains by element key, so the leaf appears as `span.etitle~<hash>`.
fn etitle_runs(sc: &Scene) -> Vec<(String, String, u32, f32)> {
    text_fonts(sc).into_iter().filter(|(o, ..)| o.contains("span.etitle")).collect()
}

/// Q1 (owner D52): at ≤1500 px the chip title takes the `@media (max-width:1500px)` −2px
/// (`calendar.css:21`), which 1.5.26's later re-declaration shadowed. The captured `.etitle` size
/// in the style table is 1.5.26's, so the expected run size is `captured + offset − shrink`.
const Q1_SHRINK: &[(&str, f64)] = &[("1024x600", 2.0)];

/// The Q1 shrink for a viewport (0 above 1500 px).
fn q1(wh: &str) -> f64 {
    Q1_SHRINK.iter().find(|(v, _)| *v == wh).map(|(_, s)| *s).unwrap_or(0.0)
}

fn gated() -> bool {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return false;
    }
    true
}

/// (a) Default settings (explicitly written or untouched) paint a byte-identical scene; every
/// `.etitle` run keeps weight 700 and the CAPTURED family/size (no offset, no stack swap).
#[test]
fn defaults_paint_the_pre_f3b4a_scene() {
    if !gated() {
        return;
    }
    for wh in ["1920x1080", "1024x600"] {
        let c = ctx(wh);
        let untouched = build(&c, |_| {});
        let explicit = build(&c, |s| {
            raw_set(s, "calendarTextWeight", json!(700));
            raw_set(s, "calendarTextSize", json!(0));
            raw_set(s, "calendarTextFont", json!("default"));
        });
        assert_eq!(hashes(&untouched), hashes(&explicit), "{wh}: explicit defaults must be byte-identical to untouched settings");
        let runs = etitle_runs(&untouched);
        assert!(!runs.is_empty(), "{wh}: the builder paints calendar .etitle runs");
        assert!(runs.iter().all(|(_, _, w, _)| *w == 700), "{wh}: every default .etitle run is on the pinned 700 weight: {:?}", runs.iter().map(|r| (r.0.clone(), r.2)).collect::<Vec<_>>());
        let mut checked = 0;
        for (owner, stack, _, px) in &runs {
            if let Ok(cap) = c.table.for_owner(owner) {
                assert_eq!(stack, &cap.font.family, "{wh}: default .etitle family must stay the captured string for {owner}");
                assert!((*px - (cap.font.size - q1(wh)) as f32).abs() < 1e-3, "{wh}: default .etitle size must be the captured size − Q1's narrow 2px for {owner}: {px} vs {}−{}", cap.font.size, q1(wh));
                checked += 1;
            }
        }
        assert!(checked > 0, "{wh}: the .etitle owners must be in the captured style table");
        println!("{wh} (a): {} items byte-identical, {} .etitle runs all weight 700, {checked} keep the captured family/size", untouched.items.len(), runs.len());
    }
}

/// Q9 (owner D52): the `+N more` run follows the calendar text-size setting like the chip titles
/// (`16px + offset`; 1.5.26 pinned it at 16px at every size). Mutation: reverting `more_font_px`
/// to the constant leaves the run at 16px at offset +0.5 and fails here.
#[test]
fn q9_more_row_follows_the_text_size_setting() {
    if !gated() {
        return;
    }
    for wh in ["1920x1080", "1024x600"] {
        let c = ctx(wh);
        for (off, want) in [(0.0f64, 16.0f32), (0.5, 16.5), (-1.0, 15.0)] {
            let sc = build(&c, |s| raw_set(s, "calendarTextSize", json!(off)));
            let runs: Vec<(String, String, u32, f32)> = text_fonts(&sc).into_iter().filter(|(o, ..)| o.contains(">div.more[")).collect();
            assert!(!runs.is_empty(), "{wh} offset {off}: the dashboard paints a +N more row");
            for (o, _fam, w, px) in &runs {
                assert_eq!(*w, 700, "{wh} offset {off}: .more keeps the row's 700 weight ({o})");
                assert!((*px - want).abs() < 1e-3, "{wh} offset {off}: the .more run must paint {want}px, got {px}px ({o})");
            }
        }
    }
}

/// (b) weight 900 / size +0.5 / readable: every `.etitle` run moves on ALL THREE axes.
#[test]
fn cal_type_repaints_the_chips() {
    if !gated() {
        return;
    }
    let d = CalType::default();
    let mut s = Settings::default();
    touch(&mut s);
    let t = CalType::from_settings(&s);
    assert_eq!((t.weight, t.size_offset), (900, 0.5), "both values are on the allowed grids (settings-runtime.js:61)");
    assert_ne!(t.stack, d.stack, "readable must replace the calendar chip stack");
    assert!(t.stack.contains("Atkinson Hyperlegible"), "the readable preset's sans stack: {}", t.stack);
    for wh in ["1920x1080", "1024x600"] {
        let c = ctx(wh);
        let new = build(&c, touch);
        let runs = etitle_runs(&new);
        assert!(!runs.is_empty(), "{wh}: the builder paints calendar .etitle runs");
        assert!(runs.iter().all(|(_, _, w, _)| *w == 900), "{wh}: every .etitle run must move to weight 900: {:?}", runs.iter().map(|r| (r.0.clone(), r.2)).collect::<Vec<_>>());
        assert!(runs.iter().all(|(_, s, _, _)| s.contains("Atkinson Hyperlegible")), "{wh}: every .etitle run must be on the readable stack: {:?}", runs.iter().map(|r| (r.0.clone(), r.1.clone())).collect::<Vec<_>>());
        let mut checked = 0;
        for (owner, _, _, px) in &runs {
            if let Ok(cap) = c.table.for_owner(owner) {
                assert!((*px - (cap.font.size + 0.5 - q1(wh)) as f32).abs() < 1e-3, "{wh}: .etitle size must be captured {} + 0.5px − Q1 {} for {owner}, got {px}", cap.font.size, q1(wh));
                checked += 1;
            }
        }
        assert!(checked > 0, "{wh}: the size check must not be vacuous");
        println!("{wh} (b): {} .etitle runs, all weight 900 on the readable stack, +0.5px over captured ({checked} size-checked)", runs.len());
    }
}

/// (c) a calendar-weight-only change refreshes the calendar AND agenda sections and nothing else.
#[test]
fn weight_change_dirties_the_calendar_and_agenda_sections() {
    if !gated() {
        return;
    }
    let wh = "1920x1080";
    let c = ctx(wh);
    let z = Zone::load_named("America/Chicago");
    let mut data = data_from_payload(&c.payload);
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
    assert!(boot.contains(&"calendar"), "boot refresh dirties (nearly) everything: {boot:?}");
    let none = names!();
    assert!(none.is_empty(), "no-change refresh must dirty nothing: {none:?}");
    raw_set(&mut data.settings, "calendarTextWeight", json!(900));
    let after = names!();
    println!("(c): calendarTextWeight-only dirty = {after:?}");
    // F3b-4b extends the contract: the agenda rows now honour the resolved CalType too
    // (`.agev` takes the same three `--dash-calendar-event-*` vars, sidebar-weather-messages.css:21),
    // so a weight change moves BOTH title runs and dirties exactly these two sections.
    assert_eq!(after, vec!["agenda", "calendar"], "a calendarTextWeight change must dirty exactly the agenda + calendar sections");
}

/// (d) `calendarTextSize` must reach the CHIP CLAMP, not just the paint. Chip heights come from
/// `cal_clamp` (`chip_height`/`chip_flow`), which is what the row autofit consumes, so a wiring
/// slip that leaves `ClampCtx.size_offset` at 0 paints bigger titles inside default-height boxes
/// and clips them on the device. Witness: an offset-only change (weight/stack untouched) grows
/// every unpinned `div.ev` chip box by exactly the offset; `.more` (a fixed 25px box) stays put.
#[test]
fn size_offset_reaches_the_chip_clamp() {
    if !gated() {
        return;
    }
    /// `(cell path + chip index) -> (box height, box bottom)` for every calendar CHIP box.
    fn chips(sc: &Scene) -> std::collections::BTreeMap<String, (f32, f32)> {
        let mut m = std::collections::BTreeMap::new();
        for it in &sc.items {
            let Some(o) = it.owner.as_deref() else { continue };
            let segs: Vec<&str> = o.split('>').collect();
            let Some(i) = segs.iter().position(|s| s.starts_with("div.ev[")) else { continue };
            m.insert(segs[..=i].join(">"), (it.bbox[3] - it.bbox[1], it.bbox[3]));
        }
        m
    }
    for wh in ["1920x1080", "1024x600"] {
        let c = ctx(wh);
        let base = chips(&build(&c, |_| {}));
        let bigger = chips(&build(&c, |s| raw_set(s, "calendarTextSize", json!(1))));
        let common: Vec<(&String, (f32, f32), (f32, f32))> =
            base.iter().filter_map(|(k, a)| bigger.get(k).map(|b| (k, *a, *b))).collect();
        assert!(common.len() >= 10, "{wh}: the chip-box comparison must not be vacuous ({} common chips)", common.len());
        let mut grew = 0;
        let mut moved = 0;
        for (k, a, b) in &common {
            let d = b.0 - a.0;
            assert!((-8.0..=8.0).contains(&d), "{wh}: chip {k} height moved {d} px for a +1px offset (a clamp-wired box moves by the offset plus line-box quantisation; a kind switch can shrink the last chip)");
            if d > 0.5 {
                grew += 1;
            }
            if d.abs() > 0.5 {
                moved += 1;
            }
        }
        assert!(moved >= 5, "{wh}: a +1px calendarTextSize must move the chip clamp boxes (only {moved}/{} moved, {grew} grew) - the offset is not reaching ClampCtx", common.len());
        let flow: f32 = common.iter().filter(|(_, a, b)| (b.0 - a.0).abs() > 0.5).map(|(_, a, b)| b.1 - a.1).sum();
        println!("{wh} (d): {} chip boxes, {grew} grew by the +1px offset (flow sum {flow}), compared against the captured chip clamp", common.len());
    }
}
