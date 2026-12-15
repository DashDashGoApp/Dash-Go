#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX96 — one focused test per owner-approved Dashboard Control cleanup item
//! (the FX90 Control cleanup list, items 1-14; summarised in CHANGELOG 2.0.0).
//!
//! `control_surface.rs` proves the port still lands on the 1.5.26 capture everywhere the item did
//! not move (and names every row it did move). This file proves the NEW rule itself, item by item,
//! so a regression fails on the rule rather than on a blessed delta.
use dashgo_kiosk::data::control_api::{age_label, freshness_rows, Fresh};
use dashgo_kiosk::kiosk::apps::control::Tab;
use dashgo_kiosk::render::Replay;
use dashgo_kiosk::scene_build::{aa_dimmer, contrast, TYPE_GLYPH, TYPE_OTHER, TYPE_SCALE};
use dashgo_kiosk::visual::palette::Palette;
use dashgo_kiosk::visual::varcolor::{ctrl_tokens, Rgba};

#[path = "control_unit/mod.rs"]
mod control_unit;
use control_unit::{build_unit, built_boxes, replay, Unit, UNITS};

const NOW: i64 = 1_797_000_000_000;

fn unit(scene: &str, wh: &str) -> &'static Unit {
    UNITS.iter().find(|u| u.scene == scene && u.wh == wh).unwrap_or_else(|| panic!("unit {scene}@{wh}"))
}

fn boxes_of<'a>(b: &'a [(String, [f64; 4])], needle: &str) -> Vec<(String, [f64; 4])> {
    b.iter().filter(|(o, _)| o.contains(needle)).cloned().collect()
}

fn paint(b: &dashgo_kiosk::scene_build::control::ControlBuild, needle: &str) -> dashgo_kiosk::scene_build::BoxPaint {
    let s = control_unit::built_scene(b);
    let all = dashgo_kiosk::scene_build::box_paint_full(&s);
    all.into_iter().find(|(o, _)| o.ends_with(needle)).unwrap_or_else(|| panic!("no box ending {needle}")).1
}

/// ITEM 1 — `--dimmer` clears WCAG AA on the card fill it is painted on, for EVERY theme, and the
/// `basic` palette resolves to the token the owner approved (`#7D7D85`). Before: 2.78:1.
#[test]
fn every_theme_dimmer_clears_aa_on_the_card_fill() {
    let mut worst = (f64::MAX, String::new());
    for theme in themes() {
        let p = Palette::from_theme(&theme);
        let ctrl = ctrl_tokens(&p);
        let dimmer = aa_dimmer(p.dimmer(), ctrl.fill, p.bg());
        // Composite the card fill over the page, then the ink over the card (`--bg` behind both).
        let over = |fg: Rgba, bg: Rgba| {
            let a = fg.a as f64;
            Rgba::srgb(
                (fg.r as f64 * a + bg.r as f64 * (1.0 - a)) as f32,
                (fg.g as f64 * a + bg.g as f64 * (1.0 - a)) as f32,
                (fg.b as f64 * a + bg.b as f64 * (1.0 - a)) as f32,
                1.0,
            )
        };
        let card = over(ctrl.fill, p.bg());
        let r = contrast(over(dimmer, card), card);
        assert!(r >= 4.5, "{theme}: dimmer {dimmer:?} is {r:.2}:1 on the card fill");
        if r < worst.0 {
            worst = (r, theme.clone());
        }
    }
    // `basic` lands on the owner's approved token, `#7D7D85` (125,125,133), within 8-bit rounding.
    let basic = Palette::from_theme("basic");
    let d = aa_dimmer(basic.dimmer(), ctrl_tokens(&basic).fill, basic.bg());
    let ch = |v: f32| (v * 255.0).round() as i32;
    assert!((ch(d.r) - 125).abs() <= 2 && (ch(d.g) - 125).abs() <= 2 && (ch(d.b) - 133).abs() <= 2,
        "basic dimmer is rgb({},{},{}) — the approved #7D7D85 within rounding", ch(d.r), ch(d.g), ch(d.b));
    assert!(worst.0 >= 4.5, "worst theme {} is {:.2}:1", worst.1, worst.0);
}

