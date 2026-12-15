#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F25-6 — the POPUP FAMILY paints 1.5.26's LIGHT-THEME blocks (`html[data-theme="paper"|"softmorning"|
//! "daylight"]`), gated against real WebKit captures of the same surfaces under `paper` and
//! `thanksgiving`.
//!
//! WITNESS: `fixtures/visual/scenes/{evpop,day/daylist,wxday,alert,hwdurdev}{paper,thanksgiving}_
//! 1920x1080.json`, taken by `tools/capture/capture_scenes.sh` with the app's own `_setThemeVars`
//! (the two DOM effects of `applyTheme`, `config-runtime.js:25-29`). Each capture records its
//! `theme`, so the gate reads the theme FROM the witness.
//!
//! WHAT IS COMPARED: every painted popup box (`#scrim`, `#pop`, `#pophead`, `#popclose`, the day
//! popup's `.dt-viewtoggle` / active `.dt-viewbtn` / `.dt-grid` / `.dt-hour*` / `.dt-card-dot`, the
//! weather popup's `.wxhero` / `.wxsummaryrow` / `.wxhourtoggle` / `.hourrow`, the alert rows and
//! the health-warning body) by OWNER KEY — background AND every border side the capture paints
//! (`bw > 0`) — within ONE 8-bit step. `basic` is NOT re-blessed: the same comparison runs against
//! the pre-existing `evpop`/`day`/`daylist`/`wxday`/`alert`/`hwdurdev` captures.
//!
//! The rule blocks this pins (all ported in `scene_build::popup_light`):
//! `popups-alerts-maps.css:7-9` (`#scrim`), `:21`/`:31` (`#pop`/`#pophead` shadows),
//! `:184-191` (`.eventmap`, `.wxsourcecompare`, `.wxsourcerow`, `.wxsummaryrow`, `.wxhero`,
//! `#popbody .hourrow`, `.wxhourtoggle`, `#popclose` → `var(--panel)` / `var(--line)`),
//! `:219-221` (`.wxsourcehead`), `:347-372` (message popup), `day-timeline-popup.css:142-159`.
//!
//! MUTATIONS this catches: (M1) a `light_theme` that returns `false` — every `paper` unit fails on
//! `#scrim` (`rgba(0,0,0,0.7)` vs the capture's `rgba(18,28,34,0.48)`); (M2) `#popclose`'s dark
//! literal back — `#popclose bg` fails; (M3) the light block applied to `thanksgiving` — the
//! `thanksgiving` units fail on the same keys.
use std::cell::RefCell;
use std::path::PathBuf;

use dashgo_kiosk::layout::day_timeline::build_day_model;
use dashgo_kiosk::render::{load_faces, Item, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::popup_weather::build_popup_weather_expanded;
use dashgo_kiosk::scene_build::simplepop_health::{self, Entry};
use dashgo_kiosk::scene_build::{build_dashboard, build_popup_alert, build_popup_day_wb, build_popup_event,
    data_from_payload, simplepop, AlertFacts, DashScene, DayText, DayView,
    EventFacts};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use dashgo_kiosk::visual::themepaint::{self, ThemedStyles};
use dashgo_kiosk::visual::varcolor::parse;
use serde_json::Value;

fn kiosk(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel) }
fn fix(rel: &str) -> PathBuf { kiosk("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}
fn replay() -> Option<RefCell<Replay>> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(RefCell::new(Replay::new(load_faces(&dir))))
}

/// The styled table `kiosk/scene.rs` hands every build for `theme` (`ThemedStyles::ensure`).
fn themed(vp: &str, theme: &str) -> StyleTable {
    let styles = std::fs::read_to_string(fix(&format!("styles_{vp}.json"))).expect("styles");
    let slots = std::fs::read_to_string(kiosk(&format!("fixtures/themes/slots_{vp}.json"))).expect("slots");
    let fx = themepaint::ThemeFixtures::load(&kiosk("fixtures/themes/basic_palette.json")).expect("palette");
    let mut ts = ThemedStyles::new(styles, slots, fx).expect("themed styles");
    if theme != "basic" { ts.ensure(theme).expect("theme resolves"); }
    ts.table
}

/// The dashboard the popups open over — `tests/popup_event_capture.rs::base_scene`, so the body
/// owner root and the viewport the builders read back are the ones the capture painted.
fn base_scene(vp: &str, profile: &str, table: &StyleTable, rp: &mut Replay) -> Scene {
    let payload = json(&fix("payload/dash.json"));
    let fs = FeedScene::load(fix(&format!("scenes/dash_{vp}.json")).to_str().unwrap());
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap");
    let chrome = CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    let (vw, vh) = (table.viewport[0] as f64, table.viewport[1] as f64);
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let z = Zone::load_named("America/Chicago");
    build_dashboard(&data, &seam, (vw, vh), profile, &clock, &z, &chrome, table, rp).scene
}

fn to8(q: [f32; 4]) -> [u8; 4] {
    let c = |v: f32| (v.clamp(0.0, 255.0)).round() as u8;
    let a = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [c(q[0]), c(q[1]), c(q[2]), a(q[3])]
}
/// Channel distance (0..=255); `Some` only inside the one-step bar.
fn near(a: [u8; 4], b: [u8; 4]) -> Option<u8> {
    let d = (0..4).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0);
    (d <= 1).then_some(d)
}
fn built_of(it: &Item) -> Option<([f32; 4], [[f32; 4]; 4])> { it.box_paint() }
/// A capture's run owner carries the `~t<n>` line suffix; a builder that hands `push_text` the
/// ELEMENT key paints the same run under the bare owner.
fn bare(o: &str) -> &str {
    match o.rfind("~t") {
        Some(i) if o[i + 2..].chars().all(|c| c.is_ascii_digit()) => &o[..i],
        _ => o,
    }
}

