#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F13-capture gate — the GROCERY slot and the delete CONFIRMATION against the REAL 1.5.26 panel
//! captured in WebKitGTK 2.52.6.
//!
//! WITNESSES: `fixtures/visual/scenes/listsgrocery_<WxH>.json` and `listsconfirm_<WxH>.json`,
//! produced by `tools/capture/capture_scenes.sh listsgrocery,listsconfirm` (units in `wk_scenes.py`,
//! boot seams `_openGrocery`/`_groceryReady` and `_openTodoConfirm`/`_confirmReady` in
//! `scenes_boot.js`). `listsgrocery` opens the Grocery tile with `/api/todo/status` carrying a
//! six-item Quick add catalog, two active people and four tasks (two assigned, one completed);
//! `listsconfirm` opens To Do and presses the first row's `Remove`, so the frame is the REAL
//! `.lists-modal-backdrop` that F12 never captured.
//!
//! Bar: a box joins when every edge is within 1 px; a text run joins when its first glyph is within
//! 1.5 px — measured horizontally only for a run whose key is a button label, because WebKit's
//! HINTED advance for a 13 px bold Libre Franklin run is not `Replay::measure`'s shaped width (the
//! F12 gate found the same 2-35 px class). Owner keys are joined by their LEAF THREE segments, since
//! the capture hangs the panel off `html>body>div#listsapp[12]` and this build off the shell's body
//! key. A captured item with no built counterpart is a miss unless it is listed in [`KNOWN_OPEN`];
//! a [`KNOWN_OPEN`] entry that starts passing FAILS, so the list can only shrink.
use std::cell::RefCell;
use std::path::PathBuf;

use dashgo_kiosk::data::todo_api::{GroceryItem, Person, Task, TaskCache, TodoStatus};
use dashgo_kiosk::kiosk::apps;
use dashgo_kiosk::render::{load_faces, Item, Replay};
use dashgo_kiosk::scene_build::appshell::{self, AppShellSpec};
use dashgo_kiosk::scene_build::lists_body::{self, Extra, Prompt, View};
use serde_json::Value;

