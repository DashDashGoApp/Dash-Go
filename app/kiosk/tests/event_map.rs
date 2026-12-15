#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F4 gate — the EVENT MAP PREVIEW inside `#pop.eventpop`, against the committed WebKit captures.
//!
//! Ground truth: `fixtures/visual/scenes/evmap_1920x1080.json` (toolbar + stage + a decoded 500x300
//! tile, `object-fit:contain`), `evmapfail_1920x1080.json` (the tile 404s: `.mapmsg` carries
//! `"Standard map unavailable"`), `evmapload_1920x1080.json` (the `.eventmap.loading` skeleton) and
//! `evmap_1024x600.json` (the `max-height:700px` stage rule). Every captured popup box is joined by
//! owner key within 1 px per edge and every text run by first-glyph origin within 1.5 px.
//!
//! The `<img>` is the one node the dump reports at its ELEMENT box while the pixels are letterboxed
//! (`object-fit:contain`), so the join asserts the element box and then the contain rule itself: the
//! built blit must sit inside the captured element rect and equal the contain-fit of that rect with
//! the tile's aspect ratio (1 px bar).
//!
//! The live half drives `evmap::fetch` against a throwaway loopback stub: the exact request lines
//! (`/api/event-map?q=…`, `/api/event-map-img?lat=…&lon=…&z=…&style=…`) and every state the two
//! reads can end in. Synthetic data only.
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{box_items, build_dashboard, build_popup_event_map, blocks, data_from_payload, text_runs, DashScene, EventFacts, MapMeta, MapState};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

/// Captured rows this gate does NOT join. Empty: the capture joins whole. A row that stops missing
/// is a failure (the gate must stay a witness, not a wish list).
const KNOWN_OPEN: &[(&str, &str)] = &[];

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as popup_event_capture)");
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}

fn base_scene(vp: &str, profile: &str, table: &StyleTable, rp: &mut Replay) -> Scene {
    let payload = json(&fix("payload/dash.json"));
    let fs = FeedScene::load(fix(&format!("scenes/dash_{vp}.json")).to_str().unwrap());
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

fn facts_of(unit: &str) -> EventFacts {
    let pay = json(&fix(&format!("payload/{unit}.json")));
    let e = &pay["event"];
    EventFacts {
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
    }
}

fn meta_of(unit: &str) -> MapMeta {
    let pay = json(&fix(&format!("payload/{unit}.json")));
    let m = &pay["map"];
    MapMeta {
        label: m["label"].as_str().unwrap_or("").into(),
        lat: m["lat"].as_f64(),
        lon: m["lon"].as_f64(),
        default_zoom: m["defaultZoom"].as_u64().map(|z| z as u32),
        default_style: m["defaultStyle"].as_str().unwrap_or("").into(),
        static_url: m["staticUrl"].as_str().unwrap_or("").into(),
        ..Default::default()
    }
}

/// The payload's generated 500x300 tile (`image/png` data URL).
fn tile_of(unit: &str) -> Vec<u8> {
    use std::io::Write as _;
    let pay = json(&fix(&format!("payload/{unit}.json")));
    let url = pay["map"]["img"].as_str().unwrap().split_once("base64,").unwrap().1;
    // Minimal base64 decoder (stdlib only): the payload carries no padding-free chunks.
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in url.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    let _ = (&mut out).write_all(&[]);
    out
}

type Rect = [f64; 4];
type Map = HashMap<String, Rect>;
type TextMap = HashMap<String, (String, f32, f32)>;

fn built_map(sc: &Scene) -> Map {
    box_items(sc).into_iter().map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect()
}
fn text_map(sc: &Scene) -> TextMap {
    text_runs(sc).into_iter().map(|(o, s, x, y)| (o, (s, x, y))).collect()
}

fn is_popup(o: &str) -> bool { o.contains("div.show#scrim[7]") }
fn known(o: &str) -> bool { KNOWN_OPEN.iter().any(|(k, _)| o.contains(k)) }

fn join(cap: &Value, built: &Map) -> (usize, usize, usize, f64, Vec<String>, Vec<&'static str>) {
    let (mut total, mut matched, mut known_hits, mut worst, mut misses) = (0, 0, 0, 0.0f64, Vec::new());
    let mut passing_known: Vec<&'static str> = Vec::new();
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if it["k"].as_str() != Some("b") || !is_popup(o) { continue; }
        let Some(r) = it["r"].as_array() else { continue; };
        let c: Vec<f64> = r.iter().map(|x| x.as_f64().unwrap()).collect();
        total += 1;
        let ok = built.get(o).map(|b| (0..4).map(|i| (b[i] - c[i]).abs()).fold(0.0f64, f64::max) <= 1.0).unwrap_or(false);
        match (ok, built.get(o)) {
            (true, Some(b)) => {
                worst = worst.max((0..4).map(|i| (b[i] - c[i]).abs()).fold(0.0f64, f64::max));
                matched += 1;
                if let Some((k, _)) = KNOWN_OPEN.iter().find(|(k, _)| o.contains(k)) { passing_known.push(k); }
            }
            (_, b) => {
                let msg = format!("{o}: webkit {c:?} vs built {b:?}");
                if known(o) { known_hits += 1; println!("KNOWN_OPEN box miss: {msg}"); } else { misses.push(msg); }
            }
        }
    }
    (matched, total, known_hits, worst, misses, passing_known)
}

