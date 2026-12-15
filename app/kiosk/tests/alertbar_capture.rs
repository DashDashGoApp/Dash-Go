#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! R7-alertbar gate — the `#alertbar` BANNER and the docked `#alerttab` TAB on the WHOLE dashboard,
//! against the committed WebKit captures.
//!
//! Ground truth: `fixtures/visual/scenes/alertbar_1920x1080.json` and `alerttab_1920x1080.json`
//! (payload `payload/alertbar.json` / `alerttab.json`, 1.5.26 in WebKitGTK 2.52.6 at the 1920x1080
//! LITE profile). The capture units seed the app's own `ALERTS` list and call the REAL
//! `renderAlerts()` (`tools/capture/scenes_boot.js` `_setAlerts`), so what is captured is the app's
//! banner painter. Both are RESTING frames: one SEVERE alert has no animation at all, and the
//! Extreme-only `alertpulse` opacity loop is pinned off in the capture override anyway
//! (`weather-alerts.css:35,39,52`; lite already stops it, `popups-alerts-maps.css:227-236`).
//!
//! Every captured banner box is joined by owner key within 1 px per edge, every captured text run by
//! owner key with the same whitespace-normalized string and a first-glyph origin within 1.5 px. A
//! miss is a defect in `scene_build::alertbar` unless it is named in [`KNOWN_OPEN`]; a known row
//! that starts passing fails the gate.
//!
//! ## What the captures settled (each was a decision the CSS alone does not make)
//! * the bar is the FULL viewport width and 50 px tall: `10+10` padding around a 30 px content line —
//!   the content height comes from the `.abdock` BUTTON (30 = `5+5` padding + `1+1` border + an 18 px
//!   `line-height:normal` box), not from the 26 px text line (`floor(23*1.16)`), because
//!   `align-items:flex-start` only tops them up;
//! * `.abdock`'s line box is 18 px, i.e. WebKit's UA `line-height:normal` for a `button` — the
//!   inherited `1.16` would have made it 17 and the bar 49 px;
//! * the HIDE run is painted in `Sans` (a form control does NOT inherit `font-family`), while the
//!   bar's own text is Libre Franklin;
//! * the docked tab is shrink-to-fit and RIGHT-anchored: `1920 - (9 + 1 + 41.921875 + 7) = 1861.078`,
//!   21 px tall (`3+4` padding + 1 px bottom border + the 13 px `floor(11*1.2)` line);
//! * in docked mode the bar is still in the DOM but parked at `translateY(-110%)`: the capture keeps
//!   its HIDE text node at y=-39 and drops the bar box. Nothing of it is on screen, so the builder
//!   paints the docked surface only — [`offscreen`] asserts every such captured item really is
//!   outside the viewport, so "we skipped it" can never hide a visible miss.
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use dashgo_kiosk::data::alerts::Alert;
use dashgo_kiosk::kiosk::alertbar::AlertBar;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::alertbar::{build_alert_banner, Mode};
use dashgo_kiosk::scene_build::{box_items, build_dashboard, data_from_payload, text_runs, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

/// Captured banner items this gate does NOT join. Empty: the capture joins whole.
const KNOWN_OPEN: &[(&str, &str)] = &[];

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as popup_alert_capture)");
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}

/// The dashboard the banner paints over — `tests/popup_alert_capture.rs::base_scene` verbatim, so the
/// body owner root (`html.profile-lite[0]>body[0]`) and the viewport are the captured ones.
/// The scene stem for a captured unit at `vp`: OT5-3 re-points every gate at the BALANCED twin of
/// the 1920x1080 witness (`<unit>_1920x1080_base.json`, OT0's capture); 1024x600 was already
/// balanced, so its shipped file IS the base frame.
fn scene_stem(unit: &str, vp: &str) -> String {
    if vp == "1920x1080" { format!("{unit}_{vp}_base") } else { format!("{unit}_{vp}") }
}

