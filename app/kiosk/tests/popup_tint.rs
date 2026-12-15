#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F6c gate — the calendar-colour tint every day-popup card carries (`dtApplyCardColor`,
//! `event-popup.js:238-251`), asserted on SYNTHETIC events with distinct calendar colours.
//!
//! 1.5.26 writes three inline declarations per card, so these are the values the browser paints —
//! there is no stylesheet behind them (`--dt-cal-color` is set at `:242` and consumed NOWHERE):
//!
//! | tier | background | border (4 edges) | border-left |
//! |---|---|---|---|
//! | lite | opaque `rgb()` of the colour over the PANEL base, α 0.15 list / 0.17 timeline+allday | same blend, α 0.34 | the raw colour |
//! | base | `rgba(colour, 0.15|0.17)` | `rgba(colour, 0.34)` | the raw colour |
//!
//! The expected strings below are derived from those expressions by hand (the panel base is
//! `--panel rgba(255,255,255,0.025)` over `--bg #0a0a0d` = `rgb(16, 16, 19)`, `dtPanelBaseRGB`
//! `:144-148`), and the same arithmetic is confirmed channel-for-channel by the committed WebKit
//! frames (`scenes/daylist_1920x1080.json` paints `rgb(33, 46, 41)`/`rgb(54, 83, 70)` for a
//! `#7fd6a8` card, `scenes/day_1024x600.json` `rgba(127, 214, 168, 0.17)`/`…0.34`).
//!
//! The three events are one red calendar (`#e0524f`), one blue (`#4f6ad8`) and one with NO colour
//! at all — `dtEventColor`'s `var(--accent)` fallback, whose two tiers differ on purpose: the lite
//! branch blends the RESOLVED accent, the base branch falls back to `dtColorToRgba`'s literal
//! `rgba(127,214,168,…)` (`:149-152`).
use std::cell::RefCell;
use std::path::PathBuf;

use dashgo_kiosk::layout::day_timeline::{build_day_model, DayModel};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{box_items, box_paints, build_dashboard, build_popup_day, data_from_payload, DashScene, DayText, DayView, PopupDay};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::pin_today;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json_at(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as popup_day)");
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}

