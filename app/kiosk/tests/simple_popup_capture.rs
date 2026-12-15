#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F6b gate — the SHARED simple `#pop` surface against committed WebKit captures.
//!
//! Units (1.5.26 in WebKitGTK 2.52.6, `tools/capture/wk_scenes.py`, payloads
//! `payload/{healthwarn,managed,appgroup}.json`, all SYNTHETIC):
//!
//! | unit | JS path | what it fixes |
//! |---|---|---|
//! | `hwdurdev` / `hwdurdata` | `openHealthWarningSilencePopup` → `openHealthWarningDurationPopup` (`health-warning-actions.js:66-92`) | duration grid on a DEVICE and a DATA warning (the two note/detail strings) |
//! | `hwselect` | `openHealthWarningSelectionPopup` (`:93-108`) | the choice list + the critical-device note |
//! | `hwinfo` | `openHealthWarningInfoPopup` (`:109-118`) | the critical-only body |
//! | `managedpop` | `showManagedSchedulePopup` (`managed-schedules-popup.js:77-130`) | detail box, shift grid, date field, custom actions |
//! | `managedlock` | same, `managedScheduleLocked()` true (`:37,88-91`) | ONE Open Dashboard Control action |
//! | `appgroupmaint` | `showMaintenanceCalendarActionPopup` (`app-calendar-actions.js:113-160`) | due row + the `Completed` section + the open action |
//!
//! Every captured `#pop` box is joined by owner key within 1 px per edge; every captured text run by
//! owner key with the same whitespace-normalized string and a first-glyph origin within 1.5 px.
//! `KNOWN_OPEN` names anything a capture cannot yet join AND its cause; a removing-fixed row fails.
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::simplepop::{self, Spec};
use dashgo_kiosk::scene_build::simplepop_dates::Day;
use dashgo_kiosk::scene_build::simplepop_group;
use dashgo_kiosk::scene_build::simplepop_health::{self, Entry};
use dashgo_kiosk::scene_build::simplepop_managed as man;
use dashgo_kiosk::scene_build::{box_items, build_dashboard, data_from_payload, text_runs, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

/// Captured runs this gate does NOT join, each with its cause. A row that starts passing fails.
const KNOWN_OPEN: &[(&str, &str)] = &[
    // T2's shaped advance is 2-3 % NARROWER than WebKit's for these runs, so a CENTRED or
    // RIGHT-ALIGNED label lands a few px left of the capture (left-aligned runs and every box join
    // exactly). This is the text-measurement seam, not the layout: it also decides that WebKit WRAPS
    // "Save chosen date" in its 164.66 px cell while T2 keeps it on one line. Recorded, not a bar.
    ("span.appgroup-action-state[0]~t0", "right-aligned mono 12 px run: T2 measures it 1.8-4.2 px narrow"),
    ("managed-schedule-button.danger[1]~t0", "centred wrapped label ('Skip this / occurrence')"),
    ("managed-schedule-custom-actions[5]>button.managed-schedule-button[2]~t0", "the 3rd custom action ('Restore normal date')"),
    ("appgroup-open-action[0]~t0", "centred 18/760 label: T2's advance is 6.4 px narrow"),
];

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}
fn json(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}
fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir")
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}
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

fn entry(v: &Value) -> Entry {
    Entry {
        key: v["key"].as_str().unwrap_or("").into(),
        text: v["text"].as_str().unwrap_or("").into(),
        tier: v["tier"].as_str().unwrap_or("data").into(),
        silenceable: v["silenceable"].as_bool().unwrap_or(false),
        age_ms: v["ageMs"].as_i64().unwrap_or(0),
    }
}