fn built_text(built: &TextMap, owner: &str) -> Option<(String, f32, f32)> {
    let base = owner.split("~t").next()?;
    let mut parts: Vec<(usize, &(String, f32, f32))> = built
        .iter()
        .filter_map(|(k, v)| Some((k.strip_prefix(base)?.strip_prefix("~t")?.parse::<usize>().ok()?, v)))
        .collect();
    if parts.is_empty() {
        return built.get(owner).map(|(s, x, y)| (s.clone(), *x, *y));
    }
    parts.sort_by_key(|(i, _)| *i);
    let s = parts.iter().map(|(_, (s, _, _))| s.as_str()).collect::<Vec<_>>().join(" ");
    let (_, x, y) = parts[0].1;
    Some((s, *x, *y))
}

fn norm(s: &str) -> String { s.split_whitespace().collect::<Vec<_>>().join(" ") }

fn text_join(cap: &Value, built: &TextMap) -> (usize, usize, usize, f64, Vec<String>, Vec<&'static str>) {
    let (mut total, mut matched, mut known_hits, mut worst, mut misses) = (0, 0, 0, 0.0f64, Vec::new());
    let mut passing_known: Vec<&'static str> = Vec::new();
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if it["k"].as_str() != Some("t") || !is_popup(o) { continue; }
        let want = it["s"].as_str().unwrap_or("");
        let first = it["g"].as_array().and_then(|g| g.first()).expect("glyph run");
        let (cx, cy) = (first[1].as_f64().unwrap(), first[2].as_f64().unwrap());
        total += 1;
        let verdict = built_text(built, o).map(|(s, bx, by)| {
            let d = ((bx - cx as f32).abs() as f64).max((by - cy as f32).abs() as f64);
            (norm(&s) == norm(want) && d <= 1.5, d)
        });
        match verdict {
            Some((true, d)) => {
                worst = worst.max(d);
                matched += 1;
                if let Some((k, _)) = KNOWN_OPEN.iter().find(|(k, _)| o.contains(k)) { passing_known.push(k); }
            }
            bad => {
                let msg = match (bad, built_text(built, o)) {
                    (_, Some((s, bx, by))) => format!("{o}: webkit {want:?}@({cx}, {cy}) vs built {s:?}@({bx}, {by})"),
                    _ => format!("{o}: no built run for {want:?}"),
                };
                if known(o) { known_hits += 1; println!("KNOWN_OPEN text miss: {msg}"); } else { misses.push(msg); }
            }
        }
    }
    (matched, total, known_hits, worst, misses, passing_known)
}