/// A `profile-lite` (or base-tier) 1920x1080/1024x600 base, `tests/popup_list_capture.rs` verbatim.
fn base_scene(vp: &str, profile: &str, table: &StyleTable, rp: &mut Replay) -> Scene {
    let payload = json_at(&fix("payload/dash.json"));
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

/// Three timed rows on two calendars plus one all-day row with a third colour, over the pinned
/// 2026-11-19 (America/Chicago) — the epoch of `payload/day.json`'s rows.
fn payload() -> Value {
    json!({ "pin": [2026, 10, 19, 12, 0, 0], "day": { "d": 0, "events": [
        { "startMs": 1795100400000i64, "endMs": 1795105800000i64, "title": "Studio Session", "color": "#e0524f" },
        { "startMs": 1795107600000i64, "endMs": 1795113000000i64, "title": "Workshop Repair", "color": "#4f6ad8" },
        { "startMs": 1795118400000i64, "endMs": 1795122000000i64, "title": "Household Errand" },
        { "startMs": 1795068000000i64, "allDay": true, "title": "Bin Day", "color": "#d9c074" },
    ]}})
}

/// The C3 day model + the payload day object + its local midnight (`tests/popup_day.rs`'s seam).
fn day_model(vp: &str) -> (DayModel, Value, i64) {
    let pay = payload();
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

/// `rgb()`/`rgba()` channels as the painter stores them (`0..255`, alpha `0..1`).
fn css(s: &str) -> [f32; 4] {
    let inner = s.trim().trim_start_matches("rgba(").trim_start_matches("rgb(").trim_end_matches(')');
    let p: Vec<&str> = inner.split(',').map(str::trim).collect();
    let n = |i: usize, d: f32| p.get(i).and_then(|v| v.parse::<f32>().ok()).unwrap_or(d);
    [n(0, 0.0), n(1, 0.0), n(2, 0.0), n(3, 1.0)]
}

/// One painted card's `(background, border colours, border widths)` — `prefix` is the card's own
/// key (`button.dt-event`, whose owner also carries the `.dt-event-<mode>` class, or
/// `button.dt-list-card`/`button.dt-allday-card`), `k` its index in paint order.
fn card_paint(sc: &Scene, prefix: &str, k: usize) -> ([f32; 4], [[f32; 4]; 4], [f32; 4]) {
    let tail = format!("[{k}]");
    let hit = box_paints(sc)
        .into_iter()
        .find(|(o, _, _, _)| o.contains(prefix) && o.ends_with(&tail) && !o.contains("dt-card-dot"));
    let (_, bg, bc, bw) = hit.unwrap_or_else(|| panic!("no painted `{prefix}[{k}]`"));
    (bg, bc, bw)
}

/// One painted card's `(background, border colours, border widths)` by owner suffix.
fn paint_of(sc: &Scene, suffix: &str) -> ([f32; 4], [[f32; 4]; 4], [f32; 4]) {
    box_paints(sc)
        .into_iter()
        .find(|(o, _, _, _)| o.ends_with(&format!(">{suffix}")))
        .map(|(_, bg, bc, bw)| (bg, bc, bw))
        .unwrap_or_else(|| panic!("no painted box `{suffix}` in {:?}", box_items(sc).len()))
}

fn assert_colour(label: &str, got: [f32; 4], want: &str) {
    let w = css(want);
    for c in 0..4 {
        assert!((got[c] - w[c]).abs() < 0.01, "{label}: channel {c} native {:?} vs 1.5.26 {want} ({w:?})", got);
    }
}

/// The composed scene of one view, over `base`.
fn view_scene(base: &Scene, pop: &PopupDay, v: DayView) -> Scene {
    let mut items = base.items.clone();
    let view = pop.views.iter().find(|x| x.view == v).unwrap_or_else(|| panic!("no {v:?} view"));
    items.extend(view.items.iter().cloned());
    base.with_items(items)
}

/// Card index of `title` in `dt.list_rows()` order — the List view paints rows in that order.
fn list_index(dt: &DayText, title: &str) -> usize {
    dt.list_rows().iter().position(|r| r.1 == title).unwrap_or_else(|| panic!("no list row {title:?}"))
}

#[test]
fn every_card_keeps_the_calendar_colour_alpha_1920() {
    let rp = replay();
    let vp = "1920x1080";
    // D52: one tier. The card carries `dtColorToRgba`'s translucent channels at BOTH viewports —
    // the OPAQUE `dtOpaque` blend the lite tier painted (`event-popup.js:245-247`) is gone.
    let table = StyleTable::load(&fix(&format!("styles_{vp}.json"))).expect("S2 style table");
    let base = base_scene(vp, "balanced", &table, &mut rp.borrow_mut());
    let (model, day, day_ms) = day_model(vp);
    let z = Zone::load_named("America/Chicago");
    let dt = DayText::of(&day, day_ms, &z);
    let pop = { let mut r = rp.borrow_mut(); build_popup_day(&model, &dt, &table, &base, &mut r) };
    // D52: the Balanced `initial` presents the Timeline; the List is still built (one toggle away).
    assert_eq!(pop.active, 0, "the Balanced tier opens a timed day on the Timeline (day-popup.js:145)");

    // LIST view: `rgba(colour, .15)` bg, `rgba(colour, .34)` border (`event-popup.js:249-250`).
    let list = view_scene(&base, &pop, DayView::List);
    let red = list_index(&dt, "Studio Session");
    let blue = list_index(&dt, "Workshop Repair");
    let none = list_index(&dt, "Household Errand");
    let (bg, bc, bw) = paint_of(&list, &format!("button.dt-list-card[{red}]"));
    assert_colour("list red bg", bg, "rgba(224, 82, 79, 0.15)");
    assert_colour("list red bc", bc[0], "rgba(224, 82, 79, 0.34)");
    assert_colour("list red bc right", bc[1], "rgba(224, 82, 79, 0.34)");
    // The 6 px left edge is NOT the raw colour: `dtApplyCardColor` sets `borderLeftColor` first
    // and then the `border-color` SHORTHAND (`event-popup.js:243` vs `:250`), which rewrites all
    // four longhands, so the left edge paints the tinted border colour too.
    assert_colour("list red border-left", bc[3], "rgba(224, 82, 79, 0.34)");
    assert_eq!(bw, [1.0, 1.0, 1.0, 6.0], "the 1 px border + 6 px left edge keep their widths");
    let (dot, _, _) = paint_of(&list, &format!("button.dt-list-card[{red}]>div.dt-list-meta[1]>div.dt-card-cal[0]>span.dt-card-dot[0]"));
    assert_colour("list red dot", dot, "rgb(224, 82, 79)");
    let (bg, bc, _) = paint_of(&list, &format!("button.dt-list-card[{blue}]"));
    assert_colour("list blue bg", bg, "rgba(79, 106, 216, 0.15)");
    assert_colour("list blue bc", bc[0], "rgba(79, 106, 216, 0.34)");
    assert_colour("list blue border-left", bc[3], "rgba(79, 106, 216, 0.34)");
    // No colour at all: `dtEventColor` hands `var(--accent)` through, which `dtParseColor` cannot
    // read, so the card takes `dtColorToRgba`'s LITERAL green (`.14` bg / `.30` border) — not the
    // resolved accent. `a_row_without_a_colour_keeps_the_literal_green` covers a themed `--accent`.
    let (bg, bc, _) = paint_of(&list, &format!("button.dt-list-card[{none}]"));
    assert_colour("list accent bg", bg, "rgba(127, 214, 168, 0.14)");
    assert_colour("list accent bc", bc[0], "rgba(127, 214, 168, 0.3)");
    assert_colour("list accent border-left", bc[3], "rgba(127, 214, 168, 0.3)");

    // TIMELINE view: the SAME calendar colours at the timeline α (.17 bg / .34 border).
    let tl = view_scene(&base, &pop, DayView::Timeline);
    let cards: Vec<String> = box_items(&tl).into_iter().map(|(o, _)| o)
        .filter(|o| o.contains(">button.dt-event.") && !o.contains("dt-card-dot")).collect();
    assert_eq!(cards.len(), 3, "one timeline card per timed row: {cards:?}");
    let (bg, bc, _) = card_paint(&tl, "button.dt-event", 0); // 09:00 red
    assert_colour("timeline red bg", bg, "rgba(224, 82, 79, 0.17)");
    assert_colour("timeline red bc", bc[0], "rgba(224, 82, 79, 0.34)");
    assert_colour("timeline red border-left", bc[3], "rgba(224, 82, 79, 0.34)");
    let (bg, _, _) = card_paint(&tl, "button.dt-event", 1); // 11:00 blue
    assert_colour("timeline blue bg", bg, "rgba(79, 106, 216, 0.17)");
    let (bg, bc, _) = card_paint(&tl, "button.dt-event", 2); // 14:00 no colour
    assert_colour("timeline accent bg", bg, "rgba(127, 214, 168, 0.14)");
    assert_colour("timeline accent border-left", bc[3], "rgba(127, 214, 168, 0.3)");

    // ALL-DAY card in the mixed day's section: α .17 like the timeline (`:270` kind "allday").
    let (bg, bc, _) = card_paint(&tl, "button.dt-allday-card", 0);
    assert_colour("allday bg", bg, "rgba(217, 192, 116, 0.17)");
    assert_colour("allday bc", bc[0], "rgba(217, 192, 116, 0.34)");
    assert_colour("allday border-left", bc[3], "rgba(217, 192, 116, 0.34)");
}

#[test]
fn base_tier_cards_keep_the_colour_alpha() {
    let rp = replay();
    let vp = "1024x600";
    let table = StyleTable::load(&fix(&format!("styles_{vp}.json"))).expect("S2 style table");
    let base = base_scene(vp, "balanced", &table, &mut rp.borrow_mut());
    let (model, day, day_ms) = day_model(vp);
    let z = Zone::load_named("America/Chicago");
    let dt = DayText::of(&day, day_ms, &z);
    let pop = { let mut r = rp.borrow_mut(); build_popup_day(&model, &dt, &table, &base, &mut r) };
    let list = view_scene(&base, &pop, DayView::List);
    for (title, want_bg, want_bc) in [
        ("Studio Session", "rgba(224, 82, 79, 0.15)", "rgba(224, 82, 79, 0.34)"),
        ("Workshop Repair", "rgba(79, 106, 216, 0.15)", "rgba(79, 106, 216, 0.34)"),
        // `dtColorToRgba`'s literal fallback for the `var(--accent)` reference (`:149-152`).
        ("Household Errand", "rgba(127, 214, 168, 0.14)", "rgba(127, 214, 168, 0.3)"),
    ] {
        let k = list_index(&dt, title);
        let (bg, bc, _) = paint_of(&list, &format!("button.dt-list-card[{k}]"));
        assert_colour(&format!("base {title} bg"), bg, want_bg);
        assert_colour(&format!("base {title} bc"), bc[2], want_bc);
        assert_colour(&format!("base {title} border-left"), bc[3], want_bc);
    }
    let tl = view_scene(&base, &pop, DayView::Timeline);
    let (bg, bc, _) = card_paint(&tl, "button.dt-event", 0);
    assert_colour("base timeline red bg", bg, "rgba(224, 82, 79, 0.17)");
    assert_colour("base timeline red bc", bc[0], "rgba(224, 82, 79, 0.34)");
}

/// A themed table resolves `--accent`; the card that carries NO calendar colour must still paint
/// `dtColorToRgba`'s LITERAL green (`event-popup.js:149-152`) — the resolved accented value only
/// reaches the card's `.dt-card-dot` (`dtEventColor`, `:229`). The lite branch used to blend the
/// RESOLVED accent into the card (`paint.accentRGB`, `:236`); D52 removed it, so a theme that
/// recolours the accent moves the dot and NOT the card.
#[test]
fn a_row_without_a_colour_keeps_the_literal_green() {
    let rp = replay();
    let vp = "1920x1080";
    let mut table = StyleTable::load(&fix(&format!("styles_{vp}.json"))).expect("S2 style table");
    table.vars.insert("--accent".into(), "rgb(143, 196, 166)".into());
    let base = base_scene(vp, "balanced", &table, &mut rp.borrow_mut());
    let (model, day, day_ms) = day_model(vp);
    let z = Zone::load_named("America/Chicago");
    let dt = DayText::of(&day, day_ms, &z);
    let pop = { let mut r = rp.borrow_mut(); build_popup_day(&model, &dt, &table, &base, &mut r) };
    let list = view_scene(&base, &pop, DayView::List);
    let k = list_index(&dt, "Household Errand");
    let (bg, bc, _) = paint_of(&list, &format!("button.dt-list-card[{k}]"));
    assert_colour("accent bg", bg, "rgba(127, 214, 168, 0.14)");
    assert_colour("accent bc", bc[0], "rgba(127, 214, 168, 0.3)");
    assert_colour("accent border-left", bc[3], "rgba(127, 214, 168, 0.3)");
    let (dot, _, _) = paint_of(&list, &format!("button.dt-list-card[{k}]>div.dt-list-meta[1]>div.dt-card-cal[0]>span.dt-card-dot[0]"));
    assert_colour("accent dot", dot, "rgb(143, 196, 166)");
}
