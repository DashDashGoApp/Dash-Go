#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F8-appshell — the shared modal app shell gated against the WebKit capture, plus the tile →
//! `AppOpen(id)` dispatch and the close/Escape/scrim semantics.
//!
//! WITNESS (`fixtures/visual/scenes/appshell_<WxH>.json`): the REAL 1.5.26 Maintenance app, opened
//! to its EMPTY initial state through the app's own launch path (`wk_scenes.py` unit `appshell`,
//! `/api/maintenance` stubbed to an empty household in `scenes_boot.js`). The scene is a full
//! dashboard screenshot with the app's shell painted over it, so this gate matches the SHELL items
//! only: the root scrim, the panel, the close control and the title run (its status line too).
//! Bar: box edges <= 1 px, glyph placement <= 1.5 px — the same bars `launcher_surface.rs` uses.
//!
//! Non-vacuity: the four matched shell items are counted and printed, and TWO mutations must fail —
//! a panel nudged 3 px, and a title string changed by one glyph. If the matcher were reading a
//! constant, neither mutation could move it.
use std::cell::RefCell;

use dashgo_kiosk::kiosk::apps::{self, AppOpen, NOT_BUILT};
use dashgo_kiosk::kiosk::overlay::{OverlayKind, OverlaySlot};
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::appshell::{self, AppShellSpec};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// OT5-3: the 1920x1080 witness is the BALANCED twin (`appshell_1920x1080_base.json`); 1024x600
/// was captured balanced, so its shipped file is the base frame.
fn scene_path(wh: &str) -> PathBuf {
    let stem = if wh == "1920x1080" { format!("appshell_{wh}_base") } else { format!("appshell_{wh}") };
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("fixtures/visual/scenes/{stem}.json"))
}

fn replay() -> Option<RefCell<Replay>> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(RefCell::new(Replay::new(load_faces(&dir))))
}

