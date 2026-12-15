#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F25-5 — the Lists dock, the on-screen keyboard, the shared text-field painter and the day
//! popup paint the ACTIVE THEME, gated against real WebKit captures of the same surfaces under
//! `paper` and `thanksgiving`.
//!
//! WITNESS: `fixtures/visual/scenes/{dock,dockexp,osk,day}{paper,thanksgiving}_1920x1080.json`,
//! taken by `tools/capture/capture_scenes.sh` with the app's own `_setThemeVars` (the two DOM
//! effects of `applyTheme`, `config-runtime.js:25-29`: one `:root{}` node + `html[data-theme]`).
//! Each capture records its `theme`, so the gate reads the theme FROM the witness.
//!
//! WHAT IS COMPARED: every painted `#listsdock` box (compact head and the expanded body's tabs,
//! toolbar, task rows, checks and empty state), the `#osk` panel and every `.oskkey` cap, and the
//! day popup's panel/close borders and head runs — each by OWNER KEY, background AND every border
//! side the capture paints (`bw > 0`), within ONE 8-bit step. The `basic` theme is NOT re-blessed:
//! the same comparison runs against the pre-existing `dock`/`dockexp`/`osk` captures.
//!
//! MUTATION the gate catches: put the OSK's `basic` panel literal back
//! (`scene_build/osk_paint.rs::panel_style` → `background: rgba(255,255,255,0.024)`) and
//! `oskpaper` fails on the panel (`0.788993 0.779127 0.74873 / 0.1978` is the 84 % light mix).
use std::cell::RefCell;
use std::path::PathBuf;

use dashgo_kiosk::data::todo_dock_ui::DockUi;
use dashgo_kiosk::layout::day_timeline::build_day_model;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard_docked, build_popup_day_wb, data_from_payload, DayText, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use dashgo_kiosk::visual::theme_ink::{self, Ink};
use dashgo_kiosk::visual::themepaint::{self, ThemedStyles};
use dashgo_kiosk::visual::varcolor::parse;
use serde_json::Value;

fn kiosk(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel) }
fn fix(rel: &str) -> PathBuf { kiosk("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

fn replay() -> Option<RefCell<Replay>> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(RefCell::new(Replay::new(load_faces(&dir))))
}

/// The styled table `kiosk/scene.rs` hands every build for `theme` (`ThemedStyles::ensure`).
fn themed(theme: &str) -> StyleTable {
    let styles = std::fs::read_to_string(fix("styles_1920x1080.json")).expect("styles");
    let slots = std::fs::read_to_string(kiosk("fixtures/themes/slots_1920x1080.json")).expect("slots");
    let fx = themepaint::ThemeFixtures::load(&kiosk("fixtures/themes/basic_palette.json")).expect("palette");
    let mut ts = ThemedStyles::new(styles, slots, fx).expect("themed styles");
    if theme != "basic" { ts.ensure(theme).expect("theme resolves"); }
    ts.table
}

fn chrome() -> CalChrome {
    let fs = FeedScene::load(fix("scenes/dash_1920x1080.json").to_str().unwrap());
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap");
    CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] }
}

/// The dashboard at 1920x1080 lite under `theme`, with the Lists dock when `dock` is given.
fn dash(theme: &str, dock: Option<&Value>, rp: &mut Replay) -> Scene {
    let table = themed(theme);
    let payload = json(&fix("payload/dash.json"));
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let z = Zone::load_named("America/Chicago");
    build_dashboard_docked(&data, &seam, (1920.0, 1080.0), "lite", &clock, &z, &chrome(), &table, rp, dock).scene
}

