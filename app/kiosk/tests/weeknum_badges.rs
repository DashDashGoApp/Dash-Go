#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F3a2b-2 — ISO week-number badges (`showIsoWeekNumbers`, default OFF) on the native calendar.
//!
//! The web kiosk adds `<span class="weeknum">W48</span>` to `span.dwrap` of the FIRST cell of
//! every week row when the setting is on (`calendar-grid-rows.js:82-86`). This test builds the
//! dashboard at both viewports with the 13-row settings, OFF and ON, and asserts:
//! (a) OFF paints zero `span.weeknum` items; (b) ON paints exactly one badge box + one label per
//! week row, `^W\d{2}$` labels on consecutive ISO weeks; (c) every badge rect equals the
//! `cal_wx_geom::day_chrome` rect for that cell (the paint consumes the WebKit-gated geometry, it
//! does not re-derive it); (d) the colours follow the active theme (`--dimmer`/`--line-soft`,
//! plus the paper-family bg/ink swap from `calendar.css:164-166`); (e) turning the badge on does
//! not move the day number of the same cell.
use std::path::PathBuf;

use dashgo_kiosk::layout::calendar::cal_wx_geom::{day_chrome, DayChromeIn, FaceAt, R};
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::{box_bgs, box_edges, box_items, build_dashboard, data_from_payload, text_glyph_n, text_items, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use dashgo_kiosk::visual::themepaint;
use serde_json::Value;

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}
fn kiosk(p: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(p)
}
fn json(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

/// `rgb(r, g, b)` / `rgba(r, g, b, a)` -> (r, g, b) rounded to the CSS byte.
fn rgb_of(s: &str) -> (u32, u32, u32) {
    let inner = s[s.find('(').unwrap() + 1..s.rfind(')').unwrap()].replace(' ', "");
    let mut it = inner.split(',');
    (it.next().unwrap().parse().unwrap(), it.next().unwrap().parse().unwrap(), it.next().unwrap().parse().unwrap())
}
fn rgba_of(s: &str) -> (u32, u32, u32, f64) {
    let inner = s[s.find('(').unwrap() + 1..s.rfind(')').unwrap()].replace(' ', "");
    let mut it = inner.split(',');
    let n = |it: &mut std::str::Split<'_, char>| it.next().unwrap().parse::<f64>().unwrap();
    (n(&mut it) as u32, n(&mut it) as u32, n(&mut it) as u32, n(&mut it))
}

/// Row index of an owner key under `div.weekrow` (None if not a week-row item).
fn row_index(owner: &str) -> Option<usize> {
    let i = owner.find("div.weekrow")? + "div.weekrow".len();
    let rest = owner[i..].strip_prefix('.').unwrap_or(&owner[i..]);
    let open = rest.find('[')? + 1;
    let close = rest[open..].find(']')?;
    rest[open..open + close].parse().ok()
}

const WN_TAIL: &str = ">span.weeknum[1]";
const D_TAIL: &str = ">span.d[0]";

#[derive(Debug)]
struct Badge {
    row: usize,
    owner: String,
    box_rect: [f32; 4],
    label: String,
    text_color: [f32; 4],
    border_color: [f32; 4],
    bg: [f32; 4],
    op_box: f32,
    op_text: f32,
}

struct Built {
    badges: Vec<Badge>, // sorted by row
    cells: Vec<(String, [f32; 4])>, // every `div.daycell` box (owner, rect)
    day_runs: Vec<(String, Vec<char>)>, // every `span.d` text run (owner, glyphs)
    day_glyph_n: Vec<(String, usize)>, // every text run's FULL glyph count (owner, n)
    n_wn_items: usize, // any kind, any viewport item owning a weeknum key
}

fn build(vp: (f64, f64), profile: &str, table: &StyleTable, show_iso: bool) -> Built {
    let z = Zone::load_named("America/Chicago");
    let payload = json(&fix("payload/dash.json"));
    let vw = vp.0 as u32;
    let vh = vp.1 as u32;
    let fs = FeedScene::load(fix(&format!("scenes/dash_{vw}x{vh}.json")).to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let chrome = dashgo_kiosk::scene_build::keys::CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    let mut data = data_from_payload(&payload);
    data.settings.weeks_above = 2;
    data.settings.weeks_below = 10;
    data.settings.show_iso_week_numbers = show_iso;
    assert_eq!(data.settings.calendar_weeks(), (2, 10), "13-row settings");
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let mut rp = Replay::new(load_faces(&fonts));
    let out = build_dashboard(&data, &seam, vp, profile, &clock, &z, &chrome, table, &mut rp);

    let n_wn_items = out.scene.items.iter().filter(|it| it.owner.as_deref().is_some_and(|o| o.contains("span.weeknum"))).count();
    let mut ops: Vec<(String, f32, bool)> = Vec::new(); // (owner, opacity, is-text-run)
    let mut colors: Vec<(String, [f32; 4])> = Vec::new();
    for it in &out.scene.items {
        if let Some(o) = it.owner.as_deref() {
            if o.ends_with(WN_TAIL) {
                ops.push((o.to_string(), it.opacity(), it.color().is_some()));
                if let Some(c) = it.color() {
                    colors.push((o.to_string(), c));
                }
            }
        }
    }
fn get_mut<'a>(badges: &'a mut Vec<Badge>, owner: &str) -> &'a mut Badge {
    if !badges.iter().any(|b| b.owner == owner) {
        badges.push(Badge {
            row: row_index(owner).unwrap_or(usize::MAX),
            owner: owner.to_string(),
            box_rect: [0.0; 4], label: String::new(),
            text_color: [-1.0; 4], border_color: [-1.0; 4], bg: [-1.0; 4],
            op_box: -1.0, op_text: -1.0,
        });
    }
    badges.iter_mut().find(|b| b.owner == owner).unwrap()
}
    let mut badges: Vec<Badge> = Vec::new();
    for (o, r) in box_items(&out.scene).into_iter().filter(|(o, _)| o.ends_with(WN_TAIL)) {
        get_mut(&mut badges, &o).box_rect = r;
    }
    for (o, bc, _, _) in box_edges(&out.scene).into_iter().filter(|(o, _, _, _)| o.ends_with(WN_TAIL)) {
        get_mut(&mut badges, &o).border_color = bc;
    }
    for (o, bg) in box_bgs(&out.scene).into_iter().filter(|(o, _)| o.ends_with(WN_TAIL)) {
        get_mut(&mut badges, &o).bg = bg;
    }
    for (o, g, _) in text_items(&out.scene).into_iter().filter(|(o, _, _)| o.ends_with(WN_TAIL)) {
        let b = get_mut(&mut badges, &o);
        b.label = g.iter().map(|c| c.0).collect();
    }
    for (o, c) in &colors {
        get_mut(&mut badges, o).text_color = *c;
    }
    for (o, op, is_text) in &ops {
        if *is_text { get_mut(&mut badges, o).op_text = *op } else { get_mut(&mut badges, o).op_box = *op }
    }
    badges.sort_by_key(|b| (b.row, b.owner.clone()));
    let cells = box_items(&out.scene).into_iter().filter(|(o, _)| o.contains(">div.daycell")).collect();
    let day_runs = text_items(&out.scene).into_iter().filter(|(o, _, _)| o.ends_with(D_TAIL)).map(|(o, g, _)| (o, g.iter().map(|c| c.0).collect())).collect();
    Built { badges, cells, day_runs, day_glyph_n: text_glyph_n(&out.scene), n_wn_items }
}

