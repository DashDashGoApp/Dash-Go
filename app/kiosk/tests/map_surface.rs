//! F21 gate — the interactive map's LIVE half over a loopback stub:
//!
//! * the exact OSM tile request SET for a centre/zoom, through `/api/map/tile?z=&x=&y=` — the
//!   route the server proxies and caches (FX109: the reads run on `kiosk::map_lane`, centre-out on
//!   two workers, so the gate compares the SORTED set after `map_route::settle`);
//! * a pan changes the set by exactly the entering column and damages the map viewport ONLY;
//! * a zoom preset re-issues the grid at the preset's level (`MAP_ZOOM_PRESETS`);
//! * search → geocode (`/api/event-map?q=`) → recentre, and the idle close at exactly
//!   `MAPFULL_IDLE_MS`;
//! * one MUTATION per rule: the same assertions against a shifted centre / a different zoom / one
//!   millisecond short of the idle deadline must FAIL — so the gate is not vacuous.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, RecvTimeoutError};

use dashgo_kiosk::data::map;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{map_route, overlay};
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::map::MapHit;

/// The map run and the port are process-global: one case at a time.
static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

const VP: (f64, f64) = (1920.0, 1080.0);

fn replay() -> Replay {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else { panic!("DASHGO_KIOSK_FONTS is required") };
    Replay::new(load_faces(&dir))
}

/// A 256×256 tile the server would hand back (a synthetic, deterministic OSM stand-in).
fn tile_png() -> Vec<u8> {
    let mut px = tiny_skia::Pixmap::new(256, 256).expect("pixmap");
    px.fill(tiny_skia::Color::from_rgba8(210, 216, 200, 255));
    px.encode_png().expect("png")
}

/// Serve `/api/event-map` (a place per call, in order) and `/api/map/tile` (a PNG) until the
/// process ends; every request line is sent to the channel.
fn stub(places: Vec<(f64, f64, String)>) -> (u16, Receiver<String>) {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind loopback stub");
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    let tile = tile_png();
    std::thread::spawn(move || {
        let mut n = 0usize;
        for s in l.incoming() {
            let Ok(mut s) = s else { return };
            let mut buf = [0u8; 2048];
            let k = s.read(&mut buf).unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..k]).to_string();
            let line = head.lines().next().unwrap_or("").to_string();
            let body: Vec<u8> = if line.contains("/api/event-map?") {
                let (lat, lon, label) = places.get(n.min(places.len().saturating_sub(1))).cloned().unwrap_or((0.0, 0.0, "X".into()));
                n += 1;
                format!("{{\"ok\":true,\"lat\":{lat},\"lon\":{lon},\"label\":\"{label}\"}}").into_bytes()
            } else if line.contains("/api/map/tile?") {
                tile.clone()
            } else {
                b"{\"ok\":false}".to_vec()
            };
            let ctype = if line.contains("/api/map/tile?") { "image/png" } else { "application/json" };
            let _ = tx.send(line);
            let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
            let _ = s.write_all(&body);
        }
    });
    (port, rx)
}

