#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! R6 gate — the WEATHER DAY POPUP (`#pop.weatherpop`) vs the committed WebKit capture.
//!
//! Ground truth: `fixtures/visual/scenes/wxday_1920x1080.json`, the `wxday` capture unit (payload
//! `payload/wxday.json`, 1920x1080 `profile-lite`, 1.5.26 in WebKitGTK 2.52.6) with its `Show hourly`
//! disclosure EXPANDED — `showWxDayPopup(0)` then one click on `.wxhourtoggle` (`render(true)`,
//! `weather-icons.js:243`), `#pop` pinned at scrollTop 0 so both sides are unscrolled.
//!
//! What the capture settled (each one was a defect in `scene_build::popup_weather`):
//! * `#pop.weatherpop` has a THIRD tier — `@media (min-width:1600px) and (min-height:900px)` →
//!   `max-width:min(1320px,90vw)` (`popups-alerts-maps.css:311-317`) — so at 1920x1080 the panel is
//!   1320 wide, not the 1180 the `:280` rule would give (`:312` wins: later rule, same specificity);
//! * the hourly row grid is re-declared LATER in `event-popup-compact.css:73-92` and wins over
//!   `popups-alerts-maps.css:266,296`: `72px 30px minmax(48px,1fr) 54px`, `gap:7px`,
//!   `padding:8px 11px`, and the row's icon SVG is `1.24em` (`:139`) = 19.84 px, not one em;
//! * `#popwhen` is `#popwhen > span(inline-flex) > span(icon)>svg`, the SVG at `1.22em` of the
//!   30 px icon font = 36.594 px — that icon, not the 19 px text line, sets the row height (46 px
//!   head band taller than the builder's 30), and the condition RUN is owned by the wrapper span;
//! * `.wxhourtoggle` is re-sized by `touch-radar.css:15` (`min-height:48px;padding:10px 14px`), so the
//!   disclosure is 100x48 with its label 15 px inside, not a 32 px pill;
//! * `.wxhourtime` prints the HOUR ONLY (`00`..`23`): `FMT.hour` is `{hour:"numeric"}` with no
//!   minute (`data-core.js:83`), where the builder printed `HH:MM`;
//! * `.wxsummaryrow`'s three auto rows are STRETCHED to the card's `min-height:100px`
//!   (26/28/16) and every item is centred in its track, which moves the label/value/unit down
//!   (label 18 px from the card top, not 13);
//! * `.wxherohigh`'s `letter-spacing:-0.05em` (`:246`) narrows the 64 px run and the hero grid's
//!   first track is the temps pair's max-content width — the meta column starts 20 px after it.
//!
//! Every captured popup BOX is joined by owner key within 1 px per edge, and every captured TEXT
//! run (`k:"t"`) by owner key with an identical string and a first-glyph origin within 1.5 px. The
//! capture is the witness, never re-blessed: a miss is a defect in the builder unless it is named in
//! `KNOWN_OPEN` with its cause, and a known row that starts passing fails the gate.
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::popup_weather::{build_popup_weather, build_popup_weather_expanded};
use dashgo_kiosk::scene_build::{box_items, build_dashboard, data_from_payload, text_runs, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

/// Captured popup items this gate does NOT join yet. Empty: the capture joins whole. A row that stops
/// missing is a failure (the gate must stay a witness, not a wish list).
const KNOWN_OPEN: &[(&str, &str)] = &[];

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as popup_day)");
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}

/// The dashboard the popup opens over — `tests/popup_event_capture.rs::base_scene` verbatim.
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

