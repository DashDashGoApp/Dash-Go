#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! T5 gate — the dashboard WITH the Lists dock (`#listsdock`) vs the committed WebKit capture.
//!
//! Ground truth: `fixtures/visual/scenes/dock_1920x1080.json` (capture unit `dock`, payload
//! `payload/dock.json`, 1920x1080 `profile-lite`, WebKitGTK 2.52.6). The unit turns the dock on
//! through the app's own `dashboardListsDockSetEnabled` with a synthetic summary (three lists,
//! five open tasks), so the in-flow THIRD app grid row is real: the calendar column and the
//! sidebar both shrink, the compliment lane moves up, and `#listsdock` paints its head.
//!
//! Two joins, both by owner key:
//! * **new items** — every captured item under `section#listsdock` (the dock's own box, head,
//!   title/count runs, ticker pill + its two copies, toggle), joined ABSOLUTELY within 1 px per
//!   edge / 1.5 px per text origin;
//! * **moved items** — every item whose rect (or first-glyph origin) differs between
//!   `dash_1920x1080.json` and the dock capture, joined on its DELTA (`dock - dash`) within 1 px.
//!   That is the region set the new grid row re-lays out — `#app`, `#calwrap`, `#calhead`, the
//!   week rows, `#sidebar`/`#agenda`/`#weather`, the compliment lane — and using the delta keeps
//!   the gate about the DOCK: a region that is 1.19 px off in the default build too (the `#wxnow`
//!   pills) still has to MOVE by exactly what the capture moved it.
//!
//! `::after` owners are excluded: the calendar fade, the agenda/14-day `mask-image` and the
//! scrollbar overlays are the compositor's fade layer (`scene.fades`, gated by
//! `tests/scene_fades.rs`), not display-list items.
//!
//! The owner-key normalization: the capture's `#app` carries the runtime class
//! `lists-dock-visible` (the JS toggles it, `lists-dock.js:100-105`), so every captured descendant
//! path carries `div.lists-dock-visible#app[4]`. The builder keys `#app` by its STATIC class list
//! (`div#app[4]`) exactly as every other section does — the gate strips the runtime token and
//! asserts the capture really carries it (witnessed, not assumed).
//!
//! The second test pins the other half of the contract: with the dock DISABLED (the shipped
//! default, `todo.dashboardDock: false`, `lists-dock.js:5`) the whole scene is item-identical to
//! `build_dashboard`, and its fold matches the witness `tests/geom_prefs.rs` pins — the dock
//! cannot move a byte when it is off.
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard, build_dashboard_docked, data_from_payload, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

/// Captured items this gate does NOT join yet, with their cause. A row that starts PASSING fails
/// the gate — these are open defects, not permissions.
const KNOWN_OPEN: &[(&str, &str)] = &[(
    "listsdock-ticker-copy[1]",
    "copy[1].x = copy[0].x + the first copy's MEASURED width + its 62 px padding — that LAYOUT rule \
     is ported (`listsdock::copy_advance` sizes the copy with the hinted per-glyph advance WebKit \
     lays these runs out with, 1192.5 px of TEXT reported by WebKit). The residual is the RUN's \
     advance itself: T2's shaped total for this 174-char mixed-weight run is 1187.4 px, 5.06 px \
     short (-0.42 %, 0.03 px/char — the aggregate of per-glyph hinting/kerning quantization, not a \
     dock rule). It is length-dependent: the 118-char `dockexp` text joins to within 1 px on the \
     same rule. copy[0], the text itself and every other dock item join.",
    // F3 CLOSED the `span#sun` entry: the two `#sunrise`/`#sunset` runs are built now
    // (`data::sunfmt` + `layout::chromepill`) and join this gate, so they are no longer known-open.
)];

const RUNTIME_CLASS: &str = "div.lists-dock-visible#app[4]";
const STATIC_APP: &str = "div#app[4]";
const DOCK_ROOT: &str = "section#listsdock[2]";

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as geom_prefs)");
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}

fn norm(o: &str) -> String { o.replace(RUNTIME_CLASS, STATIC_APP) }