/// The `<img>` join: the captured element rect (a `b` item) must exist in the capture, and the
/// built bitmap must be the contain-fit of it (`object-fit:contain`, `:58`) — inside its edges and
/// scaled by `min(W/iw, H/ih)` on the tile's own aspect.
fn img_misses(cap: &Value, full: &Scene, tile: (u32, u32)) -> (usize, Vec<String>) {
    let mut misses = Vec::new();
    let mut found = 0usize;
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if it["k"].as_str() != Some("i") { continue; }
        let Some(r) = it["r"].as_array() else { continue };
        let e: Vec<f64> = r.iter().map(|x| x.as_f64().unwrap()).collect();
        found += 1;
        let imgs: Vec<Rect> = dashgo_kiosk::scene_build::img_items(full)
            .into_iter()
            .filter(|(owner, _)| owner == o)
            .map(|(_, r)| [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])
            .collect();
        let Some(b) = imgs.first() else { misses.push(format!("{o}: no built bitmap")); continue };
        let s = (e[2] / tile.0 as f64).min(e[3] / tile.1 as f64);
        let want = [e[0] + (e[2] - tile.0 as f64 * s) / 2.0, e[1] + (e[3] - tile.1 as f64 * s) / 2.0, tile.0 as f64 * s, tile.1 as f64 * s];
        let d = (0..4).map(|i| (b[i] - want[i]).abs()).fold(0.0f64, f64::max);
        println!("img: webkit element {e:?} -> contain {want:?}, built {b:?} (delta {d:.3})");
        if d > 1.0 { misses.push(format!("{o}: built {b:?} vs contain {want:?}")); }
        // 1/16 px of LayoutUnit rounding is not "outside": the blit is the element box's contain-fit.
        if b[0] < e[0] - 0.06 || b[1] < e[1] - 0.06 || b[0] + b[2] > e[0] + e[2] + 0.06 || b[1] + b[3] > e[1] + e[3] + 0.06 {
            misses.push(format!("{o}: bit outside the element box {e:?}"));
        }
    }
    (found, misses)
}

fn table(vp: &str) -> StyleTable {
    StyleTable::load(&fix(&format!("styles_{vp}.json"))).expect("S2 style table")
}

fn build(unit: &str, vp: &str, profile: &str, state: MapState) -> Scene {
    let tb = table(vp);
    let rp = replay();
    let base = base_scene(vp, profile, &tb, &mut rp.borrow_mut());
    let f = facts_of(unit);
    let z = Zone::load_named("America/Chicago");
    let pop = { let mut r = rp.borrow_mut(); build_popup_event_map(&f, &state, &z, &tb, &base, &mut r) };
    base.with_items(pop.items)
}

#[test]
fn event_map_ready_matches_the_capture() {
    let tile = tile_of("evmap");
    let px = std::sync::Arc::new(tiny_skia::Pixmap::decode_png(&tile).expect("payload tile decodes"));
    assert_eq!((px.width(), px.height()), (500, 300), "the unit's tile is the 500x300 fixture");
    let state = MapState::Ready(dashgo_kiosk::scene_build::MapReady::loading(std::sync::Arc::new(meta_of("evmap"))).with_img(px.clone()));
    let full = build("evmap", "1920x1080", "lite", state);
    let built = built_map(&full);
    let texts = text_map(&full);
    // OT5-3: the 1920x1080 witnesses are the BALANCED twins.
    let cap = json(&fix("scenes/evmap_1920x1080_base.json"));

    let (matched, total, known_boxes, worst, misses, stale) = join(&cap, &built);
    println!("evmap: popup boxes {matched}/{total} matched (+{known_boxes} known-open), worst edge delta {worst:.3} px");
    assert!(total >= 12, "only {total} captured popup boxes — join vacuous");
    assert_eq!(matched + known_boxes, total, "evmap: popup box join misses:\n{}", misses.join("\n"));

    let (mt, tt, known_text, wt, tmiss, stale_t) = text_join(&cap, &texts);
    println!("evmap: popup text {mt}/{tt} matched (+{known_text} known-open), worst origin delta {wt:.3} px");
    assert!(tt >= 12, "only {tt} captured popup text runs — text join vacuous");
    assert_eq!(mt + known_text, tt, "evmap: popup text join misses:\n{}", tmiss.join("\n"));
    let mut started = stale;
    started.extend(stale_t);
    assert!(started.is_empty(), "KNOWN_OPEN rows now pass, remove them: {started:?}");

    let (found, imisses) = img_misses(&cap, &full, (500, 300));
    println!("evmap: {found} captured <img>; contain joins {}", if imisses.is_empty() { "all" } else { "FAIL" });
    assert!(found == 1, "the capture paints exactly one map bitmap, found {found}");
    assert!(imisses.is_empty(), "evmap: bitmap join misses:\n{}", imisses.join("\n"));

    // The population this unit exists for: both control groups, the two headings, the stage.
    for want in ["div.mapcontrols.maptoolbar[0]", "mapstylegroup", "mapzoomgroup", "div.mapstage[1]"] {
        assert!(built.keys().any(|o| o.contains(want)), "missing {want} in the built popup: {built:?}");
    }
    assert!(texts.values().any(|(s, _, _)| s == "STANDARD" || s == "Standard"), "the style labels paint");
    assert!(texts.values().any(|(s, _, _)| s == "Hybrid"), "the unselected style label paints");

    // The stage's box IS the aspect-ratio box: 720 * 11 / 26.
    let stage = built.iter().find(|(o, _)| o.ends_with("div.mapstage[1]")).map(|(_, r)| *r).unwrap();
    assert!((stage[3] - 720.0 * 11.0 / 26.0).abs() < 1.0, "stage height {stage:?} is not 26:11");

    // Mutation (non-vacuity): a 2 px origin shift must fail the box join.
    let shifted: Map = built.iter().map(|(o, r)| (o.clone(), [r[0] + 2.0, r[1], r[2], r[3]])).collect();
    let (m2, t2, k2, _, _, _) = join(&cap, &shifted);
    println!("evmap: 2 px origin mutation rejected ({m2}+{k2}/{t2} matched)");
    assert!(m2 < t2, "a 2 px origin shift did not fail the gate ({m2}/{t2})");
}

