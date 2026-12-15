#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F3a2b-1a — calendar day-number colours for week rows the S2 style capture does not cover.
//!
//! The device shows 13 week rows (weeksAbove 2, weeksBelow 10) but the style capture pinned
//! rows 0..5. Every day number under a row the capture lacks used to resolve through the
//! class-signature fallback (`span.d~<hash>`, alphabetically first variant), which cannot know
//! sun/sat/today and paints the wrong ink on at least some cells. This test builds the dashboard
//! with the 13-row settings at both viewports, prints the resolution of every `span.d` item, and
//! asserts every NON-today day number has exactly the colour of the captured cell with the SAME
//! cell classes (normal/sun/sat/other), in the basic table AND in the `thanksgiving` themed table.
use std::path::PathBuf;

use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, DashScene};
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

/// Row index of an owner key under `div.weekrow` (None if not a week-row item).
fn row_index(owner: &str) -> Option<usize> {
    let i = owner.find("div.weekrow")? + "div.weekrow".len();
    let rest = owner[i..].strip_prefix('.').unwrap_or(&owner[i..]);
    let open = rest.find('[')? + 1;
    let close = rest[open..].find(']')?;
    rest[open..open + close].parse().ok()
}

/// The `div.daycell…` owner segment of an item path under a week row (`""` when absent, e.g. a row box).
fn cell_seg(owner: &str) -> String {
    owner.split('>').find(|s| s.starts_with("div.daycell")).unwrap_or("").to_string()
}

/// Sorted class tokens of a `div.daycell…` segment, `daycell` itself excluded.
fn cell_classes(seg: &str) -> Vec<String> {
    let head = seg.split('[').next().unwrap_or(seg);
    let mut c: Vec<String> = head.split('.').skip(1).map(|s| s.split('#').next().unwrap_or(s).to_string()).filter(|s| !s.is_empty() && s != "daycell").collect();
    c.sort();
    c
}

const D_TAIL: &str = ">div.dnum[0]>span.dwrap[0]>span.d[0]";

/// Captured day-number colours keyed by cell-class set (`sun`, `sat`, `other`, …). Every captured
/// cell sharing a class set must share one colour (asserted), so the map is well-defined.
fn captured_day_colours(t: &StyleTable) -> std::collections::BTreeMap<Vec<String>, (u32, u32, u32)> {
    let mut m: std::collections::BTreeMap<Vec<String>, (u32, u32, u32)> = Default::default();
    for (k, st) in &t.elements {
        if !k.ends_with(D_TAIL) || !k.contains("div.weekrow") {
            continue;
        }
        let seg = cell_seg(k);
        if seg.is_empty() {
            continue;
        }
        let want = cell_classes(&seg);
        let c = rgb_of(&st.color);
        if let Some(prev) = m.insert(want.clone(), c) {
            assert_eq!(prev, c, "captured cells with classes {want:?} disagree on colour");
        }
    }
    m
}

struct Built {
    items: Vec<(String, (u32, u32, u32))>, // (owner, painted colour) of every `>span.d[0]` item
    weekrow_owners: Vec<String>,           // owner of every built item under a week row
}