/// The spec the unit's own JS path would build, spelled through the Rust module for that surface.
fn spec_of(unit: &str) -> Spec {
    match unit {
        "hwdurdev" | "hwdurdata" | "hwselect" | "hwinfo" => {
            let w = json(&fix("payload/healthwarn.json"));
            let key = match unit {
                "hwdurdev" => "durationDevice",
                "hwdurdata" => "durationData",
                "hwselect" => "selection",
                _ => "info",
            };
            let entries: Vec<Entry> = w["warnings"][key].as_array().unwrap().iter().map(entry).collect();
            simplepop_health::spec_for(&entries).expect("variant")
        }
        "managedpop" | "managedlock" => {
            let e = &json(&fix("payload/managed.json"))["event"];
            let info = man::info(e).expect("managed metadata");
            let when = "Starts Thu, Nov 19 · 09:00";
            if unit == "managedlock" {
                man::locked_spec(e["title"].as_str().unwrap(), when, &info)
            } else {
                man::spec(e["title"].as_str().unwrap(), when, &info, "")
            }
        }
        "appgroupmaint" => {
            let a = json(&fix("payload/appgroup.json"));
            let date = Day::new(2026, 11, 19);
            let (spec, _) = simplepop_group::maintenance_spec(
                "Maintenance", "Open Maintenance Tracker", "Thursday, November 19",
                &a["maintenance"], date, date, &[],
            );
            spec
        }
        _ => panic!("unknown unit {unit}"),
    }
}

type Rect = [f64; 4];
type Map = HashMap<String, Rect>;
type TextMap = HashMap<String, (String, f32, f32)>;

fn built_map(full: &Scene) -> Vec<(String, Rect)> {
    box_items(full).into_iter().map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect()
}
fn text_map(full: &Scene) -> Vec<(String, (String, f32, f32))> {
    text_runs(full).into_iter().map(|(o, s, x, y)| (o, (s, x, y))).collect()
}

fn known(o: &str) -> bool {
    KNOWN_OPEN.iter().any(|(k, _)| o.contains(k))
}

/// One captured/built box's ROLE: its own tag+classes with the sibling index stripped
/// (`button.healthwarning-btn.duration[3]` -> `button.healthwarning-btn.duration`). Duplicates of a
/// role are joined in DOCUMENT ORDER (both sides paint in order), so a
/// `div.healthwarning-duration-grid` that the flat builder has no element for is the only KNOWN_OPEN
/// class this gate can need — every box the builder paints must still land within 1 px.
fn role(owner: &str) -> String {
    let last = owner.rsplit('>').next().unwrap_or(owner);
    let last = last.split("~t").next().unwrap_or(last);
    let (head, tail) = match last.find('[') {
        Some(i) if last.ends_with(']') => (&last[..i], &last[i..]),
        _ => (last, ""),
    };
    let _ = tail;
    head.to_string()
}

/// Roles in PAINT ORDER: `box_items` returns the scene's items in paint order, which is the DOM
/// order both sides lay out in, so duplicates of one role join index-for-index in that order.
fn built_roles(built: &[(String, Rect)]) -> HashMap<String, Vec<Rect>> {
    let mut out: HashMap<String, Vec<Rect>> = HashMap::new();
    for (o, r) in built {
        out.entry(role(o)).or_default().push(*r);
    }
    out
}

fn join(cap: &Value, built: &[(String, Rect)]) -> (usize, usize, usize, f64, Vec<String>, Vec<&'static str>) {
    let roles = built_roles(built);
    let mut seen: HashMap<String, usize> = HashMap::new();
    let (mut total, mut matched, mut known_hits, mut worst, mut misses) = (0, 0, 0, 0.0f64, Vec::new());
    let mut passing: Vec<&'static str> = Vec::new();
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if it["k"].as_str() != Some("b") || !o.contains(SCRIM) || it.get("r").is_none() {
            continue;
        }
        let c: Vec<f64> = it["r"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        let r = role(o);
        let n = seen.entry(r.clone()).or_insert(0);
        let b = roles.get(&r).and_then(|v| v.get(*n)).copied();
        *n += 1;
        total += 1;
        let ok = b.map(|b| (0..4).map(|i| (b[i] - c[i]).abs()).fold(0.0f64, f64::max) <= 1.0).unwrap_or(false);
        match (ok, b) {
            (true, Some(b)) => {
                worst = worst.max((0..4).map(|i| (b[i] - c[i]).abs()).fold(0.0f64, f64::max));
                matched += 1;
                if let Some((k, _)) = KNOWN_OPEN.iter().find(|(k, _)| o.contains(k)) {
                    passing.push(k);
                }
            }
            (_, b) => {
                let msg = format!("{r} #{n}: webkit {c:?} vs built {b:?}");
                if known(o) {
                    known_hits += 1;
                    println!("KNOWN_OPEN box miss: {msg}");
                } else {
                    misses.push(msg);
                }
            }
        }
    }
    (matched, total, known_hits, worst, misses, passing)
}