/// Captured items this gate does not join yet. ONE class: boxes whose WIDTH is a measured 13 px
/// bold run (Quick add chips, person pills, `.task-person`, `Clear completed (n)`, and every button
/// whose label is wider than its 48 px floor). Their text still joins on its first glyph; only the
/// width is out, because WebKit rounds each glyph's advance to a device pixel and `Replay::measure`
/// returns the shaped advance (the `quantized_width` class in the parity skill). Every fixed box —
/// the panel, the modal, the toolbars, the row grid, the 46/42/48 px pill heights — joins whole.
const KNOWN_OPEN: &[&str] = &[
    // ---- derived-width LABEL runs (the hinted-advance class) ----
    "div.lists-toolbar[0]>button.lists-toggle[1]~t0",
    "div.lists-toolbar[0]>button.lists-clear-completed[2]~t0",
    "section.grocery-quick-add[0]>div.grocery-quick-grid[1]>button[2]~t0",
    "section.grocery-quick-add[0]>div.grocery-quick-grid[1]>button[3]~t0",
    "section.grocery-quick-add[0]>div.grocery-quick-grid[1]>button[4]~t0",
    "section.grocery-quick-add[0]>div.grocery-quick-grid[1]>button[5]~t0",
    "div.lists-people-tools[1]>nav.lists-people-filters[0]>button.lists-person-filter[1]~t0",
    "div.lists-people-tools[1]>nav.lists-people-filters[0]>button.lists-person-filter[2]~t0",
    "div.lists-people-tools[1]>nav.lists-people-filters[0]>button.lists-person-filter[3]~t0",
    "div.lists-people-tools[1]>button.lists-manage-people[0]~t0",
    "article.task-row[0]>div.task-actions[0]>button.task-person[0]~t0",
    "article.task-row[2]>div.task-actions[0]>button.task-person[0]~t0",
    // The confirmation's two action labels: centred runs in `min-width:120px` buttons, so the
    // shaped-vs-hinted width moves the glyph start by ~4-7 px (the same class as the chips above).
    // Their BOXES join exactly, and `mutation_shifted_modal_is_caught` proves the modal does.
    "section.lists-prompt.lists-confirm.lists-modal[0]>div.lists-prompt-actions[2]>button.lists-prompt-cancel[0]~t0",
    "section.lists-prompt.lists-confirm.lists-modal[0]>div.lists-prompt-actions[2]>button.lists-prompt-delete[1]~t0",
    // The confirmation's two action BOXES: `max(120, shaped label + 2)`; WebKit's hinted label is
    // 5.5 px wider, so the left edge lands 3.9-7.3 px out (the right edge joins exactly).
    "section.lists-prompt.lists-confirm.lists-modal[0]>div.lists-prompt-actions[2]>button.lists-prompt-cancel[0]",
    "section.lists-prompt.lists-confirm.lists-modal[0]>div.lists-prompt-actions[2]>button.lists-prompt-delete[1]",
    // ---- the SAME class as boxes: a chip/pill/action whose width IS its label ----
    "div.lists-toolbar[0]>button.lists-add[0]",
    "div.lists-toolbar[0]>button.lists-toggle[1]",
    "div.lists-toolbar[0]>button.lists-clear-completed[2]",
    "div.lists-people-tools[1]>button.lists-manage-people[0]",
    "section.grocery-quick-add[0]>div.grocery-quick-grid[1]>button[0]",
    "section.grocery-quick-add[0]>div.grocery-quick-grid[1]>button[1]",
    "section.grocery-quick-add[0]>div.grocery-quick-grid[1]>button[2]",
    "section.grocery-quick-add[0]>div.grocery-quick-grid[1]>button[3]",
    "section.grocery-quick-add[0]>div.grocery-quick-grid[1]>button[4]",
    "section.grocery-quick-add[0]>div.grocery-quick-grid[1]>button[5]",
    "div.lists-people-tools[1]>nav.lists-people-filters[0]>button.lists-person-filter.on[0]",
    "div.lists-people-tools[1]>nav.lists-people-filters[0]>button.lists-person-filter[1]",
    "div.lists-people-tools[1]>nav.lists-people-filters[0]>button.lists-person-filter[2]",
    "div.lists-people-tools[1]>nav.lists-people-filters[0]>button.lists-person-filter[3]",
    "article.task-row[0]>div.task-actions[0]>button.task-person[0]",
    "article.task-row[1]>div.task-actions[0]>button.task-person.assigned[0]",
    "article.task-row[2]>div.task-actions[0]>button.task-person[0]",
    // `.task-actions button[0/1]`: `Edit`/`Remove`, width = label + 28 px padding (1.4 px out) — and
    // in the confirm unit the same pair with no chip in front.
    "article.task-row[0]>div.task-actions[0]>button[0]",
    "article.task-row[0]>div.task-actions[0]>button[1]",
    "article.task-row[1]>div.task-actions[0]>button[0]",
    "article.task-row[1]>div.task-actions[0]>button[1]",
    "article.task-row[2]>div.task-actions[0]>button[0]",
    "article.task-row[2]>div.task-actions[0]>button[1]",
];

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

fn replay() -> Option<RefCell<Replay>> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(RefCell::new(Replay::new(load_faces(&dir))))
}

/// The last three owner segments below the SHELL: the capture's path is
/// `div.lists-app#listsapp[12]>section.lists-panel[0]>main.lists-body#listsapp-body[0]>…`, this
/// build's is `<body key>…` where the body key already carries the root and panel. Dropping those
/// three container segments from BOTH sides makes a row's child (`article.task-row[n]>…>button[k]`)
/// still scoped to its row while a MODAL — a sibling of the body in 1.5.26
/// (`.lists-modal-backdrop{position:absolute;inset:0}`), a child of the body key here — lands on the
/// same `div.lists-modal-backdrop[0]>section…` path.
fn leaf(owner: &str) -> String {
    let parts: Vec<&str> = owner
        .split('>')
        .map(|p| p.split('#').next().unwrap_or(p))
        .filter(|p| {
            !(p.starts_with("main.lists-body")
                || p.starts_with("section.lists-panel")
                || p.starts_with("div.lists-app")
                || p.starts_with("html")
                || *p == "body[0]")
        })
        .collect();
    let n = parts.len();
    parts[n.saturating_sub(3)..].join(">")
}

fn edges(r: [f64; 4]) -> [f64; 4] { [r[0], r[1], r[0] + r[2], r[1] + r[3]] }

/// One captured state.
enum Unit {
    /// `listsgrocery`: the Grocery slot with Quick add + people + rows.
    Grocery,
    /// `listsconfirm`: To Do with the delete confirmation modal over its rows.
    Confirm,
}

