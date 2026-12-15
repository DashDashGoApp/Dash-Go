#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F21 gate — the interactive map's CHROME against the committed WebKit capture.
//!
//! Ground truth: `fixtures/visual/scenes/map_1920x1080.json` / `map_1024x600.json` — the `map`
//! capture unit (1.5.26 in WebKitGTK 2.52.6, `showInteractiveMaps` forced on, ONE synthetic query
//! whose `/api/event-map` answer resolves, the Google iframe replaced by a plain box of the same
//! geometry; D17). Boxes join within 1 px per edge, text runs by string + first-glyph origin within
//! 1.5 px.
//!
//! Two joins, because `scene_dump.js` keys by PAINTED ancestors only:
//! * UNIQUE owners (`#mapfull`, `#mapbar`, `#mapframewrap`, `#maptools`, `#mapkeyboard`,
//!   `.maptoolhint`, the three bar runs, both hints) by element identity;
//! * ORDERED lists for the children whose wrapper divs paint nothing and are therefore absent from
//!   the captured path (`.maptoolbtn` x8, `.oskkey` x46) — compared in DOM order.
//!
//! KNOWN_OPEN (recorded in `docs/Dash-Go_2.0.0_Quirks.md`, none silent):
//! * the STAGE's pixels: the capture's `#mapframe_stub` is a flat box where 1.5.26 embedded Google
//!   Maps; the native stage is the server-proxied OSM tile layer, so the stub and its `img` children
//!   are NOT gated (the stage BOX itself is);
//! * the brand strings (`#maptitle` "OpenStreetMap" vs "Google Maps", the field placeholder, the two
//!   hints): the title is wider, so the three bar boxes after it shift by the string's own width;
//! * FX109: `#mapgo` / `#mapclose` are full-height (52 px) touch targets, not the 22 px quirk boxes.
//!   (The docked keyboard is a LIVE state: this gate builds the keyboard-up surface the capture has.)
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use dashgo_kiosk::layout::osk_rows;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::map::{self as paint, MapPaint};
use dashgo_kiosk::scene_build::{box_items, text_runs};
use serde_json::Value;

type Rect = [f64; 4];

/// Captured owners this gate does not join, with the cause. A row that starts passing FAILS.
const KNOWN_OPEN: &[(&str, &str)] = &[
    ("#mapsearch", "the `#maptitle` brand string is 'OpenStreetMap' (13 chars) not 'Google Maps' (11): every flex item after the title shifts by the width difference (D17)"),
    ("#mapframe_stub", "the stage's pixels: the capture stubs the Google iframe; the native stage is the OSM tile layer (D17)"),
    ("#maptitle", "the brand string is 'OpenStreetMap' where 1.5.26 says 'Google Maps' (D17: the imagery is OSM, so the old label would be a false credit)"),
    ("maposkhint", "same D17 brand word in the keyboard hint's last sentence"),
    (".oskkey", "the letters/symbols keyboard's keys are ordered-joined (their `.oskrow` wrapper paints no box, so the capture's path drops it)"),
    (".maptoolbtn", "the tool buttons are ordered-joined (their `.maptoolrow` wrapper paints no box)"),
    ("#mapgo", "FX109 deliberate divergence: 1.5.26's `.cbtn` resolved to a 22 px box (invalid control tokens); the native Search button is the field's full 52 px row with 16 px side padding so it can be hit on the panel"),
    ("#mapclose", "FX109 deliberate divergence: same full-height `× Close` as `#mapgo` (the surface's only exit besides the idle close)"),
];

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }
fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else { panic!("DASHGO_KIOSK_FONTS is required") };
    RefCell::new(Replay::new(load_faces(&dir)))
}

/// Anchor an owner on `#mapfull` (the two dumps disagree on the ROOT's classes) and drop sibling
/// indices, which the two dumps number differently (`input#mapsearch[1]` here, `[0]` in the capture).
fn ident(owner: &str) -> String {
    owner
        .split('>')
        .skip_while(|s| !s.contains("#mapfull"))
        .map(|seg| match seg.split_once('~') {
            Some((head, tail)) => format!("{}~{}", strip_index(head), tail),
            None => strip_index(seg),
        })
        .collect::<Vec<_>>()
        .join(">")
}
fn strip_index(seg: &str) -> String {
    match seg.rfind('[') {
        Some(i) if seg.ends_with(']') => seg[..i].to_string(),
        _ => seg.to_string(),
    }
}