fn built_text(built: &TextMap, owner: &str) -> Option<(String, f32, f32)> {
    let base = owner.split("~t").next()?;
    let mut parts: Vec<(usize, &(String, f32, f32))> = built
        .iter()
        .filter_map(|(k, v)| Some((k.strip_prefix(base)?.strip_prefix("~t")?.parse::<usize>().ok()?, v)))
        .collect();
    if parts.is_empty() {
        return built.get(owner).map(|(s, x, y)| (s.clone(), *x, *y));
    }
    parts.sort_by_key(|(i, _)| *i);
    let s = parts.iter().map(|(_, (s, _, _))| s.as_str()).collect::<Vec<_>>().join(" ");
    let (_, x, y) = parts[0].1;
    Some((s, *x, *y))
}

fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One captured DOM text NODE is one item; the builder paints ONE RUN PER WRAPPED LINE (`~t{i}`), so
/// the runs of one node are joined with a space and only their FIRST origin is compared. Paths are
/// compared INDEX-BLIND (the flat block model numbers its blocks, the DOM numbers its siblings), and
/// duplicates of one path join in paint/DOM order.
fn node(owner: &str) -> String {
    let base = owner.split("~t").next().unwrap_or(owner);
    base.split('>').map(role).collect::<Vec<_>>().join(">")
}

fn built_text_nodes(built: &[(String, (String, f32, f32))]) -> HashMap<String, Vec<(String, f32, f32)>> {
    let mut out: HashMap<String, Vec<(String, f32, f32)>> = HashMap::new();
    let mut prev = String::new();
    for (o, (t, x, y)) in built {
        let base = o.split("~t").next().unwrap_or(o).to_string();
        let v = out.entry(node(o)).or_default();
        if base == prev {
            if let Some(last) = v.last_mut() {
                if !last.0.is_empty() {
                    last.0.push(' ');
                }
                last.0.push_str(t);
                continue;
            }
        }
        v.push((t.clone(), *x, *y));
        prev = base;
    }
    out
}

fn text_join(cap: &Value, built: &[(String, (String, f32, f32))]) -> (usize, usize, usize, f64, Vec<String>, Vec<&'static str>) {
    if std::env::var("DASHGO_POPDUMP").is_ok() {
        for (k, v) in built.iter().filter(|(_, v)| v.0.contains("Dashboard Control")) { println!("TXT {k} {:?}", v.0); }
    }
    let nodes = built_text_nodes(built);
    let mut seen: HashMap<String, usize> = HashMap::new();
    let (mut total, mut matched, mut known_hits, mut worst, mut misses) = (0, 0, 0, 0.0f64, Vec::new());
    let mut passing: Vec<&'static str> = Vec::new();
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if it["k"].as_str() != Some("t") || !o.contains(SCRIM) {
            continue;
        }
        let want = it["s"].as_str().unwrap_or("");
        let Some(first) = it["g"].as_array().and_then(|g| g.first()) else { continue };
        let (cx, cy) = (first[1].as_f64().unwrap(), first[2].as_f64().unwrap());
        let r = node(o);
        let n = seen.entry(r.clone()).or_insert(0);
        let got = nodes.get(&r).and_then(|v| v.get(*n)).cloned();
        *n += 1;
        total += 1;
        let verdict = got.map(|(s, bx, by)| {
            let d = ((bx - cx as f32).abs() as f64).max((by - cy as f32).abs() as f64);
            (norm(&s) == norm(want) && d <= 1.5, d, s, bx, by)
        });
        match verdict {
            Some((true, d, _, _, _)) => {
                worst = worst.max(d);
                matched += 1;
                if let Some((k, _)) = KNOWN_OPEN.iter().find(|(k, _)| o.contains(k)) {
                    passing.push(k);
                }
            }
            bad => {
                let msg = match bad {
                    Some((_, _, s, bx, by)) => format!("{r}: webkit {want:?}@({cx}, {cy}) vs built {s:?}@({bx}, {by})"),
                    None => format!("{r}: no built run for {want:?}"),
                };
                if known(o) {
                    known_hits += 1;
                    println!("KNOWN_OPEN text miss: {msg}");
                } else {
                    misses.push(msg);
                }
            }
        }
    }
    (matched, total, known_hits, worst, misses, passing)
}