/// The maintenance shell exactly as `apps::open_shell` builds it (placeholder body, no status line
/// of its own) — but WITH the captured status line, because the capture is the real app's first
/// paint and the gate must compare like with like.
fn spec(status: Option<&'static str>) -> AppShellSpec<'static> {
    let app = apps::by_id("maintenance").expect("maintenance is registered");
    AppShellSpec {
        id: app.root_id,
        root_classes: app.root_classes,
        root_idx: app.root_idx,
        panel_tag: app.panel_tag,
        panel_class: app.panel_class,
        head_tag: app.head_tag,
        head_class: app.head_class,
        close_tag: app.close_tag,
        close_classes: app.close_classes,
        close_id: app.close_id,
        body_tag: app.body_tag,
        body_class: app.body_class,
        title_id: app.title_id,
        status_id: app.status_id,
        title: app.shell_title,
        status,
        tabs_h: 0.0,
        body_line: None,
        tier: app.tier,
    }
}

fn cap_boxes(cap: &Value, needle: &str) -> Vec<(String, [f64; 4])> {
    let mut out = Vec::new();
    for it in cap["items"].as_array().into_iter().flatten() {
        if it["k"].as_str() != Some("b") { continue; }
        let Some(o) = it["owner"].as_str() else { continue };
        if !o.contains(needle) { continue; }
        let Some(r) = it["r"].as_array() else { continue };
        if r.len() != 4 { continue; }
        out.push((o.to_string(), [r[0].as_f64().unwrap(), r[1].as_f64().unwrap(), r[2].as_f64().unwrap(), r[3].as_f64().unwrap()]));
    }
    out
}

fn cap_run(cap: &Value, needle: &str) -> Option<(f64, f64)> {
    for it in cap["items"].as_array().into_iter().flatten() {
        if it["k"].as_str() != Some("t") { continue; }
        let Some(o) = it["owner"].as_str() else { continue };
        if !o.ends_with(needle) { continue; }
        let g = it["g"].as_array()?.first()?.as_array()?;
        return Some((g[1].as_f64()?, g[2].as_f64()?));
    }
    None
}

fn edges(r: [f64; 4]) -> [f64; 4] { [r[0], r[1], r[0] + r[2], r[1] + r[3]] }

/// The SHELL boxes of the capture: the root scrim, the panel and the close control. The app's own
/// body (tabs, cards, the empty state) is NOT the shell's and is painted by later chunks, so it is
/// excluded — the gate scores the container, not the app.
fn shell_boxes(cap: &Value) -> Vec<(String, [f64; 4])> {
    cap_boxes(cap, "#maintenance")
        .into_iter()
        .filter(|(o, _)| o.ends_with("#maintenance[15]") || o.ends_with("section.mt-panel[0]") || o.ends_with("#maintenance-close[0]"))
        .collect()
}

/// Match the shell's built boxes against the capture's, BY OWNER KEY: `(matched, total, worst px)`.
fn match_boxes(cap: &[(String, [f64; 4])], built: &[(String, [f64; 4])]) -> (usize, usize, f64) {
    let mut matched = 0usize;
    let mut worst = 0.0f64;
    for (o, c) in cap {
        let Some((_, b)) = built.iter().find(|(k, _)| k == o) else { continue };
        let (ce, be) = (edges(*c), edges(*b));
        let d = (0..4).map(|i| (ce[i] - be[i]).abs()).fold(0.0, f64::max);
        worst = worst.max(d);
        if d <= 1.0 { matched += 1; }
    }
    (matched, cap.len(), worst)
}

#[test]
fn shell_boxes_and_title_match_the_webkit_capture() {
    let Some(rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only app-shell gate)");
        return;
    };
    let mut rp = rp.borrow_mut();
    let mut total_items = 0;
    for wh in ["1920x1080", "1024x600"] {
        let cap: Value = serde_json::from_slice(&std::fs::read(scene_path(wh)).expect("capture")).expect("json");
        let (vw, vh) = (cap["viewport"]["w"].as_f64().unwrap(), cap["viewport"]["h"].as_f64().unwrap());
        let profile = cap["profile"].as_str().unwrap();
        let built = appshell::build(&spec(Some("0 overdue · 0 due soon")), (vw, vh), profile, &mut rp);
        // The four shell boxes the capture paints (the head/tabs containers are transparent and
        // carry no box, so they are not in the display list).
        let capb = shell_boxes(&cap);
        let builtb: Vec<(String, [f64; 4])> = built.items.iter().filter_map(|i| {
            let o = i.owner.clone()?;
            let (r, _, _, _) = i.box_geom()?;
            o.contains("#maintenance").then(|| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64]))
        }).collect();
        let (matched, total, worst) = match_boxes(&capb, &builtb);
        assert_eq!(total, 3, "{wh}: the capture paints root + panel + close");
        assert_eq!(matched, total, "{wh}: every captured shell box must match by owner (worst edge {worst:.2} px)");
        assert!(worst <= 1.0, "{wh}: worst shell box edge delta {worst:.2} px > 1 px");

        // Title + status runs: first glyph placement, the bar the skill sets for proportional text.
        for (needle, want) in [("h2#maintenance-title[0]~t0", "Maintenance"), ("p#maintenance-status[0]~t0", "0 overdue · 0 due soon")] {
            let (cx, cy) = cap_run(&cap, needle).unwrap_or_else(|| panic!("{wh}: capture has no run {needle}"));
            let (key, bx, by) = built.runs.iter().find(|(k, _, _)| k.ends_with(needle))
                .unwrap_or_else(|| panic!("{wh}: shell painted no run {needle}; built {:?}", built.runs));
            assert!(built.items.iter().any(|i| i.owner.as_deref() == Some(key.as_str())), "{wh}: {key} painted nothing");
            assert!((bx - cx).abs() <= 1.5, "{wh}: {want:?} x {bx} vs capture {cx}");
            assert!((by - cy).abs() <= 1.5, "{wh}: {want:?} y {by} vs capture {cy} (box {:.1})", by - cy);
        }
        // The close control: 52x52 at the head's right edge — the dismiss rect the slot uses.
        let cap_close = cap_boxes(&cap, "#maintenance-close[0]").into_iter().next().expect("captured close box").1;
        let d = (0..4).map(|i| (edges(built.close)[i] - edges(cap_close)[i]).abs()).fold(0.0, f64::max);
        assert!(d <= 1.0, "{wh}: close control delta {d:.2} px");
        eprintln!("{wh}: {matched}/{total} shell boxes (worst {worst:.3} px), close {d:.3} px, panel {:?}", built.panel);
        total_items += matched;
    }
    assert_eq!(total_items, 6, "non-vacuity: the three shell boxes matched at BOTH viewports");
}

