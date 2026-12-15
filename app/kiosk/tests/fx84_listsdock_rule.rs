//! FX84-3 — the LISTS DOCK rule, pinned. The device walk saw settings `todo.dashboardDock:true` +
//! `todo.dashboardDockSlots.grocery:true` and NO dock row (the bottom 125 px were the message lane
//! alone). This gate states exactly when the row exists, on the live builder, at the panel's own
//! tier (1920x1080 `lite`):
//!
//! * `lists-dock.js:1-6` — "the actual grid row appears only while a selected list has an open
//!   item": `dashboardListsDockHasOpenItems()` (`:41-45`) reads the summary's `totalOpenCount`
//!   (`>0`) and falls back to each slot's `openCount`. An EMPTY selected list paints NOTHING, at
//!   every profile — there is no lite branch anywhere in `lists-dock.js` or `lists-dock.css`.
//! * `dashboardListsDockSettingEnabled()` (`:26-29`) — `todo.dashboardDock === true`; the shipped
//!   default is false (`:5`).
//! * `dashboardListsDockSetVisible` (`:100-105`) writes `#app.lists-dock-visible`, which is
//!   `lists-dock.css:6-13`: the app grid gains a THIRD row (`--listsdock-compact-h:64px`) and the
//!   calendar column + sidebar shrink IN PLACE.
//!
//! So an absent row on the device means the summary reported no open items in the armed slots (or
//! `dashboardDock` was not in `/config/settings.json`) — the same rule 1.5.26 applies. The tests
//! below pin both halves through the live builder AND the sectioned refresh (the loop's own path
//! after the first frame), so the row can never be dropped by a refresh either.
use std::path::PathBuf;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::{LiveScene, SceneSource};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::data_from_payload;
use serde_json::{json, Value};

const VP: (u32, u32) = (1920, 1080);
const T0: i64 = 1_781_050_400_000;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

fn data(dock_on: bool, open: i64) -> DashboardData {
    let mut p: Value = serde_json::from_slice(&std::fs::read(fix("payload/dash.json")).expect("payload")).expect("json");
    p["pin"] = json!([2026, 10, 19, 12, 0, 0]);
    p["events"] = json!([]);
    let mut d = data_from_payload(&p);
    d.theme = "basic".into();
    d.settings.profile = "lite".into();
    d.settings.raw = json!({
        "timezone": "America/Chicago", "profile": "lite",
        "todo": { "dashboardDock": dock_on, "dashboardDockSlots": { "grocery": true } }
    });
    // The shape `/api/todo/dock` returns (`todo_store.go` `todoDashboardDockSummary`).
    d.todo_dock.raw = json!({ "enabled": dock_on, "totalOpenCount": open, "slots": [
        { "slot": "grocery", "listId": "local-grocery", "title": "Grocery", "openCount": open, "items": [
            { "id": "t1", "title": "Oat milk", "status": "notStarted" },
            { "id": "t2", "title": "Bread", "status": "notStarted" }
        ] }
    ] });
    d
}

fn scene(d: &DashboardData) -> Scene {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let mut rp = Replay::new(load_faces(&dir));
    let mut src = LiveScene::load(VP, &fix("")).expect("the live scene source");
    src.build(d, T0).0
}

fn dock_items(sc: &Scene) -> Vec<(String, [f32; 4])> {
    sc.items.iter().filter_map(|it| {
        let o = it.owner.as_deref()?;
        o.contains("section#listsdock").then(|| (o.to_string(), it.bbox))
    }).collect()
}

fn lane_bottom(sc: &Scene) -> Option<f32> {
    sc.items.iter().find(|it| it.owner.as_deref().is_some_and(|o| o.contains("section.has-app-launcher#compliment")))
        .map(|it| it.bbox[3])
}

#[test]
fn the_dock_row_exists_exactly_while_an_armed_list_has_open_items() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    // (a) armed + open items: the row is the app grid's third row, 64 px tall, below everything.
    let with = scene(&data(true, 2));
    let items = dock_items(&with);
    assert!(!items.is_empty(), "an armed dock with an open item paints the row");
    let section = items.iter().find(|(o, _)| o.ends_with("section#listsdock[2]")).map(|(_, r)| *r)
        .expect("the dock's own section box");
    // `--listsdock-compact-h:64px` (`lists-dock.css:4`) plus the row's own `border-top:1px`
    // (`:22`, inside the border box) — the row is bottom-anchored (`grid-area:listsdock`, `:12`).
    assert!((64.0..=66.0).contains(&(section[3] - section[1])), "the compact row is 64 px + its border ({section:?})");
    assert_eq!(section[3], 1080.0, "the row is bottom-anchored (`grid-area:listsdock`)");
    assert!(items.iter().any(|(o, _)| o.contains("listsdock-head")), "the head is painted");
    assert!(items.iter().any(|(o, _)| o.contains("listsdock-ticker")), "the ticker is painted");
    // The lane is the grid's SECOND row and sits directly above the dock (the 1 px is the dock's
    // own border-top).
    let lane = lane_bottom(&with).expect("the lane is painted");
    assert!((lane - section[1]).abs() <= 2.0, "the message lane moves up with the grid ({lane} vs {section:?})");

    // (b) armed but the selected list has NO open item: nothing is painted and the lane keeps the
    // bottom of the screen — the picture the walk found.
    let empty = scene(&data(true, 0));
    assert!(dock_items(&empty).is_empty(), "an empty selected list paints no dock (`lists-dock.js:41-45`)");
    assert_eq!(lane_bottom(&empty), Some(1080.0), "without the row the lane keeps the bottom 125 px");

    // (c) open items but the setting is off: nothing (`dashboardListsDockSettingEnabled`, `:26-29`).
    let off = scene(&data(false, 2));
    assert!(dock_items(&off).is_empty(), "`todo.dashboardDock` false disables the dock");
    assert_eq!(lane_bottom(&off), Some(1080.0), "and the grid keeps its two rows");
}

/// The loop's SECOND and later frames go through `SceneSource::refresh` (sectioned rebuild). The
/// dock must survive it: a refresh that dropped the row would hide the dock on the device a few
/// seconds after boot even though the first frame painted it.
#[test]
fn the_sectioned_refresh_keeps_the_dock_row() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let mut src = LiveScene::load(VP, &fix("")).expect("the live scene source");
    let mut d = data(true, 2);
    let (first, _) = src.build(&d, T0);
    assert!(!dock_items(&first).is_empty(), "the first frame paints the dock");
    // A weather arrival (the loop's own refresh path, `refresh::Pickup`).
    d.weather = Default::default();
    let r = src.refresh(&d, T0 + 30_000).expect("the sectioned refresh answers");
    assert!(!dock_items(&r.scene).is_empty(), "the sectioned refresh keeps the dock row");
    // ...and the row is still bottom-anchored after the reflow.
    let section = dock_items(&r.scene).into_iter().find(|(o, _)| o.ends_with("section#listsdock[2]")).map(|(_, r)| r)
        .expect("the dock's section box after the refresh");
    assert_eq!(section[3], 1080.0, "still the third app-grid row, bottom-anchored");
}