fn themes() -> Vec<String> {
    // The palette table's own slugs (the console's `--ctrl-*` block is resolved per theme).
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/visual/themes_gen.rs")).expect("themes");
    let mut out = vec!["basic".to_string()];
    for line in src.lines() {
        if let Some(rest) = line.trim().strip_prefix("(\"")
            && let Some(name) = rest.split('"').next()
            && !name.is_empty()
            && !out.iter().any(|t| t == name)
        {
            out.push(name.to_string());
        }
    }
    assert!(out.len() > 20, "only {} themes found", out.len());
    out
}

/// ITEM 2 — ONE radius for the Device-status tiles (`--ctrl-radius-sm`, 10), on both tiers.
#[test]
fn the_device_status_tiles_take_one_radius() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    for wh in ["1920x1080", "1024x600"] {
        let (b, _) = build_unit(unit("control", wh), &mut rp);
        let tiles = boxes_of(&built_boxes(&b), "div.stat.unknown");
        assert!(tiles.len() >= 10, "{wh}: only {} tiles", tiles.len());
        for (o, _) in &tiles {
            let p = paint(&b, o);
            assert!(p.rad.iter().all(|r| (*r - 10.0).abs() < 0.01), "{wh} {o}: radii {:?} (want 10)", p.rad);
        }
    }
}

/// ITEM 3 — every font size the console asks for is on the documented ladder, and none is
/// fractional. (The ladder is enforced in `scene_build::control_style::font`, which snaps a
/// fractional size; this scans the call sites so a new one cannot reintroduce 11.5 px.)
#[test]
fn the_type_scale_has_no_fractional_size() {
    let mut seen = std::collections::BTreeSet::new();
    let mut files = 0usize;
    for (name, src) in control_sources() {
        files += 1;
        for (i, line) in src.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            // `font("Family", <size>, "<weight>", <ls>)` is where every painted run's size is set.
            let mut s = code;
            while let Some(at) = s.find("font(\"") {
                s = &s[at + 6..];
                let tail = s.splitn(2, '\"').nth(1).unwrap_or("");
                if let Some(px) = tail.split(',').nth(1).and_then(|v| v.trim().trim_end_matches(')').parse::<f64>().ok())
                    && (1.0..=40.0).contains(&px)
                {
                    assert!(px.fract() == 0.0, "{name}:{}: fractional type {px}: {}", i + 1, line.trim());
                    assert!(TYPE_SCALE.contains(&px) || TYPE_OTHER.contains(&px) || px == TYPE_GLYPH, "{name}:{}: {px} px is off the console's ladder", i + 1);
                    seen.insert(px as i64);
                }
            }
        }
    }
    assert!(files > 30, "only {files} control modules scanned");
    // The band that used to carry seven near-duplicate sizes now has exactly its four steps.
    assert_eq!(seen.iter().filter(|p| (11..=14).contains(*p)).count(), 4, "11-14 band: {seen:?}");
}

/// Every `control*.rs` module's source (the builders the console paints through).
fn control_sources() -> Vec<(String, String)> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/scene_build");
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).expect("scene_build") {
        let p = e.expect("entry").path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        if name.starts_with("control") && name.ends_with(".rs") {
            out.push((name.clone(), std::fs::read_to_string(&p).expect("read")));
        }
    }
    out
}

/// ITEM 4 — the Device-status card's three groups share ONE four-track grid.
#[test]
fn the_status_groups_share_one_four_up_grid() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let (b, _) = build_unit(unit("control", "1920x1080"), &mut rp);
    let all = built_boxes(&b);
    let mut widths = std::collections::BTreeSet::new();
    for g in 0..3 {
        let tiles = boxes_of(&all, &format!("section.ctrlstatus-group[{g}]>div.ctrlstatus-grid[1]>div.stat"));
        assert!(!tiles.is_empty(), "group {g} has no tiles");
        for (_, r) in &tiles {
            widths.insert(((r[2] * 100.0).round() / 100.0).to_string());
        }
        // Track 0 always starts at the rail's left edge, so the groups line up.
        let x0 = tiles.iter().map(|(_, r)| r[0]).fold(f64::MAX, f64::min);
        assert!(x0 < 400.0, "group {g} starts at {x0}");
    }
    assert_eq!(widths.len(), 1, "tile widths across the three groups: {widths:?}");
    let w: f64 = widths.iter().next().unwrap().parse().unwrap();
    // 1190 px rail, 4 tracks, 3 gaps of 8: (1190 - 24) / 4 = 291.5.
    assert!((w - 291.5).abs() < 0.2, "tile width {w} is not the 4-up track");
}

