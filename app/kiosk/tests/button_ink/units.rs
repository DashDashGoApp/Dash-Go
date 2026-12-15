//! The other capture surfaces the ink audit covers: the launcher tiles, the OSK keys, an app
//! shell's close control and the weather-alert popup. Each builder is the one its OWN capture gate
//! calls (`launcher_surface.rs`, `osk_surface.rs`, `appshell_surface.rs`, `popup_alert_capture.rs`),
//! and each unit is composited the way that gate composites it — the capture's backdrop with the
//! port's own layer on top — so the audit scores exactly the pixels the gate scores.
use std::path::PathBuf;

use dashgo_kiosk::kiosk::apps;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{build_dashboard, build_launcher_overlay, build_osk, build_popup_alert, data_from_payload, AlertFacts, DashScene};
use dashgo_kiosk::scene_build::appshell::{self, AppShellSpec};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

pub fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

pub fn json(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

/// Remove every item whose owner key contains `needle`, then append `add` — the composition rule
/// each capture gate uses for its own layer.
pub fn compose(cap: &Scene, needle: &str, add: &[std::sync::Arc<dashgo_kiosk::render::Item>]) -> Scene {
    let mut items: Vec<_> = cap.items.iter().filter(|i| !i.owner.as_deref().is_some_and(|o| o.contains(needle))).cloned().collect();
    items.extend(add.iter().cloned());
    cap.with_items(items)
}

pub fn launcher(fdir: &str, vw: u32, vh: u32, profile: &str) -> (Scene, Value) {
    let payload = json(&fix("payload/launcher.json"));
    let mut rp = Replay::new(load_faces(fdir));
    let build = build_launcher_overlay(&payload, (vw as f64, vh as f64), profile, &mut rp);
    let cap = json(&fix(&format!("scenes/launcher_{vw}x{vh}.json")));
    (build.compose_over(&Scene::from_json(&cap)), cap)
}

pub fn osk(fdir: &str, vw: u32, vh: u32) -> (Scene, Value) {
    let payload = json(&fix("payload/osk.json"));
    let cap = json(&fix(&format!("scenes/osk_{vw}x{vh}.json")));
    let scene = Scene::from_json(&cap);
    let body = cap["items"][0]["owner"].as_str().expect("body owner").to_string();
    let mut rp = Replay::new(load_faces(fdir));
    let build = build_osk(&payload, (vw as f64, vh as f64), &body, &mut rp);
    let ours = |o: &str| o.contains(">div.show#osk[") || o.contains("#__oskprobe[") || o.contains(">div.oskrow[");
    let mut items: Vec<_> = scene.items.iter().filter(|i| !i.owner.as_deref().is_some_and(ours)).cloned().collect();
    items.extend(build.items.iter().cloned());
    (scene.with_items(items), cap)
}

pub fn shell(fdir: &str, vw: u32, vh: u32, profile: &str) -> (Scene, Value) {
    let app = apps::by_id("maintenance").expect("maintenance is registered");
    let spec = AppShellSpec {
        id: app.root_id, root_classes: app.root_classes, root_idx: app.root_idx,
        panel_tag: app.panel_tag, panel_class: app.panel_class,
        head_tag: app.head_tag, head_class: app.head_class,
        close_tag: app.close_tag, close_classes: app.close_classes, close_id: app.close_id,
        body_tag: app.body_tag, body_class: app.body_class,
        title_id: app.title_id, status_id: app.status_id,
        title: app.shell_title, status: Some("0 overdue \u{b7} 0 due soon"),
        tabs_h: 0.0, body_line: None, tier: app.tier,
    };
    let mut rp = Replay::new(load_faces(fdir));
    let built = appshell::build(&spec, (vw as f64, vh as f64), profile, &mut rp);
    let cap = json(&fix(&format!("scenes/maintenance_{vw}x{vh}.json")));
    let scene = Scene::from_json(&cap);
    let mut items: Vec<_> = scene.items.iter().filter(|i| !i.owner.as_deref().is_some_and(|o| o.contains("#maintenance"))).cloned().collect();
    items.extend(built.items.iter().cloned());
    (scene.with_items(items), cap)
}

/// The dashboard base scene the alert popup is painted over — exactly `popup_alert_capture.rs`'s.
fn base_scene(vp: &str, profile: &str, table: &StyleTable, rp: &mut Replay) -> Scene {
    let payload = json(&fix("payload/dash.json"));
    let fs = FeedScene::load(fix(&format!("scenes/dash_{vp}.json")).to_str().unwrap());
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let head_h = port[1] - wrap[1];
    let chrome = dashgo_kiosk::scene_build::keys::CalChrome { wrap, port, head_h, snapback: true, row0_top: port[1] };
    let (vw, vh) = (table.viewport[0] as f64, table.viewport[1] as f64);
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let z = Zone::load_named("America/Chicago");
    build_dashboard(&data, &seam, (vw, vh), profile, &clock, &z, &chrome, table, rp).scene
}

fn facts_of(unit: &str, z: &Zone) -> (AlertFacts, i64) {
    let pay = json(&fix(&format!("payload/{unit}.json")));
    let a = &pay["alert"];
    let l = &a["endsLocal"];
    let n = |i: usize| l[i].as_i64().unwrap();
    let ends = z.utc_from_local_pick(n(0), n(1) + 1, n(2), n(3), if l.get(4).is_some() { n(4) } else { 0 }, 0, false);
    let pin = json(&fix("payload/dash.json"))["pin"].clone();
    let p: Vec<i64> = pin.as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
    let now = z.utc_from_local_pick(p[0], p[1] + 1, p[2], p[3], p[4], p[5], false);
    let f = AlertFacts {
        event: a["event"].as_str().unwrap().into(),
        severity: a["severity"].as_str().unwrap().into(),
        area: a["area"].as_str().unwrap_or("").into(),
        headline: a["headline"].as_str().unwrap_or("").into(),
        desc: a["desc"].as_str().unwrap_or("").into(),
        instruction: a["instruction"].as_str().unwrap_or("").into(),
        ends_ms: Some(ends),
    };
    (f, now)
}

pub fn popup(fdir: &str, unit: &str, vp: &str) -> (Scene, Value) {
    let table = StyleTable::load(&fix(&format!("styles_{vp}.json"))).expect("S2 style table");
    let profile = if vp == "1920x1080" { "lite" } else { "balanced" };
    let mut rp = Replay::new(load_faces(fdir));
    let base = base_scene(vp, profile, &table, &mut rp);
    let z = Zone::load_named("America/Chicago");
    let (f, now) = facts_of(unit, &z);
    let pop = build_popup_alert(&f, now, &z, &table, &base, &mut rp);
    let cap = json(&fix(&format!("scenes/{unit}_{vp}.json")));
    (base.with_items(pop.items.clone()), cap)
}