/// The facts the capture opened: `payload/wxday.json`'s day 0 through the SAME reader the tap
/// trigger uses (`kiosk::wxpop::facts`) — never a hand-built struct, so the gate proves the
/// production path and not a fixture-shaped copy of it.
fn facts() -> dashgo_kiosk::scene_build::popup_weather::WeatherDayFacts {
    let pay = json(&fix("payload/wxday.json"));
    let data = data_from_payload(&pay);
    let z = Zone::load_named("America/Chicago");
    dashgo_kiosk::kiosk::wxpop::facts(&data, 0, &z).expect("day 0 is in the payload")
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

fn is_popup(o: &str) -> bool { o.contains("div.weatherpop#pop[0]") }
fn known(o: &str) -> bool { KNOWN_OPEN.iter().any(|(k, _)| o.contains(k)) }

/// The structural join: every captured popup box, matched by owner key within 1 px per edge.
fn join(cap: &Value, built: &Map) -> (usize, usize, usize, f64, Vec<String>, Vec<&'static str>) {
    join_skip(cap, built, &[])
}

fn join_skip(cap: &Value, built: &Map, skip: &[&str]) -> (usize, usize, usize, f64, Vec<String>, Vec<&'static str>) {
    let (mut total, mut matched, mut known_hits, mut worst, mut misses) = (0, 0, 0, 0.0f64, Vec::new());
    let mut passing_known: Vec<&'static str> = Vec::new();
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if it["k"].as_str() != Some("b") || !is_popup(o) { continue; }
        if skip.iter().any(|k| o.ends_with(k)) { continue; }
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

/// A wrapped inline span is ONE captured text item carrying the whole string (its glyphs sit on
/// two lines, the break marked only by the glyph y's); the build paints one run per wrapped line
/// (`span[0]~t0`, `~t1`, …). Join those back into the span's string + first-line origin.
fn wrapped_join(o: &str, built: &TextMap) -> Option<(String, f32, f32)> {
    let base = o.strip_suffix("~t0")?;
    let mut lines: Vec<(usize, &(String, f32, f32))> = built.iter().filter_map(|(k, v)| {
        let rest = k.strip_prefix(base)?.strip_prefix("~t")?;
        rest.parse::<usize>().ok().map(|i| (i, v))
    }).collect();
    if lines.len() < 2 { return None }
    lines.sort_by_key(|(i, _)| *i);
    let s = lines.iter().map(|(_, (s, _, _))| s.as_str()).collect::<Vec<_>>().join(" ");
    Some((s, lines[0].1.1, lines[0].1.2))
}

/// The text join: string identical, first-glyph origin within 1.5 px.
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
        let mut cands: Vec<(String, f32, f32)> = Vec::new();
        if let Some(v) = built.get(o) { cands.push(v.clone()); }
        if let Some(v) = wrapped_join(o, built) { cands.push(v); }
        let scored: Vec<(bool, f64, (String, f32, f32))> = cands.into_iter().map(|v| {
            let d = ((v.1 - cx as f32).abs() as f64).max((v.2 - cy as f32).abs() as f64);
            (v.0 == want && d <= 1.5, d, v)
        }).collect();
        match scored.iter().find(|s| s.0) {
            Some((_, d, _)) => {
                worst = worst.max(*d);
                matched += 1;
                if let Some((k, _)) = KNOWN_OPEN.iter().find(|(k, _)| o.contains(k)) { passing_known.push(k); }
            }
            None => {
                let msg = match scored.first() {
                    Some((_, _, (s, bx, by))) => format!("{o}: webkit {want:?}@({cx}, {cy}) vs built {s:?}@({bx}, {by})"),
                    None => format!("{o}: no built run for {want:?}"),
                };
                if known(o) { known_hits += 1; println!("KNOWN_OPEN text miss: {msg}"); } else { misses.push(msg); }
            }
        }
    }
    (matched, total, known_hits, worst, misses, passing_known)
}

struct Gate {
    boxes: (usize, usize, usize, f64),
    texts: (usize, usize, usize, f64),
    text_map: TextMap,
}

