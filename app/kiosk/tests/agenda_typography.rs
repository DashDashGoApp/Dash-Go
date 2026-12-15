#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F3b-4b — the SIDEBAR AGENDA rows and the multi-day SPAN BAR titles honour
//! `calendarTextWeight` / `calendarTextSize` / `calendarTextFont` (1.5.26 parity:
//! `settings-runtime.js:110-117` writes `--dash-calendar-event-font` (the area-Calendar stack),
//! `--dash-calendar-event-weight` and `--dash-calendar-event-size-offset`; consumed by
//! `sidebar-weather-messages.css:21` (`.agev`: family, `calc(--agenda-event-size + offset)`,
//! weight, line-height 1.22 — `.agtitle` inherits) and `calendar.css:115` (`--event-title-size`
//! side) with the mono `.agev .at` (`:22-25`, 18/16 w600) NEVER moving.
//!
//! Span-bar reality (verified, not assumed): the Rust kiosk LAYS OUT span bars
//! (`layout/calendar/cal_spanbar.rs`, pinned by `tests/layout_cal_spanbar.rs`) but the scene
//! builder paints NO `.spantitle` text run yet, and the S2 capture carries no `.spanbar` /
//! `.spantitle` style entry (grep count 0 in both `styles_1920x1080.json` and
//! `styles_1024x600.json`). The override that would apply to them is the SAME helper the chips
//! and the agenda already share (`caltype_paint::etitle_style`), and the calendar section's
//! fingerprint — which any future span-bar paint must sit in — already folds in `CalType`
//! (F3b-4a). So the span-bar assertions here pin that zero-paint state honestly: if a
//! `.spantitle` run ever appears, it must obey (a)/(b) exactly like `.agtitle`.
//!
//! Asserts at 1920x1080 (`lite`) and 1024x600 (`balanced`):
//! (a) default settings (explicitly written `{700, 0, "default"}` or untouched) paint a
//!     byte-identical scene, with every agenda `.agtitle` run pinned at weight 700 on the
//!     CAPTURED family/size (non-vacuous count), and no span-bar title runs;
//! (b) `calendarTextWeight 900, calendarTextSize 0.5, calendarTextFont "readable"`: EVERY agenda
//!     title run paints weight 900 on the readable (Atkinson) stack at captured px + 0.5, the
//!     mono time column (`.at`/`.start`/`.end`) and the `.lbl` day labels stay on their captured
//!     styles, and the row GEOMETRY moved with the offset (title line pitch 24->25 px at 1080p);
//! (c) a `calendarTextWeight`-only change through `DashboardBuilder::refresh` dirties exactly
//!     `["agenda", "calendar"]`, and a no-change refresh dirties nothing.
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

/// `calendarTextSize`/`calendarTextWeight`/`calendarTextFont` have no `Settings` field
/// (`model.rs` is at its line budget), so a device sends them in the settings JSON —
/// `CalType::from_settings` reads them from `Settings.raw` exactly like `settings-runtime.js` does.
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

/// Every agenda-row title run: `(owner, stack, weight, px)`, paint order.
fn agtitle_runs(sc: &Scene) -> Vec<(String, String, u32, f32)> {
    text_fonts(sc).into_iter().filter(|(o, ..)| o.contains("span.agtitle")).collect()
}

/// The multi-day SPAN BAR title runs (`.spantitle`-equivalent) — see the module header: the
/// native builder paints none of these today (their layout gate is `tests/layout_cal_spanbar.rs`).
fn spantitle_runs(sc: &Scene) -> Vec<(String, String, u32, f32)> {
    text_fonts(sc).into_iter().filter(|(o, ..)| o.contains("span.spantitle")).collect()
}

/// Every mono run of an agenda row (`span.at` incl. `.allday`, `span.start`, `span.end`) plus the
/// `.lbl` day labels — the runs that must NEVER move with the three calendarText* settings.
fn mono_runs(sc: &Scene) -> Vec<(String, String, u32, f32)> {
    text_fonts(sc).into_iter().filter(|(o, ..)| o.contains("span.at") || o.contains("span.start") || o.contains("span.end") || o.contains("div.lbl")).collect()
}