fn drain(rx: &Receiver<String>) -> Vec<String> {
    let mut out = Vec::new();
    loop {
        match rx.recv_timeout(std::time::Duration::from_millis(400)) {
            Ok(l) => out.push(l),
            Err(RecvTimeoutError::Timeout) => break,
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    out
}

fn parse_tile(line: &str) -> Option<(i64, i64, i64)> {
    let q = line.split("/api/map/tile?").nth(1)?;
    let q = q.split(' ').next()?;
    let f = |k: &str| -> Option<i64> {
        q.split('&').find_map(|p| p.strip_prefix(k)).and_then(|v| v.parse().ok())
    };
    Some((f("z=")?, f("x=")?, f("y=")?))
}

fn tiles(lines: &[String]) -> Vec<(i64, i64, i64)> {
    let mut t: Vec<_> = lines.iter().filter_map(|l| parse_tile(l)).collect();
    t.sort_by_key(|k| (k.0, k.2, k.1)); // row-major, top-left first
    t
}

/// Open the surface at `q` with a stub server, and assert the FIRST read is the geocode.
fn open_with(places: Vec<(f64, f64, String)>, q: &str, rp: &mut Replay) -> (overlay::OverlaySlot, Receiver<String>) {
    let (port, rx) = stub(places);
    map::use_port(Some(port));
    map::use_enabled(true);
    let mut slot = overlay::OverlaySlot::new();
    assert!(map_route::open_at(&mut slot, VP, q, 1_000, rp), "the map opens when showInteractiveMaps is on");
    map_route::settle(&mut slot, 1_000, rp);
    (slot, rx)
}

#[test]
fn the_tile_set_is_exact_per_centre_and_zoom_and_a_pan_moves_only_the_viewport() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut rp = replay();
    // The geocode resolves to the world origin, so the expected grid is hand-computable.
    let (mut slot, rx) = open_with(vec![(0.0, 0.0, "Origin".into())], "Sample Hall", &mut rp);
    let first = drain(&rx);
    assert_eq!(first[0], "GET /api/event-map?q=Sample%20Hall HTTP/1.1", "1.5.26's geocode line (map-interactive.js:141)");
    let initial = tiles(&first);
    // z=15 (setInteractiveMapQuery resets zoom to 15), stage [0, 73, 1920, 1007] (FX109: opened on a
    // query, the keyboard is docked) at (0,0):
    // cols 16380..=16387, rows 16382..=16385, row-major.
    assert_eq!(initial.len(), 32, "8 columns x 4 rows (the origin sits on a row boundary here): {:?}", &initial[..3]);
    assert_eq!(initial[0], (15, 16380, 16382), "top-left tile first");
    assert_eq!(*initial.last().unwrap(), (15, 16387, 16385), "bottom-right tile last");
    assert!(initial.iter().all(|t| t.0 == 15));
    assert_eq!(map_route::pool_len(), 32);

    // MUTATION 1: one tile east at the same zoom is a different set — the assertion above is tied
    // to the centre, not to "any 32 tiles".
    let east = (15, 16381, 16382);
    assert_ne!(initial[0], east);
    assert!(!initial.contains(&(15, 16388, 16382)), "the next column east is NOT requested");

    // ---- a zoom PRESET (Wide = 8) -----------------------------------------
    let wide = map_route::hit_rect(MapHit::Preset(0)).expect("Wide preset painted");
    assert!(map_route::tap(&mut slot, wide[0] + 4.0, wide[1] + 4.0, 2_000, &mut rp));
    map_route::settle(&mut slot, 2_000, &mut rp);
    let zoomed = tiles(&drain(&rx));
    assert_eq!(zoomed.len(), 32, "same stage, same 8x4 window at the new level");
    assert!(zoomed.iter().all(|t| t.0 == 8), "every tile is the preset's z=8: {zoomed:?}");
    assert_eq!(zoomed[0], (8, 124, 126), "cols 124..=131, rows 126..=129 at z=8");

    // ---- a PAN of exactly one tile column --------------------------------
    let stage = map_route::hit_rect(MapHit::Stage).expect("stage painted");
    let before = zoomed.len();
    let _ = before;
    let (cx, cy) = (stage[0] + stage[2] / 2.0, stage[1] + stage[3] / 2.0);
    assert!(map_route::tap(&mut slot, cx, cy, 3_000, &mut rp), "the stage press is consumed (it opens the pan)");
    let dmg = map_route::pointer(&InputEvent::PointerMove { button: 0, x: cx + 256.0, y: cy, t_ms: 3_100 }, &mut slot, &mut rp)
        .expect("a move during the pan is consumed");
    assert_eq!(dmg, vec![[0.0, 73.0, 1920.0, 1007.0]], "the damage is the map viewport ONLY");
    assert!(drain(&rx).is_empty(), "FX109: a move only moves the pan — the frame step draws (and reads)");
    map_route::settle(&mut slot, 3_100, &mut rp);
    let pan = tiles(&drain(&rx));
    assert_eq!(pan.len(), 4, "one entering column of 4 rows: {pan:?}");
    assert!(pan.iter().all(|t| t.0 == 8 && t.1 == 123), "the column west of 124 is 123: {pan:?}");
    // MUTATION 2: the pan must NOT re-request the tiles it already had.
    assert!(!pan.iter().any(|t| t.1 == 124), "no resident tile is re-fetched by a pan");
    assert!(map_route::pointer(&InputEvent::PointerUp { button: 1, x: cx + 256.0, y: cy, t_ms: 3_200 }, &mut slot, &mut rp).is_some());
    map_route::clear();
    map::use_port(None);
}

#[test]
fn search_geocodes_recentres_and_the_idle_close_is_exactly_five_minutes() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut rp = replay();
    // Open at the origin, then the SECOND geocode resolves "Other Place" to a real coordinate.
    let (mut slot, rx) = open_with(
        vec![(0.0, 0.0, "Origin".into()), (44.977752, -93.265014, "Other Place".into())],
        "Sample Hall",
        &mut rp,
    );
    let first = drain(&rx);
    assert_eq!(tiles(&first)[0], (15, 16380, 16382));

    map_route::set_buffer_text("Side Street");
    let search = map_route::hit_rect(MapHit::Search).expect("the bar's Search button");
    assert!(map_route::tap(&mut slot, search[0] + 4.0, search[1] + 4.0, 10_000, &mut rp));
    map_route::settle(&mut slot, 10_000, &mut rp);
    let after = drain(&rx);
    assert_eq!(after[0], "GET /api/event-map?q=Side%20Street HTTP/1.1", "the committed buffer is the geocode");
    let (lat, lon) = map_route::live_centre().expect("the surface is open");
    assert!((lat - 44.977752).abs() < 1e-9 && (lon + 93.265014).abs() < 1e-9, "recentred on the place");
    let moved = tiles(&after);
    assert_eq!(moved.len(), 40, "the searched place's grid: 8 columns x 5 rows at the docked stage's 1007 px (FX109): {moved:?}");
    assert!(moved.iter().all(|t| t.0 == 15), "a query resets the zoom to 15 (setInteractiveMapQuery)");
    assert_ne!(moved[0], (15, 16380, 16382), "the grid moved with the centre");

    // ---- the idle close ---------------------------------------------------
    // MUTATION 3: one millisecond short of MAPFULL_IDLE_MS is not enough.
    assert!(!map_route::tick(&mut slot, 10_000 + map_route::IDLE_MS - 1, &mut rp), "one ms short stays open");
    assert!(slot.is_open());
    assert!(map_route::tick(&mut slot, 10_000 + map_route::IDLE_MS, &mut rp), "five minutes without input closes it");
    assert!(!slot.is_open(), "`closeInteractiveMap` ran");
    assert!(map_route::live_centre().is_none(), "the tile pool is freed with the surface");
    map::use_port(None);
}

