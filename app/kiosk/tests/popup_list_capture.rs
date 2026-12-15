#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F3g gate — the day popup's LIST view vs the two committed 1920x1080 WebKit captures.
//!
//! Ground truth: `fixtures/visual/scenes/daylist_1920x1080.json` (`payload/day.json`, six timed
//! rows, the popup opened on 1.5.26's lite-tier initial view) and
//! `fixtures/visual/scenes/dayallday_1920x1080.json` (`payload/dayallday.json`, two all-day rows,
//! no timed rows). Both are 1920x1080 `profile-lite`, so both surfaces ARE the List: the timed day
//! opens on the List under the lite tier (`day-popup.js:145`, `dtLiteDayPopupProfile() &&
//! model.timed.length ? 'list' : …`) and an all-day-only day opens on the List in every tier.
//!
//! The machinery is `tests/popup_day.rs`'s, unchanged — the same lite base scene
//! (`build_dashboard` over `payload/dash.json` + the measured app-shell seam), the same
//! `built_map`/`text_map`/`join`/`find_rect`, the same owner-keyed 1 px-per-edge box join and
//! exact-string text join. The ONE difference is the composed view: `tests/popup_day.rs` composes
//! `timeline_view(&pop)` because its captures are TIMELINE surfaces; these captures are LIST
//! surfaces, so this file composes `list_view(&pop)`.
//!
//! Test A (`daylist`) joins every captured popup box and text run, prints the worst edge delta and
//! carries a mutation proof. The mutations are chosen for THIS surface: an hour step (the grid
//! geometry) must leave the List join untouched — the List has no grid, which is also the proof
//! that the joined surface is the List and not the Timeline `tests/popup_day.rs` composes — while
//! list-relevant changes (a dropped row, a 2 px origin shift, a 2 px text shift) must fail it.
//! Test B (`dayallday`) joins the same way and additionally pins the SHAPE the capture proves: an
//! all-day-only day is a List of cards plus the bar, with no `.dt-grid`, no `.dt-allday` section
//! and a single (List) toggle.
//!
//! What the two captures settled (they are the witness — nothing here was re-blessed):
//! - `.dt-list-card` is 69 px, not 48: the card carries a `.dt-list-meta` row (`margin-top:6`,
//!   a 15 px `.dt-card-cal` line, `day-timeline-popup.css:118,49-52`) for every event whose
//!   calendar is known, and the kiosk's own source always knows one (`EventsCache.cal_name`).
//!   `day_boxes::list_card_h` now includes that row and `popup_list` paints its 8 px
//!   `.dt-card-dot` at +44.5 px from the card top. The row's NAME span has no source in the
//!   exported day payload (no `cal` object), so it stays out of the text join — the same
//!   exclusion `tests/popup_day.rs` makes for `div.dt-card-cal>span`.
//! - The all-day-only bar's `.dt-viewtoggle` is 73.125 px wide: a single-button bar must not
//!   carry the 4 px inter-button margin (`popup_view`), which it did (77.125).
//! - `.dt-list-time` is right-aligned on a MONO run WebKit hints to 8 px per glyph (104 px for
//!   `09:00 – 10:30`, 56 px for `All day`), not the 7.8 px the face measures un-hinted.
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use dashgo_kiosk::layout::day_timeline::{build_day_model, DayModel};
use dashgo_kiosk::render::{load_faces, Item, Replay, Scene};
use dashgo_kiosk::scene_build::{box_items, build_dashboard, build_popup_day, data_from_payload, text_runs, DashScene, DayText, DayView, PopupDay};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::pin_today;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as popup_day)");
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}

