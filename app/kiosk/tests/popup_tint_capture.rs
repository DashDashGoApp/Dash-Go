#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F6c capture gate — the day popup's card TINT against the BALANCED WebKit frame
//! (`fixtures/visual/scenes/daycolors_1920x1080_base.json`, unit `daycolors`, 1920x1080 `balanced`,
//! payload `payload/daycolor.json`: four timed rows over TWO colored calendars — Studio `#e0524f`
//! and Workshop `#4f6ad8`). OT5 captured the Balanced twin of every dashboard unit; the lite frame
//! this gate used to read paints an OPAQUE blend the one-tier kiosk never produces (D52), so the
//! witness is the `_base` file.
//!
//! What this frame is the witness for: every `button.dt-list-card` carries `dtApplyCardColor`'s
//! inline declarations (`event-popup.js:238-251`) — `rgba(colour, 0.15)` on the list background,
//! a `border-color` at α 0.34 on all four edges, and a `.dt-card-dot` in the calendar's own
//! colour. `--dt-cal-color` is set by that function and consumed by NO stylesheet, so these
//! colours can only come from the inline style. D52: the timed day opens on the TIMELINE, so the
//! gate composes the LIST view explicitly (the view is built at open time and swapped by one tap).
//!
//! The gate joins three things on the card items: the BOXES (every popup box, 1 px per edge — the
//! `tests/popup_list_capture.rs` join), the RUNS (each card's title/time, 1 px origin) and the
//! COLOURS (background, the four border edges and the dot, within one byte per channel of
//! WebKit's).
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use dashgo_kiosk::layout::day_timeline::build_day_model;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{box_items, box_paints, build_dashboard, build_popup_day, data_from_payload, text_runs, DashScene, DayText, DayView, PopupDay};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::pin_today;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

type Rect = [f64; 4];
/// `(background, four border colours)` — painter channels (`0..255`, alpha `0..1`).
type Paints = ([f32; 4], [[f32; 4]; 4]);

fn base_scene(table: &StyleTable, rp: &mut Replay) -> Scene {
    let payload = json(&fix("payload/dash.json"));
    // OT5-3: the dashboard the popup opens over is the BALANCED capture twin.
    let fs = FeedScene::load(fix("scenes/dash_1920x1080_base.json").to_str().unwrap());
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
    build_dashboard(&data, &seam, (vw, vh), "balanced", &clock, &z, &chrome, table, rp).scene
}

/// `rgb()`/`rgba()` → channels on the painter's `0..255` / `0..1` scale.
fn css(s: &str) -> [f32; 4] {
    let inner = s.trim().trim_start_matches("rgba(").trim_start_matches("rgb(").trim_end_matches(')');
    let p: Vec<&str> = inner.split(',').map(str::trim).collect();
    let n = |i: usize, d: f32| p.get(i).and_then(|v| v.parse::<f32>().ok()).unwrap_or(d);
    [n(0, 0.0), n(1, 0.0), n(2, 0.0), n(3, 1.0)]
}

/// The composed List surface over the `daycolor` payload, plus the popup and its text source.
fn build(rp: &RefCell<Replay>) -> (Scene, PopupDay) {
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let base = base_scene(&table, &mut rp.borrow_mut());
    let pay = json(&fix("payload/daycolor.json"));
    let z: &'static Zone = Box::leak(Box::new(Zone::load_named("America/Chicago")));
    let today = pin_today(z, pay["pin"].as_array().unwrap());
    let day: &'static Value = Box::leak(Box::new(pay["day"].clone()));
    let day_ms = z.add_days_ms(today, day["d"].as_i64().unwrap_or(0));
    let evs: Vec<(i64, Option<i64>, bool)> = day["events"].as_array().unwrap().iter()
        .map(|e| (e["startMs"].as_i64().unwrap(), e["endMs"].as_i64(), e["allDay"].as_bool().unwrap_or(false))).collect();
    let model = build_day_model(z, day_ms, &evs, 1920.0, 1080.0);
    let dt = DayText::of(day, day_ms, z);
    let pop = { let mut r = rp.borrow_mut(); build_popup_day(&model, &dt, &table, &base, &mut r) };
    // D52: the Balanced `initial` (`day-popup.js:145`) presents the TIMELINE first; the List is
    // still built at open time, and the `daycolors` witness (its `_base` twin) is that List.
    assert_eq!(pop.active, 0, "the Balanced tier opens a timed day on the Timeline");
    let mut items = base.items.clone();
    let view = pop.views.iter().find(|v| v.view == DayView::List).expect("the List view is built");
    items.extend(view.items.iter().cloned());
    (base.with_items(items), pop)
}