#[test]
fn the_render_zoom_stops_at_the_osm_pyramid_while_the_state_keeps_20() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut rp = replay();
    let (mut slot, rx) = open_with(vec![(0.0, 0.0, "Origin".into())], "Sample Hall", &mut rp);
    let _ = drain(&rx);
    let close = map_route::hit_rect(MapHit::Preset(4)).expect("Close preset = zoom 19");
    assert!(map_route::tap(&mut slot, close[0] + 4.0, close[1] + 4.0, 2_000, &mut rp));
    map_route::settle(&mut slot, 2_000, &mut rp);
    let z19 = tiles(&drain(&rx));
    assert!(z19.iter().all(|t| t.0 == 19), "the Close preset is z=19");
    let plus = map_route::hit_rect(MapHit::ZoomIn).expect("+ button");
    assert!(map_route::tap(&mut slot, plus[0] + 4.0, plus[1] + 4.0, 3_000, &mut rp));
    map_route::settle(&mut slot, 3_000, &mut rp);
    let after = drain(&rx);
    // MAP_MAX_ZOOM is 20 (1.5.26), one past OSM's own top: the state says 20, the RENDER clamps to
    // 19 so the grid still has tiles (recorded quirk), and the tiles fit the pool.
    let t = tiles(&after);
    assert!(t.iter().all(|x| x.0 == 19), "no z=20 tile is ever requested: {t:?}");
    assert!(map_route::pool_len() <= map_route::POOL_LIMIT, "the LRU bound holds");
    map_route::clear();
    map::use_port(None);
}