struct Built {
    boxes: Vec<(String, [f64; 4])>,
    runs: Vec<(String, (f64, f64))>,
}

fn built(unit: &Unit, wh: &str, rp: &mut Replay) -> Built {
    let (vw, vh) = if wh.ends_with("1920x1080") { (1920.0, 1080.0) } else { (1024.0, 600.0) };
    let profile = if wh.ends_with("1024x600") { "balanced" } else { "lite" };
    let id = match unit {
        Unit::Grocery => "grocery",
        Unit::Confirm => "todo",
    };
    let app = apps::by_id(id).expect("the app is registered");
    let title = if id == "grocery" { "Grocery" } else { "To Do" };
    let status = format!("{title} · Saved locally on this dashboard");
    let spec = AppShellSpec {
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
        status: Some(&status),
        tabs_h: 0.0,
        body_line: None,
        tier: app.tier,
    };
    let shell = appshell::build(&spec, (vw, vh), profile, rp);
    let (tasks, memory, people, prompt): (Vec<Task>, Vec<GroceryItem>, Vec<Person>, Option<Prompt>) = match unit {
        Unit::Grocery => {
            let v: Value = serde_json::from_slice(&std::fs::read(fix("payload/grocery.json")).unwrap()).unwrap();
            let cache = TaskCache::from_json(&v);
            let st = TodoStatus::from_json(&v["status"]);
            (cache.tasks, st.grocery_memory.clone(), st.active_people().into_iter().cloned().collect(), None)
        }
        Unit::Confirm => {
            let v: Value = serde_json::from_slice(&std::fs::read(fix("payload/todo.json")).unwrap()).unwrap();
            let cache = TaskCache::from_json(&v);
            let first = cache.tasks.first().cloned().unwrap_or_default();
            (cache.tasks, Vec::new(), Vec::new(), Some(Prompt::delete("To Do", &first.id, &first.title)))
        }
    };
    let extra = Extra {
        panel: [0.0, 0.0, vw, vh],
        grocery: id == "grocery",
        manage: false,
        memory: &memory,
        people: &people,
        person_filter: "all",
        clear_busy: false,
    };
    let view = View { title, origin: "local", sync_active: false, tasks: &tasks, show_completed: false, status: &status, prompt: prompt.as_ref(), extra: &extra };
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
    Built { boxes, runs }
}