fn base_scene(vp: &str, profile: &str, table: &StyleTable, rp: &mut Replay) -> Scene {
    let payload = json(&fix("payload/dash.json"));
    let fs = FeedScene::load(fix(&format!("scenes/{}.json", scene_stem("dash", vp))).to_str().unwrap());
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

/// The alert the unit seeded, and the pinned "now" `fmtUntil` compared `ends` against.
fn alert_of(unit: &str, z: &Zone) -> (Alert, i64) {
    let pay = json(&fix(&format!("payload/{unit}.json")));
    let a = &pay["alerts"][0];
    let l = &a["endsLocal"];
    let n = |i: usize| l[i].as_i64().unwrap();
    // Payload months are 0-BASED (they feed JS `new Date(y, m, d)`); the zone helper is 1-based.
    let ends = z.utc_from_local_pick(n(0), n(1) + 1, n(2), n(3), if l.get(4).is_some() { n(4) } else { 0 }, 0, false);
    let pin = json(&fix("payload/dash.json"))["pin"].clone();
    let p: Vec<i64> = pin.as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
    let now = z.utc_from_local_pick(p[0], p[1] + 1, p[2], p[3], p[4], p[5], false);
    (Alert {
        event: a["event"].as_str().unwrap().into(),
        severity: a["severity"].as_str().unwrap().into(),
        area: a["area"].as_str().unwrap_or("").into(),
        headline: a["headline"].as_str().unwrap_or("").into(),
        desc: a["desc"].as_str().unwrap_or("").into(),
        instruction: a["instruction"].as_str().unwrap_or("").into(),
        ends_ms: Some(ends),
    }, now)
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

fn is_banner(o: &str) -> bool { o.contains("#alertbar") || o.contains("#alerttab") }
fn known(o: &str) -> bool { KNOWN_OPEN.iter().any(|(k, _)| o.contains(k)) }

/// A captured item parked outside the viewport (the DOCKED unit's `translateY(-110%)` bar). The
/// builder does not paint it; this proves nothing visible is being skipped.
fn offscreen(cap: &Value, it: &Value) -> bool {
    // A box reports its rect; a text item reports glyphs — its inline box top plus the face's line.
    let top = if it["k"].as_str() == Some("b") {
        it["r"][1].as_f64().unwrap_or(0.0) + it["r"][3].as_f64().unwrap_or(0.0)
    } else {
        it["g"].as_array().and_then(|g| g.first()).map(|g| g[2].as_f64().unwrap_or(0.0) + 24.0).unwrap_or(0.0)
    };
    let _ = cap;
    top <= 0.0
}

fn join(cap: &Value, built: &Map, skipped: &mut usize) -> (usize, usize, usize, f64, Vec<String>, Vec<&'static str>) {
    let (mut total, mut matched, mut known_hits, mut worst, mut misses) = (0, 0, 0, 0.0f64, Vec::new());
    let mut passing_known: Vec<&'static str> = Vec::new();
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if it["k"].as_str() != Some("b") || !is_banner(o) { continue }
        if offscreen(cap, it) { *skipped += 1; continue }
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

fn text_join(cap: &Value, built: &TextMap, skipped: &mut usize) -> (usize, usize, usize, f64, Vec<String>, Vec<&'static str>) {
    let (mut total, mut matched, mut known_hits, mut worst, mut misses) = (0, 0, 0, 0.0f64, Vec::new());
    let mut passing_known: Vec<&'static str> = Vec::new();
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if it["k"].as_str() != Some("t") || !is_banner(o) { continue }
        if offscreen(cap, it) { *skipped += 1; continue }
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

fn check_unit(unit: &str) {
    let vp = "1920x1080";
    let table = StyleTable::load(&fix(&format!("styles_{vp}.json"))).expect("S2 style table");
    let rp = replay();
    let base = base_scene(vp, "balanced", &table, &mut rp.borrow_mut());
    let z = Zone::load_named("America/Chicago");
    let (a, now) = alert_of(unit, &z);
    let docked = unit == "alerttab";
    let mode = if docked { Mode::Docked } else { Mode::Bar };
    let body = base.items.iter().find_map(|it| it.owner.clone().filter(|o| o.ends_with(">body[0]"))).expect("body root");
    let vw = table.viewport[0] as f64;
    let banner = { let mut r = rp.borrow_mut(); build_alert_banner(std::slice::from_ref(&a), 0, mode, "balanced", vw, &body, now, &z, &mut r, false) };
    assert_eq!(banner.mode, mode, "{unit}: display mode");
    let full = base.with_items(banner.items.clone());
    let built = built_map(&full);
    let texts = text_map(&full);

    let cap = json(&fix(&format!("scenes/{}.json", scene_stem(unit, vp))));
    let mut skipped = 0usize;
    let (matched, total, known_boxes, worst, misses, stale) = join(&cap, &built, &mut skipped);
    println!("{unit} {vp}: banner boxes {matched}/{total} matched (+{known_boxes} known-open, {skipped} offscreen), worst edge delta {worst:.3} px");
    // Non-vacuity: the BAR paints 2 boxes (the banner and the HIDE button — `.abtxt` is a bare span
    // with no box of its own) and the docked unit exactly 1 (the tab). Fewer means the join looked at
    // nothing.
    assert!(total >= if docked { 1 } else { 2 }, "{unit} {vp}: only {total} captured banner boxes — join vacuous");
    assert!(misses.is_empty() && matched + known_boxes == total, "{unit} {vp}: banner box join misses:\n{}", misses.join("\n"));

    let before = skipped;
    let (mt, tt, known_text, wt, tmiss, stale_t) = text_join(&cap, &texts, &mut skipped);
    // The LITE `alerttab` frame parked the hidden bar's HIDE text above the viewport (4 extra items);
    // the BALANCED frame does not lay the parked bar at all, so nothing here may be skipped.
    assert_eq!(skipped - before, 0, "{unit}: the balanced capture paints no off-viewport banner text");
    println!("{unit} {vp}: banner text {mt}/{tt} matched (+{known_text} known-open), worst origin delta {wt:.3} px, {skipped} offscreen total");
    assert!(tt >= if docked { 1 } else { 2 }, "{unit} {vp}: only {tt} captured banner text runs — text join vacuous");
    assert!(tmiss.is_empty() && mt + known_text == tt, "{unit} {vp}: banner text join misses:\n{}", tmiss.join("\n"));
    let mut started = stale;
    started.extend(stale_t);
    assert!(started.is_empty(), "KNOWN_OPEN rows now pass, remove them: {started:?}");

    // The strings the spec names, read back off the paint (not re-typed from the payload).
    if docked {
        assert!(texts.values().any(|(s, _, _)| s == "ALERT"), "{unit}: the tab paints the singular label");
        assert!(built.keys().any(|k| k.contains("div.sev-severe.show#alerttab[2]")), "{unit}: sev-severe + .show on #alerttab");
        assert!(texts.keys().all(|k| !k.contains("#alertbar")), "{unit}: the bar paints nothing while docked");
    } else {
        let want = "SEVERE THUNDERSTORM WARNING \u{b7} until 17:00";
        assert!(texts.values().any(|(s, _, _)| s == want), "{unit}: the bar paints {want:?}: {:?}", texts.values().map(|t| &t.0).collect::<Vec<_>>());
        assert!(texts.values().any(|(s, _, _)| s == "HIDE"), "{unit}: the dock button paints HIDE");
        assert!(built.keys().any(|k| k.contains("div.sev-severe.show#alertbar[1]")), "{unit}: sev-severe + .show on #alertbar");
        // The 30 px button is what makes the bar 50 px tall — a 29 px button would be 49.
        // `ends_with` — the TEXT items' owner paths also contain `#alertbar[1]`, so a `contains`
        // would find a run, not the banner box (the gate itself joins on the whole key).
        let bar = built.iter().find(|(k, _)| k.ends_with("#alertbar[1]")).map(|(_, r)| *r).unwrap();
        assert!((bar[3] - 50.0).abs() <= 1.0, "{unit}: bar height {} not the captured 50", bar[3]);
        let dock = built.iter().find(|(k, _)| k.ends_with(">button.abdock[0]")).map(|(_, r)| *r).unwrap();
        assert!((dock[3] - 30.0).abs() <= 1.0 && (dock[2] - 74.0).abs() <= 1.0, "{unit}: HIDE button {dock:?} not the captured 74x30");
    }

    // Mutation: a 2 px origin shift must fail the box join (non-vacuity of the geometry itself).
    let shifted: Map = built.iter().map(|(o, r)| (o.clone(), [r[0] + 2.0, r[1], r[2], r[3]])).collect();
    let mut sk2 = 0usize;
    let (m2, t2, k2, _, _, _) = join(&cap, &shifted, &mut sk2);
    println!("{unit} {vp}: 2 px origin mutation rejected ({m2}+{k2}/{t2} matched)");
    assert!(m2 < t2, "a 2 px origin shift did not fail the gate ({m2}/{t2})");
}

#[test]
fn alert_bar_matches_the_capture() {
    check_unit("alertbar");
}

#[test]
fn alert_tab_matches_the_capture() {
    check_unit("alerttab");
}

/// The defaults identity: with NO alerts the banner is Hidden, [`AlertBar::mounted`] returns `None`,
/// and the dashboard scene is the untouched build (same items, same order, same hashes) — so the
/// composition hook cannot move a single pixel of the default dashboard.
#[test]
fn no_alerts_leaves_the_default_scene_byte_identical() {
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let rp = replay();
    let z = Zone::load_named("America/Chicago");
    let base = base_scene("1920x1080", "lite", &table, &mut rp.borrow_mut());
    let mut bar = AlertBar::default();
    let mounted = { let mut r = rp.borrow_mut(); bar.mounted(&base, 0, &z, &table, &mut r) };
    assert!(mounted.is_none(), "no alerts must not mount a banner");
    assert_eq!(bar.mode(0), Mode::Hidden);
    // And the same build with the bar machinery in the loop is the same scene, item for item.
    let again = base_scene("1920x1080", "lite", &table, &mut rp.borrow_mut());
    assert_eq!(again.items.len(), base.items.len());
    assert!(again.items.iter().zip(base.items.iter()).all(|(a, b)| a.hash == b.hash && a.owner == b.owner), "default scene moved");
}
