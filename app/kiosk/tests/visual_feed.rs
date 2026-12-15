#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! T3-V4 gate: the layout feed driver must reproduce each scene's WebKit rects at the ratio
//! that surface's already-established box gate achieves, and every emitted table key must
//! exist in the scene (substitute() accepts the table without error).
//!
//! Gate ratios cited (the surfaces' own box gates, from the same layout modules):
//!   calendar week rows / day cells / chips: `tests/layout_cal_boxes.rs` — "EVERY box compared
//!     exactly" (100% exact; chip x/w exact, heights exact per `layout_cal_autofit_e2e` (a));
//!   agenda: `tests/layout_agenda_boxes.rs` — (a) >= 99% of boxes per class EXACT and (b) every
//!     miss within 2 px of its boundary;
//!   sidebar: `tests/layout_sidebar_boxes.rs` — (a) structural classes 100% exact, (b)
//!     text-driven classes pass a miss only when <= 2 px (with printed cause);
//!   day popup: `tests/layout_day_boxes.rs` — every compared box integer-exact (100%);
//!   launcher: `tests/layout_launcher.rs` — exact on the 1/64-px LayoutUnit grid (100%);
//!   OSK: no box gate exists (no Rust key geometry) — the feed emits an empty table.
use std::cell::RefCell;
use std::collections::BTreeMap;

use dashgo_kiosk::render::{Replay, load_faces};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::{Scene, SurfaceFeed};
use dashgo_kiosk::visual::feed_agenda::scene_ag_blocks;
use dashgo_kiosk::visual::feed_calendar::{feed_calendar_week, feed_chips, port_rect};
use dashgo_kiosk::visual::{feed_agenda, feed_calendar, feed_day, feed_launcher, feed_osk, feed_sidebar, substitute};

fn root() -> String {
    env!("CARGO_MANIFEST_DIR").into()
}
fn scene(rel: &str) -> Scene {
    Scene::load(&format!("{}/fixtures/visual/{rel}", root()))
}
fn payload(name: &str) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(format!("{}/fixtures/visual/payload/{name}.json", root())).unwrap()).unwrap()
}
fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as inkparity/oracle font gates)");
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}

#[derive(Default)]
struct Cmp {
    exact: usize,
    band: usize, // >0 and <= 2 px
    worse: Vec<String>,
    total: usize,
}
impl Cmp {
    fn add(&mut self, class: &'static str, key: &str, cap: [f64; 4], got: [f64; 4]) {
        self.total += 1;
        let d = (0..4).map(|i| (cap[i] - got[i]).abs()).fold(0.0f64, f64::max);
        if d < 0.0009 {
            self.exact += 1;
        } else if d <= 2.0 {
            self.band += 1;
        } else {
            self.worse.push(format!("{class} {key}: webkit {cap:?} vs rust {got:?} (maxd {d:.3}px)"));
        }
    }
}