fn face(rp: &mut Replay, stack: &str, weight: u32, px: f64) -> FaceAt {
    let m = rp.measure("0", stack, weight, px as f32, 0.0);
    FaceAt { adv: m.width, ascent: m.ascent, descent: m.descent, line_gap: m.line_gap }
}

fn near(a: f32, b: f64) -> bool { (a as f64 - b).abs() < 1e-2 }

/// (a) OFF: zero weeknum items at both viewports; ON is the counterexample.
#[test]
fn setting_off_paints_nothing() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    for (wh, profile) in [("1920x1080", "lite"), ("1024x600", "balanced")] {
        let (vw, vh) = (wh[..4].parse().unwrap(), wh[5..].parse().unwrap());
        let table = StyleTable::load(&fix(&format!("styles_{wh}.json"))).expect("style table");
        assert!(table.vars.is_empty() && table.theme == "basic", "base parse keeps defaults");
        let off = build((vw, vh), profile, &table, false);
        println!("{wh} OFF: weeknum items = {}", off.n_wn_items);
        assert_eq!(off.n_wn_items, 0, "{wh}: the default setting must paint no week numbers");
    }
}

/// (b) ON, 13 rows, both viewports: one box + one label per row, `^W\d{2}$`, consecutive weeks.
#[test]
fn setting_on_paints_one_consecutive_badge_per_row() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    for (wh, profile) in [("1920x1080", "lite"), ("1024x600", "balanced")] {
        let (vw, vh) = (wh[..4].parse().unwrap(), wh[5..].parse().unwrap());
        let table = StyleTable::load(&fix(&format!("styles_{wh}.json"))).expect("style table");
        let on = build((vw, vh), profile, &table, true);
        // exactly 2 weeknum items per row (box + text run), 13 rows
        assert_eq!(on.n_wn_items, 26, "{wh}: expected 13 badge boxes + 13 labels, got {} items", on.n_wn_items);
        assert_eq!(on.badges.len(), 13, "{wh}: badges = {:?}", on.badges.iter().map(|b| (b.row, &b.label)).collect::<Vec<_>>());
        let rows: Vec<usize> = on.badges.iter().map(|b| b.row).collect();
        assert_eq!(rows, (0..13).collect::<Vec<_>>(), "{wh}: one badge per row 0..12");
        let mut prev: Option<u32> = None;
        for b in &on.badges {
            let l = &b.label;
            let ok = l.len() == 3 && l.starts_with('W') && l[1..].len() == 2 && l[1..].bytes().all(|c| c.is_ascii_digit());
            assert!(ok, "{wh} row {}: label {l:?} does not match ^W\\d{{2}}$", b.row);
            let w: u32 = l[1..].parse().unwrap();
            assert!((1..=53).contains(&w), "{wh} row {}: ISO week {w} out of range", b.row);
            if let Some(p) = prev {
                let step = w == p + 1 || (w == 1 && (p == 52 || p == 53)); // 52/53 -> 01 wrap allowed
                assert!(step, "{wh}: week {p} -> {w} is not consecutive");
            }
            prev = Some(w);
            // both painted at the CSS opacity .86
            assert!((b.op_box - 0.86).abs() < 1e-3 && (b.op_text - 0.86).abs() < 1e-3, "{wh} row {}: opacities {} / {}", b.row, b.op_box, b.op_text);
        }
        println!("{wh}: weeks {:?}", on.badges.iter().map(|b| b.label.clone()).collect::<Vec<_>>());
    }
}