/// ITEM 5 — one row's buttons share a width (`flex:1 1 0; max-width:320px`). Before, `Change PIN`
/// was 112.5 / `Remove PIN` 115.4 / `Lock now` 94.2 in a 1190 px card (844 px empty).
#[test]
fn button_rows_share_one_width() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let (b, _) = build_unit(unit("controlsetsec", "1920x1080"), &mut rp);
    let all = built_boxes(&b);
    let row = boxes_of(&all, "div.ctrlrow.compact[2]>button");
    assert_eq!(row.len(), 3, "security row buttons: {}", row.len());
    let w = row[0].1[2];
    for (o, r) in &row {
        assert!((r[2] - w).abs() < 0.01, "{o}: {} vs {w}", r[2]);
        assert!(w <= 320.0 + 0.01, "{o}: {w} exceeds the 320 px cap");
    }
    // The row used to trail off at 29 % of the card; it now fills most of it.
    let xs: Vec<f64> = row.iter().map(|(_, r)| r[0]).collect();
    let span = xs.iter().cloned().fold(f64::MIN, f64::max) - xs.iter().cloned().fold(f64::MAX, f64::min) + w;
    let theme_actions = boxes_of(&built_boxes(&{
        let (t, _) = build_unit(unit("controltheme", "1920x1080"), &mut rp);
        t
    }), "div.ctrlrow.themeactions[2]>button.cbtn");
    let tw = theme_actions[0].1[2];
    for (o, r) in &theme_actions {
        assert!((r[2] - tw).abs() < 0.01, "{o}: {} vs {tw}", r[2]);
    }
    assert!(span / 1190.0 > 0.75, "the security row fills {:.0} % of its 1190 px card", 100.0 * span / 1190.0);
}

/// ITEM 6 — both lock-timing clusters are `repeat(4,minmax(0,1fr))`: identical options share a
/// width across the two grids (382.66 vs 285 before).
#[test]
fn lock_timing_uses_one_four_track_rhythm() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let (b, _) = build_unit(unit("controlsetsec", "1920x1080"), &mut rp);
    let all = built_boxes(&b);
    let short = boxes_of(&all, "locktiming-grid-short[1]>button");
    let long = boxes_of(&all, "locktiming-grid-long[1]>button");
    assert_eq!((short.len(), long.len()), (3, 4), "short/long options: {} / {}", short.len(), long.len());
    let mut ws: Vec<f64> = short.iter().chain(&long).map(|(_, r)| r[2]).collect();
    ws.dedup();
    let (min, max) = ws.iter().cloned().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
    assert!(max - min < 0.5, "tracks differ between clusters: {min} .. {max}");
    // A four-track grid at 1920: (1164 - 24) / 4 = 285 — the LONG cluster's old width, now both.
    assert!((max - 285.0).abs() < 1.0, "track {max} is not the 4-track rhythm");
    // At 1024 the proven 2-track rule still holds.
    let (c, _) = build_unit(unit("controlsetsec", "1024x600"), &mut rp);
    let short2 = boxes_of(&built_boxes(&c), "locktiming-grid-short[1]>button");
    let xs: std::collections::BTreeSet<String> = short2.iter().map(|(_, r)| format!("{:.0}", r[0])).collect();
    assert_eq!(xs.len(), 2, "1024 must lay the short cluster out 2-up: {xs:?}");
}