/// The full-height app-shell chrome, from the DEFAULT dash capture — the device's
/// `kiosk::scene::chrome_for` computes exactly this before the dock trims it, so driving the
/// builder from it is what proves the trim arithmetic (not the capture's already-trimmed rects).
fn chrome() -> CalChrome {
    let fs = FeedScene::load(fix("scenes/dash_1920x1080.json").to_str().unwrap());
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] }
}

/// The dashboard build with the dock summary `dock` (`None` = dock off).
fn build(rp: &mut Replay, dock: Option<&Value>) -> Scene {
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let payload = json(&fix("payload/dash.json"));
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let z = Zone::load_named("America/Chicago");
    build_dashboard_docked(&data, &seam, (1920.0, 1080.0), "lite", &clock, &z, &chrome(), &table, rp, dock).scene
}

fn docksummary() -> Value { json(&fix("payload/dock.json"))["summary"].clone() }

type Rect = [f64; 4];
type Map = HashMap<String, Rect>;
type TextMap = HashMap<String, (String, f32, f32)>;

fn built_map(sc: &Scene) -> Map {
    dashgo_kiosk::scene_build::box_items(sc).into_iter().map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect()
}
fn text_map(sc: &Scene) -> TextMap {
    dashgo_kiosk::scene_build::text_runs(sc).into_iter().map(|(o, s, x, y)| (o, (s, x, y))).collect()
}

/// The wrap-tolerant index: `#wx14`'s runs are keyed WITHOUT the `~tN` line suffix (a wrapped
/// day label paints two runs under one key), while `scene_dump.js` emits one `~tN` item per DOM
/// text node. Joining a node's line runs with a space and taking the first origin is the same
/// rule `tests/popup_event_capture.rs` uses.
fn base_map(sc: &Scene) -> TextMap {
    let mut out: TextMap = TextMap::new();
    let mut lines: HashMap<String, Vec<(String, f32, f32)>> = HashMap::new();
    for (o, s, x, y) in dashgo_kiosk::scene_build::text_runs(sc) {
        let base = match o.rsplit_once("~t") {
            Some((b, n)) if n.chars().all(|c| c.is_ascii_digit()) => b.to_string(),
            _ => o.clone(),
        };
        let e = lines.entry(base.clone()).or_default();
        e.push((s, x, y));
        let first = &e[0];
        let joined = e.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>().join(" ");
        out.insert(base, (joined, first.1, first.2));
    }
    out
}

/// `white-space:normal` rendering: every whitespace run paints one space.
fn norm_ws(s: &str) -> String { s.split_whitespace().collect::<Vec<_>>().join(" ") }

fn known(o: &str) -> bool { KNOWN_OPEN.iter().any(|(k, _)| o.contains(k)) }
fn skip(o: &str) -> bool { o.contains("::") }

/// A capture's items as `(boxes, text origins)`, keyed by NORMALIZED owner.
fn cap_items(cap: &Value) -> (Map, HashMap<String, (f64, f64)>) {
    let mut boxes = Map::new();
    let mut texts = HashMap::new();
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str().map(norm) else { continue };
        if skip(&o) { continue; }
        match it["k"].as_str() {
            Some("b") => {
                let r = it["r"].as_array().unwrap();
                boxes.insert(o, [r[0].as_f64().unwrap(), r[1].as_f64().unwrap(), r[2].as_f64().unwrap(), r[3].as_f64().unwrap()]);
            }
            Some("t") => {
                let g = it["g"].as_array().and_then(|g| g.first()).expect("glyph run");
                texts.insert(o, (g[1].as_f64().unwrap(), g[2].as_f64().unwrap()));
            }
            _ => {}
        }
    }
    (boxes, texts)
}

fn worst(a: Rect, b: Rect) -> f64 { (0..4).map(|i| (a[i] - b[i]).abs()).fold(0.0f64, f64::max) }
fn delta(a: Rect, b: Rect) -> Rect { [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]] }