#[test]
fn event_map_loading_matches_the_capture() {
    let full = build("evmap", "1920x1080", "lite", MapState::Loading);
    let built = built_map(&full);
    let texts = text_map(&full);
    let cap = json(&fix("scenes/evmapload_1920x1080_base.json"));
    let (matched, total, known_boxes, worst, misses, _stale) = join(&cap, &built);
    println!("evmapload: popup boxes {matched}/{total} (+{known_boxes}), worst {worst:.3} px");
    assert!(total >= 4, "only {total} captured popup boxes — join vacuous");
    assert!(misses.is_empty() && matched + known_boxes == total, "evmapload: box misses:\n{}", misses.join("\n"));
    let (mt, tt, known_text, wt, tmiss, _st) = text_join(&cap, &texts);
    println!("evmapload: popup text {mt}/{tt} (+{known_text}), worst {wt:.3} px");
    assert!(tmiss.is_empty() && mt + known_text == tt, "evmapload: text misses:\n{}", tmiss.join("\n"));
    assert!(texts.values().any(|(s, _, _)| s == "Map loads after event details…"), "the skeleton line paints");
    let w = built.iter().find(|(o, _)| o.ends_with("div.eventmap.loading[1]")).map(|(_, r)| *r).expect("the loading block");
    assert!((w[3] - 228.0).abs() <= 1.0, "clamp(148px,25vh,228px) at 1080 = 228, got {w:?}");
    // Mutation: the skeleton's height is load-bearing (the clamp is the only thing between the
    // location row and the popup's bottom edge).
    let shifted: Map = built.iter().map(|(o, r)| (o.clone(), [r[0], r[1], r[2], r[3] + 4.0])).collect();
    let (m2, t2, k2, _, _, _) = join(&cap, &shifted);
    assert!(m2 < t2, "a 4 px taller skeleton did not fail the gate ({m2}+{k2}/{t2})");
}

#[test]
fn event_map_failed_matches_the_capture() {
    let state = MapState::Ready(dashgo_kiosk::scene_build::MapReady::loading(std::sync::Arc::new(meta_of("evmap"))).unavailable());
    let full = build("evmap", "1920x1080", "lite", state);
    let built = built_map(&full);
    let texts = text_map(&full);
    let cap = json(&fix("scenes/evmapfail_1920x1080_base.json"));
    let (matched, total, known_boxes, _w, misses, _stale) = join(&cap, &built);
    println!("evmapfail: popup boxes {matched}/{total} (+{known_boxes})");
    assert!(matches!(misses.is_empty(), true) && matched + known_boxes == total, "evmapfail: box misses:\n{}", misses.join("\n"));
    let (mt, tt, known_text, _wt, tmiss, _st) = text_join(&cap, &texts);
    println!("evmapfail: popup text {mt}/{tt} (+{known_text})");
    assert!(tmiss.is_empty() && mt + known_text == tt, "evmapfail: text misses:\n{}", tmiss.join("\n"));
    assert!(texts.values().any(|(s, _, _)| s == "Standard map unavailable"), "the failed line paints");
    assert!(built.keys().any(|o| o.ends_with("div.mapmsg[0]")), "the message box fills the stage");
    assert!(dashgo_kiosk::scene_build::img_items(&full).is_empty(), "no tile blit");
}