/// The dashboard the popup opens over — `tests/popup_day.rs::base_scene` verbatim: a
/// `profile-lite` 1920x1080 base built by `build_dashboard` with the app-shell seam.
fn base_scene(vp: &str, profile: &str, table: &StyleTable, rp: &mut Replay) -> Scene {
    let payload = json(&fix("payload/dash.json"));
    let scene_file = fix(&format!("scenes/dash_{vp}.json"));
    let fs = FeedScene::load(scene_file.to_str().unwrap());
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

/// `tests/popup_day.rs::day_model`, parameterised by payload: the C3 day model plus the day
/// object and the day's local midnight — the facts `build_popup_day` spells its text from.
fn day_model(payload: &str, vp: &str) -> (DayModel, Value, i64) {
    let pay = json(&fix(payload));
    let (vw, vh) = if vp == "1920x1080" { (1920.0, 1080.0) } else { (1024.0, 600.0) };
    let z = Zone::load_named("America/Chicago");
    let pin = pay["pin"].as_array().unwrap();
    let today = pin_today(&z, pin);
    let day = pay["day"].clone();
    let day_ms = z.add_days_ms(today, day["d"].as_i64().unwrap_or(0));
    let evs: Vec<(i64, Option<i64>, bool)> = day["events"].as_array().unwrap().iter()
        .map(|e| (e["startMs"].as_i64().unwrap(), e["endMs"].as_i64(), e["allDay"].as_bool().unwrap_or(false))).collect();
    (build_day_model(&z, day_ms, &evs, vw, vh), day, day_ms)
}

type Rect = [f64; 4];
type Map = HashMap<String, Rect>;
type TextMap = HashMap<String, (String, f32, f32)>;

/// The built box items of `sc` keyed by owner.
fn built_map(sc: &Scene) -> Map {
    box_items(sc).into_iter().map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect()
}

/// The structural join: every captured popup box that paints a rect, matched by owner key.
/// Returns (matched, total, worst per-edge delta, misses).
fn join(cap: &Value, built: &Map) -> (usize, usize, f64, Vec<String>) {
    let (mut total, mut matched, mut worst, mut misses) = (0, 0, 0.0f64, Vec::new());
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if !o.contains(">div.show#scrim") || it["k"].as_str() != Some("b") { continue; }
        let Some(r) = it["r"].as_array() else { continue };
        let c: Vec<f64> = r.iter().map(|x| x.as_f64().unwrap()).collect();
        total += 1;
        match built.get(o) {
            Some(b) => {
                let d = (0..4).map(|i| (b[i] - c[i]).abs()).fold(0.0f64, f64::max);
                worst = worst.max(d);
                if d <= 1.0 { matched += 1; } else { misses.push(format!("{o}: webkit {c:?} vs built {b:?} (maxd {d:.3})")); }
            }
            None => misses.push(format!("{o}: no built item")),
        }
    }
    (matched, total, worst, misses)
}

/// The built text runs of `sc` keyed by owner: `(string, origin x, origin y)`.
fn text_map(sc: &Scene) -> TextMap {
    text_runs(sc).into_iter().map(|(o, s, x, y)| (o, (s, x, y))).collect()
}

/// A captured text item is popup TEXT when its owner leaf is one of the runs the popup spells:
/// the header (`#poptitle`, `#popwhen`, the `#popclose` glyph) and each LIST card's
/// `div.dt-list-title` / `div.dt-list-time` (`dtBuildListCard`, `event-popup.js:277-303`).
/// The toggle labels are outside `#pophead` but inside the popup and are joined too
/// (`button.dt-viewbtn`, `dtBuildViewBar`). Calendar-name spans (`div.dt-card-cal>span`) are
/// excluded exactly as `tests/popup_day.rs` excludes them: the payload carries no `cal` object,
/// so those runs have no source string in the native model.
fn popup_text_owner(o: &str) -> bool {
    let leaf = o.rsplit('>').next().unwrap_or(o);
    o.contains("div.daytimelinepop#pop[0]")
        && ["div#poptitle", "div#popwhen", "button#popclose", "div.dt-list-title", "div.dt-list-time", "button.dt-viewbtn"]
            .iter().any(|w| leaf.starts_with(&format!("{w}[")))
}

/// The text join: (matched, total, worst origin delta, misses).
fn text_join(cap: &Value, built: &TextMap) -> (usize, usize, f64, Vec<String>) {
    let (mut total, mut matched, mut worst, mut misses) = (0, 0, 0.0f64, Vec::new());
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if it["k"].as_str() != Some("t") || !popup_text_owner(o) { continue; }
        let want = it["s"].as_str().unwrap_or("");
        let first = it["g"].as_array().and_then(|g| g.first()).expect("glyph run");
        let (cx, cy) = (first[1].as_f64().unwrap(), first[2].as_f64().unwrap());
        total += 1;
        match built.get(o) {
            Some((s, bx, by)) => {
                let d = ((bx - cx as f32).abs() as f64).max((by - cy as f32).abs() as f64);
                worst = worst.max(d);
                if s != want {
                    misses.push(format!("{o}: webkit {want:?} vs built {s:?}"));
                } else if d > 1.0 {
                    misses.push(format!("{o}: origin webkit ({cx}, {cy}) vs built ({bx}, {by}) (maxd {d:.3})"));
                } else { matched += 1; }
            }
            None => misses.push(format!("{o}: no built text item for {want:?}")),
        }
    }
    (matched, total, worst, misses)
}

fn find_rect(m: &Map, suffix: &str) -> Option<Rect> {
    let want = format!(">{suffix}");
    m.iter().find(|(k, _)| k.ends_with(&want)).map(|(_, r)| *r)
}