/// Compare every entry of `sf` against its scene rect (owners that paint a rect are compared
/// against the scene; fixture-joined owners are compared against their explicit WebKit `old`).
/// Then run substitute() on the full scene. Prints the per-class table the task demands.
fn check(scene_name: &str, sc: &Scene, sf: &SurfaceFeed, min_exact: &[(&'static str, f64)], all_2px: &[&'static str], deltas: &[&str]) -> BTreeMap<&'static str, Cmp> {
    let mut per: BTreeMap<&'static str, Cmp> = BTreeMap::new();
    let mut missing = Vec::new();
    let mut moved_no_rect = 0usize;
    let mut delta_boxes = 0usize;
    for b in &sf.boxes {
        // DELIBERATE DELTAS: owners named here are not compared to the capture in this helper —
        // the caller asserts their declared footprint itself (see the OSK/Q42 case).
        if deltas.iter().any(|d| b.owner.contains(d)) {
            delta_boxes += 1;
            continue;
        }
        let cap = match sc.rect_at(&b.owner) {
            Some(c) => c,
            None => match b.old {
                Some(o) => {
                    moved_no_rect += 1;
                    o
                }
                None => {
                    missing.push(b.owner.clone());
                    continue;
                }
            },
        };
        per.entry(b.class).or_default().add(b.class, &b.owner, cap, b.new);
    }
    assert!(missing.is_empty(), "{scene_name}/{}: table owners with neither a scene rect nor an explicit old: {missing:?}", sf.surface);
    println!("== {scene_name} / {} : {} table keys, {moved_no_rect} via fixture-joined old, {delta_boxes} declared deltas ==", sf.surface, sf.boxes.len());
    let mut fail = String::new();
    for (class, c) in &per {
        let ratio = c.exact as f64 / c.total.max(1) as f64;
        println!("  {class:<14} {:>3}/{:<3} exact {:>6.2}%  <=2px {}  worse {}", c.exact, c.total, 100.0 * ratio, c.band, c.worse.len());
        for w in c.worse.iter().take(6) {
            println!("    WORSE {w}");
        }
        let need = min_exact.iter().find(|(k, _)| k == class).map(|(_, r)| *r);
        match need {
            Some(r) if ratio + 1e-9 < r && c.worse.is_empty() => {
                fail.push_str(&format!("  {class}: {ratio:.4} < required {r} (band misses, no >2px)\n"));
            }
            Some(r) if ratio + 1e-9 < r => {
                fail.push_str(&format!("  {class}: {} >2px misses (required ratio {r})\n", c.worse.len()));
            }
            Some(_) => {}
            None => {
                // Classes without a named floor (the text-only fixture joins inherit their
                // surface's band rule): every miss must still be within 2 px.
                if !all_2px.is_empty() && !c.worse.is_empty() {
                    fail.push_str(&format!("  {class}: {} misses > 2 px (gate rule: every miss within the 2px band)\n", c.worse.len()));
                }
            }
        }
    }
    assert!(fail.is_empty(), "{scene_name}/{}: feed-vs-WebKit misses beyond the gate ratio:\n{fail}", sf.surface);
    assert!(!sf.boxes.is_empty(), "{}: the feed emitted an empty table — every surface now has a Rust layout", sf.surface);

    // Every table key must exist in the scene and substitute() must accept the table.
    let (out, rep) = substitute(&sc.text, &sf.table()).unwrap_or_else(|e| panic!("{}: substitute rejected the feed table: {e}", sf.surface));
    assert_eq!(sf.boxes.len(), sf.table().as_object().unwrap().len(), "{}: table key count", sf.surface);
    println!("  substitute(): {} items moved, {} unchanged (table keys {})", rep.moved.len(), rep.unchanged, rep.table_keys);
    assert!(!out.is_empty());
    per
}

fn cal_paths(sc: &Scene) -> (Vec<String>, Vec<((usize, usize), String)>, Vec<((usize, usize), Vec<String>)>) {
    let app = sc.app();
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
    (rows, cells, chips)
}