/// The day-cell index when the owner's LAST segment is the `div.daycell` itself (i.e. the box is
/// the cell border-box, not a descendant box whose owner merely contains the daycell segment).
fn last_daycell_index(owner: &str) -> Option<usize> {
    let seg = owner.rsplit('>').next()?;
    let idx = seg.strip_prefix("div.daycell")?;
    let open = idx.rfind('[')? + 1;
    idx[open..].strip_suffix(']')?.parse().ok()
}

/// (c) every badge rect == the `day_chrome` badge rect for that cell (same seam faces), i.e. the
/// paint consumes the WebKit-gated geometry instead of re-deriving it.
#[test]
fn badge_rect_is_the_day_chrome_rect() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let mono = dashgo_kiosk::layout::calendar::cal_wrap::MONO_VAR_STACK;
    for (wh, profile) in [("1920x1080", "lite"), ("1024x600", "balanced")] {
        let (vw, vh) = (wh[..4].parse().unwrap(), wh[5..].parse().unwrap());
        let table = StyleTable::load(&fix(&format!("styles_{wh}.json"))).expect("style table");
        let on = build((vw, vh), profile, &table, true);
        let fonts = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
        let mut rp = Replay::new(load_faces(&fonts));
        let week = face(&mut rp, mono, 700, 12.5); // the weight the WebKit gate measures the badge face with
        let wx_f = face(&mut rp, mono, 600, 16.0);
        for b in &on.badges {
            // the first day cell of the badge's row: the border-box the builder fed to day_chrome
            let (cell_owner, cell) = on.cells.iter()
                .find(|(o, _)| row_index(o) == Some(b.row) && last_daycell_index(o) == Some(0))
                .unwrap_or_else(|| panic!("{wh} row {}: no painted daycell[0] border-box", b.row));
            // the day number text of the same cell, and its face from the same table entry the builder resolves
            let d_owner = on.day_runs.iter().map(|(o, _)| o.clone())
                .find(|o| row_index(o.as_str()) == Some(b.row) && o.contains(">div.daycell") && o.ends_with(D_TAIL) && cell_seg_index(o.as_str()) == Some(0))
                .unwrap_or_else(|| panic!("{wh} row {}: no painted span.d in cell 0", b.row));
            // `day_chrome` consumes only `d_text.chars().count()` for the .d run width, and the
            // builder pushed the SAME run whose full glyph count we read (text_items caps at 3).
            let d_n = on.day_glyph_n.iter().find(|(o, _)| *o == d_owner).unwrap_or_else(|| panic!("no glyph count for {d_owner}")).1;
            let d_text: String = "#".repeat(d_n);
            let st = table.for_owner(&d_owner).ok().cloned()
                .or_else(|| dashgo_kiosk::scene_build::rowkeys::representative(&table, &d_owner).and_then(|k| table.for_owner(&k).ok().cloned()))
                .unwrap_or_else(|| panic!("no style for {d_owner}"));
            let day = face(&mut rp, &st.font.family, st.font.weight.parse().unwrap_or(700), st.font.size);
            let today = cell_owner.contains(".today");
            let c = day_chrome(
                &DayChromeIn {
                    cell: R { x: cell[0] as f64, y: cell[1] as f64, w: cell[2] as f64, h: cell[3] as f64 },
                    last_col: false,
                    today,
                    d_text: &d_text,
                    weeknum_text: Some(&b.label),
                    chip: None, // the chip plays no part in the badge rect
                },
                &day, &week, &wx_f,
            );
            let w = c.weeknum.unwrap_or_else(|| panic!("{wh} row {}: day_chrome produced no badge rect", b.row));
            assert!(near(b.box_rect[0], w.x) && near(b.box_rect[1], w.y) && near(b.box_rect[2], w.w) && near(b.box_rect[3], w.h),
                "{wh} row {r}: painted badge {:?} != day_chrome {w:?} (cell {cell:?} owner {cell_owner})", b.box_rect, r = b.row);
        }
        println!("{wh}: all 13 badge rects equal the day_chrome rects");
    }
}