/// ITEM 7 — a ten-pixel scroll thumb exists exactly when the page overflows, in the reserved
/// gutter, at the proportional height (`port^2 / content`).
#[test]
fn the_scroll_thumb_is_painted_when_the_page_overflows() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let (b, _) = build_unit(unit("controlsetsec", "1024x600"), &mut rp);
    let thumb = built_boxes(&b).into_iter().find(|(o, _)| o.ends_with("::-webkit-scrollbar-thumb"));
    let (o, r) = thumb.unwrap_or_else(|| panic!("no scrollbar thumb at 1024 (content {:.1}, port {:.1})", b.content_h, b.page[3]));
    assert!(o.contains("#ctrlpage-"), "the thumb belongs to the page it scrolls: {o}");
    assert!((r[2] - 8.0).abs() < 0.01, "thumb width {}", r[2]);
    assert!(r[0] >= b.page[0] + b.page[2] - 0.5, "the thumb sits in the gutter right of the content column");
    let want = (b.page[3] * b.page[3] / b.content_h).max(24.0);
    assert!((r[3] - want).abs() < 0.51, "thumb height {} vs port^2/content {want}", r[3]);
    // A page that FITS paints none (the `#ctrl` Overview at 1920 is shorter than its port).
    let (t, _) = build_unit(unit("controlpin", "1920x1080"), &mut rp);
    assert!(t.content_h <= t.page[3] || t.page[3] <= 0.0, "the PIN unit must not overflow: {}", t.content_h);
    assert!(built_boxes(&t).iter().all(|(o, _)| !o.ends_with("::-webkit-scrollbar-thumb")), "a fitting page paints no thumb");
}

/// ITEM 8 — one control height in the Messages action row, and `Delete` is a word.
#[test]
fn the_messages_row_has_one_height_and_full_verbs() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let _ = &mut rp;
    // The personal-messages card is built by `control_messages_surface.rs`'s own harness (its
    // `controlmsg` unit needs the page's per-card state) and THAT gate asserts the row's one 52 px
    // height on the build; here the label rule is read from the three page modules.
    let _ = &mut rp;
    // Every destructive row button reads `Delete`; no `Del` anywhere on the page.
    let mut dels = 0usize;
    let mut deletes = 0usize;
    for (name, src) in control_sources() {
        if !(name.contains("content")) {
            continue;
        }
        for line in src.lines() {
            let code = line.split("//").next().unwrap_or("");
            if code.contains("\"Del\"") {
                dels += 1;
            }
            deletes += code.matches("\"Delete\"").count();
        }
    }
    assert!(deletes >= 5, "the rows' destructive label is `Delete`: {deletes} sites");
    assert_eq!(dels, 0, "`Del` is still painted ({dels} sites)");
}

/// ITEM 9 — one uppercase level: 14 px / 750 / .07em, and NO tracking below 14 px.
#[test]
fn one_uppercase_level_and_no_small_tracking() {
    // The rule lives in the builders' font() calls, so read them: a 14 px title is 750/.07em, and
    // every tracked size below 14 px is gone (`0.0`).
    let mut files = 0usize;
    for (name, src) in control_sources() {
        files += 1;
        for (i, line) in src.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            for bad in ["0.075 * 14.0", "0.075 * 12.0", "0.075 * 13.0", "0.06 * 13.0", "0.04 * 13.0", "0.04 * 11.0", "0.065 * 12.0", "0.06 * 12.0", "0.08 * 12.0", "0.08 * 11.0"] {
                assert!(!code.contains(bad), "{name}:{}: item 9 removed `{bad}`: {}", i + 1, line.trim());
            }
            if code.contains("14.0, \"850\", 0.07 * 14.0") || code.contains("14.0, \"900\"") {
                panic!("{name}:{}: the 14 px level has one weight (750): {}", i + 1, line.trim());
            }
        }
    }
    assert!(files > 30, "only {files} control modules scanned");
}