struct Built {
    boxes: HashMap<String, Rect>,
    texts: HashMap<String, (String, f32, f32)>,
    keys: Vec<Rect>,
    tools: Vec<Rect>,
    key_texts: Vec<(String, f32, f32)>,
    tool_texts: Vec<(String, f32, f32)>,
}

fn built(vp: (f64, f64), rp: &mut Replay) -> Built {
    let mut rows: Vec<Vec<String>> = osk_rows::LETTER_ROWS.iter().map(|r| r.iter().map(|c| c.to_uppercase()).collect()).collect();
    rows.push(vec!["?123".into(), "SHIFT".into(), "space".into(), "clear".into(), "\u{232b}".into(), "Search".into()]);
    let p = MapPaint { vp, title: "OpenStreetMap", query: "Sample Hall", zoom: 15, tiles: Vec::new(), marker: None, rows, has_base: true, shifted: true, keyboard: true, notice: None, stand_ins: Vec::new() };
    let (_mb, sc) = paint::build_scene(&p, rp);
    let (mut boxes, mut texts) = (HashMap::new(), HashMap::new());
    let (mut keys, mut tools, mut key_texts, mut tool_texts) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (o, r) in box_items(&sc) {
        let rect = [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64];
        if o.contains(".oskkey") { keys.push(rect); }
        if o.contains(".maptoolbtn") { tools.push(rect); }
        boxes.insert(ident(&o), rect);
    }
    for (o, s, x, y) in text_runs(&sc) {
        if o.contains(".oskkey") { key_texts.push((s.clone(), x, y)); }
        if o.contains(".maptoolbtn") { tool_texts.push((s.clone(), x, y)); }
        texts.insert(ident(&o), (s, x, y));
    }
    Built { boxes, texts, keys, tools, key_texts, tool_texts }
}

fn norm(s: &str) -> String { s.split_whitespace().collect::<Vec<_>>().join(" ") }
fn known(o: &str) -> bool { KNOWN_OPEN.iter().any(|(k, _)| o.contains(k)) }