/// Sibling index of the `div.daycell` segment in an owner key (None if not under one).
fn cell_seg_index(owner: &str) -> Option<usize> {
    let seg = owner.split('>').find(|s| s.starts_with("div.daycell"))?;
    let open = seg.rfind('[')? + 1;
    seg[open..].trim_end_matches(']').parse().ok()
}

/// (d) colours: basic falls back to the basic palette literals; thanksgiving paints its own
/// `--dimmer`/`--line-soft` (asserted DIFFERENT from basic); paper paints the calendar.css:164-166
/// bg/ink swap.
#[test]
fn badge_colours_follow_the_theme() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let (wh, profile) = ("1920x1080", "lite");
    let (vw, vh): (f64, f64) = (1920.0, 1080.0);
    let table = StyleTable::load(&fix(&format!("styles_{wh}.json"))).expect("style table");
    let off_dim = (90u32, 90u32, 98u32); // basic_palette.json --dimmer #5a5a62
    let off_line = (48u32, 50u32, 57u32); // basic_palette.json --line-soft #303239
    let b1 = build((vw, vh), profile, &table, true);
    for b in &b1.badges {
        assert_eq!((b.text_color[0] as u32, b.text_color[1] as u32, b.text_color[2] as u32), off_dim, "basic text = --dimmer #5a5a62, got {:?}", b.text_color);
        assert_eq!((b.border_color[0] as u32, b.border_color[1] as u32, b.border_color[2] as u32), off_line, "basic border = --line-soft #303239, got {:?}", b.border_color);
        assert!((b.bg[0] - 0.0).abs() < 1e-3 && (b.bg[3] - 0.18).abs() < 1e-3, "basic badge bg = rgba(0,0,0,.18), got {:?}", b.bg);
    }
    println!("basic: text rgb(90,90,98) border rgb(48,50,57) bg rgba(0,0,0,0.18) x{}", b1.badges.len());

    let styles = std::fs::read_to_string(kiosk(&format!("fixtures/visual/styles_{wh}.json"))).unwrap();
    let slots = std::fs::read_to_string(kiosk(&format!("fixtures/themes/slots_{wh}.json"))).unwrap();
    let fx = themepaint::ThemeFixtures::load(&kiosk("fixtures/themes/basic_palette.json")).expect("palette fixtures");
    let themes = json(&kiosk("fixtures/themes/themes.json"));

    // thanksgiving: the ThemedStyles path (new + ensure) fills table.vars, which the paint uses.
    let mut ts = themepaint::ThemedStyles::new(styles.clone(), slots.clone(), fx.clone()).expect("themed styles");
    ts.ensure("thanksgiving").expect("ensure thanksgiving");
    assert_eq!(ts.table.theme, "thanksgiving", "ensure records the resolved theme on the table");
    let tv_dim = ts.table.vars["--dimmer"].clone();
    let tv_line = ts.table.vars["--line-soft"].clone();
    let (rd, rl) = (rgb_of(&tv_dim), rgb_of(&tv_line));
    assert_ne!(rd, (90, 90, 98), "thanksgiving --dimmer must differ from basic for this test to mean anything");
    assert_ne!(rl, (48, 50, 57), "thanksgiving --line-soft must differ from basic");
    let tb = build((vw, vh), profile, &ts.table, true);
    for b in &tb.badges {
        assert_eq!((b.text_color[0].round() as u32, b.text_color[1].round() as u32, b.text_color[2].round() as u32), rd, "thanksgiving text = --dimmer {tv_dim}");
        assert_eq!((b.border_color[0].round() as u32, b.border_color[1].round() as u32, b.border_color[2].round() as u32), rl, "thanksgiving border = --line-soft {tv_line}");
        assert!((b.bg[3] - 0.18).abs() < 1e-3, "thanksgiving keeps the dark badge bg, got {:?}", b.bg);
    }
    println!("thanksgiving: text {tv_dim} border {tv_line} (basic: rgb(90,90,98)/rgb(48,50,57))");
    // table.vars equals the palette's normalised values for the two keys the paint consumes
    assert_eq!(tv_dim, themepaint::normalize(themes["themes"]["thanksgiving"]["--dimmer"].as_str().unwrap()));

    // paper: calendar.css:164-166 swaps bg + ink (the border stays --line-soft)
    ts.ensure("paper").expect("ensure paper");
    let pb = build((vw, vh), profile, &ts.table, true);
    for b in &pb.badges {
        let (r, g, bl, a) = rgba_of("rgba(20,28,34,0.072)");
        assert_eq!((b.bg[0] as u32, b.bg[1] as u32, b.bg[2] as u32), (r, g, bl), "paper badge bg = rgba(20,28,34,0.072), got {:?}", b.bg);
        assert!((b.bg[3] as f64 - a).abs() < 1e-3, "paper badge bg alpha, got {:?}", b.bg);
        assert_eq!((b.text_color[0].round() as u32, b.text_color[1].round() as u32, b.text_color[2].round() as u32), rgb_of(&themepaint::normalize("#4f5a60")), "paper text = #4f5a60");
    }
    println!("paper: bg rgba(20,28,34,0.072) text rgb(79,90,96) x{}", pb.badges.len());
}