/// The LIST view's items from a build — what these two captures show.
fn list_view(pop: &PopupDay) -> Vec<Arc<Item>> {
    pop.views
        .iter()
        .find(|v| v.view == DayView::List)
        .expect("a day with rows stages a list view")
        .items
        .clone()
}

/// Compose `base` + the List view and return the joined counts for `cap`.
fn compose(base: &Scene, pop: &PopupDay) -> Scene {
    let mut items = base.items.clone();
    items.extend(list_view(pop).iter().cloned());
    base.with_items(items)
}

#[test]
fn day_list_view_matches_the_capture() {
    let vp = "1920x1080";
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let rp = replay();
    let base = base_scene(vp, "balanced", &table, &mut rp.borrow_mut());
    let (model, day, day_ms) = day_model("payload/day.json", vp);
    assert!(model.timeline.is_some(), "the timed day payload stages a timeline");
    let z = Zone::load_named("America/Chicago");
    let dt = DayText::of(&day, day_ms, &z);
    let pop = { let mut r = rp.borrow_mut(); build_popup_day(&model, &dt, &table, &base, &mut r) };
    // D52: the Balanced `initial` (`day-popup.js:145`) presents the TIMELINE on a timed day; the
    // List is still built at open time (a toggle tap is a swap, not a rebuild), and the `daylist`
    // capture is that List — so this gate keeps joining the List view it has always joined.
    assert_eq!(pop.active, 0, "the timed day presents the Timeline first (day-popup.js:145)");
    let full = compose(&base, &pop);

    let built = built_map(&full);
    let in_pop = |o: &&String| o.contains("div.daytimelinepop#pop[0]");
    let pboxes = built.keys().filter(in_pop).count();
    let pruns = text_map(&full).keys().filter(in_pop).count();
    println!("{vp}: built popup boxes {pboxes}, runs {pruns}");
    assert!(pboxes >= 20, "non-vacuity — only {pboxes} popup boxes");
    assert!(pruns >= 8, "non-vacuity — only {pruns} popup runs");

    // OT5-3: the 1920x1080 witness is the BALANCED twin (`daylist_1920x1080_base`), which paints
    // the same List surface.
    let cap = json(&fix(&format!("scenes/daylist_{vp}_base.json")));
    let (matched, total, worst, misses) = join(&cap, &built);
    println!("daylist: popup boxes {matched}/{total} matched, worst edge delta {worst:.3} px");
    assert!(total >= 15, "only {total} captured popup boxes — join vacuous");
    assert_eq!(matched, total, "daylist: popup box join misses:\n{}", misses.join("\n"));

    let texts = text_map(&full);
    let (mt, tt, wt, tmiss) = text_join(&cap, &texts);
    println!("daylist: popup text {mt}/{tt} matched, worst origin delta {wt:.3} px");
    assert!(tt >= 8, "only {tt} captured popup text runs — text join vacuous");
    assert_eq!(mt, tt, "daylist: popup text join misses:\n{}", tmiss.join("\n"));

    // The painted list shape: one card per event, inside `.dt-list`, and no grid.
    assert!(find_rect(&built, "div.dt-grid[0]").is_none(), "the List view paints no `.dt-grid`");
    assert!(find_rect(&built, "div.dt-allday[0]").is_none(), "the List view paints no `.dt-allday`");
    for k in 0..6 {
        assert!(built.keys().any(|o| o.ends_with(&format!("button.dt-list-card[{k}]"))), "card {k} is painted");
    }

    // (c) Mutation 1 — an HOUR STEP: the List has no grid, so growing the grid must leave this
    // join byte-identical. That is the discrimination proof that the surface joined is the List
    // and not the Timeline (`tests/popup_day.rs` composes the Timeline and the same edit moves it).
    let mut hourly = model.clone();
    if let Some(t) = hourly.timeline.as_mut() { t.grid_height_px += t.hour_px as f64; }
    let pop_h = { let mut r = rp.borrow_mut(); build_popup_day(&hourly, &dt, &table, &base, &mut r) };
    let (m1, t1, w1, _) = join(&cap, &built_map(&compose(&base, &pop_h)));
    println!("daylist: hour-step mutation leaves the List join at {m1}/{t1} (worst {w1:.3} px)");
    assert_eq!((m1, t1), (matched, total), "an hour step moved the LIST — this surface is not the list");

    // (c) Mutation 2 — a row count change: dropping a row must fail the join (the stack and the
    // panel are sized by it).
    let mut fewer = model.clone();
    if let Some(t) = fewer.timeline.as_mut() { let n = t.laid.len(); t.laid.truncate(n - 1); }
    fewer.timed_idx.pop();
    let pop_f = { let mut r = rp.borrow_mut(); build_popup_day(&fewer, &dt, &table, &base, &mut r) };
    let (m2, t2, _, _) = join(&cap, &built_map(&compose(&base, &pop_f)));
    println!("daylist: row-count mutation rejected ({m2}/{t2} matched)");
    assert!(m2 < t2, "dropping a row did not fail the gate ({m2}/{t2})");

    // (c) Mutation 3 — the popup ORIGIN: shift every built box 2 px right; the join must reject it.
    let shifted: Map = built.iter().map(|(o, r)| (o.clone(), [r[0] + 2.0, r[1], r[2], r[3]])).collect();
    let (m3, t3, _, _) = join(&cap, &shifted);
    println!("daylist: 2 px origin mutation rejected ({m3}/{t3} matched)");
    assert!(m3 < t3, "a 2 px origin shift did not fail the gate ({m3}/{t3})");

    // (c) Mutation 4 — the text ORIGIN: shift every run 2 px and the text join must fail.
    let moved: TextMap = texts.iter().map(|(o, (s, x, y))| (o.clone(), (s.clone(), x + 2.0, *y))).collect();
    let (m4, t4, _, _) = text_join(&cap, &moved);
    println!("daylist: 2 px text shift rejected ({m4}/{t4} matched)");
    assert!(m4 < t4, "a 2 px text shift did not fail the text gate ({m4}/{t4})");
}

