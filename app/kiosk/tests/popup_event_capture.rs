#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! R5 gate — the EVENT DETAIL POPUP (`#pop.eventpop`) vs the committed WebKit capture.
//!
//! Ground truth: `fixtures/visual/scenes/evpop_1920x1080.json`, the `evpop` capture unit (payload
//! `payload/evpop.json`, 1920x1080 `profile-lite`, 1.5.26 in WebKitGTK 2.52.6). The unit opens
//! `showEventPopup` on ONE synthetic EVENTS-shaped event ("Morning Brief", 07:00-07:45 on the pinned
//! day) that carries a calendar name, no location and no description — the calendar-only case.
//!
//! Every captured popup BOX is joined by owner key within 1 px per edge, and every captured TEXT
//! run (`k:"t"`) by owner key with an identical string and a first-glyph origin within 1.5 px. The
//! capture is the witness, never re-blessed: a miss is a defect in `scene_build::popup_event` unless
//! it is named in `KNOWN_OPEN` with its cause, and a known row that starts passing fails the gate.
//!
//! What this unit settled (all three were defects in the builder):
//! - `.eventmetaitem.eventcalendar`'s own div is the bordered box; `.eventcalname` is a plain span
//!   that paints nothing (`event-popup-compact.css:24-28`). The builder painted the border on the
//!   span, so the box owner did not exist in the capture.
//! - `#popwhen`'s lines are owned by `span.wstart` / `span.wend` (`eventPopupWhen`,
//!   `event-popup.js:2-11`), not by `#popwhen` itself.
//! - a calendar-only event paints `.eventpopupnone`: `showEventPopup` gates the line on
//!   `!ev.location && !details.desc` (`event-popup.js:75`), where the meta block is not a detail.
//!   The builder suppressed it whenever a meta row existed — the divergence the R5 spec recorded.
//! It also pinned the head's whole-px line boxes (30*1.16 -> 34, 19*1.28 -> 24), `#popwhen`'s 1 px
//! grid gap, and `.eventcalendar`'s `8px 10px` padding with a centred key+name column.
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{box_items, build_dashboard, build_popup_event, data_from_payload, text_runs, DashScene, EventFacts};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

/// Captured popup items that this gate does NOT join yet. Empty: the capture joins whole. A row
/// that stops missing is a failure (the gate must stay a witness, not a wish list).
const KNOWN_OPEN: &[(&str, &str)] = &[];

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as popup_day)");
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}

/// The dashboard the popup opens over — `tests/popup_list_capture.rs::base_scene` verbatim, so the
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

/// The event facts the capture opened, from a unit payload's single row.
fn facts_of(unit: &str) -> EventFacts {
    let pay = json(&fix(&format!("payload/{unit}.json")));
    let e = &pay["event"];
    EventFacts {
        title: e["title"].as_str().unwrap().into(),
        start_ms: e["startMs"].as_i64().unwrap(),
        end_ms: e["endMs"].as_i64(),
        all_day: e["allDay"].as_bool().unwrap_or(false),
        location: e["location"].as_str().unwrap_or("").into(),
        description: e["desc"].as_str().unwrap_or("").into(),
        calendar: e["cal"].as_str().unwrap().into(),
        // A payload row carrying `writeback` is the READY state evpop3 witnesses; scenes_boot
        // answers the status registry with `status` so the section paints.
        writeback: e.get("writeback").is_some(),
        // The READY row with a PIN-configured calendar: `evpop3` paints both buttons, so the
        // fixture is the `deleteAllowed` state (`writeback.deleteRequiresPin` false).
        writeback_recurring: false,
        writeback_pin: false,
        writeback_note: None,
        writeback_input: None,
    }
}

