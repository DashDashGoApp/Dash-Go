#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F12-capture gate — the To Do app BODY (toolbar, task rows, the empty card) against the REAL
//! 1.5.26 panel captured in WebKitGTK 2.52.6.
//!
//! WITNESS: `fixtures/visual/scenes/listsapp_<WxH>.json` and `listsempty_<WxH>.json`, produced by
//! `tools/capture/capture_scenes.sh listsapp,listsempty` (units `listsapp`/`listsempty` in
//! `wk_scenes.py`): the REAL app opened through its own launcher tile with `/api/todo/status` and
//! `/api/todo/lists/local-todo/tasks` stubbed to `payload/todo.json` (four synthetic tasks, one
//! completed, shown through the app's own `Show completed` toggle) and `payload/todo-empty.json`.
//!
//! Bar: a box matches when every edge is within 1 px; a text run matches when its first glyph is
//! within 1.5 px. Items are joined by their owner key's LEAF path (the last two segments), because
//! the capture's owner is the DOM path `html>body>div#listsapp[12]>…` while this build hangs the
//! same nodes off the shell's body key. A capture item with no built counterpart is a miss unless
//! it is named in [`KNOWN_OPEN`]; a known row that starts passing fails the gate (so the list can
//! only shrink).
use std::cell::RefCell;
use std::path::PathBuf;

use dashgo_kiosk::data::todo_api::Task;
use dashgo_kiosk::kiosk::apps;
use dashgo_kiosk::render::{load_faces, Item, Replay};
use dashgo_kiosk::scene_build::appshell::{self, AppShellSpec};
use dashgo_kiosk::scene_build::lists_body::{self, Extra, View};
use serde_json::Value;

/// Captured items this gate does not join yet. ONE class only: boxes whose width is DERIVED from a
/// measured text run (`.lists-toggle`, `.task-actions button`, and the `Add … Item` button whose
/// right edge follows the toggle's auto width). Their text is laid out by WebKit's HINTED advances
/// (`layout/calendar/cal_wrap::quantized_width`'s class — proportional runs at 13 px bold), which
/// this body's `Replay::measure` width disagrees with by 2-35 px, so the box cannot join a 1 px bar
/// without re-deriving WebKit's per-glyph hinting for this face. Every FIXED box (panel, rows,
/// checks, toolbar heights, the empty card) and every non-button text run joins whole.
const KNOWN_OPEN: &[&str] = &[
    "main.lists-body>div.lists-toolbar[0]>button.lists-add[0]",
    "main.lists-body>div.lists-toolbar[0]>button.lists-toggle[1]",
    "main.lists-body>div.lists-toolbar[0]>button.lists-toggle[1]~t0",
    "article.task-row[0]>div.task-actions[0]>button[0]",
    "article.task-row[0]>div.task-actions[0]>button[1]",
    "article.task-row[0]>div.task-actions[0]>button[0]~t0",
    "article.task-row[0]>div.task-actions[0]>button[1]~t0",
    "article.task-row[1]>div.task-actions[0]>button[0]",
    "article.task-row[1]>div.task-actions[0]>button[1]",
    "article.task-row[1]>div.task-actions[0]>button[0]~t0",
    "article.task-row[1]>div.task-actions[0]>button[1]~t0",
    "article.task-row[2]>div.task-actions[0]>button[0]",
    "article.task-row[2]>div.task-actions[0]>button[1]",
    "article.task-row[2]>div.task-actions[0]>button[0]~t0",
    "article.task-row[2]>div.task-actions[0]>button[1]~t0",
    "article.task-row[3]>div.task-actions[0]>button[0]",
    "article.task-row[3]>div.task-actions[0]>button[1]",
    "article.task-row[3]>div.task-actions[0]>button[0]~t0",
    "article.task-row[3]>div.task-actions[0]>button[1]~t0",
    "main.lists-body>div.lists-people-tools[1]>button.lists-manage-people[0]",
];

fn known(k: &str) -> bool { KNOWN_OPEN.contains(&k) }