/// ITEM 10 — the panel keeps 1480 and the rows now FILL it (item 5 alone). Measured: the two rows
/// the proposal called a "40 % ribbon" cover >= 75 % of the card after `flex:1 1 0`; capping the
/// panel at 1180 would buy ~10 pp more on two rows and re-pin every box on every page, so it is not
/// applied (the FX90 cleanup's item 10 says the two are alternatives).
#[test]
fn the_content_column_is_filled_without_capping_the_panel() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let (b, _) = build_unit(unit("controlsetsec", "1920x1080"), &mut rp);
    assert!((b.panel[2] - 1480.0).abs() < 0.01, "the panel stays 1480 at 1920: {}", b.panel[2]);
    let all = built_boxes(&b);
    let row = boxes_of(&all, "div.ctrlrow.compact[2]>button");
    let span = row.iter().map(|(_, r)| r[2] + 12.0).sum::<f64>() - 12.0;
    assert!(span / 1190.0 > 0.75, "security row fills {:.0} %", 100.0 * span / 1190.0);
}

/// ITEM 11 — one age formatter, never negative, one epoch (`age_label`, see `control_age.rs`).
#[test]
fn the_console_paints_one_age_format() {
    let fresh = Fresh { cal_ok_ms: Some(NOW / 1000 - 600), wx_ok_ms: Some(NOW + 60_000), events: 3, boot_ms: Some(NOW - 60_000) };
    let rows = freshness_rows(&fresh, NOW);
    assert_eq!(rows[0].value, "10m ago");
    assert_eq!(rows[1].value, "just now", "a stamp ahead of the clock floors at zero");
    assert_eq!(age_label(fresh.boot_ms, NOW), "1m ago");
    for v in rows.iter().map(|r| r.value.as_str()) {
        assert!(!v.contains('-'), "{v}");
    }
}

/// ITEM 12 — `details.ctrlstatus-more` is a footer STRIP: no fill, no radius, one 1 px top rule.
#[test]
fn the_more_details_strip_is_a_footer() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let (b, _) = build_unit(unit("control", "1920x1080"), &mut rp);
    let p = paint(&b, "details.ctrlstatus-more[0]");
    assert!(p.rad.iter().all(|r| *r == 0.0), "radius {:?}", p.rad);
    assert!(p.bg[3] < 0.001, "the strip must paint no fill: {:?}", p.bg);
    assert!(p.bw[0] > 0.9 && p.bw[1] == 0.0 && p.bw[2] == 0.0 && p.bw[3] == 0.0, "one top rule: {:?}", p.bw);
}

/// ITEM 13 — the tab rail is 48 px (the page's control height) and the labels are sentence case.
#[test]
fn the_tab_rail_is_48_and_sentence_case() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    for wh in ["1920x1080", "1024x600"] {
        let (b, _) = build_unit(unit("control", wh), &mut rp);
        let tabs = boxes_of(&built_boxes(&b), "div.ctrltabs[0]>button.cbtn");
        assert_eq!(tabs.len(), 6, "{wh}: {} tab buttons", tabs.len());
        for (o, r) in &tabs {
            assert!((r[3] - 48.0).abs() < 0.01, "{wh} {o}: height {}", r[3]);
        }
        // No `::after` underline: the accent FILL is the only selection signal.
        assert!(built_boxes(&b).iter().all(|(o, _)| o != "x" && !(o.contains("ctrltabs") && o.contains("::after"))), "{wh}: the rail still paints an ::after");
    }
    // The rail reads as NAVIGATION: sentence case, the console's word case for every button
    // ("Change PIN", "Refresh history"), with UPPERCASE reserved for card/group headings.
    for t in Tab::ALL {
        let l = t.label();
        assert!(l.chars().next().is_some_and(|c| c.is_uppercase()), "{l} starts a sentence");
        assert!(l.chars().skip(1).any(|c| c.is_lowercase()), "{l} is not UPPERCASE");
    }
}

