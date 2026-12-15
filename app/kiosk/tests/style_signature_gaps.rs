#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX8d — the VALUE-DEPENDENT day-state class sets of the native dashboard.
//!
//! `renderCalendar` (`app/ui/js/calendar-grid-rows.js:70-73`) picks each cell's class list from
//! the DATE — `daycell` + `today` + `sat|sun` + `other` — so `daycell.sat.today` is an ordinary
//! Saturday. The S2 style table is a CAPTURE of one pinned day (`pinDay`), so it holds only the
//! combinations that day produced: `daycell`, `.other`, `.other.sat`, `.other.sun`, `.sat`,
//! `.sun`, `.today` — NOT `sat.today` / `sun.today`. Before FX8d such a cell resolved to nothing
//! and its box was skipped, and its day number fell through to an arbitrary `span.d~<hash>`.
//!
//! The agenda has the same shape one level up (`layout/calendar/agenda.rs` builds
//! `agday today sat` for block 0), and the chip classes are chosen by the calendar TAG /
//! title (`calendar-span-helpers.js:10-15`), never by the calendar colour — so `.ev.holiday` is a
//! class no capture holds while the colour itself is inline (`calendar-grid-rows.js:108`).
//!
//! Every expectation below is the 1.5.26 cascade, cited inline; colours are the theme palettes in
//! `fixtures/themes/themes.json` (basic from `basic_palette.json`). Synthetic payload only.
use std::path::PathBuf;