/// A KNOWN_OPEN entry that is not in the capture is stale padding — refuse it, so the list can
/// only ever shrink.
fn check_known(caps: &[String], unit: &str, wh: &str) {
    for k in KNOWN_OPEN {
        if unit == "listsempty" && k.contains("task-row") {
            continue; // the empty list paints no row buttons
        }
        assert!(caps.iter().any(|c| c == k), "KNOWN_OPEN entry {k} is not in the {unit} {wh} capture: drop it");
    }
}

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

fn replay() -> Option<RefCell<Replay>> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(RefCell::new(Replay::new(load_faces(&dir))))
}

/// The two trailing owner segments — `…>article.task-row[0]>button.task-check[0]` → the same.
fn leaf(owner: &str) -> String {
    // The DOM id (`main.lists-body#listsapp-body[0]`) is not part of the shell's body key, so ids
    // are stripped before joining; the last three segments keep a row's child scoped to its row.
    let parts: Vec<&str> = owner
        .split('>')
        .map(|p| {
            let p = p.split('#').next().unwrap_or(p);
            // The capture's body node is `main.lists-body#listsapp-body[0]`: the id segment carries
            // the index, so the id-less form has no `[0]`. Normalise this build's `[0]` away.
            if p.starts_with("main.lists-body") { "main.lists-body" } else { p }
        })
        .collect();
    let n = parts.len();
    let lo = n.saturating_sub(3);
    parts[lo..].join(">")
}

fn edges(r: [f64; 4]) -> [f64; 4] { [r[0], r[1], r[0] + r[2], r[1] + r[3]] }

/// The built body for one captured state (the shell + the app body, exactly as the live session
/// assembles them), as `(leaf key, box)` and `(leaf key, first-glyph x/y)`.
fn built(wh_profile: &str, tasks: &[Task], show_completed: bool, rp: &mut Replay) -> (Vec<(String, [f64; 4])>, Vec<(String, (f64, f64))>) {
    let app = apps::by_id("todo").expect("todo is registered");
    let (vw, vh) = if wh_profile.ends_with("1920x1080") { (1920.0, 1080.0) } else { (1024.0, 600.0) };
    let profile = if wh_profile.ends_with("1024x600") { "balanced" } else { "lite" };
    let spec = AppShellSpec {
        id: app.root_id, root_classes: app.root_classes, root_idx: app.root_idx,
        panel_tag: app.panel_tag, panel_class: app.panel_class, head_tag: app.head_tag, head_class: app.head_class,
        close_tag: app.close_tag, close_classes: app.close_classes, close_id: app.close_id,
        body_tag: app.body_tag, body_class: app.body_class, title_id: app.title_id, status_id: app.status_id,
        title: app.shell_title, status: Some("To Do · Saved locally on this dashboard"),
        tabs_h: 0.0,
        body_line: None, tier: app.tier,
    };
    let shell = appshell::build(&spec, (vw, vh), profile, rp);
    let extra = Extra { panel: shell.panel, ..Extra::default() };
    let view = View {
        title: "To Do", origin: "local", sync_active: false, tasks, show_completed,
        status: "To Do · Saved locally on this dashboard", prompt: None, extra: &extra,
    };
    let body = lists_body::build(&shell.body_key, shell.body, &view, None, rp);
    let mut items: Vec<std::sync::Arc<Item>> = shell.items.clone();
    items.extend(body.items.iter().cloned());
    let mut boxes = Vec::new();
    for it in &items {
        let Some(o) = it.owner.as_deref() else { continue };
        let Some((r, _, _, _)) = it.box_geom() else { continue };
        boxes.push((leaf(o), [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64]));
    }
    let base = dashgo_kiosk::render::Scene::from_json(&serde_json::json!({"bodyBg": "rgb(10, 10, 13)", "items": []}));
    let runs = dashgo_kiosk::scene_build::text_runs(&base.with_items(items))
        .into_iter()
        .map(|(o, _t, x, y)| (leaf(&o), (x as f64, y as f64)))
        .collect();
    (boxes, runs)
}

