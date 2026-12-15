#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! T3-V5 — visual gate wiring (design doc §Q1 steps 1–5, §Q3, plan §T3).
//! Per manifest crop view: R0 = the captured scene painted by `Replay`; R1 = the same scene with
//! the V4 Rust-layout feed table substituted (same renderer both times — MAD(R0,R1) is a pure
//! layout delta). Gate: MAD <= [`MAD_GATE`] and zero edge violations both directions
//! ([`edges::DEFAULTS`]). The WebKit `get_snapshot` PNG is the paint anchor MAD(R0, png): reported
//! per crop and pinned <= [`ANCHOR_CAP`] so the paint lane cannot silently collapse (the layout
//! gate never scores against the PNG). Every R1 crop's pixel digest is pinned in
//! `fixtures/visual/gate_digests.json`. Non-vacuity (§Q3.5): +3px shift of one owner per surface
//! must FAIL with a named violation inside that owner's painted extent; swapping two same-class
//! owners' rects must FAIL. The OSK crops are covered by the C9 keyboard feed
//! (`visual::feed_osk`, gated against the C9 box captures). Rig-only like inkparity:
//! without DASHGO_KIOSK_FONTS every test prints SKIP and returns.
use std::cell::RefCell; use std::collections::BTreeMap;
use std::path::PathBuf;

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::{Rect, Scene as FeedScene, SurfaceFeed};
use dashgo_kiosk::visual::feed_agenda::scene_ag_blocks;
use dashgo_kiosk::visual::feed_calendar::{feed_calendar_week, feed_chips, port_rect};
use dashgo_kiosk::visual::{crop_mad, edges, feed_agenda, feed_calendar, feed_day, feed_launcher, feed_osk, feed_sidebar, substitute};
use dashgo_kiosk::visual::{Crop, MAD_GATE, Rgba};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use tiny_skia::Pixmap;
/// Paint-anchor ceiling (report-pinned, not the layout gate): exceeding FAILS naming the crop.
const ANCHOR_CAP: f64 = 8.0;
/// Vacuity shift, px — one step past the 2 px rung of the V1 calibration ladder (§Q3.5).
const SHIFT_PX: f64 = 3.0;
fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn manifest() -> Value { let p = fix("manifest.json"); serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", p.display())) }
/// Crop name -> the V4 surface whose table drives it.
fn surface_of(crop: &str) -> &'static str {
    if crop.starts_with("1_") { "calendar" }
    else if crop.starts_with("2_") { "chips" }
    else if crop.starts_with("3_") { "agenda" }
    else if crop.starts_with("4_") { "sidebar" }
    else if crop.starts_with("5_") { "day" }
    else if crop.starts_with("6a") { "launcher" }
    else { "osk" }
}
fn rect_crop(r: Rect) -> Crop {
    let (x, y) = (r[0].floor().max(0.0) as u32, r[1].floor().max(0.0) as u32);
    let (br, bb) = ((r[0] + r[2]).ceil().max(0.0) as u32, (r[1] + r[3]).ceil().max(0.0) as u32);
    Crop::new(x, y, (br - x).max(1), (bb - y).max(1))
}
fn inter(a: Crop, b: Crop) -> Crop {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    Crop::new(x, y, (a.x + a.w).min(b.x + b.w).saturating_sub(x), (a.y + a.h).min(b.y + b.h).saturating_sub(y))
}
fn inflate(c: Crop, m: u32) -> Crop {
    Crop::new(c.x.saturating_sub(m), c.y.saturating_sub(m), c.w + 2 * m, c.h + 2 * m)
}
/// Copy the top-left w×h of a Replay frame (the painter always paints the 1920×1080 canvas).
fn take_top_left(pm: &Pixmap, w: u32, h: u32) -> Pixmap {
    let (sw, dw) = (pm.width() as usize, w as usize);
    let mut out = Pixmap::new(w, h).expect("sub pixmap");
    for y in 0..h as usize {
        let (a, b) = (y * sw * 4, y * dw * 4);
        out.data_mut()[b..b + dw * 4].copy_from_slice(&pm.data()[a..a + dw * 4]);
    }
    out
}
fn paint_frame(r: &mut Replay, v: &Value, vw: u32, vh: u32) -> Pixmap {
    r.paint(&Scene::from_json(v));
    take_top_left(&r.pm, vw, vh)
}
fn arr(r: Rect) -> Value { Value::Array(r.iter().map(|x| Value::from(*x)).collect()) }
fn get_rect(t: &Value, key: &str) -> Rect {
    let v = &t[key];
    let a = if v.is_array() { v.as_array().unwrap() } else { v["new"].as_array().unwrap() };
    a.iter().map(|n| n.as_f64().unwrap()).collect::<Vec<f64>>().try_into().unwrap()
}
fn set_rect(t: &mut Value, key: &str, r: Rect) {
    if t[key].is_object() {
        t[key].as_object_mut().unwrap().insert("new".into(), arr(r));
    } else {
        t[key] = arr(r);
    }
}
/// SHA-256 over the RGBA bytes of a frame's crop region (contiguous rows, row-major).
fn crop_digest(pm: &Pixmap, crop: Crop) -> String {
    let c = crop.clamp(pm.width() as usize, pm.height() as usize);
    let (w, data) = (pm.width() as usize, pm.data());
    let mut h = Sha256::new();
    for y in c.y as usize..c.y as usize + c.h as usize {
        let a = (y * w + c.x as usize) * 4;
        h.update(&data[a..a + c.w as usize * 4]);
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}
fn payload(name: &str) -> Value { serde_json::from_slice(&std::fs::read(fix(&format!("payload/{name}.json"))).unwrap()).unwrap() }
fn kind_of(rel: &str) -> &str { rel.rsplit('/').next().unwrap().split('_').next().unwrap() }
/// True iff moving this table entry moves pixels: no other key descends from it. Children WITH
/// their own entries stay pinned to their own rects when an ancestor moves, so a non-leaf owner
/// is not a testable perturbation target.
fn is_leaf(t: &Value, owner: &str) -> bool {
    t.as_object().unwrap().keys().all(|k| k == owner || !matches!(k.get(owner.len()..), Some(r) if r.starts_with('>') || r.starts_with('~') || r.starts_with(':')))
}
// per-scene preparation: V4 feeds -> merged substitute table -> R0 / R1 / WebKit PNG

struct Prep {
    vw: u32,
    vh: u32,
    sc: FeedScene,
    table: Value,
    surfaces: Vec<(&'static str, SurfaceFeed)>,
    r0: Pixmap,
    r1: Pixmap,
    png: Option<Pixmap>,
    moved: usize,
}
impl Prep {
    fn surface(&self, name: &str) -> &SurfaceFeed {
        &self.surfaces.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("no {name} surface in the feed")).1
    }
    /// Paint anchor MAD(R0, WebKit PNG) over one crop; None when the PNG is not on this machine.
    fn anchor(&self, crop: Crop) -> Option<f64> {
        self.png.as_ref().map(|p| crop_mad(Rgba::from_pixmap(&self.r0), Rgba::from_pixmap(p), crop).mad)
    }
    fn anchor_str(&self, crop: Crop) -> String { self.anchor(crop).map_or("SKIP".to_string(), |a| format!("{a:.3}")) }
    fn score(&self, crop: Crop, r1: &Pixmap) -> edges::CropScore {
        edges::score_crop(Rgba::from_pixmap(&self.r0), Rgba::from_pixmap(r1), crop, MAD_GATE, &edges::DEFAULTS)
    }
    fn vp(&self) -> String { format!("{}x{}", self.vw, self.vh) }
}
/// The V4 feed tables for one scene, dispatched by the scene file's kind (dash|day|launcher|osk).
fn build_feeds(sc: &FeedScene, z: &Zone, rp: &RefCell<Replay>, kind: &str) -> Vec<(&'static str, SurfaceFeed)> {
    match kind {
        // D52 Q42 (owner-approved): this gate proves the RUST LAYOUT reproduces the WebKit capture,
        // so the keyboard is laid out with 1.5.26's own geometry — no space-key cap
        // (`control/message-scroll-feed.css:65` `max-width:none` shadowed both author caps). The
        // shipped 280px cap is gated by `tests/osk_surface.rs`, `tests/layout_osk_geom.rs` and
        // `tests/visual_feed.rs`'s Q42 footprint arm.
        "osk" => return vec![("osk", feed_osk::feed_osk_at(sc, rp, f64::INFINITY))],
        "day" => return vec![("day", feed_day::feed_day(sc, &payload("day"), z, rp))],
        "launcher" => return vec![("launcher", feed_launcher::feed_launcher(sc))],
        _ => {}
    }
    let app = sc.app();
    let pay = payload("dash");
    let port = port_rect(sc, &app);
    let wrap = sc.kid(&app, "section", &[], Some("calwrap")).unwrap();
    let scroll = sc.kid(&wrap, "div", &[], Some("calscroll")).unwrap();
    let rows = sc.kids_by(&scroll, "div", &["weekrow"], None);
    let mut cells = Vec::new();
    let mut chips = Vec::new();
    for (ri, r) in rows.iter().enumerate() {
        for (ci, c) in sc.kids_by(r, "div", &["daycell"], None).into_iter().enumerate() {
            cells.push(((ri, ci), c.clone()));
            if let Some(el) = sc.kid(&c, "div", &["evlist"], None) {
                chips.push(((ri, ci), sc.kids_by(&el, "div", &["ev"], None)));
            }
        }
    }
    assert!(!rows.is_empty(), "dash scene has no weekrow — cannot feed the calendar surfaces");
    // D52 Q1 (owner D52): this gate measures LAYOUT ACCURACY (R1 vs the 1.5.26 capture), so the
    // model replays the capture's own typography (`title_minus = 0`). The shipped −2px is a
    // product delta gated by `layout_cal_autofit_e2e`'s delta arm and the native scene tests.
    let m = feed_calendar::calendar_model_at(sc, &pay, z, rp, port, sc.rect_at(&rows[0]).expect("weekrow paints")[1], 0, Some(0.0));
    let list = sc.find_desc(&app, "div", &[], Some("agendalist")).unwrap();
    let (sfa, _) = feed_agenda::feed_agenda(sc, &pay, z, rp, scene_ag_blocks(sc, &list));
    vec![
        ("calendar", feed_calendar_week(sc, &m, port, rows, cells)),
        ("chips", feed_chips(sc, &m, port, chips)),
        ("agenda", sfa),
        ("sidebar", feed_sidebar::feed_sidebar(sc, &pay, z, rp)),
    ]
}
/// Merge surface tables into one substitute table; a key claimed by two surfaces with different
/// rects is a join bug (identical duplicates are harmless and kept once).
fn merge(sfs: &[(&str, SurfaceFeed)]) -> Value {
    let mut out = Map::new();
    for (_, sf) in sfs {
        for (k, v) in sf.table().as_object().unwrap() {
            if let Some(prev) = out.insert(k.clone(), v.clone()) {
                assert_eq!(&prev, v, "table key {k:?} claimed twice with different rects (surfaces share an owner)");
            }
        }
    }
    Value::Object(out)
}
fn prepare(rel: &str, vw: u32, vh: u32, png: &str, z: &Zone, fdir: &str, painter: &mut Replay) -> Prep {
    let sc = FeedScene::load(&fix(rel).to_string_lossy());
    let rp = RefCell::new(Replay::new(load_faces(fdir)));
    let surfaces = build_feeds(&sc, z, &rp, kind_of(rel));
    let table = merge(&surfaces);
    let r0 = paint_frame(painter, &serde_json::from_str(&sc.text).unwrap(), vw, vh);
    let (r1text, rep) = substitute(&sc.text, &table).unwrap_or_else(|e| panic!("{rel}: the feed table was rejected: {e}"));
    let r1 = paint_frame(painter, &serde_json::from_str::<Value>(&r1text).unwrap(), vw, vh);
    Prep { vw, vh, sc, table, surfaces, r0, r1, png: Pixmap::load_png(fix(png)).ok(), moved: rep.moved.len() }
}
/// Load every scene named in the manifest once (8 scenes behind the 14 crop views).
fn prepare_all(man: &Value, z: &Zone, fdir: &str, painter: &mut Replay) -> BTreeMap<String, Prep> {
    let mut prep: BTreeMap<String, Prep> = BTreeMap::new();
    for e in man["crops"].as_array().unwrap() {
        let rel = e["scene"].as_str().unwrap().to_string();
        if prep.contains_key(&rel) { continue; }
        let (vw, vh) = (e["viewport"]["w"].as_u64().unwrap() as u32, e["viewport"]["h"].as_u64().unwrap() as u32);
        prep.insert(rel.clone(), prepare(&rel, vw, vh, e["pngCommitted"].as_str().unwrap(), z, fdir, painter));
    }
    prep
}
fn crop_of_entry(e: &Value) -> Crop {
    let r = e["cropRect"].as_array().unwrap();
    Crop::new(r[0].as_u64().unwrap() as u32, r[1].as_u64().unwrap() as u32, r[2].as_u64().unwrap() as u32, r[3].as_u64().unwrap() as u32)
}
// the gate: R0 vs R1 per crop, paint anchor reported + pinned, R1 digests pinned

/// D52 (2026-11-30, owner-approved look change): the ONE crop the agenda fixes move away from the
/// captured 1.5.26 geometry, with its deviation PINNED (not exempted): MAD over the crop and the
/// edge-violation count must be exactly these values, so any further drift — more or less — fails.
/// The R1 pixel digest is pinned as well (`gate_digests.json`), and the new boxes are pinned per
/// box by `fixtures/layout/d52_agenda_deltas.json` (tests/layout_agenda_boxes.rs). The other
/// agenda/weather crops measure MAD 0.000 and keep the untouched R0-vs-R1 gate.
const D52_MOVED_CROPS: &[(&str, &str, f64, usize)] = &[
    // (crop, viewport, MAD R0-R1 vs the pre-D52 capture, edge violations)
    ("3_agenda_list", "1024x600", 13.682, 100),
];

#[test]
fn t3_visual_gate_r0_vs_r1_all_crops() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only T3 visual gate)");
        return;
    };
    let man = manifest();
    assert_eq!(man["crops"].as_array().unwrap().len(), 14, "14 crop views in the manifest");
    let z = Zone::load_named("America/Chicago");
    let mut painter = Replay::new(load_faces(&fdir));
    let prep = prepare_all(&man, &z, &fdir, &mut painter);
    eprintln!("\nT3 visual gate — R0 (WebKit geometry) vs R1 (Rust-layout feed substituted), both Replay:");
    eprintln!("{:<27} {:>9}  {:>7}  {:>5}  {:>10}  {:>4}  {:>10}  {}", "crop", "viewport", "owners", "moved", "MAD R0-R1", "viol", "anchor", "gate");
    let mut digests: BTreeMap<String, String> = BTreeMap::new();
    let mut covered = 0usize;
    for e in man["crops"].as_array().unwrap() {
        let (name, rel) = (e["crop"].as_str().unwrap(), &e["scene"].as_str().unwrap()[..]);
        let p = &prep[rel];
        let crop = crop_of_entry(e);
        digests.insert(format!("{}@{}", name, p.vp()), crop_digest(&p.r1, crop));
        let owners = p.surface(surface_of(name)).boxes.len();
        let anchor = p.anchor_str(crop);
        if let Some(a) = p.anchor(crop) {
            assert!(a <= ANCHOR_CAP, "{name}: paint anchor MAD {a:.3} > {ANCHOR_CAP} — the paint lane collapsed; fix the paint, do not loosen this cap");
        }
        let s = p.score(crop, &p.r1);
        // D52: the crop the look change moves has its deviation pinned exactly; every other crop
        // must still pass the untouched R0-vs-R1 similarity gate.
        let moved = D52_MOVED_CROPS.iter().find(|(n, v, _, _)| *n == name && *v == p.vp());
        eprintln!(
            "{:<27} {:>9}  {:>7}  {:>5}  {:>10.3}  {:>4}  {:>10}  {}",
            name,
            p.vp(),
            owners,
            p.moved,
            s.diff.mad,
            s.edges.violations.len(),
            anchor,
            if moved.is_some() { "D52 pinned deviation".to_string() } else if s.pass() { "PASS".to_string() } else { "FAIL".to_string() }
        );
        for viol in &s.edges.violations { eprintln!("    {}", viol.name()); }
        match moved {
            Some((_, _, mad, viol)) => {
                assert!((s.diff.mad - mad).abs() < 0.02, "{name}@{}: D52 deviation MAD {:.3} drifted from the pinned {mad:.3}", p.vp(), s.diff.mad);
                assert_eq!(s.edges.violations.len(), *viol, "{name}@{}: D52 edge-violation count drifted from the pinned {viol}", p.vp());
            }
            None => assert!(s.pass(), "{name}@{}: {}", p.vp(), s.line()),
        }
        covered += 1;
    }
    assert_eq!(covered, 14, "14 covered crop views (7 surfaces x 2 viewports)");
    pin_digests(&man, &digests);
}
/// Pin the R1 crop digests: any future pixel change in a substituted crop shows up as drift.
fn pin_digests(man: &Value, digests: &BTreeMap<String, String>) {
    let path = fix("gate_digests.json");
    let obj: Map<String, Value> = digests.iter().map(|(k, h)| (k.clone(), Value::String(h.clone()))).collect();
    if std::env::var("DASHGO_VISUAL_GATE_UPDATE").is_ok() {
        let doc = serde_json::json!({
            "_comment": "T3-V5 pin: SHA-256 over the RGBA bytes of each R1 crop (Rust-layout-substituted scene, Replay-rendered, DASHGO_KIOSK_FONTS fonts). Re-pin on the rig with DASHGO_VISUAL_GATE_UPDATE=1 after an intentional change.",
            "engine": manifest()["engine"],
            "params": "sobel 48, component 12, tol 1, MAD_GATE 6.0, anchor cap 8.0",
            "crops": man["crops"], "digests": obj,
        });
        std::fs::write(&path, format!("{}\n", serde_json::to_string_pretty(&doc).unwrap())).unwrap();
        eprintln!("pinned {} R1 crop digests -> {}", digests.len(), path.display());
        return;
    }
    let cur: Value = serde_json::from_slice(&std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e} — run with DASHGO_VISUAL_GATE_UPDATE=1 on the rig", path.display()))).unwrap();
    let mut drift = Vec::new();
    for (k, h) in digests {
        match cur["digests"][k].as_str() {
            Some(x) if x == h => {}
            Some(x) => drift.push(format!("{k}: committed {x}, now {h}")),
            None => drift.push(format!("{k}: {h} is missing from the committed pin")),
        }
    }
    assert!(drift.is_empty(), "R1 crop digests drifted (that is the point of the pin — inspect, then re-pin with DASHGO_VISUAL_GATE_UPDATE=1):\n{}", drift.join("\n"));
    eprintln!("R1 crop digests: {}/{} match the committed pin", digests.len(), digests.len());
}
// non-vacuity (§Q3.5): a deliberate layout error must trip the gate, named, in the right place
/// A table with a deliberate defect -> the substituted, Replay-rendered frame.
fn render_with(p: &Prep, table: &Value, painter: &mut Replay) -> Pixmap {
    let (text, _) = substitute(&p.sc.text, table).unwrap_or_else(|e| panic!("perturbed table rejected: {e}"));
    paint_frame(painter, &serde_json::from_str::<Value>(&text).unwrap(), p.vw, p.vh)
}
/// Union of the geometry of every item an owner's entry moves (its own box + its descendants):
/// text can overflow the border-box, and a +SHIFT_PX shift moves the *painted* extent.
fn painted_extent(sc: &FeedScene, owner: &str) -> Option<Crop> {
    let mut u = Crop::default();
    let add = |x: f64, y: f64, w: f64, h: f64, u: &mut Crop| { let c = rect_crop([x, y, w, h]); *u = if u.area() == 0 { c } else { u.union(&c) }; };
    for it in sc.v["items"].as_array().unwrap() {
        let Some(rest) = it["owner"].as_str().and_then(|o| o.strip_prefix(owner)) else { continue };
        if !rest.is_empty() && !rest.starts_with('>') && !rest.starts_with('~') && !rest.starts_with(':') { continue; }
        if let Some(r) = it["r"].as_array().filter(|a| a.len() == 4) { add(r[0].as_f64().unwrap(), r[1].as_f64().unwrap(), r[2].as_f64().unwrap(), r[3].as_f64().unwrap(), &mut u); }
        if let Some(gs) = it["g"].as_array() { for g in gs { let a = g.as_array().unwrap(); add(a[1].as_f64().unwrap(), a[2].as_f64().unwrap(), a[3].as_f64().unwrap(), a[4].as_f64().unwrap(), &mut u); } }
    }
    (!u.is_empty()).then_some(u)
}
/// The biggest LEAF box of `surf` overlapping the crop: shifting a leaf moves real structure.
fn pick_owner(p: &Prep, surf: &str, crop: Crop) -> (String, Crop) {
    let mut best: Option<(usize, String, Crop)> = None;
    for b in &p.surface(surf).boxes {
        if !is_leaf(&p.table, &b.owner) { continue; }
        let Some(c) = painted_extent(&p.sc, &b.owner) else { continue };
        if inter(c, crop).is_empty() { continue; }
        if best.as_ref().map_or(true, |(a, _, _)| c.area() > *a) { best = Some((c.area(), b.owner.clone(), c)); }
    }
    best.map(|(_, o, c)| (o, c)).unwrap_or_else(|| panic!("{surf}: no owner overlaps the crop — nothing to perturb (vacuous surface?)"))
}
/// All LEAF owner pairs on `surf` (disjoint painted extents >= 8 px apart) overlapping `crop`,
/// sorted FARTHEST apart first: a far swap puts ink where none was, what the edge gate targets.
fn swap_pairs(p: &Prep, surf: &str, crop: Crop) -> Vec<(String, String)> {
    let mut leaves: Vec<(String, Crop)> = Vec::new();
    for b in &p.surface(surf).boxes {
        if !is_leaf(&p.table, &b.owner) { continue; }
        if let Some(c) = painted_extent(&p.sc, &b.owner) { if !inter(c, crop).is_empty() { leaves.push((b.owner.clone(), c)); } }
    }
    let mut out: Vec<(f64, String, String)> = Vec::new();
    for a in 0..leaves.len() {
        for b in a + 1..leaves.len() {
            if !inter(leaves[a].1, leaves[b].1).is_empty() { continue; }
            let (ra, rb) = (get_rect(&p.table, &leaves[a].0), get_rect(&p.table, &leaves[b].0));
            let d = (0..4).map(|i| (ra[i] - rb[i]).abs()).fold(0.0f64, f64::max);
            if d >= 8.0 { out.push((d, leaves[a].0.clone(), leaves[b].0.clone())); }
        }
    }
    out.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap());
    out.into_iter().map(|(_, a, b)| (a, b)).collect()
}
fn tail(s: &str, n: usize) -> String {
    let t = s.split('>').next_back().unwrap_or(s);
    if t.chars().count() <= n { t.to_string() } else { format!("…{}", t.chars().rev().take(n - 1).collect::<String>().chars().rev().collect::<String>()) }
}
/// Vacuity (a): shift one owner per surface +SHIFT_PX px in x -> that crop must FAIL, with a
/// named violation inside that owner's bbox.
#[test]
fn t3_not_vacuous_owner_shift() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only T3 visual gate)");
        return;
    };
    let man = manifest();
    let z = Zone::load_named("America/Chicago");
    let mut painter = Replay::new(load_faces(&fdir));
    let prep = prepare_all(&man, &z, &fdir, &mut painter);
    eprintln!("\nVACUITY (a) — shift one owner per surface +{SHIFT_PX} px in x:");
    eprintln!("{:<27} {:>9}  {:<30} {:>10}  {:>4}  {}", "crop", "viewport", "owner shifted", "MAD R0-R1", "viol", "gate");
    let mut cases = 0usize;
    for e in man["crops"].as_array().unwrap() {
        let (name, rel) = (e["crop"].as_str().unwrap(), &e["scene"].as_str().unwrap()[..]);
        let surf = surface_of(name);
        let p = &prep[rel];
        let crop = crop_of_entry(e);
        let (owner, rect) = pick_owner(p, surf, crop);
        let mut table = p.table.clone();
        let mut r = get_rect(&table, &owner);
        r[0] += SHIFT_PX;
        set_rect(&mut table, &owner, r);
        let bad = render_with(p, &table, &mut painter);
        let s = p.score(crop, &bad);
        let inside = s.edges.violations.iter().filter(|x| !inter(inflate(x.bbox, 2), inflate(rect, 2)).is_empty()).count();
        eprintln!("{:<27} {:>9}  {:<30} {:>10.3}  {:>4}  {}", name, p.vp(), tail(&owner, 30), s.diff.mad, s.edges.violations.len(), if s.pass() { "PASSED (VACUOUS!)" } else { "correctly FAILS" });
        assert!(!s.pass(), "vacuity: shifting {owner} +{SHIFT_PX}px in {surf} still passes {name}");
        assert!(!s.edges.violations.is_empty(), "vacuity: no named violation for the +{SHIFT_PX}px shift of {owner} in {name}");
        assert!(inside > 0, "vacuity: no violation inside the bbox of {owner} {rect:?} in {name}");
        cases += 1;
    }
    assert_eq!(cases, 14, "one shift per covered surface x both viewports");
}
/// Vacuity (b): swap two owners' rects on a surface -> that crop must FAIL (MAD > gate, or a
/// named violation at one of the two owners' painted places).
#[test]
fn t3_not_vacuous_owner_swap() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only T3 visual gate)");
        return;
    };
    let man = manifest();
    let z = Zone::load_named("America/Chicago");
    let mut painter = Replay::new(load_faces(&fdir));
    let prep = prepare_all(&man, &z, &fdir, &mut painter);
    eprintln!("\nVACUITY (b) — swap two same-class owners' rects on one surface per scene:");
    eprintln!("{:<27} {:>9}  {:<10} {:<32} {:>10}  {:>4}  {}", "crop", "viewport", "surface", "swapped pair", "MAD R0-R1", "viol", "gate");
    let mut cases = 0usize;
    for e in man["crops"].as_array().unwrap() {
        let (name, rel) = (e["crop"].as_str().unwrap(), &e["scene"].as_str().unwrap()[..]);
        let surf = surface_of(name);
        if surf == "chips" || surf == "sidebar" { continue; } // one swap per scene shape is the point
        let p = &prep[rel];
        let crop = crop_of_entry(e);
        let mut won: Option<(String, String, edges::CropScore)> = None;
        for (ka, kb) in swap_pairs(p, surf, crop) {
            let (ea, eb) = (painted_extent(&p.sc, &ka).expect("a paints"), painted_extent(&p.sc, &kb).expect("b paints"));
            let mut table = p.table.clone();
            let (ga, gb) = (get_rect(&table, &ka), get_rect(&table, &kb));
            set_rect(&mut table, &ka, gb);
            set_rect(&mut table, &kb, ga);
            let bad = render_with(p, &table, &mut painter);
            let s = p.score(crop, &bad);
            let at = |c: Crop| s.edges.violations.iter().any(|x| !inter(inflate(x.bbox, 2), inflate(c, 2)).is_empty());
            if !s.pass() && ((!s.edges.violations.is_empty() && (at(ea) || at(eb))) || !s.mad_pass()) { won = Some((ka, kb, s)); break; }
        }
        let (ka, kb, s) = won.unwrap_or_else(|| panic!("{surf}: NO leaf-rect swap in {name} trips the gate — the gate is vacuous for this surface"));
        eprintln!("{:<27} {:>9}  {:<10} {:<32} {:>10.3}  {:>4}  {}", name, p.vp(), surf, format!("{} <-> {}", tail(&ka, 15), tail(&kb, 15)), s.diff.mad, s.edges.violations.len(), "correctly FAILS");
        cases += 1;
    }
    assert!(cases >= 4, "expected a swap case per non-dash-split surface x viewport, got {cases}");
}
