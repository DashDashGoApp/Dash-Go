//! F27.2 — `mapImageStyle` is the event map's OPENING style.
//!
//! 1.5.26 `draw` seeds the toolbar with `normalizeEventMapStyle(CONFIG.mapImageStyle ||
//! m.defaultStyle || "standard")` (`app/ui/js/event-maps.js:69`). `CONFIG.mapImageStyle` always
//! holds `standard`/`hybrid` (`config-defaults.js:100`, filtered at `settings-runtime.js:268`), so
//! the served `defaultStyle` never decides on the device. The native port took the payload's value;
//! `scene_build::event_map::opening_style` now takes the resolved config first, and `kiosk::evmap`
//! records it once at boot (`frame.rs`, `evmap::use_style`).
//!
//! Mutation the test bites: reading `meta.default_style` before the config (the request line goes
//! back to `style=standard` and the message back to "Standard map unavailable").
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Mutex;

use dashgo_kiosk::kiosk::evmap;
use dashgo_kiosk::scene_build::event_map::opening_style;
use dashgo_kiosk::scene_build::MapState;
use serde_json::json;

/// `evmap`'s style/port are process-global; this binary's tests serialize on a lock.
static LOCK: Mutex<()> = Mutex::new(());

fn stub(meta: &str) -> (u16, std::sync::mpsc::Receiver<String>) {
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
            let _ = tx.send(head.lines().next().unwrap_or("").to_string());
            if n == 0 {
                let body = meta.as_bytes();
                let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
                let _ = s.write_all(body);
            } else {
                let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
            }
        }
    });
    (port, rx)
}

#[test]
fn config_style_beats_the_payload_default() {
    let _serial = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // `CONFIG || payload || "standard"`, and a bogus config still normalizes to standard.
    assert_eq!(opening_style("hybrid", "standard"), "hybrid");
    assert_eq!(opening_style("standard", "hybrid"), "standard");
    assert_eq!(opening_style("", "hybrid"), "hybrid");
    assert_eq!(opening_style("", ""), "standard");
    assert_eq!(opening_style("satellite", "hybrid"), "standard");

    // Wired: the payload says standard, the dashboard says hybrid -> hybrid tile request + message.
    let (port, rx) = stub(r#"{"ok":true,"lat":44.977752,"lon":-93.265014,"defaultZoom":15,"defaultStyle":"standard"}"#);
    evmap::use_port(Some(port));
    evmap::use_style(&json!({ "mapImageStyle": "hybrid" }));
    match evmap::fetch("Sample Hall") {
        MapState::Ready(r) => {
            assert_eq!(r.style, "hybrid", "the dashboard's mapImageStyle is the opening style");
            assert_eq!(r.msg, "Hybrid map unavailable");
        }
        _ => panic!("expected a ready (failed-tile) map"),
    }
    assert_eq!(rx.recv().unwrap(), "GET /api/event-map?q=Sample%20Hall HTTP/1.1");
    assert_eq!(rx.recv().unwrap(), "GET /api/event-map-img?lat=44.977752&lon=-93.265014&z=15&style=hybrid HTTP/1.1");

    // And `standard` from settings overrides a hybrid payload, the other way round.
    let (port, rx) = stub(r#"{"ok":true,"lat":1.5,"lon":-2.25,"defaultZoom":13,"defaultStyle":"hybrid"}"#);
    evmap::use_port(Some(port));
    evmap::use_style(&json!({ "mapImageStyle": "standard" }));
    match evmap::fetch("Hall") {
        MapState::Ready(r) => assert_eq!(r.style, "standard"),
        _ => panic!("expected a ready map"),
    }
    let _ = rx.recv();
    assert_eq!(rx.recv().unwrap(), "GET /api/event-map-img?lat=1.500000&lon=-2.250000&z=13&style=standard HTTP/1.1");
    evmap::use_port(None);
}
