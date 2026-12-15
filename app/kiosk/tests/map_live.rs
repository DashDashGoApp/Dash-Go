#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F4 follow-up gate — LIVE `.mapstyle`/`.mapzoom` taps inside the open event popup, and the 5 s
//! `Trying map providers…` state (`app/ui/js/event-maps.js:81-96`).
//!
//! What the browser does on a press (`:94-96`): `if(next===currentStyle)return` /
//! `if(def.z===currentZoom)return`, else `loadMap()` → `.mapmsg = "Loading … map…"`, `img.src =
//! mapImageUrl(...)` — ONE new tile request, no metadata re-read (`EVENT_MAP_CACHE`, `:108`).
//! This gate asserts the request line verbatim, the "already selected" no-op, the 5 s line and the
//! `MapReady::select` decisions.
use std::cell::RefCell;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;

use dashgo_kiosk::kiosk::{evmap, evmap_tap, overlay};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::event_map::{MapChoice, MapState, SLOW_MSG};
use dashgo_kiosk::scene_build::{build_dashboard, build_popup_event_map, data_from_payload, DashScene, EventFacts};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

/// `evmap_tap::ARMED` is process-global: one case at a time.
static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}
fn json_file(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}
fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else { panic!("DASHGO_KIOSK_FONTS is required") };
    RefCell::new(Replay::new(load_faces(&dir)))
}
fn table(vp: &str) -> StyleTable {
    StyleTable::load(&fix(&format!("styles_{vp}.json"))).expect("S2 style table")
}
fn base_scene(vp: &str, profile: &str, tbl: &StyleTable, rp: &mut Replay) -> Scene {
    let payload = json_file(&fix("payload/dash.json"));
    let fs = FeedScene::load(fix(&format!("scenes/dash_{vp}.json")).to_str().unwrap());
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let head_h = port[1] - wrap[1];
    let chrome = dashgo_kiosk::scene_build::keys::CalChrome { wrap, port, head_h, snapback: true, row0_top: port[1] };
    let (vw, vh) = (tbl.viewport[0] as f64, tbl.viewport[1] as f64);
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let z = Zone::load_named("America/Chicago");
    build_dashboard(&data, &seam, (vw, vh), profile, &clock, &z, &chrome, tbl, rp).scene
}

