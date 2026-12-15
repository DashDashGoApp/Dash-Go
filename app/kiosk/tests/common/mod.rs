//! FX16 — shared test scaffolding for the Control console's round-2 gates.
//!
//! `tests/common/mod.rs` is a MODULE, not a test target: cargo compiles it into every test binary
//! that declares `mod common;`, so the device-shaped Calendar Manager payload and the loopback stub
//! that serves it live in exactly one place.
//!
//! The payload is SYNTHETIC and matches the SHAPE of the device's own `/api/calendars/manage`
//! document (14 rows: 2 app calendars, 10 local `.ics`, 2 private CalDAV mirrors), with names, URLs
//! and colours invented. Two properties of the real document are what the FX16 bugs needed:
//! * `calendars[].url` is the server's canonical `SourceIdentity` — LOWERCASED;
//! * `privateCalendars.selected[].source` is the vdirsyncer map's own `calendars/<Name>.<color>.<tag>.ics`
//!   — original case.
#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

/// The device's 14-row Calendar Manager document.
pub fn device_manage() -> serde_json::Value {
    let mut cals = vec![
        serde_json::json!({"name":"Chores","url":"calendars/chore-wheel.ics","color":"#7fc4c4","kind":"app","owner":"chore-wheel","enabled":true,"outputEnabled":true}),
        serde_json::json!({"name":"Maintenance","url":"calendars/maintenance.ics","color":"#d9c074","kind":"app","owner":"maintenance","enabled":true,"outputEnabled":true}),
    ];
    for i in 0..10 {
        cals.push(serde_json::json!({
            "name": format!("Local feed {i}"),
            "url": format!("calendars/feed{i}.ics"),
            "color": "teal",
            "kind": "local",
            "enabled": i % 2 == 0,
            "sourceLabel": format!("Local feed {i} \u{00b7} local")
        }));
    }
    for (name, hex) in [("home", "1a2b3c.4d5e6f"), ("work", "7a8b9c.0d1e2f")] {
        cals.push(serde_json::json!({
            "name": name, "url": format!("calendars/{name}.{hex}.ics"), "kind": "writeback",
            "enabled": true, "sourceLabel": "Private iCloud / CalDAV mirror \u{00b7} remote calendar is unchanged",
            "writebackRegistered": true, "privateSelected": true
        }));
    }
    serde_json::json!({
        "calendars": cals,
        "privateCalendars": {
            "available": true,
            "discovering": false,
            "updatedAt": "2026-11-27T10:00:00Z",
            "notices": ["Discovery finished. Nothing was activated automatically."],
            "legacyBroadMirror": false,
            "candidates": [],
            "selected": [
                // ORIGINAL CASE, exactly what `privateCalendarSource(name, color, tag)` returns.
                {"source":"calendars/Home.1a2b3c.4d5e6f.ics","name":"Home","provider":"caldav","providerLabel":"iCloud / CalDAV","writable":true,"sync":"synced","state":"synced"},
                {"source":"calendars/Work.7a8b9c.0d1e2f.ics","name":"Work","provider":"caldav","providerLabel":"iCloud / CalDAV","writable":true,"sync":"synced","state":"synced"}
            ]
        },
        // The writeback REGISTRY keys its rows the canonical (lowercased) way, like the manager's
        // own `calendars[].url` — a third spelling of the same calendar's source.
        "writeback": {"enabled": true, "requirePin": false, "calendars": [
            {"source":"calendars/home.1a2b3c.4d5e6f.ics","enabled":true},
            {"source":"calendars/work.7a8b9c.0d1e2f.ics","enabled":true}
        ]},
        "trash": [],
        "retentionDays": 30
    })
}

/// A loopback control server that answers the console's reads from [`device_manage`] and records
/// every request line, so a gate can prove what the loop did (and did NOT) ask for.
pub struct Stub {
    pub port: u16,
    pub seen: Arc<Mutex<Vec<String>>>,
}

pub fn device_stub() -> Stub {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind the stub");
    let port = l.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let manage = device_manage();
    std::thread::spawn(move || {
        for conn in l.incoming() {
            let Ok(mut c) = conn else { continue };
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let Ok(n) = c.read(&mut buf) else { break };
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                if raw.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            if raw.is_empty() {
                continue;
            }
            let head = String::from_utf8_lossy(&raw).to_string();
            let mut it = head.lines().next().unwrap_or("").split(' ');
            let method = it.next().unwrap_or("").to_string();
            let path = it.next().unwrap_or("").to_string();
            log.lock().unwrap().push(format!("{method} {path}"));
            let body = match path.split('?').next().unwrap_or("") {
                "/api/lock/status" => r#"{"enabled":false,"available":true,"timeout":"session","options":[]}"#.to_string(),
                "/api/status" => r#"{"wifi":{},"profile":"balanced","profileLabel":"Balanced"}"#.to_string(),
                "/api/calendars/manage" => manage.to_string(),
                "/api/moon/status" => r#"{"phase":"waxing","illumination":42}"#.to_string(),
                "/api/cache/status" => r#"{"events":12,"lastBuild":"2026-11-27T09:00:00Z"}"#.to_string(),
                "/api/household-schedules" => r#"{"schedules":{"paydays":[],"pickups":[]}}"#.to_string(),
                // The Quick-visibility popup's list and the Diagnostics card's saved summary.
                "/api/calendars" => r#"[{"name":"Chores","url":"calendars/chore-wheel.ics","enabled":true,"color":"teal"},{"name":"Home","url":"calendars/home.1a2b3c.4d5e6f.ics","enabled":true,"color":"blue"}]"#.to_string(),
                "/api/doctor/status" => r#"{"exists":true,"label":"Healthy","checkedAt":1796000000000,"fixCount":0,"failCount":0,"warnCount":0,"issues":[]}"#.to_string(),
                _ => "{}".to_string(),
            };
            let _ = c.write_all(
                format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).as_bytes(),
            );
            let _ = c.flush();
        }
    });
    Stub { port, seen }
}

impl Stub {
    /// Every request line recorded so far.
    pub fn requests(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }
}
