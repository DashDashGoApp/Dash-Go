//! F3b-4d split (size guard): the shared harness of `tests/geom_prefs.rs` — the fixture/style
//! context for one viewport, the settings-mutating build, the live-chrome seam (`kiosk::scene::
//! chrome_for`) at a resolved `GeomType`, and the painted-box/hash helpers the assertions read.
//! The two F3b-4c geometry preferences and what they must move are documented in `geom_prefs.rs`.
use std::path::PathBuf;

pub use dashgo_kiosk::data::DashboardData;
pub use dashgo_kiosk::data::geomtype::GeomType;
pub use dashgo_kiosk::data::model::Settings;
pub use dashgo_kiosk::layout::sidebar_geom::APP_GRID_GAP;
pub use dashgo_kiosk::render::{Replay, Scene, load_faces};
pub use dashgo_kiosk::scene_build::keys::CalChrome;
pub use dashgo_kiosk::scene_build::sections::DashboardBuilder;
pub use dashgo_kiosk::scene_build::{DashScene, build_dashboard, data_from_payload};
pub use dashgo_kiosk::time::tz::Zone;
pub use dashgo_kiosk::visual::feed::Scene as FeedScene;
pub use dashgo_kiosk::visual::styles::StyleTable;
pub use serde_json::Value;

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}
fn jsonf(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

/// The seam + style fixtures for one viewport, and the Chrome rect `build_dashboard` needs.
pub struct Ctx {
    pub vp: (f64, f64),
    pub profile: String,
    pub table: StyleTable,
    pub payload: Value,
    pub chrome: CalChrome,
}
pub fn ctx(wh: &str) -> Ctx {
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

/// `rowHeight`/`sidebarWidth` have no `Settings` field (`model.rs` is at its line budget), so a
/// device sends them in the settings JSON — `GeomType::from_settings` reads them off `Settings.raw`
/// exactly like `settings-runtime.js:277` reads them off the settings object.
pub fn raw_set(s: &mut Settings, k: &str, v: Value) {
    if !s.raw.is_object() {
        s.raw = serde_json::json!({});
    }
    s.raw.as_object_mut().expect("settings object").insert(k.into(), v);
}

/// The LIVE app-shell chrome for `c`'s viewport at a resolved `GeomType` — the same
/// `kiosk::scene::chrome_for` the kiosk calls each refresh (F3b-4d: it takes the preference).
pub fn live_chrome(c: &Ctx, geom: &GeomType) -> CalChrome {
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let mut rp = Replay::new(load_faces(&fonts));
    dashgo_kiosk::kiosk::scene::chrome_for(&c.table, &mut rp, c.vp.0, c.vp.1, geom)
}

/// Build the dashboard with the app-shell chrome `chrome` and `apply` mutating the parsed settings
/// before the build (F3b-4d: the widened-calendar test drives the LIVE chrome, not the capture's).
pub fn build_with(c: &Ctx, chrome: &CalChrome, apply: impl FnOnce(&mut Settings)) -> Scene {
    let z = Zone::load_named("America/Chicago");
    let mut data = data_from_payload(&c.payload);
    apply(&mut data.settings);
    let seam = DashScene::from_payload(&c.payload);
    let clock = seam.clock(true);
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let mut rp = Replay::new(load_faces(&fonts));
    build_dashboard(&data, &seam, c.vp, &c.profile, &clock, &z, chrome, &c.table, &mut rp).scene
}

/// Build the dashboard against the captured app-shell chrome, with `apply` mutating the settings.
pub fn build(c: &Ctx, apply: impl FnOnce(&mut Settings)) -> Scene {
    build_with(c, &c.chrome, apply)
}

/// The full item identity of a scene: every item's content hash, in paint order.
pub fn hashes(sc: &Scene) -> Vec<u64> {
    sc.items.iter().map(|it| it.hash).collect()
}

/// The whole-scene witness: FNV-1a (offset basis 1469598103934665603, prime 1099511628211) folded
/// over every item's content hash in paint order, one u64 at a time.
pub fn fold(sc: &Scene) -> u64 {
    let mut h: u64 = 1469598103934665603;
    for it in &sc.items {
        h = (h ^ it.hash).wrapping_mul(1099511628211);
    }
    h
}

/// Every painted box whose owner path's LEAF segment starts with `prefix`, as `[x, y, w, h]` in
/// paint order. The Builder files full chains (`html.profile-lite[0]>…>div.weekrow[3]`), so this
/// selects the element itself and not its ancestors or children.
pub fn leaf(sc: &Scene, prefix: &str) -> Vec<[f32; 4]> {
    sc.items.iter().filter_map(|it| {
        let o = it.owner.as_deref()?;
        let l = o.rsplit('>').next().unwrap_or(o);
        if l.starts_with(prefix) { Some([it.bbox[0], it.bbox[1], it.bbox[2] - it.bbox[0], it.bbox[3] - it.bbox[1]]) } else { None }
    }).collect()
}

/// The same, restricted to boxes whose owner chain passes through `ancestor` — e.g. the day labels
/// of the agenda rows only, not the weather cards' `.lbl` boxes.
pub fn boxes_under(sc: &Scene, ancestor: &str, prefix: &str) -> Vec<[f32; 4]> {
    sc.items.iter().filter_map(|it| {
        let o = it.owner.as_deref()?;
        let l = o.rsplit('>').next().unwrap_or(o);
        if l.starts_with(prefix) && o.contains(ancestor) { Some([it.bbox[0], it.bbox[1], it.bbox[2] - it.bbox[0], it.bbox[3] - it.bbox[1]]) } else { None }
    }).collect()
}

/// The first such box, with a message that names what was missing.
pub fn one(sc: &Scene, prefix: &str) -> [f32; 4] {
    let v = leaf(sc, prefix);
    assert!(!v.is_empty(), "no painted box with leaf {prefix} in the scene");
    v[0]
}

pub fn gated() -> bool {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return false;
    }
    true
}