/// A stub that answers `n` GETs in order: the metadata JSON, then the tile (or 404).
fn stub(n: usize, meta: &str, tile: Option<Vec<u8>>) -> (u16, std::sync::mpsc::Receiver<String>) {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind loopback stub");
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    let meta = meta.to_string();
    std::thread::spawn(move || {
        for _ in 0..n {
            let Ok((mut s, _)) = l.accept() else { return };
            let mut buf = [0u8; 2048];
            let k = s.read(&mut buf).unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..k]).to_string();
            let _ = tx.send(head.lines().next().unwrap_or("").to_string());
            if !head.starts_with("GET /api/event-map-img") {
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

fn tile_of(unit: &str) -> Vec<u8> {
    let pay = json_file(&fix(&format!("payload/{unit}.json")));
    let b64 = pay["map"]["img"].as_str().unwrap().split_once("base64,").unwrap().1;
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in b64.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

fn facts() -> EventFacts {
    EventFacts {
        title: "Sample Hall".into(),
        start_ms: 1_784_000_000_000,
        end_ms: None,
        all_day: false,
        location: "Sample Hall".into(),
        description: "Synthetic detail.".into(),
        calendar: "Family".into(),
        writeback: false,
        writeback_recurring: false,
        writeback_pin: false,
        writeback_note: None,
        writeback_input: None,
    }
}

#[test]
fn style_and_zoom_taps_reload_the_tile_with_the_exact_url() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // FX24: the map is per-location cached across the process; this case pins the REQUESTS a cold
    // open makes, so it starts from an empty cache (under the lock — another case warms it).
    dashgo_kiosk::kiosk::evmap_cache::clear();
    let meta = r#"{"ok":true,"label":"Sample Hall","lat":44.977752,"lon":-93.265014,"defaultZoom":15,"defaultStyle":"standard"}"#;
    let tile = tile_of("evmap");
    // metadata + tile for the initial build, then one tile per press that changes something.
    let (port, rx) = stub(4, meta, Some(tile.clone()));
    evmap::use_port(Some(port));
    let state = evmap::fetch("Sample Hall");
    assert_eq!(rx.recv().unwrap(), "GET /api/event-map?q=Sample%20Hall HTTP/1.1");
    assert_eq!(rx.recv().unwrap(), "GET /api/event-map-img?lat=44.977752&lon=-93.265014&z=15&style=standard HTTP/1.1");

    let tb = table("1920x1080");
    let rp = replay();
    let base = base_scene("1920x1080", "lite", &tb, &mut rp.borrow_mut());
    let z = Zone::load_named("America/Chicago");
    let f = facts();
    let mut slot = overlay::OverlaySlot::new();
    {
        let mut r = rp.borrow_mut();
        let ev = build_popup_event_map(&f, &state, &z, &tb, &base, &mut r);
        evmap_tap::arm(&ev, &f, &z, &state, &tb, 0);
        slot.open(overlay::Overlay::new(overlay::OverlayKind::EventPopup, ev.items, ev.panel).with_dismiss(ev.close));
    }
    // A second slot holds the SAME popup the arm describes, so the tap seam sees an EventPopup.
    let mut slot2 = overlay::OverlaySlot::new();
    {
        let mut r = rp.borrow_mut();
        let ev = build_popup_event_map(&f, &state, &z, &tb, &base, &mut r);
        evmap_tap::arm(&ev, &f, &z, &state, &tb, 0);
        slot2.open(overlay::Overlay::new(overlay::OverlayKind::EventPopup, ev.items, ev.panel).with_dismiss(ev.close));
    }
    let hybrid = evmap_tap::rect(MapChoice::Style(1)).expect("Hybrid button armed");
    // A press on "Hybrid" is ONE new tile request with style=hybrid, same z. FX10: the read is a
    // worker — the pressed frame first repaints with the toolbar switched and `.mapmsg` back to
    // "Loading … map…" (`event-maps.js:84-85`, `img.src` re-assigned), and the tile lands on the
    // frame step's pickup (`img.onload`).
    {
        let mut r = rp.borrow_mut();
        assert!(evmap_tap::tap(&mut slot2, hybrid[0] + 4.0, hybrid[1] + 4.0, Some(&tb), &base, &mut r));
    }
    let got = rx.recv().unwrap();
    eprintln!("after hybrid tap: {got}");
    assert_eq!(got, "GET /api/event-map-img?lat=44.977752&lon=-93.265014&z=15&style=hybrid HTTP/1.1");
    match evmap_tap::state() {
        Some(MapState::Ready(ref r)) => {
            assert_eq!((r.style.as_str(), r.zoom), ("hybrid", 15), "the toolbar switches on the PRESS");
            assert!(r.img.is_none() && r.msg.starts_with("Loading "), "the pressed frame shows `Loading hybrid map…`, not the tile (`event-maps.js:84`)");
        }
        other => panic!("expected a ready map, got {}", other.is_none()),
    }
    // The tile lands on the next pickup, on the SAME live popup (`loadMap` never rebuilds it).
    let landed = {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if { let mut r = rp.borrow_mut(); evmap_tap::pickup(&mut slot2, &tb, &base, &mut r) } { break true; }
            assert!(std::time::Instant::now() < deadline, "the tile never landed on the pickup");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };
    assert!(landed);
    match evmap_tap::state() {
        Some(MapState::Ready(r)) => {
            assert_eq!((r.style.as_str(), r.zoom), ("hybrid", 15));
            assert!(r.img.is_some(), "`img.onload`: the landed tile is painted");
        }
        _ => panic!("the map closed instead of landing"),
    }
    // The SELECTED style button is consumed and changes nothing (`if(next===currentStyle)return`).
    {
        let mut r = rp.borrow_mut();
        assert!(evmap_tap::tap(&mut slot2, hybrid[0] + 4.0, hybrid[1] + 4.0, Some(&tb), &base, &mut r));
    }
    let dup = rx.recv_timeout(std::time::Duration::from_millis(250));
    eprintln!("selected-style second press: {dup:?} state={:?}", evmap_tap::state().map(|s| matches!(s, MapState::Ready(_))));
    // "Area" posts z=13 with the CURRENT style, and the toolbar keeps the hybrid selection.
    let area = evmap_tap::rect(MapChoice::Zoom(0)).expect("Area button armed");
    {
        let mut r = rp.borrow_mut();
        assert!(evmap_tap::tap(&mut slot2, area[0] + 4.0, area[1] + 4.0, Some(&tb), &base, &mut r));
    }
    let got = rx.recv().unwrap();
    eprintln!("after zoom tap: {got}");
    assert_eq!(got, "GET /api/event-map-img?lat=44.977752&lon=-93.265014&z=13&style=hybrid HTTP/1.1");
    evmap::use_port(None);
    evmap_tap::clear();
}

#[test]
fn slow_provider_line_is_five_seconds_and_never_over_a_tile() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(SLOW_MSG, "Trying map providers…");
    let tb = table("1920x1080");
    let rp = replay();
    let base = base_scene("1920x1080", "lite", &tb, &mut rp.borrow_mut());
    let z = Zone::load_named("America/Chicago");
    let meta = std::sync::Arc::new(dashgo_kiosk::scene_build::MapMeta {
        label: "Sample Hall".into(),
        lat: Some(44.977752),
        lon: Some(-93.265014),
        default_zoom: Some(15),
        default_style: "standard".into(),
        static_url: String::new(),
        ..Default::default()
    });
    // No image yet: the timer flips the line once, then never again.
    let loading = MapState::Ready(dashgo_kiosk::scene_build::MapReady::loading(meta.clone()));
    let ev = { let mut r = rp.borrow_mut(); build_popup_event_map(&facts(), &loading, &z, &tb, &base, &mut r) };
    evmap_tap::arm(&ev, &facts(), &z, &loading, &tb, 0);
    assert!(!evmap_tap::slow_timer(1_000, 1_000), "nothing before 5 s");
    assert!(evmap_tap::slow_timer(5_000, 5_000));
    assert!(!evmap_tap::slow_timer(6_000, 6_000), "the line is set once");
    match evmap_tap::state() {
        Some(MapState::Ready(r)) => assert_eq!(r.msg, SLOW_MSG),
        _ => panic!("no armed map"),
    }
    // With a decoded tile painted, the timer does nothing (`img.style.display!=="none"`).
    let tile = tile_of("evmap");
    let px = std::sync::Arc::new(tiny_skia::Pixmap::decode_png(&tile).expect("tile"));
    let ready = MapState::Ready(dashgo_kiosk::scene_build::MapReady::loading(meta).with_img(px));
    let ev = { let mut r = rp.borrow_mut(); build_popup_event_map(&facts(), &ready, &z, &tb, &base, &mut r) };
    evmap_tap::arm(&ev, &facts(), &z, &ready, &tb, 0);
    assert!(!evmap_tap::slow_timer(5_000, 5_000));
    evmap_tap::clear();
}

#[test]
fn fx10_the_lane_answers_each_task_only_to_its_own_seq() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let meta = r#"{"ok":true,"label":"Sample Hall","lat":44.977752,"lon":-93.265014,"defaultZoom":15,"defaultStyle":"standard"}"#;
    let (port, _rx) = stub(4, meta, Some(tile_of("evmap")));
    evmap::use_port(Some(port));
    // Task A starts and is superseded by task B (a re-open or another event) before A is picked.
    let a = evmap::start("Sample Hall");
    let b = evmap::start("Sample Hall");
    let mut saw_a = false;
    let got_b = {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if evmap::take(a).is_some() { saw_a = true; }
            if let Some(s) = evmap::take(b) { break s; }
            assert!(std::time::Instant::now() < deadline, "task B never landed on the lane");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };
    assert!(!saw_a, "a superseded task's answer must never reach the lane");
    match &got_b {
        MapState::Ready(r) => assert!(r.img.is_some(), "task B lands with its own tile"),
        MapState::Off => panic!("task B landed Off"),
        MapState::Loading => panic!("task B landed Loading"),
    }
    assert_eq!(evmap::take(b).map(|_| ()), None, "one delivery is consumed once");
    evmap::use_port(None);
}