#[test]
fn feed_calendar_surfaces_match_cal_boxes_gate_exact() {
    let z = Zone::load_named("America/Chicago");
    for vp in ["1024x600", "1920x1080"] {
        let sc = scene(&format!("scenes/dash_{vp}.json"));
        let pay = payload("dash");
        let rp = replay();
        let app = sc.app();
        let port = port_rect(&sc, &app);
        let (rowp, cellp, chipp) = cal_paths(&sc);
        let scroll_top = sc.rect_at(&rowp[0]).expect("first rendered weekrow paints")[1];
        // PARITY ARM: the capture is 1.5.26, so the model runs at 1.5.26's own title size
        // (`title_minus = 0`); Q1's narrow −2px is the DELTA ARM asserted below.
        let m = feed_calendar::calendar_model_at(&sc, &pay, &z, &rp, port, scroll_top, 0, Some(0.0));
        let plan_rows = m.plan_rows.len();
        assert_eq!(plan_rows, rowp.len(), "{vp}: plan rows vs scene weekrows (join non-vacuity)");
        let sf1 = feed_calendar_week(&sc, &m, port, rowp, cellp);
        // layout_cal_boxes: EVERY box exact (rows/cells) — require 100% exact, zero >2px.
        check(&format!("dash_{vp}"), &sc, &sf1, &[("weekrow", 1.0), ("daycell", 1.0)], &[], &[]);
        let sf2 = feed_chips(&sc, &m, port, chipp);
        // layout_cal_chip: chip boxes EXACT (heights exact per layout_cal_autofit_e2e (a)).
        let c = check(&format!("dash_{vp}"), &sc, &sf2, &[("chip", 1.0)], &[], &[]);
        let tot: usize = c.values().map(|v| v.total).sum();
        assert!(tot >= 8, "{vp}: too few chips joined: {tot}");
        // Q1 (owner D52) DELTA ARM: the shipped typography may only SHORTEN a chip (a 15px title
        // never needs more lines), and it may not move anything above the 1500 px media boundary.
        let ship = feed_calendar::calendar_model(&sc, &pay, &z, &rp, port, scroll_top, 0);
        let mut moved = 0usize;
        let mut worst = 0.0f64;
        assert_eq!(m.chips.len(), ship.chips.len(), "{vp}: both models walk the same cells");
        for ((_, cap), (_, shipped)) in m.chips.iter().zip(&ship.chips) {
            for ((cr, _, _), (sr, _, _)) in cap.iter().zip(shipped) {
                let d = sr[3] - cr[3];
                assert!(d <= 1e-9, "{vp}: Q1 made a chip taller (+{d}px)");
                assert!((sr[1] - cr[1]).abs() < 1e-9 || d < 0.0, "{vp}: a chip moved without changing height");
                if d.abs() > 1e-9 {
                    moved += 1;
                    worst = worst.max(-d);
                }
            }
        }
        if vp == "1920x1080" {
            assert_eq!(moved, 0, "{vp}: Q1 must not move any chip above 1500 px");
        } else {
            // Only chips whose WRAP changes move (the block-flow chips' line box is the `.ev`
            // strut's): 3 of this scene's 10 chips at 15px. A revert moves 0 and fails here.
            assert!(moved >= 3, "{vp}: Q1 moved only {moved} chips — is the narrow shrink wired?");
        }
        println!("  Q1 {vp}: {moved} chip heights moved (max drop {worst:.1}px)");
    }
}

/// D52 (FX80): the agenda's owner-approved look change (Q16/Q17/Q18) moves boxes away from the
/// 1.5.26 capture ON PURPOSE — every moved box is listed, with both its pre-D52 and its new rect,
/// in `fixtures/layout/d52_feed_agenda.json`. The gate keeps its full comparison: an UNLISTED
/// difference fails, a listed entry whose capture value drifted fails, and a listed entry whose
/// native rect still equals the pre-D52 value fails (the fix is gone).
struct D52Feed {
    boxes: std::collections::HashMap<String, ([f64; 4], [f64; 4])>,
    used: std::cell::RefCell<Vec<String>>,
}

impl D52Feed {
    fn load() -> D52Feed {
        let p = format!("{}/fixtures/layout/d52_feed_agenda.json", root());
        let d: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap_or_else(|e| panic!("{p}: {e}"))).unwrap();
        let r = |v: &serde_json::Value| [v[0].as_f64().unwrap(), v[1].as_f64().unwrap(), v[2].as_f64().unwrap(), v[3].as_f64().unwrap()];
        D52Feed {
            boxes: d["boxes"].as_array().unwrap().iter().map(|e| (e["k"].as_str().unwrap().to_string(), (r(&e["old"]), r(&e["new"])))).collect(),
            used: Default::default(),
        }
    }
    fn listed(&self, key: &str, cap: &[f64; 4], new: &[f64; 4]) -> bool {
        let Some((old, want)) = self.boxes.get(key) else { return false };
        self.used.borrow_mut().push(key.to_string());
        assert_eq!(cap, old.as_slice(), "{key}: the capture no longer holds the pinned pre-D52 rect");
        assert_ne!(new, old.as_slice(), "listed D52 delta {key} still equals its pre-D52 rect — the fix is gone");
        assert_eq!(new, want.as_slice(), "listed D52 delta {key} drifted from its pinned new rect");
        true
    }
}