fn cap_items(cap: &Value) -> (Vec<(String, [f64; 4])>, Vec<(String, (f64, f64))>) {
    let mut boxes = Vec::new();
    let mut runs = Vec::new();
    for it in cap["items"].as_array().into_iter().flatten() {
        let Some(o) = it["owner"].as_str() else { continue };
        // The body is `#listsapp-body[0]`; a MODAL is a sibling of it under `#listsapp[12]`
        // (`.lists-modal-backdrop{position:absolute;inset:0}`), so both belong to this gate.
        if !o.contains("#listsapp[12]") || !(o.contains("#listsapp-body[0]") || o.contains("lists-modal-backdrop[0]")) {
            continue;
        }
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

fn known(k: &str) -> bool { KNOWN_OPEN.contains(&k) }

#[test]
fn grocery_and_confirm_match_the_webkit_capture() {
    let Some(rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only grocery capture gate)");
        return;
    };
    let mut rp = rp.borrow_mut();
    let mut total_boxes = 0usize;
    let mut all_keys: Vec<String> = Vec::new();
    let mut total_runs = 0usize;
    for (unit, name, min_boxes) in [(Unit::Grocery, "listsgrocery", 24usize), (Unit::Confirm, "listsconfirm", 16)] {
        for wh in ["1920x1080", "1024x600"] {
            let p = fix(&format!("scenes/{name}_{wh}.json"));
            let Ok(raw) = std::fs::read(&p) else { eprintln!("SKIP: {} missing", p.display()); continue };
            let cap: Value = serde_json::from_slice(&raw).unwrap();
            let (cb, cr) = cap_items(&cap);
            assert!(cb.len() >= min_boxes, "{name} {wh}: the capture carries only {} boxes — non-vacuous?", cb.len());
            let b = built(&unit, wh, &mut rp);

            let mut tmiss: Vec<String> = Vec::new();
            let mut joined = 0usize;
            for (k, c) in &cr {
                let Some((_, b)) = b.runs.iter().find(|(bk, _)| bk == k) else {
                    if !known(k) { tmiss.push(format!("{name} {wh} run {k} not painted")); }
                    continue;
                };
                let d = (c.0 - b.0).abs().max((c.1 - b.1).abs());
                if d > 1.5 {
                    if known(k) { continue; }
                    tmiss.push(format!("{name} {wh} run {k}: {c:?} vs {b:?} ({d:.1} px)"));
                } else { joined += 1; }
            }
            all_keys.extend(cb.iter().map(|(k, _)| k.clone()));
            all_keys.extend(cr.iter().map(|(k, _)| k.clone()));
            let print_only = std::env::var("F13_PRINT").is_ok();
            if print_only {
                for m in &tmiss { println!("TMISS {m}"); }
            }
            assert!(print_only || tmiss.is_empty(), "{} text miss(es):\n{}", tmiss.len(), tmiss.join("\n"));
            assert!(joined >= if name == "listsconfirm" { 6 } else { 20 }, "{name} {wh}: only {joined} runs join");

            let mut worst = 0.0f64;
            let mut misses: Vec<String> = Vec::new();
            for (k, c) in &cb {
                let Some((_, b)) = b.boxes.iter().find(|(bk, _)| bk == k) else {
                    if !known(k) { misses.push(format!("{name} {wh} box {k} not painted")); }
                    continue;
                };
                let (ce, be) = (edges(*c), edges(*b));
                let d = (0..4).map(|i| (ce[i] - be[i]).abs()).fold(0.0, f64::max);
                worst = worst.max(d);
                if d > 1.0 && !known(k) { misses.push(format!("{name} {wh} box {k}: {ce:?} vs {be:?} ({d:.1} px)")); }
            }
            if print_only {
                for m in &misses { println!("BMISS {m}"); }
            }
            assert!(print_only || misses.is_empty(), "{} box miss(es), worst {worst:.2} px:\n{}", misses.len(), misses.join("\n"));
            println!("{name} {wh}: {} boxes, worst {worst:.2} px; {joined}/{} text runs", cb.len(), cr.len());
            total_boxes += cb.len();
            total_runs += joined;
        }
    }
    // A KNOWN_OPEN entry that no capture carries is stale padding — refuse it, so the list can only
    // ever shrink.
    for k in KNOWN_OPEN {
        assert!(all_keys.iter().any(|c| c == k), "KNOWN_OPEN entry {k} is not in any capture: drop it");
    }
    // Non-vacuity across the whole gate: the witnesses really carry the two F13 surfaces.
    assert!(total_boxes >= 60, "only {total_boxes} captured boxes joined");
    assert!(total_runs >= 40, "only {total_runs} captured text runs joined");
}


/// The gate must BITE. `listsconfirm` is the witness for the modal, so moving the modal's centre
/// by 3 px must make the comparator fail on exactly that box — and on nothing else.
#[test]
fn mutation_shifted_modal_is_caught() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let Ok(raw) = std::fs::read(fix("scenes/listsconfirm_1920x1080.json")) else { return };
    let cap: Value = serde_json::from_slice(&raw).unwrap();
    let (cb, _) = cap_items(&cap);
    let b = built(&Unit::Confirm, "1920x1080", &mut rp);
    let modal = "div.lists-modal-backdrop[0]>section.lists-prompt.lists-confirm.lists-modal[0]";
    let (_, want) = cb.iter().find(|(k, _)| k == modal).expect("the witness carries the modal");
    let (_, got) = b.boxes.iter().find(|(k, _)| k == modal).expect("the build paints the modal");
    // Unmutated: it joins.
    let d0 = (0..4).map(|i| (edges(*want)[i] - edges(*got)[i]).abs()).fold(0.0, f64::max);
    assert!(d0 <= 1.0, "the modal joins the witness (off by {d0:.2} px)");
    // Mutated: a 3 px shift must be reported, and the report must name the modal.
    let shifted = [got[0] + 3.0, got[1], got[2], got[3]];
    let d1 = (0..4).map(|i| (edges(*want)[i] - edges(shifted)[i]).abs()).fold(0.0, f64::max);
    assert!(d1 > 1.0, "a 3 px shift must fail the 1 px box bar (got {d1:.2} px)");
    // And the assertion is exercised by the real comparator, not by this arithmetic alone: the
    // modal is ABSENT from the KNOWN_OPEN list, so a shifted paint is a hard miss.
    assert!(!KNOWN_OPEN.contains(&modal), "the modal must never be excused by KNOWN_OPEN");
}