#[test]
fn all_day_only_day_is_a_list_of_cards() {
    let vp = "1920x1080";
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let rp = replay();
    let base = base_scene(vp, "balanced", &table, &mut rp.borrow_mut());
    let (model, day, day_ms) = day_model("payload/dayallday.json", vp);
    assert!(model.timeline.is_none(), "an all-day-only day stages no timeline");
    assert_eq!(model.all_day_idx.len(), 2, "two all-day rows");
    let z = Zone::load_named("America/Chicago");
    let dt = DayText::of(&day, day_ms, &z);
    let pop = { let mut r = rp.borrow_mut(); build_popup_day(&model, &dt, &table, &base, &mut r) };
    assert_eq!(pop.views.len(), 1, "no timed rows means a single view: the List");
    assert_eq!(pop.active, 0, "and it is the presented one");
    let full = compose(&base, &pop);
    let built = built_map(&full);

    let cap = json(&fix(&format!("scenes/dayallday_{vp}_base.json")));
    let (matched, total, worst, misses) = join(&cap, &built);
    println!("dayallday: popup boxes {matched}/{total} matched, worst edge delta {worst:.3} px");
    assert!(total >= 8, "only {total} captured popup boxes — join vacuous");
    assert_eq!(matched, total, "dayallday: popup box join misses:\n{}", misses.join("\n"));

    let texts = text_map(&full);
    let (mt, tt, wt, tmiss) = text_join(&cap, &texts);
    println!("dayallday: popup text {mt}/{tt} matched, worst origin delta {wt:.3} px");
    assert!(tt >= 6, "only {tt} captured popup text runs — text join vacuous");
    assert_eq!(mt, tt, "dayallday: popup text join misses:\n{}", tmiss.join("\n"));

    // The SHAPE the capture proves: a List of cards + the viewbar, NOT a section plus a grid.
    let cards: std::collections::BTreeSet<String> = built.keys()
        .map(|o| o.rsplit('>').next().unwrap().to_string())
        .filter(|l| l.starts_with("button.dt-list-card["))
        .collect();
    assert_eq!(cards.iter().cloned().collect::<Vec<_>>(), vec!["button.dt-list-card[0]".to_string(), "button.dt-list-card[1]".to_string()],
        "one `.dt-list-card` per all-day row, got {cards:?}");
    assert!(find_rect(&built, "div.dt-list[0]").is_some(), "the `.dt-list` stack paints");
    assert!(find_rect(&built, "div.dt-viewbar[0]").is_some(), "the viewbar paints");
    assert!(find_rect(&built, "div.dt-grid[0]").is_none(), "no `.dt-grid` on an all-day-only day");
    assert!(built.keys().all(|o| !o.contains("dt-allday")), "no `.dt-allday` section");
    let cap_items = cap["items"].as_array().unwrap();
    let cap_has = |cls: &str| cap_items.iter().any(|i| i["owner"].as_str().map(|o| o.contains(cls)).unwrap_or(false));
    assert!(cap_has("button.dt-list-card"), "the capture itself shows list cards");
    assert!(!cap_has("dt-grid") && !cap_has("dt-allday"), "and no grid or all-day section");
}