/// Every captured popup box joined to the build by owner (1 px per edge).
fn box_join(cap: &Value, sc: &Scene) -> (usize, usize, f64, Vec<String>) {
    let built: HashMap<&str, Rect> = box_items(sc).into_iter()
        .map(|(o, r)| (Box::leak(o.into_boxed_str()) as &str, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect();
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

/// Each card's title/time run joined to the build (string + origin, 1 px).
fn run_join(cap: &Value, sc: &Scene) -> (usize, usize, f64, Vec<String>) {
    let built: HashMap<&str, (String, f32, f32)> = text_runs(sc).into_iter()
        .map(|(o, s, x, y)| (Box::leak(o.into_boxed_str()) as &str, (s, x, y))).collect();
    let (mut total, mut matched, mut worst, mut misses) = (0, 0, 0.0f64, Vec::new());
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        let leaf = o.rsplit('>').next().unwrap_or(o);
        let card_run = o.contains("div.daytimelinepop#pop[0]")
            && ["div.dt-list-title[", "div.dt-list-time["].iter().any(|w| leaf.starts_with(w));
        if it["k"].as_str() != Some("t") || !card_run { continue; }
        let want = it["s"].as_str().unwrap_or("");
        let first = it["g"].as_array().and_then(|g| g.first()).expect("glyph run");
        let (cx, cy) = (first[1].as_f64().unwrap(), first[2].as_f64().unwrap());
        total += 1;
        match built.get(o) {
            Some((s, bx, by)) => {
                let d = ((*bx - cx as f32).abs() as f64).max((*by - cy as f32).abs() as f64);
                worst = worst.max(d);
                if s != want { misses.push(format!("{o}: webkit {want:?} vs built {s:?}")); }
                else if d > 1.0 { misses.push(format!("{o}: origin webkit ({cx}, {cy}) vs built ({bx}, {by}) (maxd {d:.3})")); }
                else { matched += 1; }
            }
            None => misses.push(format!("{o}: no built run for {want:?}")),
        }
    }
    (matched, total, worst, misses)
}

/// The captured colours of the box item `pred` accepts.
fn cap_paints(cap: &Value, pred: impl Fn(&str) -> bool) -> Paints {
    let it = cap["items"].as_array().unwrap().iter().find(|it| {
        it["k"].as_str() == Some("b") && it["owner"].as_str().is_some_and(|o| pred(o))
    }).expect("the capture paints that box");
    let bg = css(it["bg"].as_str().expect("box background"));
    let bc = it["bc"].as_array().expect("box border colours");
    let mut edges = [[0.0f32; 4]; 4];
    for (i, e) in edges.iter_mut().enumerate() {
        *e = css(bc[i].as_str().expect("one border colour per edge"));
    }
    (bg, edges)
}

/// The built colours of the box item `pred` accepts.
fn built_paints(sc: &Scene, pred: impl Fn(&str) -> bool) -> Paints {
    let hit = box_paints(sc).into_iter().find(|(o, _, _, _)| pred(o)).expect("the build paints that box");
    (hit.1, hit.2)
}

/// One card's (and its dot's) owners, matched by card index.
fn card_owners(k: usize) -> (impl Fn(&str) -> bool + use<>, impl Fn(&str) -> bool + use<>) {
    let (card, dot) = (format!("button.dt-list-card[{k}]"), format!("button.dt-list-card[{k}]"));
    (
        move |o: &str| o.ends_with(&card),
        move |o: &str| o.contains(&dot) && o.ends_with("span.dt-card-dot[0]"),
    )
}

fn assert_within_one(cap: Paints, built: Paints, what: &str) {
    let pairs = [(cap.0, built.0, "background")].into_iter()
        .chain((0..4).map(|i| (cap.1[i], built.1[i], "border edge")))
        .collect::<Vec<_>>();
    for (c, b, label) in pairs {
        for ch in 0..4 {
            assert!((c[ch] - b[ch]).abs() <= 1.0,
                "{what} {label}: native {:?} vs WebKit {:?} (channel {ch})", b, c);
        }
    }
}

#[test]
fn day_popup_cards_carry_the_calendar_tint_the_capture_shows() {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as popup_day)");
    };
    let rp = RefCell::new(Replay::new(load_faces(&dir)));
    let (sc, _pop) = build(&rp);
    let cap = json(&fix("scenes/daycolors_1920x1080_base.json"));
    assert_eq!(cap["profile"].as_str(), Some("balanced"), "the frame is the one tier the kiosk paints");
    assert_eq!(cap["htmlClass"].as_str(), Some(""), "and the Balanced root carries no profile class");
    assert_eq!(cap["payload"].as_str(), Some("payload/daycolor.json"), "and the colored payload");

    let (matched, total, worst, misses) = box_join(&cap, &sc);
    println!("daycolors: popup boxes {matched}/{total} matched, worst edge delta {worst:.3} px");
    assert!(total >= 15, "only {total} captured popup boxes — join vacuous");
    assert_eq!(matched, total, "daycolors: popup box join misses:\n{}", misses.join("\n"));

    let (mt, tt, wt, tmiss) = run_join(&cap, &sc);
    println!("daycolors: card runs {mt}/{tt} matched, worst origin delta {wt:.3} px");
    assert!(tt >= 8, "only {tt} captured card runs — run join vacuous");
    assert_eq!(mt, tt, "daycolors: card run join misses:\n{}", tmiss.join("\n"));

    for k in 0..4 {
        let (card, dot) = card_owners(k);
        assert_within_one(cap_paints(&cap, &card), built_paints(&sc, &card), &format!("card {k}"));
        // The dot paints NO border (width 0), so only its background is a colour the tint owns —
        // WebKit's computed `border-color` there is the inherited `--dim`, not a card fact.
        let (cbg, _) = cap_paints(&cap, &dot);
        let (bbg, _) = built_paints(&sc, &dot);
        for ch in 0..4 {
            assert!((cbg[ch] - bbg[ch]).abs() <= 1.0, "card {k} dot background: native {bbg:?} vs WebKit {cbg:?} (channel {ch})");
        }
    }

    // Non-vacuity: the frame really carries TWO different calendar colours, and neither is the
    // stock green the painters used before this chunk (`rgba(127,214,168,0.10)`).
    let red = cap_paints(&cap, |o| o.ends_with(">button.dt-list-card[0]")).0;
    let blue = cap_paints(&cap, |o| o.ends_with(">button.dt-list-card[2]")).0;
    assert!((red[0] - blue[0]).abs() > 5.0, "the two calendars must tint differently: {red:?} vs {blue:?}");
    assert!(red[3] > 0.10 && red[3] < 0.25 && blue[3] > 0.10 && blue[3] < 0.25,
        "the Balanced tint is TRANSLUCENT (α 0.15 list): {red:?} / {blue:?}");
    assert!((red[0] - 127.0).abs() > 5.0 || (red[1] - 214.0).abs() > 5.0, "not the stock green: {red:?}");
}