/// Run the join for one unit (`wxday` expanded / `wxdaycol` collapsed) and fail on any unexplained
/// miss. `floor` is the non-vacuity floor for (boxes, text runs).
fn gate(vp: &str, unit: &str, expanded: bool, floor: (usize, usize), content_coords: bool) -> Gate {
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let rp = replay();
    let base = base_scene(vp, "lite", &table, &mut rp.borrow_mut());
    let f = facts();
    assert_eq!(f.day_label, "Thursday, November 19");
    assert_eq!(f.hours.len(), 24, "the payload publishes 24 hourly rows for the pinned day");
    let pop = {
        let mut r = rp.borrow_mut();
        if expanded { build_popup_weather_expanded(&f, &table, &base, &mut r) }
        else { build_popup_weather(&f, &table, &base, &mut r) }
    };
    let full = base.with_items(pop.items.clone());
    let mut built = built_map(&full);
    let mut texts = text_map(&full);
    // OT5-3: the 1920x1080 witnesses are the BALANCED twins.
    let stem = if vp == "1920x1080" { format!("{unit}_{vp}_base") } else { format!("{unit}_{vp}") };
    let cap = json(&fix(&format!("scenes/{stem}.json")));

    // The COLLAPSED unit is compared in CONTENT coordinates only when the panel's own height is not
    // the thing under test: its panel is unclamped, so a missing block would drag every box down by a
    // constant. Both units join absolutely now that the source card is built (its 60 px is what makes
    // the collapsed panel the same height as WebKit's), so `content_coords` is only a fallback.
    if content_coords {
        let key = "div.weatherpop#pop[0]";
        let cap_panel = cap["items"].as_array().unwrap().iter()
            .find(|i| i["owner"].as_str().is_some_and(|o| o.ends_with(key)))
            .and_then(|i| i["r"].as_array())
            .map(|r| (r[0].as_f64().unwrap(), r[1].as_f64().unwrap())).expect("#pop in the capture");
        let b = built.iter().find(|(o, _)| o.ends_with(key)).map(|(_, r)| (r[0], r[1])).expect("#pop in the build");
        let (dx, dy) = (cap_panel.0 - b.0, cap_panel.1 - b.1);
        println!("{unit}: content coords, panel shift ({dx:.3}, {dy:.3})");
        built = built.into_iter().filter(|(o, _)| !o.ends_with(key))
            .map(|(o, r)| (o, [r[0] + dx, r[1] + dy, r[2], r[3]])).collect();
        texts = texts.into_iter().map(|(o, (s, x, y))| (o, (s, x + dx as f32, y + dy as f32))).collect();
    }
    let skip: &[&str] = if content_coords { &["div.weatherpop#pop[0]"] } else { &[] };
    let (matched, total, known_boxes, worst, misses, stale) = join_skip(&cap, &built, skip);
    println!("{unit}: popup boxes {matched}/{total} matched (+{known_boxes} known-open), worst edge delta {worst:.3} px");
    assert!(total >= floor.0, "{unit}: only {total} captured popup boxes — join vacuous");
    assert!(misses.is_empty(), "{unit}: popup box join misses:\n{}", misses.join("\n"));
    assert_eq!(matched + known_boxes, total, "{unit}: popup box join misses:\n{}", misses.join("\n"));

    let (mt, tt, known_text, wt, tmiss, stale_t) = text_join(&cap, &texts);
    println!("{unit}: popup text {mt}/{tt} matched (+{known_text} known-open), worst origin delta {wt:.3} px");
    assert!(tt >= floor.1, "{unit}: only {tt} captured popup text runs — text join vacuous");
    assert!(tmiss.is_empty(), "{unit}: popup text join misses:\n{}", tmiss.join("\n"));
    assert_eq!(mt + known_text, tt, "{unit}: popup text join misses:\n{}", tmiss.join("\n"));

    let mut started = stale;
    started.extend(stale_t);
    assert!(started.is_empty(), "{unit}: KNOWN_OPEN rows now pass, remove them: {started:?}");

    // Mutation 2: the card is what makes the collapsed panel 60 px taller than a build without it
    // (`popup_weather_sources::card_h` 46 + the 14 px `margin-top`), so dropping it must move the
    // panel by exactly that much. This is the positive proof that the joined panel height carries
    // the card and not just the boxes below the fold of the expanded unit.
    if !expanded {
        let mut bare = f.clone();
        bare.sources.clear();
        let shrunk = build_popup_weather(&bare, &table, &base, &mut rp.borrow_mut());
        let d = pop.panel[3] - shrunk.panel[3];
        println!("{unit}: without the sources card the panel is {d:.3} px shorter");
        assert!((d - 60.0).abs() <= 1.0, "{unit}: dropping the sources card moved the panel {d:.3} px, not 60");
    }

    // Mutation: a 2 px origin shift must fail the box join (non-vacuity of the geometry itself).
    let shifted: Map = built.iter().map(|(o, r)| (o.clone(), [r[0] + 2.0, r[1], r[2], r[3]])).collect();
    let (m2, t2, k2, _, _, _) = join_skip(&cap, &shifted, skip);
    println!("{unit}: 2 px origin mutation rejected ({m2}+{k2}/{t2} matched)");
    assert!(m2 < t2, "{unit}: a 2 px origin shift did not fail the gate ({m2}/{t2})");
    Gate { boxes: (matched, total, known_boxes, worst), texts: (mt, tt, known_text, wt), text_map: texts }
}

