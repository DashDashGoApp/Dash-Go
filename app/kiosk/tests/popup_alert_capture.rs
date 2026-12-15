#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! R7 gate — the WEATHER ALERT popup (`#pop`, the GENERIC shell) vs the committed WebKit capture.
//!
//! Ground truth: `fixtures/visual/scenes/alert{,2}_1920x1080.json` (+ the 1024x600 compact tier,
//! same box model — the alert popup has NO tier re-declaration) from the capture units `alert` and
//! `alert2` (payload `payload/alert{,2}.json`, 1.5.26 in WebKitGTK 2.52.6). `loadAlerts` is stubbed
//! in every capture (`scenes_boot.js:19`), so the unit calls `showAlertPopup({event, severity, area,
//! ends, …})` with a hand-built activeAlerts-shaped object (`settings-alerts.js:32-40`), which is the
//! honest path for a surface whose fetch the harness neutralizes.
//!
//! Every captured popup BOX is joined by owner key within 1 px per edge, and every captured TEXT
//! run by owner key with the same whitespace-normalized string and a first-glyph origin within
//! 1.5 px. A miss is a defect in `scene_build::popup_alert` unless it is named in `KNOWN_OPEN` with
//! its cause, and a known row that starts passing fails the gate.
//!
//! What the capture settled (each was a decision the CSS alone does not make):
//! * the popup carries NO severity class and NO mode class: `showAlertPopup` calls
//!   `setPopupMode("")` (`:142`), which strips every `#pop` mode class, and the `sev-*` class lives
//!   on `#alertbar`/`#alerttab` only (`weather-alerts.css:39-42`) — so a builder that put
//!   `sev-severe` on the panel would be inventing chrome the JS never paints;
//! * `#popwhen`'s run is owned by `span.wstart`, and its text is `Severe · until 17:00` — the
//!   severity word plus `fmtUntil` (`:56-60,143-145`), with the `FMT.popDay` prefix only when the
//!   end lands on another day (`alert2`: `Moderate · until Fri, Nov 20 04:00`);
//! * `#pophead` is 108 px with the generic `18px 20px 14px` padding, a 26/1.25 title box (32.5
//!   FLOORED to 32) and a `line-height:normal` 19 px mono `#popwhen` box (25) — not the event
//!   popup's compact numbers;
//! * the pre-wrap tail keeps its BLANK lines as line boxes: six 27 px boxes, four inked. The
//!   dumper reports the first glyph after a preserved newline as a ZERO-WIDTH rect on the blank
//!   line (a WebKit range quirk) — the wrap join therefore ignores zero-width glyphs;
//! * `.row` is 42 px (7 + 27 + 7 + the 1 px rule) and its value span is right-aligned against the
//!   body's 24 px padding.
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{box_items, build_dashboard, build_popup_alert, data_from_payload, text_runs, AlertFacts, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

/// Captured popup items this gate does NOT join yet. Empty: the capture joins whole.
const KNOWN_OPEN: &[(&str, &str)] = &[];

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as popup_day)");
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}

/// The dashboard the popup opens over — `tests/popup_event_capture.rs::base_scene` verbatim, so the
/// body owner root and the viewport the builder reads back are the ones the capture painted.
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