#[test]
fn event_map_compact_stage_matches_the_capture() {
    let tile = tile_of("evmap");
    let px = std::sync::Arc::new(tiny_skia::Pixmap::decode_png(&tile).expect("payload tile decodes"));
    let state = MapState::Ready(dashgo_kiosk::scene_build::MapReady::loading(std::sync::Arc::new(meta_of("evmap"))).with_img(px));
    let full = build("evmap", "1024x600", "balanced", state);
    let built = built_map(&full);
    let texts = text_map(&full);
    let cap = json(&fix("scenes/evmap_1024x600.json"));
    let (matched, total, known_boxes, worst, misses, _stale) = join(&cap, &built);
    println!("evmap@1024: boxes {matched}/{total} (+{known_boxes}), worst {worst:.3} px");
    assert!(misses.is_empty() && matched + known_boxes == total, "evmap@1024: box misses:\n{}", misses.join("\n"));
    let (mt, tt, known_text, _wt, tmiss, _st) = text_join(&cap, &texts);
    println!("evmap@1024: text {mt}/{tt} (+{known_text})");
    assert!(tmiss.is_empty() && mt + known_text == tt, "evmap@1024: text misses:\n{}", tmiss.join("\n"));
    let stage = built.iter().find(|(o, _)| o.ends_with("div.mapstage[1]")).map(|(_, r)| *r).unwrap();
    assert_eq!(stage[3], 168.0, "at 600 px tall the stage is clamp(154px,28vh,208px) = 168");
    let (found, imisses) = img_misses(&cap, &full, (500, 300));
    assert!(found == 1 && imisses.is_empty(), "evmap@1024: bitmap join:\n{}", imisses.join("\n"));
}

// ---- the data half: `evmap::fetch` against a throwaway loopback stub ---------------------------

/// A stub that answers the metadata read with `meta`, then the tile read with `tile` (or a 404 when
/// `tile` is `None`), recording each request line verbatim.
fn stub(meta: &str, tile: Option<Vec<u8>>) -> (u16, std::sync::mpsc::Receiver<String>) {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind loopback stub");
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    let meta = meta.to_string();
    std::thread::spawn(move || {
        for n in 0..2 {
            let Ok((mut s, _)) = l.accept() else { return };
            let mut buf = [0u8; 2048];
            let k = s.read(&mut buf).unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..k]).to_string();
            let line = head.lines().next().unwrap_or("").to_string();
            let _ = tx.send(line);
            if n == 0 {
                let body = meta.as_bytes();
                let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
                let _ = s.write_all(body);
            } else if let Some(t) = &tile {
                let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", t.len()).as_bytes());
                let _ = s.write_all(t);
            } else {
                let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}\n");
            }
        }
    });
    (port, rx)
}

/// `evmap::use_port` is process-global and the test harness runs tests on parallel threads, so
/// the two live-fetch tests serialize on this lock (the `radar_overlay.rs` PORT_LOCK pattern);
/// without it one test's stub answered the other's query (`q=Hall` vs `q=Sample%20Hall`).
static PORT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn fetch_reads_the_two_routes_byte_for_byte() {
    let _serial = PORT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let meta = r#"{"ok":true,"label":"Sample Hall","lat":44.977752,"lon":-93.265014,"defaultZoom":15,"defaultStyle":"standard"}"#;
    let tile = tile_of("evmap");
    let (port, rx) = stub(meta, Some(tile.clone()));
    dashgo_kiosk::kiosk::evmap::use_port(Some(port));
    let state = dashgo_kiosk::kiosk::evmap::fetch("Sample Hall");
    // `mapQueryAllowed` + `encodeURIComponent` + `mapImageUrl`'s `toFixed(6)`, in that order.
    assert_eq!(rx.recv().unwrap(), "GET /api/event-map?q=Sample%20Hall HTTP/1.1");
    assert_eq!(rx.recv().unwrap(), "GET /api/event-map-img?lat=44.977752&lon=-93.265014&z=15&style=standard HTTP/1.1");
    match state {
        MapState::Ready(r) => {
            let px = r.img.expect("the tile decodes");
            assert_eq!((px.width(), px.height()), (500, 300));
            assert_eq!(r.zoom, 15);
            assert_eq!(r.style, "standard");
        }
        _ => panic!("expected a ready map"),
    }
    dashgo_kiosk::kiosk::evmap::use_port(None);
}