fn facts() -> EventFacts { facts_of("evpop") }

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
/// Returns (matched, total, known-expected, worst edge delta, hard misses, stale known rows).
fn join(cap: &Value, built: &Map) -> (usize, usize, usize, f64, Vec<String>, Vec<&'static str>) {
    let (mut total, mut matched, mut known_hits, mut worst, mut misses) = (0, 0, 0, 0.0f64, Vec::new());
    let mut passing_known: Vec<&'static str> = Vec::new();
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if it["k"].as_str() != Some("b") || !is_popup(o) { continue; }
        let Some(r) = it["r"].as_array() else { continue };
        let c: Vec<f64> = r.iter().map(|x| x.as_f64().unwrap()).collect();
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

/// The built runs for one captured text node. `scene_dump.js` emits ONE item per DOM text node
/// (whole `textContent` + per-glyph rects), while the builder paints one run per WRAPPED line. For
/// a node the builder wrapped, join its line runs with a single space — CSS `white-space:normal`
/// collapses the newlines a payload may carry — and take the first line's origin.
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

/// The `white-space:normal` rendering of a string: every run of whitespace paints one space.
fn norm(s: &str) -> String { s.split_whitespace().collect::<Vec<_>>().join(" ") }

/// The text join: same text (whitespace-normalized) and first-glyph origin within 1.5 px.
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

/// The WRAP join: the capture's own line boxes for one text node (distinct glyph-top rows, in
/// order) against the builder's per-line run origins. This is what a box gate cannot see — a
/// description that wraps at the wrong word keeps the same box until the line count changes.
fn wrap_misses(cap: &Value, built: &TextMap, key: &str) -> (usize, usize, Vec<String>) {
    let mut rows: Vec<f64> = Vec::new();
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if it["k"].as_str() != Some("t") || !o.contains(key) { continue; }
        for g in it["g"].as_array().unwrap() {
            let y = g[2].as_f64().unwrap();
            if rows.last().map(|v| (v - y).abs() > 0.6).unwrap_or(true) { rows.push(y); }
        }
    }
    let mut runs: Vec<(usize, f32, f32)> = built
        .iter()
        .filter_map(|(k, (_, x, y))| {
            if !k.contains(key) { return None; }
            Some((k.rsplit("~t").next()?.parse::<usize>().ok()?, *x, *y))
        })
        .collect();
    runs.sort_by_key(|(i, _, _)| *i);
    let mut misses = Vec::new();
    if rows.len() != runs.len() {
        misses.push(format!("{key}: webkit {} line(s) {rows:?} vs built {} line(s)", rows.len(), runs.len()));
    }
    for (i, cy) in rows.iter().enumerate() {
        if let Some((_, _, by)) = runs.get(i) {
            let d = (*by as f64 - cy).abs();
            if d > 1.5 { misses.push(format!("{key} line {i}: webkit y={cy} vs built y={by}")); }
        }
    }
    (rows.len().min(runs.len()), rows.len().max(runs.len()), misses)
}

#[test]
fn event_popup_matches_the_capture() {
    let vp = "1920x1080";
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let rp = replay();
    let base = base_scene(vp, "lite", &table, &mut rp.borrow_mut());
    let f = facts();
    assert_eq!(f.calendar, "Cal A", "the payload event carries the calendar name every real event has");
    let z = Zone::load_named("America/Chicago");
    let pop = { let mut r = rp.borrow_mut(); build_popup_event(&f, &z, &table, &base, &mut r) };
    let full = base.with_items(pop.items.clone());
    let built = built_map(&full);
    let texts = text_map(&full);

    // OT5-3: the 1920x1080 witnesses are the BALANCED twins.
    let sfx = if vp == "1920x1080" { "_base" } else { "" };
    let cap = json(&fix(&format!("scenes/evpop_{vp}{sfx}.json")));
    let (matched, total, known_boxes, worst, misses, stale) = join(&cap, &built);
    println!("evpop: popup boxes {matched}/{total} matched (+{known_boxes} known-open), worst edge delta {worst:.3} px");
    assert!(total >= 4, "only {total} captured popup boxes — join vacuous");
    assert_eq!(matched + known_boxes, total, "evpop: popup box join misses:\n{}", misses.join("\n"));
    assert!(misses.is_empty(), "evpop: popup box join misses:\n{}", misses.join("\n"));

    let (mt, tt, known_text, wt, tmiss, stale_t) = text_join(&cap, &texts);
    println!("evpop: popup text {mt}/{tt} matched (+{known_text} known-open), worst origin delta {wt:.3} px");
    assert!(tt >= 6, "only {tt} captured popup text runs — text join vacuous");
    assert_eq!(mt + known_text, tt, "evpop: popup text join misses:\n{}", tmiss.join("\n"));
    assert!(tmiss.is_empty(), "evpop: popup text join misses:\n{}", tmiss.join("\n"));

    // A KNOWN_OPEN row that starts passing means the cause was fixed: drop the row, don't keep it.
    let mut started = stale;
    started.extend(stale_t);
    assert!(started.is_empty(), "KNOWN_OPEN rows now pass, remove them: {started:?}");

    // The content the unit is about: the calendar row is a BOX, and the "no details" line is painted
    // for a calendar-only event (the R5 divergence, now fixed).
    assert!(built.keys().any(|o| o.ends_with(">div.eventmetaitem.eventcalendar[0]")), "the calendar row is the bordered box: {built:?}");
    assert!(built.keys().all(|o| !o.contains("span.eventcalname[")), "`.eventcalname` paints no box of its own");
    assert!(texts.keys().any(|o| o.contains("div.eventpopupnone[1]~t0")) || texts.keys().any(|o| o.contains("eventpopupnone")),
        "a calendar-only event still paints 'No additional details.'");
    assert!(texts.values().any(|(s, _, _)| s == "No additional details."));
    assert!(!cap["items"].as_array().unwrap().iter().any(|i| i["owner"].as_str().unwrap_or("").contains("calendar-writeback")),
        "no writeback actions section in the capture");

    // Mutation: a 2 px origin shift must fail the box join (non-vacuity of the geometry itself).
    let shifted: Map = built.iter().map(|(o, r)| (o.clone(), [r[0] + 2.0, r[1], r[2], r[3]])).collect();
    let (m2, t2, k2, _, _, _) = join(&cap, &shifted);
    println!("evpop: 2 px origin mutation rejected ({m2}+{k2}/{t2} matched)");
    assert!(m2 < t2, "a 2 px origin shift did not fail the gate ({m2}/{t2})");
}