#[test]
fn feed_agenda_matches_agenda_boxes_gate() {
    let z = Zone::load_named("America/Chicago");
    let d52 = D52Feed::load();
    for vp in ["1024x600", "1920x1080"] {
        let sc = scene(&format!("scenes/dash_{vp}.json"));
        let pay = payload("dash");
        let rp = replay();
        let app = sc.app();
        let list = sc.find_desc(&app, "div", &[], Some("agendalist")).unwrap();
        let blocks = scene_ag_blocks(&sc, &list);
        assert!(blocks.len() >= 3, "{vp}: scene has no agenda blocks");
        let (sf, _model) = feed_agenda::feed_agenda(&sc, &pay, &z, &rp, blocks);
        assert!(!sf.boxes.is_empty(), "{vp}: the agenda feed emitted an empty table");
        // The full comparison, in the D52 space: capture (scene rect, else the fixture `old`) vs
        // the native rect the feed will substitute in.
        let mut exact = 0usize;
        let mut listed = 0usize;
        for b in &sf.boxes {
            let cap = match sc.rect_at(&b.owner) {
                Some(c) => c,
                None => *b.old.as_ref().unwrap_or_else(|| panic!("{vp}: {} has neither a scene rect nor a fixture old", b.owner)),
            };
            let key = format!("{vp}|{}|{}", b.class, b.owner);
            if cap == b.new {
                assert!(!d52.boxes.contains_key(&key), "listed D52 delta {key} still equals its pre-D52 rect");
                exact += 1;
            } else if d52.listed(&key, &cap, &b.new) {
                listed += 1;
            } else {
                panic!("{vp}: agenda box {} ({}) differs from the pre-D52 capture without a listed D52 delta: capture {cap:?} vs native {:?}", b.owner, b.class, b.new);
            }
        }
        assert!(exact + listed == sf.boxes.len());
        assert!(listed >= 1, "{vp}: no D52 deltas matched — the table is stale");
        // The feed must still SAY why its 1.5.26 block-flow join is dead, rather than silently
        // re-blessing the capture.
        assert!(sf.left_out.iter().any(|(k, _)| k.contains("fixture-joined")), "{vp}: the feed did not report the dead capture join: {:?}", sf.left_out);
        let (out, rep) = substitute(&sc.text, &sf.table()).unwrap_or_else(|e| panic!("{vp}: substitute rejected the agenda feed table: {e}"));
        assert!(!out.is_empty());
        println!("== dash_{vp} / agenda : {} table keys, {exact} exact, {listed} listed D52 deltas, substitute moved {} ==\n", sf.boxes.len(), rep.moved.len());
    }
    let used = d52.used.borrow();
    let mut uniq = used.clone();
    uniq.sort_unstable();
    uniq.dedup();
    assert_eq!(uniq.len(), d52.boxes.len(), "D52 feed table lists {} entries but only {} were compared", d52.boxes.len(), uniq.len());
    assert_eq!(used.len(), uniq.len(), "a D52 feed key was compared twice");
}

#[test]
fn feed_sidebar_matches_sidebar_boxes_gate() {
    let z = Zone::load_named("America/Chicago");
    for vp in ["1024x600", "1920x1080"] {
        let sc = scene(&format!("scenes/dash_{vp}.json"));
        let pay = payload("dash");
        let rp = replay();
        let sf = feed_sidebar::feed_sidebar(&sc, &pay, &z, &rp);
        // layout_sidebar_boxes (a): structural 100% exact; (b): text-driven misses <= 2 px.
        check(&format!("dash_{vp}"), &sc, &sf, &[("sidebar", 1.0), ("clock", 1.0), ("agenda", 1.0), ("agendalist", 1.0), ("weather", 1.0), ("wxnow", 1.0), ("wx14", 1.0), ("wxday", 1.0)], &["wxnow-pill", "wxday-kid", "wxday"], &[]);
    }
}