/// Every painted string, plus each wrapped span joined back (`~t0`, `~t1`, … → one string, so a
/// CSS-wrapped line still reads as the span's full text).
fn painted_strings(texts: &TextMap) -> Vec<String> {
    let mut out: Vec<String> = texts.values().map(|(s, _, _)| s.clone()).collect();
    for k in texts.keys() {
        if k.ends_with("~t0") {
            if let Some(w) = wrapped_join(k, texts) { out.push(w.0); }
        }
    }
    out
}

fn hour_labels(texts: &TextMap) -> Vec<String> {
    let mut v: Vec<String> = texts.iter().filter(|(o, _)| o.contains("wxhourtime")).map(|(_, (s, _, _))| s.clone()).collect();
    v.sort();
    v
}

#[test]
fn weather_popup_matches_the_capture() {
    let g = gate("1920x1080", "wxday", true, (30, 90), false);
    let texts = &g.text_map;
    // The content the unit is about: the expanded day's own strings, one run per hourly row, and the
    // disclosure reading `Show fewer` (the collapsed view is the `wxdaycol` unit).
    for want in ["Thursday, November 19", "68\u{b0}", "/ 45\u{b0}", "Feels up to 66\u{b0}", "Hourly", "Show fewer",
                 "0.09\" total", "6.4", "High", "07:05", "16:42"] {
        assert!(texts.values().any(|(s, _, _)| s == want), "missing painted string {want:?}");
    }
    let labels = hour_labels(texts);
    assert_eq!(labels.len(), 24, "expanded view paints every hour of the day, got {labels:?}");
    for want in ["00", "07", "13", "23"] {
        assert!(labels.iter().any(|s| s == want), "hour cell {want:?} missing from {labels:?}");
    }
    assert!(!labels.iter().any(|s| s.contains(':')), "`FMT.hour` prints the hour only: {labels:?}");
    println!("wxday: boxes {}/{} text {}/{}", g.boxes.0, g.boxes.1, g.texts.0, g.texts.1);
}

#[test]
fn weather_popup_collapsed_matches_the_capture() {
    let g = gate("1920x1080", "wxdaycol", false, (15, 40), false);
    let texts = &g.text_map;
    // `render(false)` = `compactHourlyIndexes` (10 of 24 on the wide tier, step 3 -> 8 rows) and the
    // disclosure still reads `Show hourly` — and the pill is 107 wide (11 characters) instead of 100.
    let painted = painted_strings(texts);
    for want in ["Thursday, November 19", "Hourly", "Show hourly",
                 // `appendWeatherSourceDetails`' collapsed card: the summary (CSS-uppercased) and the
                 // one `Unavailable` row per configured provider (`weather-blend.js:279-303`).
                 "WEATHER SOURCES \u{b7} 1 SOURCE \u{b7} TAP TO SHOW", "Open-Meteo", "Unavailable",
                 "free \u{b7} no key \u{b7} non-commercial \u{b7} hourly + 16-day", "No response"] {
        assert!(painted.iter().any(|s| s == want), "missing painted string {want:?}");
    }

    let labels = hour_labels(texts);
    assert_eq!(labels.len(), 8, "compact set is 8 of 24 rows on the wide tier, got {labels:?}");
    assert_eq!(labels, vec!["00", "03", "06", "09", "12", "15", "18", "21"]);
    println!("wxdaycol: boxes {}/{} text {}/{}", g.boxes.0, g.boxes.1, g.texts.0, g.texts.1);
}