#[test]
fn fetch_paints_the_states_the_js_paints() {
    let _serial = PORT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // A tile 404 => `.mapmsg` "Standard map unavailable" (`event-maps.js:88`).
    let meta = r#"{"ok":true,"lat":1.5,"lon":-2.25,"defaultZoom":13,"defaultStyle":"hybrid"}"#;
    let (port, _rx) = stub(meta, None);
    dashgo_kiosk::kiosk::evmap::use_port(Some(port));
    match dashgo_kiosk::kiosk::evmap::fetch("Hall") {
        MapState::Ready(r) => {
            assert!(r.img.is_none());
            assert_eq!(r.msg, "Hybrid map unavailable");
            assert_eq!(r.zoom, 13);
            assert_eq!(r.style, "hybrid");
        }
        _ => panic!("expected a ready (failed-tile) map"),
    }
    dashgo_kiosk::kiosk::evmap::use_port(None);

    // A not-ok answer removes the block: NO state at all (`:59-60`). FX24 caches a location's
    // GEOCODE answer, so the same query must be asked from a cold cache — the case is about the
    // payload's shape, not about two servers disagreeing on one place.
    dashgo_kiosk::kiosk::evmap_cache::clear();
    let (port, _rx) = stub(r#"{"ok":false}"#, None);
    dashgo_kiosk::kiosk::evmap::use_port(Some(port));
    assert!(matches!(dashgo_kiosk::kiosk::evmap::fetch("Hall"), MapState::Off));
    dashgo_kiosk::kiosk::evmap::use_port(None);

    // A location shorter than 3 characters never dials (`mapQueryAllowed`, `:16`).
    dashgo_kiosk::kiosk::evmap::use_port(Some(1));
    assert!(matches!(dashgo_kiosk::kiosk::evmap::fetch("  a "), MapState::Off));
    dashgo_kiosk::kiosk::evmap::use_port(None);
}

#[test]
fn meta_defaults_follow_the_js_normalizers() {
    let v: Value = serde_json::from_str(r#"{"ok":true,"lat":1.0,"lon":2.0,"defaultZoom":11,"defaultStyle":"satellite"}"#).unwrap();
    let m = dashgo_kiosk::kiosk::evmap::meta_from_json(&v).expect("lat/lon is enough");
    assert_eq!(m.zoom(), 15, "an unlisted zoom collapses to 15");
    assert_eq!(m.style(), "standard", "an unknown style collapses to standard");
    let v: Value = serde_json::from_str(r#"{"ok":true,"staticUrl":"https://x/y.png"}"#).unwrap();
    assert!(dashgo_kiosk::kiosk::evmap::meta_from_json(&v).is_some(), "a staticUrl alone is paintable");
    let v: Value = serde_json::from_str(r#"{"ok":true,"label":"x"}"#).unwrap();
    assert!(dashgo_kiosk::kiosk::evmap::meta_from_json(&v).is_none(), "no tile source => wrap.remove()");
    assert!(dashgo_kiosk::kiosk::evmap::meta_from_json(&serde_json::json!({"ok":false,"lat":1,"lon":2})).is_none());
}

#[test]
fn control_buttons_change_exactly_one_axis() {
    let meta = std::sync::Arc::new(meta_of("evmap"));
    let r = dashgo_kiosk::scene_build::MapReady::loading(meta.clone());
    let bl = blocks(722.0, 1920.0, 1080.0);
    let pick = |x: f64, y: f64| r.select(x, y, &bl);
    // The selected pair never reloads (`if(next===currentStyle)return`, `:62`).
    let s0 = bl.style_buttons[0];
    assert!(pick(s0[0] + 4.0, s0[1] + 4.0).is_none(), "the selected style is inert");
    let s1 = bl.style_buttons[1];
    let n = pick(s1[0] + 4.0, s1[1] + 4.0).expect("hybrid switches the style");
    assert_eq!(n.style, "hybrid");
    assert_eq!(n.zoom, 15, "a style change keeps the zoom");
    assert_eq!(n.msg, "Loading hybrid street map…");
    let z0 = bl.zoom_buttons[0];
    let n = pick(z0[0] + 4.0, z0[1] + 4.0).expect("area switches the zoom");
    assert_eq!(n.zoom, 13);
    assert_eq!(n.style, "standard");
    assert_eq!(n.msg, "Loading standard area map…");
    assert!(pick(4.0, 4.0).is_none(), "a click outside every button selects nothing");
}