/// The popup's layer root in every captured unit (`#pop`'s own scrim).
const SCRIM: &str = "div.show#scrim[7]";

fn check_unit(unit: &str, vp: &str) {
    let table = StyleTable::load(&fix(&format!("styles_{vp}.json"))).expect("S2 style table");
    let profile = if vp == "1920x1080" { "lite" } else { "balanced" };
    let rp = replay();
    let base = base_scene(vp, profile, &table, &mut rp.borrow_mut());
    let spec = spec_of(unit);
    let pop = { let mut r = rp.borrow_mut(); simplepop::build(&spec, &table, &base, &mut r) };
    let full = base.with_items(pop.items.clone());
    let built = built_map(&full);
    let texts = text_map(&full);

    if std::env::var("DASHGO_POPDUMP").is_ok() {
        for (k, r) in built.iter().filter(|(k, _)| k.contains(SCRIM)) { println!("BUILT {k} {r:?}"); }
    }
    // OT5-3: the 1920x1080 witnesses are the BALANCED twins.
    let stem = if vp == "1920x1080" { format!("{unit}_{vp}_base") } else { format!("{unit}_{vp}") };
    let cap = json(&fix(&format!("scenes/{stem}.json")));
    let (matched, total, known_boxes, worst, misses, stale) = join(&cap, &built);
    println!("{unit} {vp}: boxes {matched}/{total} matched (+{known_boxes} known-open), worst edge delta {worst:.3} px");
    assert!(total >= 4, "{unit} {vp}: only {total} captured popup boxes — join vacuous");
    assert!(misses.is_empty() && matched + known_boxes == total, "{unit} {vp}: box join misses:\n{}", misses.join("\n"));

    let (mt, tt, known_text, wt, tmiss, stale_t) = text_join(&cap, &texts);
    println!("{unit} {vp}: text {mt}/{tt} matched (+{known_text} known-open), worst origin delta {wt:.3} px");
    assert!(tt >= 4, "{unit} {vp}: only {tt} captured text runs — text join vacuous");
    assert!(tmiss.is_empty() && mt + known_text == tt, "{unit} {vp}: text join misses:\n{}", tmiss.join("\n"));
    let mut started = stale;
    started.extend(stale_t);
    assert!(started.is_empty(), "KNOWN_OPEN rows now pass, remove them: {started:?}");

    // Mutation: a 2 px origin shift must fail the box join (non-vacuity of the geometry join).
    let shifted: Vec<(String, Rect)> = built.iter().map(|(o, r)| (o.clone(), [r[0] + 2.0, r[1], r[2], r[3]])).collect();
    let (m2, t2, k2, _, _, _) = join(&cap, &shifted);
    println!("{unit} {vp}: 2 px origin mutation rejected ({m2}+{k2}/{t2} matched)");
    assert!(m2 < t2, "a 2 px origin shift did not fail the gate ({m2}/{t2})");
}

#[test]
fn health_warning_variants_match_the_capture() {
    for u in ["hwdurdev", "hwdurdata", "hwselect", "hwinfo"] {
        check_unit(u, "1920x1080");
    }
    check_unit("hwdurdev", "1024x600");
}

#[test]
fn managed_schedule_popup_matches_the_capture() {
    for u in ["managedpop", "managedlock"] {
        check_unit(u, "1920x1080");
    }
}

#[test]
fn app_group_popup_matches_the_capture() {
    check_unit("appgroupmaint", "1920x1080");
}