/// The alert the unit opened, and the pinned "now" `fmtUntil` compared `ends` against.
fn facts_of(unit: &str, z: &Zone) -> (AlertFacts, i64) {
    let pay = json(&fix(&format!("payload/{unit}.json")));
    let a = &pay["alert"];
    let l = &a["endsLocal"];
    let n = |i: usize| l[i].as_i64().unwrap();
    // Payload months are 0-BASED (they feed JS `new Date(y, m, d)`); the zone helper is 1-based.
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

type Rect = [f64; 4];
type Map = HashMap<String, Rect>;
type TextMap = HashMap<String, (String, f32, f32)>;

fn built_map(sc: &Scene) -> Map {
    box_items(sc).into_iter().map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect()
}
fn text_map(sc: &Scene) -> TextMap {
    text_runs(sc).into_iter().map(|(o, s, x, y)| (o, (s, x, y))).collect()
}

fn is_popup(o: &str) -> bool { o.contains("div.show#scrim[7]") }
fn known(o: &str) -> bool { KNOWN_OPEN.iter().any(|(k, _)| o.contains(k)) }

/// The structural join: every captured popup box, matched by owner key within 1 px per edge.
fn join(cap: &Value, built: &Map) -> (usize, usize, usize, f64, Vec<String>, Vec<&'static str>) {
    let (mut total, mut matched, mut known_hits, mut worst, mut misses) = (0, 0, 0, 0.0f64, Vec::new());
    let mut passing_known: Vec<&'static str> = Vec::new();
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if it["k"].as_str() != Some("b") || !is_popup(o) { continue; }
        let c: Vec<f64> = it["r"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        total += 1;
        let ok = built.get(o).map(|b| (0..4).map(|i| (b[i] - c[i]).abs()).fold(0.0f64, f64::max) <= 1.0).unwrap_or(false);
        match (ok, built.get(o)) {
            (true, Some(b)) => {
                worst = worst.max((0..4).map(|i| (b[i] - c[i]).abs()).fold(0.0f64, f64::max));
                matched += 1;
                if let Some((k, _)) = KNOWN_OPEN.iter().find(|(k, _)| o.contains(k)) { passing_known.push(k); }
            }
            (_, b) => {
                let msg = format!("{o}: webkit {c:?} vs built {b:?}");
                if known(o) { known_hits += 1; println!("KNOWN_OPEN box miss: {msg}"); } else { misses.push(msg); }
            }
        }
    }
    (matched, total, known_hits, worst, misses, passing_known)
}

/// The built runs for one captured text node: ONE item per DOM text node in the capture, one run
/// per WRAPPED line in the builder (`~t{i}` is the VISUAL line index, blanks skipped).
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

fn norm(s: &str) -> String { s.split_whitespace().collect::<Vec<_>>().join(" ") }

fn text_join(cap: &Value, built: &TextMap) -> (usize, usize, usize, f64, Vec<String>, Vec<&'static str>) {
    let (mut total, mut matched, mut known_hits, mut worst, mut misses) = (0, 0, 0, 0.0f64, Vec::new());
    let mut passing_known: Vec<&'static str> = Vec::new();
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if it["k"].as_str() != Some("t") || !is_popup(o) { continue; }
        let want = it["s"].as_str().unwrap_or("");
        let first = it["g"].as_array().and_then(|g| g.first()).expect("glyph run");
        let (cx, cy) = (first[1].as_f64().unwrap(), first[2].as_f64().unwrap());
        total += 1;
        let verdict = built_text(built, o).map(|(s, bx, by)| {
            let d = ((bx - cx as f32).abs() as f64).max((by - cy as f32).abs() as f64);
            (norm(&s) == norm(want) && d <= 1.5, d)
        });
        match verdict {
            Some((true, d)) => {
                worst = worst.max(d);
                matched += 1;
                if let Some((k, _)) = KNOWN_OPEN.iter().find(|(k, _)| o.contains(k)) { passing_known.push(k); }
            }
            bad => {
                let msg = match (bad, built_text(built, o)) {
                    (_, Some((s, bx, by))) => format!("{o}: webkit {want:?}@({cx}, {cy}) vs built {s:?}@({bx}, {by})"),
                    _ => format!("{o}: no built run for {want:?}"),
                };
                if known(o) { known_hits += 1; println!("KNOWN_OPEN text miss: {msg}"); } else { misses.push(msg); }
            }
        }
    }
    (matched, total, known_hits, worst, misses, passing_known)
}

/// Inked lines of one captured text node: distinct glyph-top rows, ZERO-WIDTH rects dropped (the
/// dumper reports the first glyph after a `pre-wrap` newline as a 0-wide rect on the blank line).
fn ink_rows(cap: &Value, key: &str) -> Vec<f64> {
    let mut rows: Vec<f64> = Vec::new();
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if it["k"].as_str() != Some("t") || !o.contains(key) { continue; }
        for g in it["g"].as_array().unwrap() {
            if g[3].as_f64().unwrap_or(0.0) <= 0.0 { continue; }
            let y = g[2].as_f64().unwrap();
            if rows.last().map(|v| (v - y).abs() > 0.6).unwrap_or(true) { rows.push(y); }
        }
    }
    rows
}

/// The WRAP join: the capture's inked lines against the builder's ink-line origins (blank pre-wrap
/// lines shift every later line, so a lost blank line fails even when the text still matches).
fn wrap_misses(cap: &Value, built: &TextMap, key: &str) -> (usize, usize, Vec<String>) {
    let rows = ink_rows(cap, key);
    let mut runs: Vec<(usize, f64)> = built
        .iter()
        .filter(|(k, _)| k.contains(key))
        .filter_map(|(k, (_, _, y))| Some((k.rsplit("~t").next()?.parse::<usize>().ok()?, *y as f64)))
        .collect();
    runs.sort_by_key(|(i, _)| *i);
    let mut misses = Vec::new();
    if rows.len() != runs.len() {
        misses.push(format!("{key}: webkit {} inked line(s) {rows:?} vs built {} line(s)", rows.len(), runs.len()));
    }
    for (i, cy) in rows.iter().enumerate() {
        if let Some((_, by)) = runs.get(i) {
            if (by - cy).abs() > 1.5 { misses.push(format!("{key} line {i}: webkit y={cy} vs built y={by}")); }
        }
    }
    (rows.len().min(runs.len()), rows.len().max(runs.len()), misses)
}