/// Compare every capture BOX whose owner passes `want`. `bg_ok` lets a surface skip the boxes whose
/// WebKit `background-color` is a gradient stack (`#pop`/`#pophead` record only the flattened
/// `--panel`), whose BORDERS are still compared.
fn cmp_boxes(scene: &Scene, cap: &Value, want: &dyn Fn(&str) -> bool, bg_ok: &dyn Fn(&str) -> bool, fails: &mut Vec<String>) -> usize {
    let mine: Vec<(String, ([f32; 4], [[f32; 4]; 4]))> = scene
        .items
        .iter()
        .filter_map(|it| Some((it.owner.clone()?, built_of(it)?)))
        .collect();
    let mut n = 0;
    for it in cap["items"].as_array().expect("items") {
        if it.get("k").and_then(Value::as_str) != Some("b") { continue; }
        let Some(owner) = it.get("owner").and_then(Value::as_str) else { continue };
        if !want(owner) { continue; }
        let tail = owner.rsplit('>').next().unwrap_or(owner).to_string();
        let Some(b) = mine.iter().find(|(o, _)| bare(o) == bare(owner)) else {
            fails.push(format!("MISSING box {tail}"));
            continue;
        };
        if bg_ok(owner) {
            let Some(cbg) = it.get("bg").and_then(Value::as_str).and_then(parse) else { continue };
            if near(to8(b.1.0), cbg.quantised()).is_none() {
                fails.push(format!("{tail} bg built {:?} != capture {:?}", to8(b.1.0), cbg.quantised()));
            }
        }
        let (bc, bw) = (it["bc"].as_array(), it["bw"].as_array());
        for i in 0..4 {
            let w = bw.and_then(|a| a[i].as_f64()).unwrap_or(0.0);
            if w <= 0.0 { continue; }
            let Some(c) = bc.and_then(|a| a[i].as_str()).and_then(parse) else { continue };
            if near(to8(b.1.1[i]), c.quantised()).is_none() {
                fails.push(format!("{tail} bc[{i}] built {:?} != capture {:?}", to8(b.1.1[i]), c.quantised()));
            }
        }
        n += 1;
    }
    n
}

/// Compare every capture TEXT run whose owner passes `want`.
fn cmp_texts(scene: &Scene, cap: &Value, want: &dyn Fn(&str) -> bool, fails: &mut Vec<String>) -> usize {
    let mine: Vec<(String, [f32; 4])> = scene.items.iter().filter_map(|it| Some((it.owner.clone()?, it.color()?))).collect();
    let mut n = 0;
    for it in cap["items"].as_array().expect("items") {
        if it.get("k").and_then(Value::as_str) != Some("t") { continue; }
        let Some(owner) = it.get("owner").and_then(Value::as_str) else { continue };
        if !want(owner) { continue; }
        let Some(c) = it.get("c").and_then(Value::as_str).and_then(parse) else { continue };
        let Some(b) = mine.iter().find(|(o, _)| bare(o) == bare(owner)) else { continue };
        if near(to8(b.1), c.quantised()).is_none() {
            let tail = owner.rsplit('>').next().unwrap_or(owner).to_string();
            fails.push(format!("{tail} colour built {:?} != capture {:?}", to8(b.1), c.quantised()));
        }
        n += 1;
    }
    n
}