/// R5-2: the SAME popup with a LOCATION row (`.eventlocationtext`, because lite leaves
/// `CONFIG.showInteractiveMaps` false) and a multi-line DESCRIPTION with one unbreakable token.
/// The map task still fires; the capture stubs `/api/event-map` not-ok, so `.eventmap` REMOVES
/// itself (event-maps.js:60) and no map tile is witnessed — the `evpop3`-style map surface is
/// still open, recorded as follow-up.
#[test]
fn event_popup_details_match_the_capture() {
    let vp = "1920x1080";
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let rp = replay();
    let base = base_scene(vp, "lite", &table, &mut rp.borrow_mut());
    let f = facts_of("evpop2");
    assert!(!f.location.is_empty() && !f.description.is_empty(), "evpop2 carries a location and a description");
    let z = Zone::load_named("America/Chicago");
    let pop = { let mut r = rp.borrow_mut(); build_popup_event(&f, &z, &table, &base, &mut r) };
    let full = base.with_items(pop.items.clone());
    let built = built_map(&full);
    let texts = text_map(&full);

    let sfx = if vp == "1920x1080" { "_base" } else { "" };
    let cap = json(&fix(&format!("scenes/evpop2_{vp}{sfx}.json")));
    let (matched, total, known_boxes, worst, misses, stale) = join(&cap, &built);
    println!("evpop2: popup boxes {matched}/{total} matched (+{known_boxes} known-open), worst edge delta {worst:.3} px");
    assert!(total >= 6, "only {total} captured popup boxes — join vacuous");
    assert!(misses.is_empty() && matched + known_boxes == total, "evpop2: popup box join misses:\n{}", misses.join("\n"));

    let (mt, tt, known_text, wt, tmiss, stale_t) = text_join(&cap, &texts);
    println!("evpop2: popup text {mt}/{tt} matched (+{known_text} known-open), worst origin delta {wt:.3} px");
    assert!(tt >= 9, "only {tt} captured popup text runs — text join vacuous");
    assert!(tmiss.is_empty() && mt + known_text == tt, "evpop2: popup text join misses:\n{}", tmiss.join("\n"));
    let mut started = stale;
    started.extend(stale_t);
    assert!(started.is_empty(), "KNOWN_OPEN rows now pass, remove them: {started:?}");

    // The rows this unit exists for: a location VALUE BOX (not the interactive `.locbtn`, which lite
    // never paints) and a description that wraps to four lines (payload newlines collapse).
    assert!(built.keys().any(|o| o.ends_with("span.eventlocationtext[1]")), "the location value is a bordered box: {built:?}");
    assert!(built.keys().all(|o| !o.contains("button.locbtn")), "lite leaves showInteractiveMaps false: no `.locbtn`");
    assert!(!cap["items"].as_array().unwrap().iter().any(|i| i["owner"].as_str().unwrap_or("").contains("eventmap")),
        "the not-ok map stub removed the skeleton before the dump");
    for (key, want_lines) in [("div.eventpopupdesc[1]", 4usize), ("span.eventlocationtext[1]", 2usize)] {
        let (ok, all, wm) = wrap_misses(&cap, &texts, key);
        println!("evpop2: wrap {key} {ok}/{all} lines (want {want_lines})");
        assert!(wm.is_empty(), "evpop2: {key} wrap misses:\n{}", wm.join("\n"));
        assert_eq!(all, want_lines, "evpop2: {key} wraps to {all} line(s), not {want_lines}");
    }

    // Mutation: a 2 px origin shift must break BOTH joins (geometry and text are load-bearing).
    let shifted: Map = built.iter().map(|(o, r)| (o.clone(), [r[0] + 2.0, r[1], r[2], r[3]])).collect();
    let (m2, t2, k2, _, _, _) = join(&cap, &shifted);
    let stext: TextMap = texts.iter().map(|(o, (s, x, y))| (o.clone(), (s.clone(), x + 2.0, *y))).collect();
    let (mt2, tt2, kt2, _, _, _) = text_join(&cap, &stext);
    println!("evpop2: 2 px mutation rejected (boxes {m2}+{k2}/{t2}, text {mt2}+{kt2}/{tt2})");
    assert!(m2 < t2, "a 2 px box shift did not fail the gate ({m2}/{t2})");
    assert!(mt2 < tt2, "a 2 px text shift did not fail the gate ({mt2}/{tt2})");
}