/// `DockUi::apply` — the annotated summary the live loop hands `set_dock`.
fn dock_doc(expanded: bool, slot: &str) -> Value {
    let pay = json(&fix(if expanded { "payload/dockexp.json" } else { "payload/dock.json" }));
    DockUi { expanded, slot: slot.to_string() }.apply(&pay["summary"])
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

/// A built style's colour: the box's own paint (`bg`/`bc`/`bw` for a box, `color` for a run).
fn built_of(it: &dashgo_kiosk::render::Item) -> Option<([f32; 4], [[f32; 4]; 4])> { it.box_paint() }

/// The built `#app` owner is the STATIC one (`div#app[4]`); a capture's carries the runtime dock
/// classes (`div.lists-dock-visible[.lists-dock-expanded]#app[4]`), the same normalisation
/// `tests/listsdock_expanded.rs` makes.
fn norm(o: &str) -> String {
    o.replace("div.lists-dock-visible.lists-dock-expanded#app[4]", "div#app[4]")
        .replace("div.lists-dock-visible#app[4]", "div#app[4]")
}

/// A capture's run owner carries the `~t<n>` line suffix (`keys::seg` writes it); a builder that
/// hands `push_text` the ELEMENT key paints the same run under the bare owner.
fn bare(o: &str) -> &str {
    match o.rfind("~t") {
        Some(i) if o[i + 2..].chars().all(|c| c.is_ascii_digit()) => &o[..i],
        _ => o,
    }
}

/// Compare every capture BOX whose owner passes `want` against the built scene. `bg_ok` lets a
/// surface skip the boxes whose WebKit `background-color` is not what the paint composes (a
/// `linear-gradient(...),var(--bg)` stack records only the var; an overlay composite records the
/// flattened colour) — their BORDERS are still compared.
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
        let owner = norm(owner);
        if !want(&owner) { continue; }
        let tail = owner.rsplit('>').next().unwrap_or(&owner).to_string();
        let Some(b) = mine.iter().find(|(o, _)| bare(o) == bare(&owner)) else {
            fails.push(format!("MISSING box {tail}"));
            continue;
        };
        if bg_ok(&owner) {
            let Some(cbg) = it.get("bg").and_then(Value::as_str).and_then(parse) else { continue };
            if near(to8(b.1.0), cbg.quantised()).is_none() {
                fails.push(format!("{tail} bg built {:?} != capture {:?}", to8(b.1.0), cbg.quantised()));
            }
        }
        // Only the sides the capture PAINTS are compared: an unpainted side keeps whatever colour
        // the shorthand left on it, which WebKit reports but never draws.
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

/// Compare every capture TEXT run whose owner passes `want` against the built scene.
fn cmp_texts(scene: &Scene, cap: &Value, want: &dyn Fn(&str) -> bool, fails: &mut Vec<String>) -> (usize, usize) {
    let mine: Vec<(String, [f32; 4])> = scene
        .items
        .iter()
        .filter_map(|it| Some((it.owner.clone()?, it.color()?)))
        .collect();
    let (mut n, mut skipped) = (0usize, 0usize);
    for it in cap["items"].as_array().expect("items") {
        if it.get("k").and_then(Value::as_str) != Some("t") { continue; }
        let Some(owner) = it.get("owner").and_then(Value::as_str) else { continue };
        let owner = norm(owner);
        if !want(&owner) { continue; }
        let tail = owner.rsplit('>').next().unwrap_or(&owner).to_string();
        let Some(c) = it.get("c").and_then(Value::as_str).and_then(parse) else {
            fails.push(format!("{tail} capture has no colour"));
            continue;
        };
        let Some(b) = mine.iter().find(|(o, _)| bare(o) == bare(&owner)) else {
            // A run whose element the port paints NO box for (a cap fully outside the capture
            // frame: `osk.rs`'s documented `visible` rule) has no native counterpart by design.
            skipped += 1;
            continue;
        };
        if near(to8(b.1), c.quantised()).is_none() {
            fails.push(format!("{tail} colour built {:?} != capture {:?}", to8(b.1), c.quantised()));
        }
        n += 1;
    }
    if skipped > 0 {
        eprintln!("{skipped} capture run(s) have no built element (outside the paint frame)");
    }
    (n, skipped)
}

/// An empty display list — the keyboard builds on its own (it needs no dashboard behind it).
fn empty_scene() -> Scene {
    Scene::from_json(&serde_json::json!({ "items": [], "bodyBg": "rgb(10, 10, 13)" }))
}

const DOCK_UNITS: [(&str, &str, bool); 4] = [
    ("dockpaper", "paper", false),
    ("dockthanksgiving", "thanksgiving", false),
    ("dockexppaper", "paper", true),
    ("dockexpthanksgiving", "thanksgiving", true),
];

#[test]
fn the_lists_dock_paints_the_active_theme() {
    let Some(rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set");
        return;
    };
    let mut fails = Vec::new();
    let mut grounds: Vec<(String, [u8; 4])> = Vec::new();
    for (scene, want, expanded) in DOCK_UNITS {
        // OT5-3: the 1920x1080 witnesses are the BALANCED twins.
        let cap = json(&fix(&format!("scenes/{scene}_1920x1080_base.json")));
        let theme = cap.get("theme").and_then(Value::as_str).expect("capture records its theme");
        assert_eq!(theme, want, "{scene}: capture theme {theme} != {want}");
        let doc = dock_doc(expanded, if expanded { "home" } else { "home" });
        let sc = dash(theme, Some(&doc), &mut rp.borrow_mut());
        let want_dock = |o: &str| o.contains("listsdock");
        let all = |_: &str| true;
        let mut n = cmp_boxes(&sc, &cap, &want_dock, &all, &mut fails);
        n += cmp_texts(&sc, &cap, &want_dock, &mut fails).0;
        assert!(n >= 8, "{scene}: only {n} dock items compared");
        // The dock's ground is the theme's `--bg`.
        if let Some(it) = cap["items"].as_array().expect("items").iter().find(|i| {
            i["k"].as_str() == Some("b") && i["owner"].as_str().is_some_and(|o| o.ends_with("section#listsdock[2]"))
        }) {
            grounds.push((scene.to_string(), parse(it["bg"].as_str().unwrap()).unwrap().quantised()));
        }
    }
    assert_eq!(grounds.len(), DOCK_UNITS.len(), "every unit contributes its dock ground");
    assert_ne!(grounds[0].1, grounds[1].1, "paper and thanksgiving docks are painted identically");
    assert!(fails.is_empty(), "the Lists dock is theme-blind:\n{}", fails.join("\n"));
}

#[test]
fn the_basic_dock_still_matches_the_committed_captures() {
    let Some(rp) = replay() else { return };
    let mut fails = Vec::new();
    for (scene, expanded) in [("dock", false), ("dockexp", true)] {
        // OT5-3: the 1920x1080 witnesses are the BALANCED twins.
        let cap = json(&fix(&format!("scenes/{scene}_1920x1080_base.json")));
        let sc = dash("basic", Some(&dock_doc(expanded, "home")), &mut rp.borrow_mut());
        let want_dock = |o: &str| o.contains("listsdock");
        let all = |_: &str| true;
        let mut n = cmp_boxes(&sc, &cap, &want_dock, &all, &mut fails);
        n += cmp_texts(&sc, &cap, &want_dock, &mut fails).0;
        assert!(n >= 8, "{scene}: only {n} dock items compared");
    }
    assert!(fails.is_empty(), "the basic dock drifted:\n{}", fails.join("\n"));
}

const OSK_UNITS: [(&str, &str); 2] = [("oskpaper", "paper"), ("oskthanksgiving", "thanksgiving")];

#[test]
fn the_keyboard_paints_the_active_theme() {
    let Some(rp) = replay() else { return };
    let payload = json(&fix("payload/osk.json"));
    // OT5-3: the keyboard's own witness stays the LITE capture (the Balanced twin captured a
    // different key state, see `the_basic_keyboard_still_matches_the_committed_capture`), so this
    // themed comparison keeps its matching root. `build_osk` takes no tier.
    let body = "html.profile-lite[0]>body[0]";
    let mut fails = Vec::new();
    let mut fills: Vec<[u8; 4]> = Vec::new();
    for (scene, want) in OSK_UNITS {
        // OT5-3: the OSK keeps its LITE witnesses (the Balanced twins captured a different key
        // state — see `the_basic_keyboard_still_matches_the_committed_capture`).
        let cap = json(&fix(&format!("scenes/{scene}_1920x1080.json")));
        let theme = cap.get("theme").and_then(Value::as_str).expect("capture records its theme");
        assert_eq!(theme, want, "{scene}: capture theme {theme} != {want}");
        let built = dashgo_kiosk::scene_build::build_osk_themed(&payload, (1920.0, 1080.0), body, theme, &mut rp.borrow_mut());
        let sc = empty_scene().with_items(built.items);
        let want_osk = |o: &str| o.contains("div.show#osk[18]") || o.contains("__oskprobe");
        let all = |_: &str| true;
        let mut n = cmp_boxes(&sc, &cap, &want_osk, &all, &mut fails);
        n += cmp_texts(&sc, &cap, &want_osk, &mut fails).0;
        assert!(n >= 20, "{scene}: only {n} keyboard items compared");
        let panel = cap["items"].as_array().expect("items").iter().find(|i| {
            i["k"].as_str() == Some("b") && i["owner"].as_str().is_some_and(|o| o.ends_with("div.show#osk[18]"))
        }).expect("the panel paints");
        fills.push(parse(panel["bg"].as_str().unwrap()).unwrap().quantised());
    }
    assert_ne!(fills[0], fills[1], "the two keyboards paint the same panel");
    assert!(fails.is_empty(), "the keyboard is theme-blind:\n{}", fails.join("\n"));
}

#[test]
fn the_basic_keyboard_still_matches_the_committed_capture() {
    let Some(rp) = replay() else { return };
    // OT5-3: the OSK keeps its LITE witness. The Balanced twin captured a DIFFERENT keyboard
    // state — its keys are `button.oskkey` with no `on` class and the submit key paints
    // `rgba(255,255,255,20)` / `rgb(67,69,79)` instead of the accent, so it cannot witness this
    // surface (22 boxes + the submit key's fill/border differ, measured). Nothing in the flip
    // reaches the OSK either: `build_osk` takes no tier and paints no tier-gated rule.
    let cap = json(&fix("scenes/osk_1920x1080.json"));
    let payload = json(&fix("payload/osk.json"));
    let built = dashgo_kiosk::scene_build::build_osk(&payload, (1920.0, 1080.0), "html.profile-lite[0]>body[0]", &mut rp.borrow_mut());
    let sc = empty_scene().with_items(built.items);
    let want_osk = |o: &str| o.contains("div.show#osk[18]") || o.contains("__oskprobe");
    let all = |_: &str| true;
    let mut fails = Vec::new();
    let mut n = cmp_boxes(&sc, &cap, &want_osk, &all, &mut fails);
    n += cmp_texts(&sc, &cap, &want_osk, &mut fails).0;
    assert!(n >= 20, "only {n} keyboard items compared");
    assert!(fails.is_empty(), "the basic keyboard drifted:\n{}", fails.join("\n"));
}

/// The day popup's read-back surface: the panel and close borders and the head's two runs, all of
/// which come from `popup_event::Tokens::of` — the table `daypop` hands the popup with the RAW
/// palette in `vars` (F25-5's seam). The light-theme LITERAL blocks of `day-timeline-popup.css:
/// 142-159` (view toggle, grid, hour lines, card dots) are F25-6's, so they are not gated here.
#[test]
fn the_day_popup_paints_the_active_theme() {
    let Some(rp) = replay() else { return };
    let pay = json(&fix("payload/day.json"));
    let z = Zone::load_named("America/Chicago");
    let pin = pay["pin"].as_array().expect("pin");
    let pin_today = dashgo_kiosk::visual::feed::pin_today(&z, pin);
    let day = pay["day"].clone();
    let day_ms = z.add_days_ms(pin_today, day["d"].as_i64().unwrap_or(0));
    let evs: Vec<(i64, Option<i64>, bool)> = day["events"].as_array().expect("events").iter()
        .map(|e| (e["startMs"].as_i64().unwrap(), e["endMs"].as_i64(), e["allDay"].as_bool().unwrap_or(false)))
        .collect();
    let model = build_day_model(&z, day_ms, &evs, 1920.0, 1080.0);
    let dt = DayText::of(&day, day_ms, &z);
    let mut fails = Vec::new();
    let mut grounds: Vec<[u8; 4]> = Vec::new();
    for (scene, want) in [("daypaper", "paper"), ("daythanksgiving", "thanksgiving")] {
        // OT5-3: the 1920x1080 witnesses are the BALANCED twins.
        let cap = json(&fix(&format!("scenes/{scene}_1920x1080_base.json")));
        let theme = cap.get("theme").and_then(Value::as_str).expect("capture records its theme");
        assert_eq!(theme, want, "{scene}: capture theme {theme} != {want}");
        let mut rp = rp.borrow_mut();
        let base = dash("basic", None, &mut rp);
        // The same seam `daypop::open` uses: the RAW palette on the table's `vars`.
        let table = themed(theme);
        let raw = Ink::from_table(&table).raw_table(&table);
        let pop = build_popup_day_wb(&model, &dt, &raw, &base, &mut rp, false);
        let mut items = base.items.clone();
        for v in &pop.views { items.extend(v.items.iter().cloned()); }
        let sc = base.with_items(items);
        // `#popclose` is left out: its own border/background are `popup_view`'s paint (a sibling
        // chunk's file), not the read-back surface this chunk themes.
        let want_pop = |o: &str| {
            !o.contains("button#popclose[0]") && (o.ends_with("div.daytimelinepop#pop[0]") || o.contains("div#pophead[0]"))
        };
        // A `linear-gradient(...),var(--bg)` stack records only the var as `background-color`
        // (WebKit keeps the gradient in `background-image`), and `#popclose` is a flattened overlay
        // composite: those three backgrounds are not comparable, their borders are.
        let bg_ok = |o: &str| !(o.ends_with("div.daytimelinepop#pop[0]") || o.contains("div#pophead[0]"));
        let mut n = cmp_boxes(&sc, &cap, &want_pop, &bg_ok, &mut fails);
        n += cmp_texts(&sc, &cap, &want_pop, &mut fails).0;
        assert!(n >= 4, "{scene}: only {n} day-popup items compared");
        let ground = cap["items"].as_array().expect("items").iter().find(|i| {
            i["k"].as_str() == Some("b") && i["owner"].as_str().is_some_and(|o| o.ends_with("div.daytimelinepop#pop[0]"))
        }).expect("the panel paints");
        grounds.push(parse(ground["bg"].as_str().unwrap()).unwrap().quantised());
    }
    assert_ne!(grounds[0], grounds[1], "the two day popups paint the same ground");
    assert!(fails.is_empty(), "the day popup is theme-blind:\n{}", fails.join("\n"));
}

/// Rule 1 of the theming note: the dock/OSK/field ink is the RAW palette of the table's resolved
/// slug, and the table's own `vars` (8-bit normalised) never enter it.
#[test]
fn the_ink_is_the_raw_palette_of_the_tables_theme() {
    for theme in ["paper", "thanksgiving", "basic"] {
        let table = themed(theme);
        let ink = Ink::from_table(&table);
        assert_eq!(ink.theme, theme, "the ink follows the table's resolved slug");
        let dock = ink.dock();
        assert_eq!(dock.bg, theme_ink::Ink::of(theme).dock().bg, "{theme}: bg is the raw palette");
        assert_eq!(dock.card, theme_ink::CARD, "{theme}: --card is never themed");
        assert_eq!(parse(&dock.bg).unwrap().quantised(), ink.palette().bg().quantised());
    }
    assert_ne!(Ink::of("paper").dock().bg, Ink::of("thanksgiving").dock().bg);
    assert_ne!(Ink::of("paper").osk().fill, Ink::of("thanksgiving").osk().fill);
    // The light-theme `--ctrl-*` block (`control/theme-weather.css:77-85`) only for the readability
    // trio: `paper`'s fill is the 84 % mix, `thanksgiving`'s is plain `--panel`.
    let paper = parse(&Ink::of("paper").osk().fill).expect("a color() serialisation");
    assert!(paper.form == dashgo_kiosk::visual::varcolor::Form::Srgb, "the light fill is a mix");
    assert_eq!(Ink::of("thanksgiving").osk().fill, Ink::of("thanksgiving").palette().panel().css());
}

/// The shared text-field painter: the `basic` ink is the frozen `basic` palette, and a themed ink
/// moves the four field tokens (`--panel`, `--fg`, `--dimmer`, `--line`) to the theme's.
#[test]
fn the_text_field_painter_paints_the_field_ink() {
    let basic = theme_ink::FieldInk::basic();
    let p = theme_ink::Ink::of("paper");
    let f = p.field();
    assert_eq!(basic.panel, dashgo_kiosk::visual::palette::Palette::basic().panel().css());
    assert_eq!(f.panel, p.palette().panel().css(), "the field's fill is the theme's --panel");
    assert_eq!(f.dimmer, p.palette().dimmer().css());
    assert_ne!(basic.panel, f.panel, "paper's field fill is not the basic one");
    assert_ne!(basic.line, f.line, "paper's field border is not the basic one");
    // The committed Control field capture (`controlmsg`) records the basic values the painter drew
    // before this chunk: `background:var(--panel)`, `border:1px solid var(--line)`, `color:var(--fg)`.
    let cap = json(&fix("scenes/controlmsg_1920x1080.json"));
    let field = cap["items"].as_array().expect("items").iter().find(|i| {
        i["k"].as_str() == Some("b") && i["owner"].as_str().is_some_and(|o| o.ends_with("input.oskfield[0]"))
    }).expect("the message search field paints");
    assert!(near(parse(field["bg"].as_str().unwrap()).unwrap().quantised(), parse(&basic.panel).unwrap().quantised()).is_some());
    assert!(near(parse(field["bc"][0].as_str().unwrap()).unwrap().quantised(), parse(&basic.line).unwrap().quantised()).is_some());
}