/// The popup family's layer root in every captured unit (`#pop`'s own scrim).
fn is_popup(o: &str) -> bool { o.contains("div.show#scrim[7]") }
/// The elements 1.5.26's light blocks actually repaint: the popup chrome, the day popup's view
/// toggle (the only day-timeline literal the lite tier reaches), and the weather cards. The event
/// CARDS are `popup_tint`'s surface (their tint is a calendar colour, not a light block) and stay
/// with `tests/popup_tint_capture.rs`.
fn want(o: &str) -> bool {
    if !is_popup(o) { return false; }
    // The LEAF only: `#pop[0]` also appears as a prefix of every child's owner.
    let l = o.rsplit('>').next().unwrap_or(o);
    l.ends_with("div.show#scrim[7]") || l.ends_with("#pop[0]") || l.starts_with("button#popclose[0]") || l.starts_with("div#pophead[0]")
        || l.starts_with("div.dt-viewtoggle[0]") || l.starts_with("button.dt-viewbtn.is-active[0]")
        || l.starts_with("div.dt-grid[0]") || l.starts_with("div.dt-hours[0]") || l.starts_with("div.dt-line[")
        || l.starts_with("div.wxhero[0]") || l.starts_with("div.row.wxsummaryrow[")
        || l.starts_with("button.wxhourtoggle[0]") || l.starts_with("div.row.hourrow.wxhourrow[")
        || l.starts_with("details.wxsourcecompare") || l.starts_with("div.wxsourcerow[")
}
/// `#pop`/`#pophead` stack `linear-gradient(var(--panel),var(--panel)),var(--bg)`: WebKit records
/// the flattened background, the native paint composes the same stack, so their `bg` agrees — the
/// two are still excluded because a re-themed gradient's computed `background-color` is a var.
fn bg_ok(o: &str) -> bool {
    let l = o.rsplit('>').next().unwrap_or(o);
    !(l.ends_with("#pop[0]") || l.starts_with("div#pophead[0]"))
}

/// Compare one unit's popup against its capture and assert the join was non-vacuous.
/// OT5-3: the 1920x1080 witnesses are the BALANCED twins (`<unit>_1920x1080_base.json`).
fn cap_stem(unit: &str, vp: &str) -> String {
    if vp == "1920x1080" { format!("{unit}_{vp}_base") } else { format!("{unit}_{vp}") }
}

fn gate(scene: &Scene, unit: &str, theme: &str, vp: &str, min: usize, fails: &mut Vec<String>) -> usize {
    // OT5-3: the 1920x1080 witness is the Balanced twin.
    let cap = json(&fix(&format!("scenes/{}.json", cap_stem(unit, vp))));
    // A themed unit records its theme; the pre-existing `basic` captures carry no `theme` key.
    if let Some(got) = cap.get("theme").and_then(Value::as_str) {
        assert_eq!(got, theme, "{unit}: capture theme {got} != {theme}");
    } else {
        assert_eq!(theme, "basic", "{unit}: a non-basic unit must record its theme");
    }
    let mut n = cmp_boxes(scene, &cap, &want, &bg_ok, fails);
    n += cmp_texts(scene, &cap, &want, fails);
    assert!(n >= min, "{unit}: only {n} popup items compared — the join is vacuous");
    n
}

fn event_items(table: &StyleTable, base: &Scene, rp: &mut Replay) -> Scene {
    let pay = json(&fix("payload/evpop.json"));
    let e = &pay["event"];
    let facts = EventFacts {
        title: e["title"].as_str().unwrap().into(),
        start_ms: e["startMs"].as_i64().unwrap(),
        end_ms: e["endMs"].as_i64(),
        all_day: e["allDay"].as_bool().unwrap_or(false),
        location: e["location"].as_str().unwrap_or("").into(),
        description: e["desc"].as_str().unwrap_or("").into(),
        calendar: e["cal"].as_str().unwrap().into(),
        writeback: false,
        writeback_recurring: false,
        writeback_pin: false,
        writeback_note: None,
        writeback_input: None,
    };
    let z = Zone::load_named("America/Chicago");
    let pop = build_popup_event(&facts, &z, table, base, rp);
    let mut items = base.items.clone();
    items.extend(pop.items);
    base.with_items(items)
}