/// ITEM 14 — below 1100 the To Do card's option groups are 2 tracks (190.5 px before).
#[test]
fn the_todo_options_are_two_up_on_the_compact_tier() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let (b, _) = build_unit(unit("controlsettodo", "1024x600"), &mut rp);
    let dock = |bb: Vec<(String, [f64; 4])>| -> Vec<(String, [f64; 4])> {
        bb.into_iter().filter(|(o, _)| o.contains("ctrl-todo-dashboard-dock[1]") && o.contains(">button")).collect()
    };
    let acts = dock(built_boxes(&b));
    assert!(!acts.is_empty(), "no dock options painted");
    let xs: std::collections::BTreeSet<String> = acts.iter().map(|(_, r)| format!("{:.0}", r[0])).collect();
    assert_eq!(xs.len(), 2, "the dock must lay out 2-up at 1024: {xs:?}");
    let w = acts[0].1[2];
    assert!(w > 250.0, "width {w} is still the 190 px compact minimum");
    // The wide tier keeps its auto-fit: no 2-up collapse there.
    let (t, _) = build_unit(unit("controlsettodo", "1920x1080"), &mut rp);
    let wide = dock(built_boxes(&t));
    let wx: std::collections::BTreeSet<String> = wide.iter().map(|(_, r)| format!("{:.0}", r[0])).collect();
    assert!(wx.len() >= 2, "the wide tier keeps its auto-fit: {wx:?}");
}

/// FX96 CROPS — `FX96_CROPS=1 cargo test --release --test control_cleanup_fx96 fx96_crops` writes
/// the AFTER crops into `docs/screenshots/fx96/` from the SAME synthetic fixture renders the gates
/// use (no device screenshot anywhere). The BEFORE half of each pair is the frozen FX90 crop in
/// `docs/screenshots/fx90/` for the items that had one; the items FX96 introduced (the 4-up grid,
/// the footer strip, the scroll thumb) have no 1.5.26 frame of their own by construction, so their
/// "before" is the capture box list the gate prints, not a picture of a different build.
#[test]
fn fx96_crops() {
    if std::env::var("FX96_CROPS").is_err() {
        return;
    }
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/screenshots/fx96");
    std::fs::create_dir_all(&dir).expect("mkdir");
    // (name, unit, needle whose box is the crop's focus, pad)
    let shots: [(&str, &str, &str, &str, f64); 4] = [
        ("fx96-01-overview-tiles", "control", "1920x1080", "section.ctrlstatus-group[1]", 6.0),
        ("fx96-02-security-row", "controlsetsec", "1920x1080", "div.ctrlrow.compact[2]", 6.0),
        ("fx96-03-locktiming-grids", "controlsetsec", "1920x1080", "div.actiongroup.locktiming", 6.0),
        ("fx96-05-compact-scroll-thumb", "controlsetsec", "1024x600", "", 0.0),
    ];
    for (name, scene, wh, needle, pad) in shots {
        let u = unit(scene, wh);
        let (b, cap) = build_unit(u, &mut rp);
        let base = dashgo_kiosk::render::Scene::from_json(&cap);
        let mut items: Vec<_> = base.items.iter().filter(|i| !i.owner.as_deref().is_some_and(|o| o.contains("#ctrl"))).cloned().collect();
        items.extend(b.items.iter().cloned());
        rp.paint(&base.with_items(items));
        let pm = rp.pm.clone();
        let (pw, ph) = (pm.width() as f64, pm.height() as f64);
        let (mut x0, mut y0, mut x1, mut y1) = (0.0, 0.0, pw, ph);
        if !needle.is_empty() {
            let all = built_boxes(&b);
            if let Some((_, r)) = all.iter().find(|(o, _)| o.contains(needle)) {
                x0 = (r[0] - pad).max(0.0);
                y0 = (r[1] - pad).max(0.0);
                x1 = (r[0] + r[2] + pad).min(pw);
                y1 = (r[1] + r[3] + pad).min(ph);
            }
        }
        let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
        let mut out = tiny_skia::Pixmap::new(w, h).expect("crop");
        let src = pm.data();
        let dst = out.data_mut();
        for row in 0..h as usize {
            for col in 0..w as usize {
                let s = ((y0 as usize + row) * pm.width() as usize + x0 as usize + col) * 4;
                let d = (row * w as usize + col) * 4;
                dst[d..d + 4].copy_from_slice(&src[s..s + 4]);
            }
        }
        out.save_png(dir.join(format!("{name}.png"))).expect("png");
        println!("wrote {} ({}x{})", name, w, h);
    }
}

/// The console's pinned clock, so an age string is a fixed fact (mirrors `control_unit::NOW`).
#[test]
fn the_clock_the_gate_pins_is_the_one_the_age_uses() {
    assert_eq!(control_unit::NOW, NOW);
}