fn run(vp: &str) {
    let (vw, vh) = match vp { "1920x1080" => (1920.0, 1080.0), _ => (1024.0, 600.0) };
    let cap = json(&fix(&format!("scenes/map_{vp}.json")));
    let b = { let mut r = replay(); let mut r = r.borrow_mut(); built((vw, vh), &mut r) };
    let mut misses: Vec<String> = Vec::new();
    let mut passing: Vec<&'static str> = Vec::new();
    // ordered lists
    let mut cap_keys: Vec<Rect> = Vec::new();
    let mut cap_tools: Vec<Rect> = Vec::new();
    let mut cap_key_texts: Vec<(String, f64, f64)> = Vec::new();
    let mut cap_tool_texts: Vec<(String, f64, f64)> = Vec::new();
    let (mut box_n, mut box_ok, mut text_n, mut text_ok) = (0, 0, 0, 0);
    let (mut worst_box, mut worst_text) = (0.0f64, 0.0f64);
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if !o.contains("#map") && !o.contains(".oskkey") && !o.contains(".maptoolbtn") { continue; }
        let ordered = o.contains(".oskkey") || o.contains(".maptoolbtn");
        match it["k"].as_str().unwrap_or("") {
            "b" => {
                let w: Vec<f64> = it["r"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
                if ordered {
                    if o.contains(".oskkey") { cap_keys.push([w[0], w[1], w[2], w[3]]); } else { cap_tools.push([w[0], w[1], w[2], w[3]]); }
                    continue;
                }
                box_n += 1;
                let id = ident(o);
                match b.boxes.get(&id) {
                    Some(g) if (0..4).map(|i| (g[i] - w[i]).abs()).fold(0.0f64, f64::max) <= 1.0 => {
                        box_ok += 1;
                        worst_box = worst_box.max((0..4).map(|i| (g[i] - w[i]).abs()).fold(0.0f64, f64::max));
                        if let Some((k, _)) = KNOWN_OPEN.iter().find(|(k, _)| o.contains(k)) { passing.push(k); }
                    }
                    other => {
                        let msg = format!("BOX {id}: webkit {w:?} vs built {other:?}");
                        if known(o) { println!("KNOWN_OPEN {msg}"); } else { misses.push(msg); }
                    }
                }
            }
            "t" => {
                let want = it["s"].as_str().unwrap_or("");
                let g = it["g"].as_array().and_then(|g| g.first()).expect("glyph run");
                let (cx, cy) = (g[1].as_f64().unwrap(), g[2].as_f64().unwrap());
                if ordered {
                    let row = (want.to_string(), cx, cy);
                    if o.contains(".oskkey") { cap_key_texts.push(row); } else { cap_tool_texts.push(row); }
                    continue;
                }
                text_n += 1;
                let base = ident(o).trim_end_matches("~t0").to_string();
                let mut joined: Vec<(usize, &(String, f32, f32))> = b.texts.iter()
                    .filter_map(|(k, v)| Some((k.strip_prefix(&base)?.strip_prefix("~t")?.parse::<usize>().ok()?, v)))
                    .collect();
                joined.sort_by_key(|(i, _)| *i);
                let looked = if joined.len() > 1 {
                    let s = joined.iter().map(|(_, (s, _, _))| s.as_str()).collect::<Vec<_>>().join(" ");
                    Some((s, joined[0].1 .1, joined[0].1 .2))
                } else {
                    b.texts.get(&ident(o)).cloned()
                };
                match looked.as_ref() {
                    Some((s, x, y)) if norm(s) == norm(want) && ((*x as f64 - cx).abs().max((*y as f64 - cy).abs()) <= 1.5) => {
                        text_ok += 1;
                        worst_text = worst_text.max((*x as f64 - cx).abs().max((*y as f64 - cy).abs()));
                        if let Some((k, _)) = KNOWN_OPEN.iter().find(|(k, _)| o.contains(k)) { passing.push(k); }
                    }
                    other => {
                        let msg = format!("TEXT {} : webkit {want:?}@({cx}, {cy}) vs built {other:?}", ident(o));
                        if known(o) { println!("KNOWN_OPEN {msg}"); } else { misses.push(msg); }
                    }
                }
            }
            _ => {}
        }
    }
    // ordered joins
    for (label, cap_r, got_r) in [("key", &cap_keys, &b.keys), ("tool", &cap_tools, &b.tools)] {
        assert_eq!(cap_r.len(), got_r.len(), "{vp}: {label} count (captured {} vs built {})", cap_r.len(), got_r.len());
        for (i, (c, g)) in cap_r.iter().zip(got_r.iter()).enumerate() {
            let d = (0..4).map(|k| (g[k] - c[k]).abs()).fold(0.0f64, f64::max);
            box_n += 1;
            if d <= 1.0 { box_ok += 1; worst_box = worst_box.max(d); } else { misses.push(format!("{label}[{i}]: webkit {c:?} vs built {g:?}")); }
        }
    }
    for (label, cap_t, got_t) in [("keyt", &cap_key_texts, &b.key_texts), ("toolt", &cap_tool_texts, &b.tool_texts)] {
        assert_eq!(cap_t.len(), got_t.len(), "{vp}: {label} count");
        for (i, (c, g)) in cap_t.iter().zip(got_t.iter()).enumerate() {
            let d = ((g.1 as f64 - c.1).abs()).max((g.2 as f64 - c.2).abs());
            text_n += 1;
            if norm(&g.0) == norm(&c.0) && d <= 1.5 { text_ok += 1; worst_text = worst_text.max(d); }
            else { misses.push(format!("{label}[{i}]: webkit {:?}@({}, {}) vs built {:?}@({}, {})", c.0, c.1, c.2, g.0, g.1, g.2)); }
        }
    }
    eprintln!("{vp}: boxes {box_ok}/{box_n} (worst {worst_box:.2} px), texts {text_ok}/{text_n} (worst {worst_text:.2} px)");
    assert!(box_n >= 50 && text_n >= 50, "{vp}: non-vacuity (boxes {box_n}, texts {text_n})");
    assert!(misses.is_empty(), "{vp}: {}/{} boxes, {}/{} texts; {} un-recorded miss(es):\n{}", box_ok, box_n, text_ok, text_n, misses.len(),
        misses.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
    assert!(passing.is_empty(), "{vp}: KNOWN_OPEN rows that now PASS (delete them): {passing:?}");
}

#[test]
fn the_map_chrome_matches_the_1920_capture() { run("1920x1080"); }

#[test]
fn the_map_chrome_matches_the_1024_compact_capture() { run("1024x600"); }