/// The agenda title runs' painted y positions, paint order (the row pitch witness).
fn title_ys(sc: &Scene) -> Vec<f32> {
    sc.items.iter().filter(|it| it.owner.as_deref().unwrap_or("").contains("span.agtitle")).map(|it| it.bbox[1]).collect()
}

fn gated() -> bool {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return false;
    }
    true
}

/// (a) Default settings (explicitly written or untouched) paint a byte-identical scene; every
/// agenda `.agtitle` run keeps weight 700 and the CAPTURED family/size; no span-bar title runs.
#[test]
fn defaults_paint_the_pre_f3b4b_scene() {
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
        let runs = agtitle_runs(&untouched);
        assert!(!runs.is_empty(), "{wh}: the builder paints agenda .agtitle runs");
        assert!(runs.iter().all(|(_, _, w, _)| *w == 700), "{wh}: every default .agtitle run is on the pinned 700 weight: {:?}", runs.iter().map(|r| (r.0.clone(), r.2)).collect::<Vec<_>>());
        let mut checked = 0;
        for (owner, stack, _, px) in &runs {
            if let Ok(cap) = c.table.for_owner(owner) {
                assert_eq!(stack, &cap.font.family, "{wh}: default .agtitle family must stay the captured string for {owner}");
                assert!((*px - cap.font.size as f32).abs() < 1e-3, "{wh}: default .agtitle size must stay the captured size for {owner}: {px} vs {}", cap.font.size);
                checked += 1;
            }
        }
        assert!(checked > 0, "{wh}: the .agtitle owners must be in the captured style table");
        assert!(spantitle_runs(&untouched).is_empty(), "{wh}: no .spantitle paint site exists in the native builder yet (see module header)");
        println!("{wh} (a): {} items byte-identical, {} .agtitle runs all weight 700, {checked} keep the captured family/size, {} span-bar title runs", untouched.items.len(), runs.len(), spantitle_runs(&untouched).len());
    }
}