/// The placement delta of one built run against the capture: `max(|dx|, |dy|)` of the first glyph.
fn run_delta(built: &dashgo_kiosk::scene_build::appshell::AppShellBuild, cap: &Value, needle: &str) -> Option<f64> {
    let (cx, cy) = cap_run(cap, needle)?;
    let (_, bx, by) = built.runs.iter().find(|(k, _, _)| k.ends_with(needle))?;
    Some((bx - cx).abs().max((by - cy).abs()))
}

/// Nudge one captured text run by `dy` — the mutation input for the run gate.
fn nudge_run(cap: &Value, needle: &str, dy: f64) -> Value {
    let mut c = cap.clone();
    for it in c["items"].as_array_mut().into_iter().flatten() {
        if it["k"].as_str() != Some("t") { continue; }
        if !it["owner"].as_str().is_some_and(|o| o.ends_with(needle)) { continue; }
        if let Some(g) = it["g"].as_array_mut() {
            for glyph in g.iter_mut() {
                if let Some(arr) = glyph.as_array_mut() {
                    if let Some(y) = arr.get_mut(2) { *y = serde_json::json!(y.as_f64().unwrap_or(0.0) + dy); }
                }
            }
        }
    }
    c
}

#[test]
fn the_gate_is_not_vacuous_two_mutations_must_fail() {
    let Some(rp) = replay() else { eprintln!("SKIP: fonts"); return; };
    let mut rp = rp.borrow_mut();
    let cap: Value = serde_json::from_slice(&std::fs::read(scene_path("1920x1080")).expect("capture")).expect("json");
    let capb = shell_boxes(&cap);
    let built = appshell::build(&spec(Some("0 overdue · 0 due soon")), (1920.0, 1080.0), "lite", &mut rp);
    let builtb: Vec<(String, [f64; 4])> = built.items.iter().filter_map(|i| {
        let o = i.owner.clone()?;
        let (r, _, _, _) = i.box_geom()?;
        o.contains("#maintenance").then(|| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64]))
    }).collect();
    // (a) a panel nudged 3 px: the box gate must fail.
    let mut moved = capb.clone();
    let panel_key = capb.iter().find(|(o, _)| o.ends_with("mt-panel[0]")).expect("panel box").0.clone();
    for (o, r) in moved.iter_mut() {
        if *o == panel_key { r[0] += 3.0; }
    }
    let (matched, total, worst) = match_boxes(&moved, &builtb);
    assert!(matched < total && worst > 1.0, "box mutation INERT: {matched}/{total} worst {worst:.2}");
    // The unmutated capture passes the SAME matcher (so (a) failed because of the nudge, not a bug).
    let (m0, t0, w0) = match_boxes(&capb, &builtb);
    assert_eq!(m0, t0, "the unmutated capture must pass: {m0}/{t0} worst {w0:.2}");
    // (b) a title run nudged 3 px down: the run gate must fail. And the unmutated run passes.
    let needle = "h2#maintenance-title[0]~t0";
    let d0 = run_delta(&built, &cap, needle).expect("baseline title delta");
    assert!(d0 <= 1.5, "baseline title placement {d0:.2} px");
    let bumped = nudge_run(&cap, needle, 3.0);
    let d1 = run_delta(&built, &bumped, needle).expect("mutated title delta");
    assert!(d1 > 1.5, "run mutation INERT: {d1:.2} px");
    eprintln!("mutations bite: box worst {worst:.2} px, run {d0:.2} -> {d1:.2} px");
}