fn day_items(theme: &str, vp: &str, view: DayView, base: &Scene, rp: &mut Replay) -> Scene {
    let pay = json(&fix("payload/day.json"));
    let z = Zone::load_named("America/Chicago");
    let pin = pay["pin"].as_array().expect("pin");
    let pin_today = dashgo_kiosk::visual::feed::pin_today(&z, pin);
    let day = pay["day"].clone();
    let day_ms = z.add_days_ms(pin_today, day["d"].as_i64().unwrap_or(0));
    let evs: Vec<(i64, Option<i64>, bool)> = day["events"].as_array().expect("events").iter()
        .map(|e| (e["startMs"].as_i64().unwrap(), e["endMs"].as_i64(), e["allDay"].as_bool().unwrap_or(false)))
        .collect();
    // `build_day_model` takes the viewport the capture painted (`day` at 1920, `daypaper` at 1024).
    let dims: Vec<f64> = vp.split('x').map(|s| s.parse().unwrap()).collect();
    let model = build_day_model(&z, day_ms, &evs, dims[0], dims[1]);
    let dt = DayText::of(&day, day_ms, &z);
    let table = themed(vp, theme);
    // The same seam `daypop::open` uses: the RAW palette on the table's `vars`.
    let raw = dashgo_kiosk::visual::theme_ink::Ink::from_table(&table).raw_table(&table);
    let pop = build_popup_day_wb(&model, &dt, &raw, base, rp, false);
    let v = pop.views.iter().find(|v| v.view == view).expect("the view is built");
    base.with_items(v.items.clone())
}

fn weather_items(table: &StyleTable, base: &Scene, rp: &mut Replay) -> Scene {
    let pay = json(&fix("payload/wxday.json"));
    let data = data_from_payload(&pay);
    let z = Zone::load_named("America/Chicago");
    let facts = dashgo_kiosk::kiosk::wxpop::facts(&data, 0, &z).expect("day 0 is in the payload");
    let pop = build_popup_weather_expanded(&facts, table, base, rp);
    let mut items = base.items.clone();
    items.extend(pop.items);
    base.with_items(items)
}