/// (b) weight 900 / size +0.5 / readable: every agenda title run moves on ALL THREE axes, the
/// mono time column and the day labels keep their captured styles, and the row geometry followed
/// the size offset (the title line pitch — `line122(title_fs)` — grew, pushing lower rows down).
#[test]
fn cal_type_repaints_the_agenda_rows() {
    if !gated() {
        return;
    }
    let d = CalType::default();
    let mut s = Settings::default();
    touch(&mut s);
    let t = CalType::from_settings(&s);
    assert_eq!((t.weight, t.size_offset), (900, 0.5), "both values are on the allowed grids (settings-runtime.js:61)");
    assert_ne!(t.stack, d.stack, "readable must replace the agenda title stack");
    assert!(t.stack.contains("Atkinson Hyperlegible"), "the readable preset's sans stack: {}", t.stack);
    for wh in ["1920x1080", "1024x600"] {
        let c = ctx(wh);
        let base = build(&c, |_| {});
        let new = build(&c, touch);
        let runs = agtitle_runs(&new);
        assert!(!runs.is_empty(), "{wh}: the builder paints agenda .agtitle runs");
        assert!(runs.iter().all(|(_, _, w, _)| *w == 900), "{wh}: every .agtitle run must move to weight 900: {:?}", runs.iter().map(|r| (r.0.clone(), r.2)).collect::<Vec<_>>());
        assert!(runs.iter().all(|(_, s, _, _)| s.contains("Atkinson Hyperlegible")), "{wh}: every .agtitle run must be on the readable stack: {:?}", runs.iter().map(|r| (r.0.clone(), r.1.clone())).collect::<Vec<_>>());
        let mut checked = 0;
        for (owner, _, _, px) in &runs {
            if let Ok(cap) = c.table.for_owner(owner) {
                assert!((*px - (cap.font.size + 0.5) as f32).abs() < 1e-3, "{wh}: .agtitle size must be captured {} + 0.5px for {owner}, got {px}", cap.font.size);
                checked += 1;
            }
        }
        assert!(checked > 0, "{wh}: the size check must not be vacuous");
        assert!(spantitle_runs(&new).is_empty(), "{wh}: no .spantitle paint site exists in the native builder yet (see module header)");
        // The mono time column and the `.lbl` labels NEVER move with `calendarText*` (the CSS rule
        // overrides the inherited `.agev` font for them; the geometry's mono18 face is fixed).
        // D52 (Q16) exception: the captured 18/16 px IS the base tier's value — the native model
        // applies `clamp(14px, --agenda-event-size * .95|.82, 18|16px)` per tier
        // (`agenda_geom::time_fonts`), so at 1024x600 (compact) `.at` paints 16.15 and
        // `.end`/`.at.allday` 13.94. `.lbl` still keeps the captured 18.
        let fit = dashgo_kiosk::layout::sidebar_geom::sb_sizes(c.vp.0, c.vp.1, 380.0).fit;
        let (at_fs, end_fs) = dashgo_kiosk::layout::calendar::agenda_geom::time_fonts(&fit, c.vp.0);
        for (owner, stack, w, px) in mono_runs(&new) {
            if let Ok(cap) = c.table.for_owner(&owner) {
                assert_eq!((&stack, &w), (&cap.font.family, &cap.font.weight.parse::<u32>().unwrap_or(400)), "{wh}: the mono agenda run {owner} must keep the captured family/weight");
                let want = if owner.contains("div.lbl") {
                    cap.font.size as f32
                } else if owner.contains("span.end") || owner.contains("span.at.allday") {
                    end_fs as f32
                } else {
                    at_fs as f32
                };
                assert!((px - want).abs() < 1e-3, "{wh}: the mono agenda run {owner} must paint the tier's size: {px} vs {want} (captured {})", cap.font.size);
            }
        }
        // Geometry proof: +0.5px on a 20 px title makes the row pitch floor(20*1.22)=24 grow to
        // floor(20.5*1.22)=25. A tighter box may also make one more title WRAP (one more run),
        // but rows can never get shorter: the run count can only grow and the bottom-most title
        // must sit strictly LOWER than before.
        let (y0, y1) = (title_ys(&base), title_ys(&new));
        assert!(!y0.is_empty() && !y1.is_empty(), "{wh}: agenda title runs must exist to witness the pitch");
        assert!(y1.len() >= y0.len(), "{wh}: a bigger title can only add wrapped runs: {} -> {}", y0.len(), y1.len());
        let (b0, b1) = (y0.iter().copied().fold(f32::NEG_INFINITY, f32::max), y1.iter().copied().fold(f32::NEG_INFINITY, f32::max));
        assert!(b1 > b0, "{wh}: the size offset must move the row GEOMETRY, not just the paint: bottom title y {b0} -> {b1}");
        println!("{wh} (b): {} .agtitle runs, all weight 900 on the readable stack, +0.5px over captured ({checked} size-checked); mono runs pinned; bottom title y {b0} -> {b1}", runs.len());
    }
}

/// (c) a `calendarTextWeight`-only change dirties exactly `["agenda", "calendar"]`; boot dirties
/// the agenda; a no-change refresh dirties nothing.
#[test]
fn weight_change_dirties_exactly_agenda_and_calendar() {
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
    assert!(boot.contains(&"agenda"), "boot refresh dirties the agenda section: {boot:?}");
    let none = names!();
    assert!(none.is_empty(), "no-change refresh must dirty nothing: {none:?}");
    raw_set(&mut data.settings, "calendarTextWeight", json!(900));
    let after = names!();
    println!("(c): calendarTextWeight-only dirty = {after:?}");
    assert_eq!(after, vec!["agenda", "calendar"], "a calendarTextWeight change must dirty exactly the agenda + calendar sections");
    let none2 = names!();
    assert!(none2.is_empty(), "the follow-up no-change refresh must dirty nothing: {none2:?}");
    // And back: dropping the setting again dirties exactly the same two sections.
    data.settings.raw.as_object_mut().unwrap().remove("calendarTextWeight");
    let back = names!();
    assert_eq!(back, vec!["agenda", "calendar"], "removing the weight override must dirty exactly agenda + calendar again");
}