#[test]
fn dock_matches_the_capture() {
    let rp = replay();
    let dock = docksummary();
    assert_eq!(dock["totalOpenCount"], serde_json::json!(6), "the payload's open count is the painted count");
    let off = build(&mut rp.borrow_mut(), None);
    let on = build(&mut rp.borrow_mut(), Some(&dock));
    let built = built_map(&on);
    let texts = text_map(&on);
    let bases = base_map(&on);
    let bases_off = base_map(&off);
    let texts_off = text_map(&off);
    let built_off = built_map(&off);

    // OT5-3: the 1920x1080 witness is the BALANCED twin.
    let cap = json(&fix("scenes/dock_1920x1080_base.json"));
    // ... and its comparison partner is the same-tier dash frame.
    let dash = json(&fix("scenes/dash_1920x1080_base.json"));
    assert!(cap["items"].as_array().unwrap().iter().any(|i| i["owner"].as_str().map(|o| o.contains(RUNTIME_CLASS)).unwrap_or(false)),
        "the dock capture must carry `lists-dock-visible` on #app");
    assert!(!dash["items"].as_array().unwrap().iter().any(|i| i["owner"].as_str().map(|o| o.contains(RUNTIME_CLASS)).unwrap_or(false)),
        "the default dash capture must NOT carry the runtime class");
    let (cb, ct) = cap_items(&cap);
    let (db, dt) = cap_items(&dash);

    // --- boxes ------------------------------------------------------------------------------
    let (mut new_hit, mut new_all, mut mv_hit, mut mv_all) = (0usize, 0usize, 0usize, 0usize);
    let (mut known_hits, mut worst_new, mut worst_delta) = (0usize, 0.0f64, 0.0f64);
    let mut misses: Vec<String> = Vec::new();
    let mut passing_known: Vec<&'static str> = Vec::new();
    for (o, c) in &cb {
        let in_dock = o.contains(DOCK_ROOT);
        let moved = db.get(o).map(|d| worst(*d, *c) > 0.01).unwrap_or(false);
        if !in_dock && !moved { continue }
        let verdict = match built.get(o) {
            Some(b) if in_dock => {
                new_all += 1;
                let d = worst(*b, *c);
                Some((d <= 1.0, d, format!("{o}: webkit {c:?} vs built {b:?}")))
            }
            Some(b) if moved => {
                mv_all += 1;
                let bd = built_off.get(o).map(|x| delta(*b, *x)).unwrap_or([f64::NAN; 4]);
                let cd = delta(*c, db[o]);
                let d = worst(bd, cd);
                Some((d <= 1.0, d, format!("{o}: webkit {c:?} (delta {cd:?}) vs built {b:?} (delta {bd:?})")))
            }
            _ => None,
        };
        match verdict {
            Some((true, d, _)) => {
                if in_dock { new_hit += 1; worst_new = worst_new.max(d); } else { mv_hit += 1; worst_delta = worst_delta.max(d); }
                if let Some((k, _)) = KNOWN_OPEN.iter().find(|(k, _)| o.contains(k)) { passing_known.push(k); }
            }
            bad => {
                let msg = match bad {
                    Some((_, _, m)) => m,
                    _ => format!("{o}: webkit {c:?} vs NOT BUILT"),
                };
                if known(o) { known_hits += 1; println!("KNOWN_OPEN box miss: {msg}"); } else { misses.push(msg); }
            }
        }
    }
    println!("dock: NEW boxes {new_hit}/{new_all} (worst {worst_new:.3} px); MOVED boxes {mv_hit}/{mv_all} (worst delta {worst_delta:.3} px); +{known_hits} known-open");
    assert!(new_all >= 4, "only {new_all} captured #listsdock boxes — join vacuous (section, head, ticker, toggle)");
    assert!(mv_all >= 8, "only {mv_all} captured boxes moved — the grid row did not re-lay the dashboard");
    assert!(misses.is_empty(), "dock: box join misses:\n{}", misses.join("\n"));
    assert_eq!(new_hit + mv_hit + known_hits, new_all + mv_all, "dock: box join incomplete");

    // --- text -------------------------------------------------------------------------------
    let (mut tn_all, mut tm_all, mut tn_hit, mut tm_hit, mut kt, mut worst_t) = (0usize, 0usize, 0usize, 0usize, 0usize, 0.0f64);
    let mut tmiss: Vec<String> = Vec::new();
    for (o, (cx, cy)) in &ct {
        let in_dock = o.contains(DOCK_ROOT);
        let moved = dt.get(o).map(|d| (*cx - d.0).abs() > 0.01 || (*cy - d.1).abs() > 0.01).unwrap_or(false);
        if !in_dock && !moved { continue }
        let want = cap["items"].as_array().unwrap().iter().find(|i| i["owner"].as_str().map(|x| norm(x) == *o).unwrap_or(false) && i["k"].as_str() == Some("t")).map(|i| i["s"].as_str().unwrap_or("").to_string()).unwrap_or_default();
        // The builder keys `#wx14` runs without the `~tN` line suffix: fall back to the
        // wrap-tolerant index for those nodes.
        let base = match o.rsplit_once("~t") {
            Some((b, n)) if n.chars().all(|c| c.is_ascii_digit()) => b.to_string(),
            _ => o.clone(),
        };
        let hit = texts.get(o).map(|(s, x, y)| (s.clone(), *x, *y)).or_else(|| bases.get(&base).cloned());
        match hit {
            Some((s, bx, by)) => {
                // A MOVED run joins on its DELTA only (pre-existing string/measure gaps belong to
                // the default-scene gates; this gate owns what the dock MOVED). A dock-owned run
                // joins absolutely, string included.
                let ok = if in_dock {
                    let d = ((bx as f64) - cx).abs().max((by as f64) - cy);
                    tn_all += 1;
                    if norm_ws(&s) == norm_ws(&want) && d <= 1.5 { tn_hit += 1; worst_t = worst_t.max(d); true } else { false }
                } else {
                    let (ox, oy) = texts_off.get(o).map(|(_, x, y)| (*x, *y)).or_else(|| bases_off.get(&base).map(|(_, x, y)| (*x, *y))).unwrap_or((bx, by));
                    let bd = ((bx as f64 - ox as f64), (by as f64 - oy as f64));
                    let cd = (cx - dt.get(o).map(|d| d.0).unwrap_or(*cx), cy - dt.get(o).map(|d| d.1).unwrap_or(*cy));
                    let d = (bd.0 - cd.0).abs().max((bd.1 - cd.1).abs());
                    tm_all += 1;
                    if d <= 1.0 { tm_hit += 1; worst_t = worst_t.max(d); true } else { false }
                };
                if ok {
                    if let Some((k, _)) = KNOWN_OPEN.iter().find(|(k, _)| o.contains(k)) { passing_known.push(k); }
                } else if known(o) { kt += 1; println!("KNOWN_OPEN text miss {o}: webkit {want:?}@({cx},{cy}) vs built {s:?}@({bx},{by})"); }
                else { tmiss.push(format!("{o}: webkit {want:?}@({cx}, {cy}) vs built {s:?}@({bx}, {by})")); }
            }
            None => {
                if known(o) { kt += 1; println!("KNOWN_OPEN text miss {o}: not built"); }
                else { tmiss.push(format!("{o}: webkit {want:?} NOT BUILT")); }
            }
        }
    }
    println!("dock: text {}/{} (dock) + {}/{} (moved) joined, worst origin delta {worst_t:.3} px, +{kt} known-open", tn_hit, tn_all, tm_hit, tm_all);
    assert!(tn_all >= 4, "only {tn_all} captured #listsdock text runs — text join vacuous");
    assert!(tmiss.is_empty(), "dock: text join misses:\n{}", tmiss.join("\n"));
    assert!(passing_known.is_empty(), "KNOWN_OPEN rows now pass, remove them: {passing_known:?}");

    // The dock itself: the joined ticker text, the toggle label, and BOTH marquee copies.
    assert!(texts.values().any(|(s, _, _)| s.contains("Home Chores · Water the plants")), "joined ticker text is painted");
    assert!(!texts.values().any(|(s, _, _)| s.contains("Clean the filter")), "a COMPLETED task never reaches the ticker");
    assert!(texts.values().any(|(s, _, _)| s == "Lists"));
    assert!(texts.values().any(|(s, _, _)| s == "6 open"));
    assert!(texts.values().any(|(s, _, _)| s == "View items"));
    assert_eq!(texts.keys().filter(|k| k.contains("listsdock-ticker-copy")).count(), 2, "the ticker has TWO aria-hidden copies");

    // Mutation: a 2 px shift of every built item must break the join (geometry is load-bearing).
    let mut shifted = 0;
    for (o, c) in &cb {
        if let Some(b) = built.get(o) {
            let b2 = [b[0], b[1] + 2.0, b[2], b[3]];
            if worst(b2, *c) > 1.0 { shifted += 1; }
        }
    }
    println!("dock: 2 px shift mutation rejected ({shifted} of {} in scope)", cb.len());
    assert!(shifted >= 12, "a 2 px shift did not fail the gate ({shifted} misses)");
}