use dashgo_kiosk::render::scene::Scene;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{box_paints, box_rings, build_dashboard, data_from_payload, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use dashgo_kiosk::visual::themepaint;
use serde_json::{json, Value};

fn kiosk(p: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(p)
}
fn jsonf(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

/// The two weekend TODAY pins (2026-11-19 is a Thursday, so +2 = Saturday, +3 = Sunday).
const PINS: [([i64; 6], &str); 2] = [([2026, 10, 21, 9, 0, 0], "sat"), ([2026, 10, 22, 9, 0, 0], "sun")];
const WEEKDAY: [i64; 6] = [2026, 10, 19, 12, 34, 56];

/// One theme's expected cascade colours: `--todaywash` (the today cell fill, `calendar.css:76`),
/// `--today` (the ring `:79` and the day-number pill `:88`), `--line-soft` (the `.daycell`
/// right border `:60`), `--sat` / `--sun` (the weekday inks `:91-92`, `sidebar-weather-messages.css:20`)
/// and `.ev.holiday`'s fill (`:106`, light `:173-175`).
struct Exp {
    theme: &'static str,
    wash: ([u32; 3], f32),
    today: [u32; 3],
    line: [u32; 3],
    sat: [u32; 3],
    sun: [u32; 3],
    holiday: ([u32; 3], f32),
}
const EXPS: [Exp; 3] = [
    // basic_palette.json: --today #d9c074, --todaywash rgba(217,192,116,0.12), --line-soft #303239,
    // --sat #8bb4d4, --sun #d99a9a; `.ev.holiday` dark fill rgba(139,180,212,0.13).
    Exp { theme: "basic", wash: ([217, 192, 116], 0.12), today: [217, 192, 116], line: [48, 50, 57], sat: [139, 180, 212], sun: [217, 154, 154], holiday: ([139, 180, 212], 0.13) },
    // themes.json paper: --today #a66a12, --todaywash rgba(166,106,18,0.13), --line-soft #d5dddf,
    // --sat #176f8f, --sun #a84646; light `.ev.holiday` fill rgba(23,111,143,0.115) (`calendar.css:173-175`).
    Exp { theme: "paper", wash: ([166, 106, 18], 0.13), today: [166, 106, 18], line: [213, 221, 223], sat: [23, 111, 143], sun: [168, 70, 70], holiday: ([23, 111, 143], 0.115) },
    // themes.json thanksgiving: --today #e8b85f, --todaywash rgba(232,184,95,0.12), --line-soft #36291b,
    // --sat #d08a4a, --sun #c05f54; dark `.ev.holiday` fill.
    Exp { theme: "thanksgiving", wash: ([232, 184, 95], 0.12), today: [232, 184, 95], line: [54, 41, 27], sat: [208, 138, 74], sun: [192, 95, 84], holiday: ([139, 180, 212], 0.13) },
];

/// The style table for one viewport + theme: the committed basic table, or the theme-slotted one
/// (`themepaint::themed_text`, the same generator `tests/style_fallbacks.rs` uses).
fn table_for(wh: &str, theme: &str) -> StyleTable {
    let styles = std::fs::read_to_string(kiosk(&format!("fixtures/visual/styles_{wh}.json"))).expect("styles");
    if theme == "basic" {
        return StyleTable::parse(&styles).expect("basic table");
    }
    let slots = std::fs::read_to_string(kiosk(&format!("fixtures/themes/slots_{wh}.json"))).expect("slots");
    let fx = themepaint::ThemeFixtures::load(&kiosk("fixtures/themes/basic_palette.json")).expect("palette");
    let text = themepaint::themed_text(&styles, &slots, theme, &fx).unwrap_or_else(|p| panic!("{wh} {theme}: {p:?}"));
    let mut t = StyleTable::parse(&text).expect("themed table");
    // exactly what `ThemedStyles::ensure` does after parsing a themed document (theme slug + the
    // resolved palette): the frame path paints from this table, so the test must too.
    t.theme = theme.to_string();
    t.vars = themepaint::effective_palette(theme, &fx);
    t
}

/// The committed payload with the pin moved and two SYNTHETIC events added on the pinned day:
/// a holiday-tagged calendar row (the class the capture never saw) and one whose calendar colour
/// is an arbitrary hex (never in the capture either).
fn payload(pin: [i64; 6]) -> Value {
    let mut p = jsonf(&kiosk("fixtures/visual/payload/dash.json"));
    p["pin"] = json!(pin);
    // Only the two synthetic rows: the today cell must not autofit them away (the committed
    // payload already fills it), and this test is about PAINT, not fit.
    p["events"] = json!([
        {"d": 0, "h": 9, "mi": 0, "title": "Synthetic Holiday", "tag": "holiday", "color": "#c04a7a", "dur": 60},
        {"d": 0, "h": 11, "mi": 0, "title": "Synthetic Palette", "color": "#123456", "dur": 60}
    ]);
    p
}

fn scene(wh: &str, theme: &str, pin: [i64; 6]) -> Scene {
    let (vw, vh): (f64, f64) = (wh[..4].parse().unwrap(), wh[5..].parse().unwrap());
    let profile = if vw > 1200.0 { "lite" } else { "balanced" };
    let table = table_for(wh, theme);
    let payload = payload(pin);
    let z = Zone::load_named("America/Chicago");
    let fs = FeedScene::load(kiosk(&format!("fixtures/visual/scenes/dash_{vw}x{vh}.json")).to_str().expect("path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap");
    let chrome = CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    let mut data = data_from_payload(&payload);
    data.settings.weeks_above = 2;
    data.settings.weeks_below = 10;
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let mut rp = Replay::new(load_faces(&fonts));
    build_dashboard(&data, &seam, (vw, vh), profile, &clock, &z, &chrome, &table, &mut rp).scene
}

fn gated() -> bool {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return false;
    }
    true
}

fn last_seg(owner: &str) -> &str {
    owner.rsplit('>').next().unwrap_or("")
}

fn rgb(c: [f32; 4]) -> [u32; 3] {
    [c[0].round() as u32, c[1].round() as u32, c[2].round() as u32]
}

/// Byte-exact RGB, alpha within the CSS serialisation's precision.
fn same(c: [f32; 4], want: ([u32; 3], f32)) -> bool {
    rgb(c) == want.0 && (c[3] - want.1).abs() < 1e-2
}

/// The painted box of one owner: `(bg, bc, bw, rad, shadows)`.
fn box_of(sc: &Scene, owner_needle: &str, seg_prefix: &str) -> (String, [f32; 4], [[f32; 4]; 4], [f32; 4], [f32; 4], Vec<(bool, [f32; 4])>) {
    let owners: Vec<String> = box_paints(sc).into_iter().map(|(o, ..)| o).filter(|o| o.contains(owner_needle) && last_seg(o).starts_with(seg_prefix)).collect();
    assert_eq!(owners.len(), 1, "expected exactly one `{seg_prefix}` box under `{owner_needle}`, got {owners:?}");
    let o = &owners[0];
    let (_, bg, bc, bw) = box_paints(sc).into_iter().find(|(x, ..)| x == o).expect("box");
    let (_, rad, sh) = box_rings(sc).into_iter().find(|(x, ..)| x == o).expect("rings");
    (o.clone(), bg, bc, bw, rad, sh)
}

/// (1) A weekend TODAY cell paints its `--todaywash` fill, its `inset 2px var(--today)` ring and
/// the `.daycell` border of its own column: `.daycell.today{background:var(--todaywash);
/// box-shadow:inset 0 0 0 2px var(--today);border-radius:3px}` (`calendar.css:75-81`) combined
/// with the same-family captured cell — `.daycell.sat` is the last child (`.daycell:last-child{
/// border-right:none}`, `:73`) while `.daycell.sun` keeps the `:60` right border.
#[test]
fn weekend_today_cell_paints_its_wash_and_ring() {
    if !gated() {
        return;
    }
    for wh in ["1920x1080", "1024x600"] {
        for e in &EXPS {
            for (pin, day) in PINS {
                let sc = scene(wh, e.theme, pin);
                let needle = format!("div.daycell.{day}.today");
                let (owner, bg, bc, bw, rad, sh) = box_of(&sc, &needle, "div.daycell");
                assert!(same(bg, e.wash), "{wh} {} {day}: today-cell fill must be --todaywash {:?}, got {:?} ({owner})", e.theme, e.wash, bg);
                assert_eq!(sh.len(), 1, "{wh} {} {day}: the today cell carries exactly the one inset ring ({sh:?})", e.theme);
                assert!(sh[0].0 && rgb(sh[0].1) == e.today, "{wh} {} {day}: ring must be inset `--today` {:?}, got {:?}", e.theme, e.today, sh[0]);
                assert!(rad.iter().all(|r| (*r - 3.0).abs() < 1e-3), "{wh} {} {day}: today radius 3px, got {rad:?}", e.theme);
                // `.daycell:last-child` (Sat is column 6 at the default first day) has no right border.
                if day == "sat" {
                    assert!(bw[1] < 0.5, "{wh} {} sat: last-child must have no right border, got {}", e.theme, bw[1]);
                } else {
                    assert!((bw[1] - 1.0).abs() < 1e-3, "{wh} {} sun: `.daycell` keeps its 1px right border, got {}", e.theme, bw[1]);
                    assert_eq!(rgb(bc[1]), e.line, "{wh} {} sun: right border is --line-soft {:?}, got {:?}", e.theme, e.line, bc[1]);
                }
                println!("{wh} {} {day}: cell bg={:?} ring={:?} bw1={}", e.theme, bg, sh, bw[1]);
            }
        }
    }
}

/// (2) The weekend TODAY day number is the `--today` pill: `.daycell.today .dnum .d{color:#0a0a0d;
/// background:var(--today);border-radius:5px;padding:0 7px}` (`calendar.css:87-90`) — it wins over
/// `.daycell.sat/.sun .dnum` (`:91-92`) on specificity, so the pill's captured entry is the
/// cascade result for the pair, not the alphabetically-first `span.d~<hash>`.
#[test]
fn weekend_today_day_number_paints_the_pill() {
    if !gated() {
        return;
    }
    for wh in ["1920x1080", "1024x600"] {
        for e in &EXPS {
            for (pin, day) in PINS {
                let sc = scene(wh, e.theme, pin);
                let needle = format!("div.daycell.{day}.today");
                let (owner, bg, ..) = box_of(&sc, &needle, "span.d[");
                assert_eq!(rgb(bg), e.today, "{wh} {} {day}: pill background is --today {:?}, got {:?} ({owner})", e.theme, e.today, bg);
                let (_, rad, _) = box_rings(&sc).into_iter().find(|(o, ..)| *o == owner).expect("pill box");
                assert!(rad.iter().all(|r| (*r - 5.0).abs() < 1e-3), "{wh} {} {day}: pill radius 5px, got {rad:?}", e.theme);
                let runs: Vec<[f32; 4]> = text_colors(&sc, &owner);
                assert_eq!(runs.len(), 1, "{wh} {} {day}: exactly one day-number run ({runs:?})", e.theme);
                assert_eq!(rgb(runs[0]), [10, 10, 13], "{wh} {} {day}: pill ink is #0a0a0d, got {:?}", e.theme, runs[0]);
                println!("{wh} {} {day}: pill bg={:?} ink={:?}", e.theme, bg, runs[0]);
            }
        }
    }
}

/// The painted colours of every TEXT item filed under `owner`.
fn text_colors(sc: &Scene, owner: &str) -> Vec<[f32; 4]> {
    sc.items.iter().filter(|it| it.owner.as_deref() == Some(owner)).filter_map(|it| it.color()).collect()
}

/// (3) The agenda's TODAY block on a weekend: `.agday{padding:10px 20px 9px;border-bottom:1px
/// solid var(--line-soft)}` (`sidebar-weather-messages.css:17`) is the WHOLE block box — `:19-20`
/// only recolour `.lbl`, and `.agday.sat .lbl` (`:20`) is later than `.agday.today .lbl` (`:19`)
/// at equal specificity, so the weekend ink wins on a weekend today.
#[test]
fn weekend_today_agenda_row_paints_box_and_label() {
    if !gated() {
        return;
    }
    for wh in ["1920x1080", "1024x600"] {
        for e in &EXPS {
            for (pin, day) in PINS {
                let sc = scene(wh, e.theme, pin);
                let needle = format!("div.agday.{day}.today");
                let (owner, bg, bc, bw, rad, _) = box_of(&sc, &needle, "div.agday");
                assert!(bg[3] < 1e-3, "{wh} {} {day}: the agenda block has no fill, got {:?} ({owner})", e.theme, bg);
                assert!((bw[2] - 1.0).abs() < 1e-3, "{wh} {} {day}: border-bottom 1px, got {}", e.theme, bw[2]);
                assert_eq!(rgb(bc[2]), e.line, "{wh} {} {day}: border-bottom is --line-soft {:?}, got {:?}", e.theme, e.line, bc[2]);
                assert!(rad.iter().all(|r| *r == 0.0), "{wh} {} {day}: no radius on `.agday`, got {rad:?}", e.theme);
                let lbl = format!("{owner}>div.lbl[0]");
                let ink: Vec<[f32; 4]> = text_colors(&sc, &lbl);
                assert!(!ink.is_empty(), "{wh} {} {day}: the block label must paint", e.theme);
                let want = if day == "sat" { e.sat } else { e.sun };
                assert_eq!(rgb(ink[0]), want, "{wh} {} {day}: `.agday.{day} .lbl` ink {:?}, got {:?}", e.theme, want, ink[0]);
                println!("{wh} {} {day}: agday bw2={} lbl={:?}", e.theme, bw[2], ink[0]);
            }
        }
    }
}

/// (4) `.ev.holiday` — a chip class picked by the calendar TAG (`calendar-span-helpers.js:11`), a
/// value the capture never rendered: `.ev.holiday{background:rgba(139,180,212,0.13)}`
/// (`calendar.css:106`), light themes `rgba(23,111,143,0.115)` (`:173-175`). Its left rail is the
/// event's own colour, inline (`calendar-grid-rows.js:108`).
#[test]
fn holiday_chip_paints_without_a_captured_class() {
    if !gated() {
        return;
    }
    for wh in ["1920x1080", "1024x600"] {
        for e in &EXPS {
            for (pin, day) in PINS {
                let sc = scene(wh, e.theme, pin);
                let needle = format!("div.daycell.{day}.today");
                let (owner, bg, bc, bw, ..) = box_of(&sc, &needle, "div.ev.holiday");
                assert!(same(bg, e.holiday), "{wh} {} {day}: `.ev.holiday` fill {:?}, got {:?} ({owner})", e.theme, e.holiday, bg);
                assert!((bw[3] - 3.0).abs() < 1e-3, "{wh} {} {day}: `.ev` border-left 3px, got {}", e.theme, bw[3]);
                assert_eq!(rgb(bc[3]), [192, 74, 122], "{wh} {} {day}: inline `borderLeftColor` (#c04a7a) must win, got {:?}", e.theme, bc[3]);
                println!("{wh} {} {day}: holiday bg={:?} rail={:?}", e.theme, bg, bc[3]);
            }
        }
    }
}

/// (5) A chip whose CALENDAR COLOUR class the capture never saw still paints that colour — because
/// 1.5.26 never turns a calendar colour into a class at all: `classify()` returns only
/// holiday/birthday/pay (`calendar-span-helpers.js:10-15`) and the colour is the inline
/// `e.style.borderLeftColor=ev.cal.color||"var(--accent)"` (`calendar-grid-rows.js:108`).
#[test]
fn a_chip_keeps_its_own_calendar_colour() {
    if !gated() {
        return;
    }
    for wh in ["1920x1080", "1024x600"] {
        let sc = scene(wh, "basic", PINS[0].0);
        let hits: Vec<(String, [f32; 4])> = box_paints(&sc)
            .into_iter()
            .filter(|(o, ..)| o.contains("div.daycell.sat.today") && last_seg(o).starts_with("div.ev["))
            .map(|(o, _, bc, _)| (o, bc[3]))
            .collect();
        // the synthetic row is the only one carrying #123456; the holiday chip's rail is #c04a7a
        // and lives under a `.ev.holiday` segment, so the join is unambiguous.
        let mine: Vec<&(String, [f32; 4])> = hits.iter().filter(|(_, c)| rgb(*c) == [18, 52, 86]).collect();
        assert_eq!(hits.len(), 1, "{wh}: exactly one plain `.ev` chip under the today cell, got {hits:?}");
        assert_eq!(mine.len(), 1, "{wh}: the chip's own colour (#123456) must paint, got {hits:?}");
        println!("{wh}: chip rail={:?} ({})", mine[0].1, mine[0].0);
    }
}

/// (6) The exact captured path is untouched: a WEEKDAY today cell keeps the captured
/// `.daycell.today` paint (and the pill keeps its ink) — the fallback must never win over a
/// capture, and the same code path paints both.
#[test]
fn weekday_today_is_the_captured_cell() {
    if !gated() {
        return;
    }
    for wh in ["1920x1080", "1024x600"] {
        for e in &EXPS {
            let sc = scene(wh, e.theme, WEEKDAY);
            let needle = "div.daycell.today";
            let (owner, bg, bc, bw, rad, sh) = box_of(&sc, needle, "div.daycell");
            assert!(same(bg, (e.wash.0, e.wash.1)), "{wh} {}: weekday today fill {:?} ({owner})", e.theme, bg);
            assert_eq!(sh.len(), 1, "{wh} {}: weekday today carries the ring", e.theme);
            assert!((bw[1] - 1.0).abs() < 1e-3 && rgb(bc[1]) == e.line, "{wh} {}: weekday today keeps its right border", e.theme);
            assert!(rad.iter().all(|r| (*r - 3.0).abs() < 1e-3), "{wh} {}: weekday today radius 3", e.theme);
            let (_, pbg, ..) = box_of(&sc, needle, "span.d[");
            assert_eq!(rgb(pbg), e.today, "{wh} {}: weekday today pill is --today", e.theme);
            println!("{wh} {} weekday: cell bg={:?} pill={:?}", e.theme, bg, pbg);
        }
    }
}