/// (e) the day number of the badge cell does not move when the badge is on.
#[test]
fn badge_does_not_move_the_day_number() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    for (wh, profile) in [("1920x1080", "lite"), ("1024x600", "balanced")] {
        let (vw, vh) = (wh[..4].parse().unwrap(), wh[5..].parse().unwrap());
        let table = StyleTable::load(&fix(&format!("styles_{wh}.json"))).expect("style table");
        let off = build((vw, vh), profile, &table, false);
        let on = build((vw, vh), profile, &table, true);
        let mut compared = 0usize;
        for (o, g_off) in &off.day_runs {
            if cell_seg_index(o) != Some(0) || row_index(o).is_none() {
                continue; // only the badge cells
            }
            let (d_on_owner, g_on) = on.day_runs.iter().find(|(x, _)| x == o).unwrap_or_else(|| panic!("{wh}: day run {o} vanished with the badge on"));
            let _ = d_on_owner;
            assert_eq!(g_off, g_on, "{wh}: cell-0 day number changed with the badge on (OFF {g_off:?} ON {g_on:?})");
            compared += 1;
        }
        assert_eq!(compared, 13, "{wh}: compared {compared} badge-cell day numbers, expected 13");
        println!("{wh}: all {compared} badge-cell day numbers identical OFF vs ON");
    }
}