/// The default (dock off) scene is untouched: `build_dashboard` and the docked entry point with
/// `None` produce the SAME item hashes, the same item count, and the witness fold
/// `tests/geom_prefs.rs` pins for the pre-dock build (F3: 628 items, fold 7b2651d2638719c1).
#[test]
fn dock_off_is_byte_identical() {
    let rp = replay();
    let plain = {
        let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
        let payload = json(&fix("payload/dash.json"));
        let data = data_from_payload(&payload);
        let seam = DashScene::from_payload(&payload);
        let clock = seam.clock(true);
        let z = Zone::load_named("America/Chicago");
        build_dashboard(&data, &seam, (1920.0, 1080.0), "lite", &clock, &z, &chrome(), &table, &mut rp.borrow_mut()).scene
    };
    let none = build(&mut rp.borrow_mut(), None);
    let empty = build(&mut rp.borrow_mut(), Some(&json(&fix("payload/dock.json"))["empty"].clone()));
    let ident = |s: &Scene| {
        let mut h: u64 = 1469598103934665603;
        let mut v = s.items.iter().map(|i| i.hash).collect::<Vec<_>>();
        v.push(0); // length sentinel
        for x in &v { h = (h ^ *x).wrapping_mul(1099511628211); }
        v
    };
    assert_eq!(ident(&plain), ident(&none), "dock=None must not move one item");
    assert_eq!(plain.items.len(), 626, "the pre-dock scene's item count (F3 adds the two #sun runs)");
    let fold = |s: &Scene| s.items.iter().fold(1469598103934665603u64, |h, it| (h ^ it.hash).wrapping_mul(1099511628211));
    println!("dock off: items {} fold {:016x}", plain.items.len(), fold(&plain));
    // D52 Q16/Q17/Q18 (FX80): 0xe6ff20d7be90cb49 -> 0x40b7ae45ff8e4e8b (one-line day labels + the
    // fixed 24-hour `.at` column; see tests/geom_prefs.rs for the full old -> new note).
    // OT5-1 (D52 base flip): re-pinned with tests/geom_prefs.rs (paint-only, 638 items).
    // Soak fixround P1 (2026-12-08): hum-row text fix moves the geom_prefs witness — delta
    // evidence in tests/geom_prefs.rs (counts unchanged; only the `div.meta[2]>span.sub[1]`
    // item moves). 0x94de_673f_a3cd_f6d1 -> 0x9fda_7bfa_7701_39ea.
    // 2.1.2 re-pin: clamped agenda titles, delta evidence in tests/geom_prefs.rs.
    assert_eq!(fold(&plain), 0x2c62_1c4d_bde6_7925u64, "the geom_prefs witness fold (F3: +2 #sun runs)");
    // An empty summary (what the app stores on a failed fetch, `lists-dock.js:225-228`) paints nothing.
    assert_eq!(ident(&plain), ident(&empty), "an empty dock summary must not move one item");
}