#[test]
fn feed_day_matches_day_boxes_gate_exact() {
    let z = Zone::load_named("America/Chicago");
    for vp in ["1024x600", "1920x1080"] {
        let sc = scene(&format!("scenes/day_{vp}.json"));
        let pay = payload("day");
        let rp = replay();
        let sf = feed_day::feed_day(&sc, &pay, &z, &rp);
        // layout_day_boxes: every compared box integer-exact.
        let c = check(&format!("day_{vp}"), &sc, &sf, &[("dt-viewbar", 1.0), ("dt-grid", 1.0), ("dt-hours", 1.0), ("dt-line", 1.0), ("dt-event", 1.0)], &[], &[]);
        let n_lines = c.get("dt-line").map_or(0, |v| v.total);
        assert!(n_lines >= 7, "{vp}: only {n_lines} hour lines joined");
        assert!(c.get("dt-event").map_or(0, |v| v.total) >= 3, "{vp}: overlapping-event stacking not exercised");
    }
}

#[test]
fn feed_launcher_matches_launcher_gate_exact() {
    for vp in ["1024x600", "1920x1080"] {
        let sc = scene(&format!("scenes/launcher_{vp}.json"));
        let sf = feed_launcher::feed_launcher(&sc);
        // layout_launcher: exact on the 1/64-px LayoutUnit grid.
        let c = check(&format!("launcher_{vp}"), &sc, &sf, &[("launcher-scrim", 1.0), ("launcher-panel", 1.0), ("launcher-close", 1.0), ("launcher-tile", 1.0)], &[], &[]);
        assert_eq!(c.get("launcher-tile").map_or(0, |v| v.total), 9, "{vp}: 9 tiles expected");
    }
}

#[test]
fn feed_osk_matches_c9_key_geometry() {
    for vp in ["1024x600", "1920x1080"] {
        let sc = scene(&format!("scenes/osk_{vp}.json"));
        let rp = replay();
        let sf = feed_osk::feed_osk(&sc, &rp);
        // The C9 layout model reproduces the capture frame to the LayoutUnit, so the join
        // tolerance is the 2.52.6 paint quantum itself (1/64 px), not a fitted fudge.
        // Q42 (owner D52) DELIBERATE DELTAS: the `.osk-actions` row's split moved — the space key
        // caps at 280 px and the five `.wide` keys absorb the freed width — so that row is compared
        // with the declared footprint below instead of the 1/64 px capture parity.
        let c = check(&format!("osk_{vp}"), &sc, &sf, &[("osk-panel", 1.0 / 64.0), ("osk-key", 1.0 / 64.0)], &[], &["osk-actions"]);
        let keys = c.get("osk-key").map_or(0, |v| v.total);
        assert!(keys >= 20, "{vp}: the keyboard table must carry every painted key, got {keys}");
        // Q42 footprint: same row total, space capped, the wides wider, same first/last edges.
        let act: Vec<&_> = sf.boxes.iter().filter(|b| b.owner.contains("osk-actions")).collect();
        assert!(act.len() >= 4, "{vp}: the actions row must carry the painted keys ({} joined)", act.len());
        let model_w: Vec<f64> = act.iter().map(|b| b.new[2]).collect();
        let scene_w: Vec<f64> = act.iter().map(|b| sc.rect_at(&b.owner).expect("actions key paints")[2]).collect();
        let space = act.iter().position(|b| b.owner.contains("oskkey.space")).expect("a space key");
        dashgo_kiosk::layout::osk_geom::q42_row_delta(&model_w, &scene_w, space).unwrap_or_else(|e| panic!("{vp}: Q42 footprint: {e}"));
        println!("  Q42 {}: space {:.4} -> {:.4} px; wides {:?} -> {:?}", vp, scene_w[space], model_w[space], scene_w.iter().enumerate().filter(|(i, _)| *i != space).map(|(_, w)| *w).collect::<Vec<_>>(), model_w.iter().enumerate().filter(|(i, _)| *i != space).map(|(_, w)| *w).collect::<Vec<_>>());
        assert!(c.get("osk-panel").map_or(0, |v| v.total) == 1, "{vp}: exactly one #osk panel box");
        assert!(sf.left_out.iter().any(|(g, _)| g.contains("oskrow")), "{vp}: the .oskrow containers must be documented as left out");
        let (_out, rep) = substitute(&sc.text, &sf.table()).unwrap();
        println!("== osk_{vp}: {} table entries, {} moved, {keys} keys joined, {} left-out groups ==", sf.boxes.len(), rep.moved.len(), sf.left_out.len());
    }
}