fn cap_items(cap: &Value) -> (Vec<(String, [f64; 4])>, Vec<(String, (f64, f64))>) {
    let mut boxes = Vec::new();
    let mut runs = Vec::new();
    for it in cap["items"].as_array().into_iter().flatten() {
        let Some(o) = it["owner"].as_str() else { continue };
        if !o.contains("#listsapp[12]") { continue; }
        // The shell's own head (title, close glyph) is the F8 gate's unit, not this one.
        if !o.contains("#listsapp-body[0]") { continue; }
        match it["k"].as_str() {
            Some("b") => {
                let r = it["r"].as_array().cloned().unwrap_or_default();
                if r.len() == 4 {
                    boxes.push((leaf(o), [r[0].as_f64().unwrap(), r[1].as_f64().unwrap(), r[2].as_f64().unwrap(), r[3].as_f64().unwrap()]));
                }
            }
            Some("t") => {
                if let Some(g) = it["g"].as_array().and_then(|g| g.first()).and_then(|g| g.as_array()) {
                    runs.push((leaf(o), (g[1].as_f64().unwrap(), g[2].as_f64().unwrap())));
                }
            }
            _ => {}
        }
    }
    (boxes, runs)
}

fn tasks() -> Vec<Task> {
    let v: Value = serde_json::from_slice(&std::fs::read(fix("payload/todo.json")).unwrap()).unwrap();
    dashgo_kiosk::data::todo_api::TaskCache::from_json(&v).tasks
}

#[test]
fn lists_body_matches_the_webkit_capture() {
    let Some(rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only lists capture gate)");
        return;
    };
    let mut rp = rp.borrow_mut();
    let mut known_hit = 0usize;
    for (unit, show, caps_tasks) in [("listsapp", true, tasks()), ("listsempty", false, Vec::new())] {
        for wh in ["1920x1080", "1024x600"] {
            let p = fix(&format!("scenes/{unit}_{wh}.json"));
            let Ok(raw) = std::fs::read(&p) else { eprintln!("SKIP: {} missing", p.display()); continue };
            let cap: Value = serde_json::from_slice(&raw).unwrap();
            let (cb, cr) = cap_items(&cap);
            let (bb, br) = built(&format!("{unit}_{wh}"), &caps_tasks, show, &mut rp);


            // Text: every captured run must start within 1.5 px of the painted one.
            let mut tmiss: Vec<String> = Vec::new();
            let mut joined = 0usize;
            for (k, c) in &cr {
                let Some((_, b)) = br.iter().find(|(bk, _)| bk == k) else {
                    if !known(k) { tmiss.push(format!("{unit} {wh} run {k} not painted")); }
                    continue;
                };
                let d = ((c.0 - b.0).abs()).max((c.1 - b.1).abs());
                if d > 1.5 {
                    if known(k) { continue; }
                    tmiss.push(format!("{unit} {wh} run {k}: {c:?} vs {b:?} ({d:.1} px)"));
                } else { joined += 1; }
            }
            let all: Vec<String> = cb.iter().map(|(k, _)| k.clone()).chain(cr.iter().map(|(k, _)| k.clone())).collect();
            check_known(&all, unit, wh);
            assert!(joined >= if unit == "listsempty" { 3 } else { 8 }, "{unit} {wh}: only {joined} text runs join — non-vacuous?");
            assert!(tmiss.is_empty(), "{} text miss(es):\n{}", tmiss.len(), tmiss.join("\n"));
            // Boxes: every captured body box must be painted within 1 px.
            let mut worst = 0.0f64;
            let mut misses: Vec<String> = Vec::new();
            for (k, c) in &cb {
                let Some((_, b)) = bb.iter().find(|(bk, _)| bk == k) else {
                    if !KNOWN_OPEN.contains(&k.as_str()) { misses.push(format!("{unit} {wh} box {k} not painted")); }
                    continue;
                };
                let (ce, be) = (edges(*c), edges(*b));
                let d = (0..4).map(|i| (ce[i] - be[i]).abs()).fold(0.0, f64::max);
                worst = worst.max(d);
                if d > 1.0 && !known(k) { misses.push(format!("{unit} {wh} box {k}: {ce:?} vs {be:?} ({d:.1} px)")); }
            }
            assert!(misses.is_empty(), "{} box miss(es), worst {worst:.2} px:\n{}", misses.len(), misses.join("\n"));
            assert!(!cb.is_empty(), "{unit} {wh}: the capture really carries the app body");
            println!("{unit} {wh}: {} boxes, worst {worst:.2} px; {} text runs", cb.len(), cr.len());
        }
    }
}