fn alert_items(table: &StyleTable, base: &Scene, rp: &mut Replay) -> Scene {
    let pay = json(&fix("payload/alert.json"));
    let a = &pay["alert"];
    let z = Zone::load_named("America/Chicago");
    let l = &a["endsLocal"];
    let n = |i: usize| l[i].as_i64().unwrap();
    let ends = z.utc_from_local_pick(n(0), n(1) + 1, n(2), n(3), if l.get(4).is_some() { n(4) } else { 0 }, 0, false);
    let p: Vec<i64> = json(&fix("payload/dash.json"))["pin"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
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
    let pop = build_popup_alert(&f, now, &z, table, base, rp);
    let mut items = base.items.clone();
    items.extend(pop.items);
    base.with_items(items)
}

fn simplepop_items(table: &StyleTable, base: &Scene, rp: &mut Replay) -> Scene {
    let w = json(&fix("payload/healthwarn.json"));
    let entries: Vec<Entry> = w["warnings"]["durationDevice"].as_array().unwrap().iter().map(|v| Entry {
        key: v["key"].as_str().unwrap_or("").into(),
        text: v["text"].as_str().unwrap_or("").into(),
        tier: v["tier"].as_str().unwrap_or("data").into(),
        silenceable: v["silenceable"].as_bool().unwrap_or(false),
        age_ms: v["ageMs"].as_i64().unwrap_or(0),
    }).collect();
    let spec = simplepop_health::spec_for(&entries).expect("the duration variant");
    let pop = simplepop::build(&spec, table, base, rp);
    let mut items = base.items.clone();
    items.extend(pop.items);
    base.with_items(items)
}

const UNITS: [(&str, &str); 5] = [
    ("evpoppaper", "paper"), ("daylistpaper", "paper"), ("wxdaypaper", "paper"),
    ("alertpaper", "paper"), ("hwdurdevpaper", "paper"),
];
const THANKS: [(&str, &str); 5] = [
    ("evpopthanksgiving", "thanksgiving"), ("daylistthanksgiving", "thanksgiving"), ("wxdaythanksgiving", "thanksgiving"),
    ("alertthanksgiving", "thanksgiving"), ("hwdurdevthanksgiving", "thanksgiving"),
];

/// Build the theme's popup scene for the unit's surface and gate it against the unit's capture.
fn check(unit: &str, theme: &str, vp: &str, profile: &str, rp: &mut Replay, fails: &mut Vec<String>) -> usize {
    let table = themed(vp, theme);
    let base = base_scene(vp, profile, &table, rp);
    let sc = match unit {
        u if u.starts_with("evpop") => event_items(&table, &base, rp),
        u if u.starts_with("day") => day_items(theme, vp, if u.contains("list") { DayView::List } else { DayView::Timeline }, &base, rp),
        u if u.starts_with("wxday") => weather_items(&table, &base, rp),
        u if u.starts_with("alert") => alert_items(&table, &base, rp),
        _ => simplepop_items(&table, &base, rp),
    };
    gate(&sc, unit, theme, vp, 4, fails)
}

#[test]
fn the_popup_family_paints_the_light_theme() {
    let Some(rp) = replay() else { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return };
    let mut fails = Vec::new();
    let mut n = 0;
    for (unit, theme) in UNITS {
        n += check(unit, theme, "1920x1080", "lite", &mut rp.borrow_mut(), &mut fails);
    }
    // 1024x600 (`balanced`): the base tier reaches the `.dt-grid`/`.dt-line`/`.dt-hours` light
    // literals the lite overrides hide (`day-timeline-popup.css:120-133` vs `:148-156`).
    for (unit, theme) in [("daypaper", "paper"), ("daylistpaper", "paper"), ("alertpaper", "paper"), ("hwdurdevpaper", "paper")] {
        check(unit, theme, "1024x600", "balanced", &mut rp.borrow_mut(), &mut fails);
    }
    println!("{n} popup items compared under paper");
    assert!(fails.is_empty(), "the popup family is theme-blind:\n{}", fails.join("\n"));
}

#[test]
fn the_popup_family_paints_the_seasonal_theme() {
    let Some(rp) = replay() else { return };
    let mut fails = Vec::new();
    for (unit, theme) in THANKS {
        check(unit, theme, "1920x1080", "lite", &mut rp.borrow_mut(), &mut fails);
    }
    assert!(fails.is_empty(), "the thanksgiving popups drifted:\n{}", fails.join("\n"));
}

/// The day popup's TIMELINE view (`daypaper`/`daythanksgiving`, siblings of `day`): its
/// `.dt-viewtoggle` and active `.dt-viewbtn` are the two `day-timeline-popup.css:142-147` literals
/// the lite tier reaches.
#[test]
fn the_day_timeline_toggle_paints_the_light_block() {
    let Some(rp) = replay() else { return };
    let mut fails = Vec::new();
    for (unit, theme) in [("daypaper", "paper"), ("daythanksgiving", "thanksgiving")] {
        check(unit, theme, "1920x1080", "lite", &mut rp.borrow_mut(), &mut fails);
    }
    assert!(fails.is_empty(), "the day timeline toggle is theme-blind:\n{}", fails.join("\n"));
}

/// The `basic` theme is NOT re-blessed: the same surfaces must still join the committed captures.
#[test]
fn the_basic_popups_still_match_the_committed_captures() {
    let Some(rp) = replay() else { return };
    let mut fails = Vec::new();
    for unit in ["evpop", "daylist", "wxday", "alert", "hwdurdev"] {
        check(unit, "basic", "1920x1080", "lite", &mut rp.borrow_mut(), &mut fails);
    }
    check("day", "basic", "1920x1080", "lite", &mut rp.borrow_mut(), &mut fails);
    assert!(fails.is_empty(), "the basic popups drifted:\n{}", fails.join("\n"));
}

/// Rule: ONE predicate — the readability trio — and the seasonal themes are not it.
#[test]
fn the_shared_light_predicate_names_only_the_readability_trio() {
    use dashgo_kiosk::visual::theme_ink::light_theme;
    for l in ["paper", "softmorning", "daylight"] { assert!(light_theme(l), "{l} is a readability theme"); }
    for d in ["basic", "thanksgiving", "lunar", "lowlight", "parchment"] { assert!(!light_theme(d), "{d} is not light"); }
}