/// R5-2: `calendarWritebackEventActions` in its READY state — `.calendar-writeback-actions`
/// section (border-top only), the save-locally note, and the Manage/Delete button row. The status
/// registry is a payload stub, so no control-server or CalDAV call exists in the capture.
#[test]
fn event_popup_writeback_actions_match_the_capture() {
    let vp = "1920x1080";
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let rp = replay();
    let base = base_scene(vp, "lite", &table, &mut rp.borrow_mut());
    let f = facts_of("evpop3");
    assert!(f.writeback, "evpop3 is the writeback-eligible row");
    let z = Zone::load_named("America/Chicago");
    let pop = { let mut r = rp.borrow_mut(); build_popup_event(&f, &z, &table, &base, &mut r) };
    let full = base.with_items(pop.items.clone());
    let built = built_map(&full);
    let texts = text_map(&full);

    let sfx = if vp == "1920x1080" { "_base" } else { "" };
    let cap = json(&fix(&format!("scenes/evpop3_{vp}{sfx}.json")));
    let (matched, total, known_boxes, worst, misses, stale) = join(&cap, &built);
    println!("evpop3: popup boxes {matched}/{total} matched (+{known_boxes} known-open), worst edge delta {worst:.3} px");
    assert!(total >= 8, "only {total} captured popup boxes — join vacuous");
    assert!(misses.is_empty() && matched + known_boxes == total, "evpop3: popup box join misses:\n{}", misses.join("\n"));

    let (mt, tt, known_text, wt, tmiss, stale_t) = text_join(&cap, &texts);
    println!("evpop3: popup text {mt}/{tt} matched (+{known_text} known-open), worst origin delta {wt:.3} px");
    assert!(tt >= 10, "only {tt} captured popup text runs — text join vacuous");
    assert!(tmiss.is_empty() && mt + known_text == tt, "evpop3: popup text join misses:\n{}", tmiss.join("\n"));
    let mut started = stale;
    started.extend(stale_t);
    assert!(started.is_empty(), "KNOWN_OPEN rows now pass, remove them: {started:?}");

    assert!(built.keys().any(|o| o.ends_with("section.calendar-writeback-actions[0]")), "the actions section is a box: {built:?}");
    assert!(built.keys().any(|o| o.ends_with("button.calendar-writeback-btn.primary[0]")), "Manage event button");
    assert!(built.keys().any(|o| o.ends_with("button.calendar-writeback-btn.danger[1]")), "Delete event button");
    assert!(texts.values().any(|(s, _, _)| s == "Dashboard edits save locally first. Remote calendar sync follows."),
        "the section's own note is painted");

    let shifted: Map = built.iter().map(|(o, r)| (o.clone(), [r[0], r[1] + 2.0, r[2], r[3]])).collect();
    let (m2, t2, k2, _, _, _) = join(&cap, &shifted);
    println!("evpop3: 2 px mutation rejected ({m2}+{k2}/{t2} matched)");
    assert!(m2 < t2, "a 2 px box shift did not fail the gate ({m2}/{t2})");
}