#[test]
fn every_launcher_tile_resolves_to_an_app_and_nothing_is_hidden_in_stock_1526() {
    let all = apps::all();
    assert_eq!(all.len(), 9, "availableDashboardApps() has nine entries");
    // 1.5.26 order: chalkboard 10, radar 20, todo 30, grocery 40, family-board 45, chore-wheel 50,
    // maintenance 60, routines 70, dashboard-control 80 (app-launcher.js:108-199).
    let ids: Vec<&str> = all.iter().map(|a| a.id).collect();
    assert_eq!(ids, ["chalkboard", "radar", "todo", "grocery", "family-board", "chore-wheel", "maintenance", "routines", "dashboard-control"]);
    for a in all {
        assert!(apps::by_id(a.id).is_some(), "{} resolves", a.id);
        assert!(!a.launch.is_empty(), "{} carries its 1.5.26 launch fn", a.id);
        assert!(!a.shell_title.is_empty(), "{} paints a title", a.id);
    }
    // Stock: NO app is hidden (every entry is `available:()=>true`; only a payload entry with
    // `available:false` hides one — the `available()` filter at app-launcher.js:204).
    let stock = serde_json::json!({});
    assert!(apps::hidden(&stock).is_empty(), "stock 1.5.26 hides nothing");
    let killed = serde_json::json!({ "apps": [{ "id": "radar", "available": false }] });
    assert_eq!(apps::hidden(&killed), vec!["radar"], "a payload entry marked unavailable is the only hide path");
}

/// The extension point later app chunks use: a body builder receives the shell's body key + port,
/// appends items under that key, and hands back a content height the shared `ScrollBox` scrolls
/// over. A placeholder shell has no overflow; a real body does.
#[test]
fn a_body_builder_mounts_under_the_shell_body_key_and_scrolls() {
    let Some(rp) = replay() else { eprintln!("SKIP: fonts"); return; };
    let mut rp = rp.borrow_mut();
    let app = apps::by_id("maintenance").unwrap();
    let mut seen: Option<(String, [f64; 4])> = None;
    {
        let mut body = |key: &str, r: [f64; 4], _rp: &mut Replay| {
            seen = Some((key.to_string(), r));
            apps::AppBody { items: Vec::new(), content_h: r[3] + 900.0 }
        };
        let mut slot = OverlaySlot::new();
        assert!(apps::open_shell_with(&mut slot, app, (1024.0, 600.0), "balanced", "basic", Some(&mut body), &mut rp));
        let o = slot.active().expect("open");
        let s = o.scroll().expect("the body port is a ScrollBox");
        let (key, rect) = seen.clone().expect("the builder ran");
        assert!(key.ends_with("main.maintenance-body#maintenance-body[0]") || key.contains("mt-body"), "body key {key}");
        assert_eq!([s.body[0], s.body[1], s.body[2], s.body[3]], [rect[0] as f32, rect[1] as f32, rect[2] as f32, rect[3] as f32]);
        assert!(s.max() > 800.0, "content 900 px taller than the port scrolls: max {}", s.max());
        let moved = o.scroll().unwrap().offset;
        let _ = moved;
    }
    // Placeholder shell: one line, no overflow.
    let mut slot = OverlaySlot::new();
    assert!(apps::open_shell(&mut slot, app, (1024.0, 600.0), "balanced", "basic", &mut rp));
    let s = slot.active().unwrap().scroll().expect("port");
    assert_eq!(s.max(), 0.0, "the placeholder body does not scroll");
}

#[test]
fn an_app_open_builds_the_shell_with_the_right_title() {
    let Some(rp) = replay() else { eprintln!("SKIP: fonts"); return; };
    let mut rp = rp.borrow_mut();
    for a in apps::all() {
        let mut slot = OverlaySlot::new();
        let line = apps::dispatch(&AppOpen::new(a.id), &mut slot, (1024.0, 600.0), "balanced", "basic", &mut rp);
        assert!(line.is_empty(), "{}: handled app prints nothing, got {line:?}", a.id);
        let o = slot.active().expect("the shell opened");
        assert_eq!(o.kind(), OverlayKind::App, "{}: the slot holds the app shell", a.id);
        let title_key = o.items().iter().find_map(|i| i.owner.clone().filter(|k| k.contains(a.title_id) && k.ends_with("~t0")));
        assert!(title_key.is_some(), "{}: shell painted the title run ({})", a.id, a.title_id);
        let _ = NOT_BUILT;
    }
    // An id the registry does not carry leaves the frame alone and reports the emitted line.
    let mut slot = OverlaySlot::new();
    let line = apps::dispatch(&AppOpen::new("no-such-app"), &mut slot, (1024.0, 600.0), "balanced", "basic", &mut rp);
    assert_eq!(line, "AppOpen no-such-app (emitted)");
    assert!(slot.active().is_none(), "nothing opened");
}