fn check_unit(unit: &str, vp: &str) {
    let table = StyleTable::load(&fix(&format!("styles_{vp}.json"))).expect("S2 style table");
    let profile = if vp == "1920x1080" { "lite" } else { "balanced" };
    let rp = replay();
    let base = base_scene(vp, profile, &table, &mut rp.borrow_mut());
    let z = Zone::load_named("America/Chicago");
    let (f, now) = facts_of(unit, &z);
    let pop = { let mut r = rp.borrow_mut(); build_popup_alert(&f, now, &z, &table, &base, &mut r) };
    let full = base.with_items(pop.items.clone());
    let built = built_map(&full);
    let texts = text_map(&full);

    // OT5-3: the 1920x1080 witnesses are the BALANCED twins.
    let stem = if vp == "1920x1080" { format!("{unit}_{vp}_base") } else { format!("{unit}_{vp}") };
    let cap = json(&fix(&format!("scenes/{stem}.json")));
    let (matched, total, known_boxes, worst, misses, stale) = join(&cap, &built);
    println!("{unit} {vp}: popup boxes {matched}/{total} matched (+{known_boxes} known-open), worst edge delta {worst:.3} px");
    assert!(total >= 5, "{unit} {vp}: only {total} captured popup boxes — join vacuous");
    assert!(misses.is_empty() && matched + known_boxes == total, "{unit} {vp}: popup box join misses:\n{}", misses.join("\n"));

    let (mt, tt, known_text, wt, tmiss, stale_t) = text_join(&cap, &texts);
    println!("{unit} {vp}: popup text {mt}/{tt} matched (+{known_text} known-open), worst origin delta {wt:.3} px");
    assert!(tt >= 6, "{unit} {vp}: only {tt} captured popup text runs — text join vacuous");
    assert!(tmiss.is_empty() && mt + known_text == tt, "{unit} {vp}: popup text join misses:\n{}", tmiss.join("\n"));
    let mut started = stale;
    started.extend(stale_t);
    assert!(started.is_empty(), "KNOWN_OPEN rows now pass, remove them: {started:?}");

    // The strings the spec names, read back off the paint (not re-typed from the payload).
    assert!(texts.values().any(|(s, _, _)| s == &f.event), "{unit}: #poptitle paints the alert event");
    let want_when = if unit == "alert2" { "Moderate \u{b7} until Fri, Nov 20 04:00" } else { "Severe \u{b7} until 17:00" };
    assert!(texts.values().any(|(s, _, _)| s == want_when), "{unit}: #popwhen paints {want_when:?}");
    assert!(texts.keys().any(|k| k.contains("div#popwhen[1]>span.wstart[0]~t0")), "{unit}: the when run is owned by span.wstart");

    // The alert popup paints NO severity class and NO mode class (the JS strips them): the panel
    // owner key is bare `div#pop[0]`, and the `sev-*` classes only ever live on the banner/tab.
    assert!(built.keys().any(|k| k.ends_with(PANEL)), "{unit}: the panel is the bare `div#pop` shell: {:?}", built.keys().find(|k| k.contains("#pop[0]")));
    assert!(!built.keys().any(|k| k.contains("sev-")), "{unit}: no severity class on any popup box");

    // The pre-wrap tail keeps its blank lines: alert paints 6 boxes (4 inked), alert2 5 (4 inked).
    let (ok, all, wm) = wrap_misses(&cap, &texts, "div[1]~t");
    println!("{unit} {vp}: tail ink lines {ok}/{all}");
    assert!(wm.is_empty(), "{unit} {vp}: tail wrap misses:\n{}", wm.join("\n"));
    assert_eq!(all, 4, "{unit} {vp}: the tail wraps to {all} inked line(s), not 4");

    // Mutation: a 2 px origin shift must fail the box join (non-vacuity of the geometry itself).
    let shifted: Map = built.iter().map(|(o, r)| (o.clone(), [r[0] + 2.0, r[1], r[2], r[3]])).collect();
    let (m2, t2, k2, _, _, _) = join(&cap, &shifted);
    println!("{unit} {vp}: 2 px origin mutation rejected ({m2}+{k2}/{t2} matched)");
    assert!(m2 < t2, "a 2 px origin shift did not fail the gate ({m2}/{t2})");
}

/// The panel's owner key inside the popup (the tail of the full path).
const PANEL: &str = "div.show#scrim[7]>div#pop[0]";

#[test]
fn alert_popup_matches_the_capture() {
    for vp in ["1920x1080", "1024x600"] {
        check_unit("alert", vp);
    }
}

#[test]
fn alert_popup_second_unit_matches_the_capture() {
    for vp in ["1920x1080", "1024x600"] {
        check_unit("alert2", vp);
    }
}