/// FX109b: a stub whose tiles at `refuse_z` answer 429 (the server's request cap), everything else
/// like [`stub`]; the geocode always resolves to the origin.
fn stub_refusing(refuse_z: i64) -> (u16, Receiver<String>) {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind loopback stub");
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    let tile = tile_png();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { return };
            let mut buf = [0u8; 2048];
            let k = s.read(&mut buf).unwrap_or(0);
            let line = String::from_utf8_lossy(&buf[..k]).lines().next().unwrap_or("").to_string();
            let refused = parse_tile(&line).is_some_and(|t| t.0 == refuse_z);
            let (status, ctype, body): (&str, &str, Vec<u8>) = if refused {
                ("429 Too Many Requests", "application/json", b"{\"error\":\"map tile request limit reached\"}".to_vec())
            } else if line.contains("/api/map/tile?") {
                ("200 OK", "image/png", tile.clone())
            } else {
                ("200 OK", "application/json", b"{\"ok\":true,\"lat\":0,\"lon\":0,\"label\":\"Origin\"}".to_vec())
            };
            let _ = tx.send(line);
            let _ = s.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
            let _ = s.write_all(&body);
        }
    });
    (port, rx)
}

fn painted_owners(slot: &overlay::OverlaySlot) -> Vec<String> {
    slot.active().expect("open").painted().iter().filter_map(|i| i.owner.clone()).collect()
}

/// FX109b — the device report "Street/Wide turn the map black and it never loads":
/// * a refused tile the view has LEFT must not keep the run redrawing (its past-due retry made every
///   frame a draw and the loop's wake immediate, for the rest of the surface's life);
/// * a zoom step paints pool STAND-INS (the resident parent level, scaled) at once, not black;
/// * every tile owner names its (z, x, y), so a zoom swap at one box is a damaged item.
#[test]
fn fx109b_refusals_do_not_spin_and_zoom_steps_paint_stand_ins() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut rp = replay();
    let (port, rx) = stub_refusing(15);
    map::use_port(Some(port));
    map::use_enabled(true);
    let mut slot = overlay::OverlaySlot::new();
    assert!(map_route::open_at(&mut slot, VP, "Sample Hall", 1_000, &mut rp));
    map_route::settle(&mut slot, 1_000, &mut rp);
    assert!(tiles(&drain(&rx)).iter().all(|t| t.0 == 15), "the z=15 grid was asked for (and refused)");
    // Leave z=15 for the Wide preset (z=8, served).
    let wide = map_route::hit_rect(MapHit::Preset(0)).expect("Wide");
    assert!(map_route::tap(&mut slot, wide[0] + 4.0, wide[1] + 4.0, 2_000, &mut rp));
    map_route::settle(&mut slot, 2_000, &mut rp);
    assert_eq!(map_route::live_zoom(), Some(8));
    let _ = drain(&rx);
    // Long past every z=15 retry: nothing in view failed, so the frame step owes NOTHING.
    let later = 2_000 + 3 * map_route::RETRY_MS;
    assert!(map_route::step(&mut slot, later, &mut rp).is_none(), "an off-view refusal must not redraw every frame");
    let wake = map_route::wake_at(later as u64).expect("open");
    assert!(wake > later as u64 + 1_000, "the loop sleeps until the idle close, not now: wake={wake} now={later}");
    assert!(drain(&rx).is_empty(), "and nothing is re-read");
    // `+` to z=9: the FIRST paint (before any read lands) shows the z=8 parents, scaled.
    let plus = map_route::hit_rect(MapHit::ZoomIn).expect("+");
    assert!(map_route::tap(&mut slot, plus[0] + 4.0, plus[1] + 4.0, later + 10, &mut rp));
    let owners = painted_owners(&slot);
    assert!(owners.iter().filter(|o| o.contains("osm-standin")).count() >= 20, "z=8 stand-ins fill the z=9 grid while it loads");
    map_route::settle(&mut slot, later + 10, &mut rp);
    let owners = painted_owners(&slot);
    assert!(owners.iter().any(|o| o.contains("osm-tile#t9-")), "the z=9 tiles landed, named by (z, x, y)");
    assert!(!owners.iter().any(|o| o.contains("osm-standin")), "landed tiles replace every stand-in");
    map_route::clear();
    map::use_port(None);
}