fn build(vp: (f64, f64), profile: &str, table: &StyleTable) -> Built {
    let z = Zone::load_named("America/Chicago");
    let payload = json(&fix("payload/dash.json"));
    let vw = vp.0 as u32;
    let vh = vp.1 as u32;
    let scene_file = format!("scenes/dash_{vw}x{vh}.json");
    let fs = FeedScene::load(fix(&scene_file).to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let chrome = dashgo_kiosk::scene_build::keys::CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    let mut data = data_from_payload(&payload);
    // The owner's device setting: 2 weeks above + 10 below = 13 planned rows.
    data.settings.weeks_above = 2;
    data.settings.weeks_below = 10;
    assert_eq!(data.settings.calendar_weeks(), (2, 10), "13-row settings");
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let mut rp = Replay::new(load_faces(&fonts));
    let out = build_dashboard(&data, &seam, vp, profile, &clock, &z, &chrome, table, &mut rp);
    let mut items = Vec::new();
    let mut weekrow_owners = Vec::new();
    for it in &out.scene.items {
        let Some(o) = it.owner.as_deref() else { continue };
        if o.contains("div.weekrow") {
            weekrow_owners.push(o.to_string());
        }
        // text runs only (the today pill is a BOX item with the same owner key)
        let Some(c) = it.color() else { continue };
        if o.ends_with(">span.d[0]") {
            items.push((o.to_string(), (c[0].round() as u32, c[1].round() as u32, c[2].round() as u32)));
        }
    }
    Built { items, weekrow_owners }
}

/// Prints every day-number resolution and asserts the colour contract: a NON-today day number
/// must equal the captured colour of the cell with the same classes (in `table`).
fn check(label: &str, b: &Built, table: &StyleTable) {
    let expected = captured_day_colours(table);
    let mut bad: Vec<String> = Vec::new();
    println!("== {label}: {} day-number items ==", b.items.len());
    for (owner, got) in &b.items {
        let ri = row_index(owner).unwrap_or(999);
        let seg = cell_seg(owner);
        let cls = cell_classes(&seg);
        let exact = table.elements.contains_key(owner.as_str());
        println!("row {ri:>2} cell ` {seg}` exact_hit={exact} painted={got:?} owner={owner}");
        if cls.iter().any(|c| c == "today") {
            continue;
        }
        let want = *expected.get(&cls).unwrap_or_else(|| panic!("{label}: no captured cell with classes {cls:?} to compare against"));
        if *got != want {
            bad.push(format!("row {ri} cell `{seg}`: painted {got:?} != captured {want:?} (exact_hit={exact})"));
        }
    }
    assert!(b.items.len() >= 13 * 7, "13 rows x 7 cells of day numbers, got {}", b.items.len());
    assert!(bad.is_empty(), "{label}: {}/{} day numbers painted with the wrong colour:\n{}", bad.len(), b.items.len(), bad.join("\n"));
    println!("{label}: all {} day numbers match the captured colour of their cell class", b.items.len());
}

/// (a) zero items under `div.weekrow` may resolve through anything but an EXACT table hit
/// (own key, or the representative captured key the row remap picks for it).
fn check_no_fallbacks(label: &str, b: &Built, table: &StyleTable) {
    let mut fb: Vec<String> = Vec::new();
    for o in &b.weekrow_owners {
        if !table.elements.contains_key(o.as_str()) && dashgo_kiosk::scene_build::rowkeys::representative(table, o).is_none() {
            fb.push(o.clone());
        }
    }
    println!("{label}: {} items under div.weekrow, {} without an exact hit", label, fb.len());
    assert!(fb.is_empty(), "{label}: week-row items not resolved by an exact table hit:\n{}", fb.iter().take(20).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn day_number_colours_13_rows() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    for (wh, profile) in [("1920x1080", "lite"), ("1024x600", "balanced")] {
        let (vw, vh) = (wh[..4].parse().unwrap(), wh[5..].parse().unwrap());
        let table = StyleTable::load(&fix(&format!("styles_{wh}.json"))).expect("style table");
        let b = build((vw, vh), profile, &table);
        check(&format!("{wh} basic"), &b, &table);
        check_no_fallbacks(&format!("{wh} basic"), &b, &table);

        // thanksgiving theme (the frame path paints the ThemedStyles table, tests/theme_apply.rs)
        let styles = std::fs::read_to_string(kiosk(&format!("fixtures/visual/styles_{wh}.json"))).unwrap();
        let slots = std::fs::read_to_string(kiosk(&format!("fixtures/themes/slots_{wh}.json"))).unwrap();
        let fx = themepaint::ThemeFixtures::load(&kiosk("fixtures/themes/basic_palette.json")).expect("palette fixtures");
        let themed_text = themepaint::themed_text(&styles, &slots, "thanksgiving", &fx).unwrap_or_else(|p| panic!("{wh}: {p:?}"));
        let ttable = StyleTable::parse(&themed_text).expect("themed table");
        let tb = build((vw, vh), profile, &ttable);
        check(&format!("{wh} thanksgiving"), &tb, &ttable);
        check_no_fallbacks(&format!("{wh} thanksgiving"), &tb, &ttable);

        // in the themed table a plain (non-today, non-weekend, in-month) day number is --fg
        let themes = json(&kiosk("fixtures/themes/themes.json"));
        let fg = themepaint::normalize(themes["themes"]["thanksgiving"]["--fg"].as_str().unwrap());
        let plain = captured_day_colours(&ttable);
        assert_eq!(plain[&Vec::new()], rgb_of(&fg), "{wh}: themed normal day colour must be --fg {fg}");
    }
}

/// Rewrite the `div.weekrow[i]` sibling index of an owner key to `r` (None if not under a week row).
fn rewrite_row(key: &str, r: usize) -> Option<String> {
    let i = key.find("div.weekrow")? + "div.weekrow".len();
    let open = i + key[i..].find('[')?;
    let close = open + 1 + key[open + 1..].find(']')?;
    Some(format!("{}{}{}", &key[..open + 1], r, &key[close..]))
}

/// F3a2b-1a-perf — the precomputed `RowIndex` must answer EXACTLY like `representative_scan` on
/// every owner the 13-row builds produce (both viewports, basic and thanksgiving tables) AND on
/// every captured week-row key of the table with its row index rewritten to the unpinned rows
/// 6..=12 (plus the captured keys themselves). The count of compared owners is printed and must
/// exceed 500.
#[test]
fn row_representative_index_matches_scan() {
    use dashgo_kiosk::scene_build::rowkeys::{representative, representative_scan};
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let mut compared = 0usize;
    fn check(t: &StyleTable, o: &str, compared: &mut usize) {
        *compared += 1;
        assert_eq!(representative(t, o).as_deref(), representative_scan(t, o).as_deref(), "rowindex != scan for owner {o:?}");
    }
    for (wh, profile) in [("1920x1080", "lite"), ("1024x600", "balanced")] {
        let (vw, vh) = (wh[..4].parse().unwrap(), wh[5..].parse().unwrap());
        let table = StyleTable::load(&fix(&format!("styles_{wh}.json"))).expect("style table");
        let styles = std::fs::read_to_string(kiosk(&format!("fixtures/visual/styles_{wh}.json"))).unwrap();
        let slots = std::fs::read_to_string(kiosk(&format!("fixtures/themes/slots_{wh}.json"))).unwrap();
        let fx = themepaint::ThemeFixtures::load(&kiosk("fixtures/themes/basic_palette.json")).expect("palette fixtures");
        let themed_text = themepaint::themed_text(&styles, &slots, "thanksgiving", &fx).expect("themed text");
        let ttable = StyleTable::parse(&themed_text).expect("themed table");
        for (label, t) in [("basic", &table), ("thanksgiving", &ttable)] {
            let b = build((vw, vh), profile, t);
            for o in &b.weekrow_owners {
                check(t, o, &mut compared);
            }
            for k in t.elements.keys().filter(|k| k.contains("div.weekrow")) {
                check(t, k, &mut compared);
                for r in 6..=12usize {
                    if let Some(o) = rewrite_row(k, r) {
                        check(t, &o, &mut compared);
                    }
                }
            }
            println!("{wh} {label}: running total of owners compared = {compared}");
        }
    }
    println!("rowindex equivalence: {compared} owners compared, all identical to the scan");
    assert!(compared > 500, "compared only {compared} owners (need > 500)");
}
