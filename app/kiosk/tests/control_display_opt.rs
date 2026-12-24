//! FX57 — the Display page's two contracts that only exist OFF the frame thread:
//!
//! 1. **optimistic then revert** — `applySettings(patch)` runs before `postSettings()`
//!    (`control-navigation.js:31`, `control-display-weather.js:17-19`), so the card paints the new
//!    value at once; a REFUSED save restores the pre-apply snapshot and shows the server's line.
//!    Before FX57 the patch only landed after a blocking 200, so neither half was observable.
//! 2. **fire-and-forget screen off** — `POST /api/display/off {}` is submitted BEFORE `closeCtrl()`
//!    (`control-system-actions.js:123-125`), and the close's lane bump drops only the ANSWER: the
//!    request still reaches the server.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::apps::control::Control;
use serde_json::json;

const NOW: i64 = 1_797_000_000_000;

#[derive(Clone, Debug)]
struct Req {
    method: String,
    path: String,
    body: String,
}

/// A control server: `/api/settings` answers `settings_status`, everything else 200.
fn stub(settings_status: u16) -> (u16, Arc<Mutex<Vec<Req>>>) {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = l.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    thread::spawn(move || {
        for conn in l.incoming() {
            let Ok(mut c) = conn else { return };
            let Some(r) = read(&mut c) else { continue };
            let code = if r.path == "/api/settings" { settings_status } else { 200 };
            let body = if r.path == "/config/settings.json" {
                json!({ "weatherIconStyle": "soft", "rowHeight": 245 }).to_string()
            } else {
                json!({ "ok": true }).to_string()
            };
            log.lock().unwrap().push(r);
            let head = format!(
                "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = c.write_all(head.as_bytes());
            let _ = c.write_all(body.as_bytes());
            let _ = c.flush();
        }
    });
    (port, seen)
}

fn read(s: &mut TcpStream) -> Option<Req> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    loop {
        let n = s.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..i]).to_string();
            let clen = head
                .lines()
                .find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)))
                .unwrap_or(0);
            while buf.len() < i + 4 + clen {
                let n = s.read(&mut tmp).ok()?;
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
            }
            let mut it = head.lines().next()?.split(' ');
            let method = it.next()?.to_string();
            let path = it.next()?.to_string();
            return Some(Req { method, path, body: String::from_utf8_lossy(&buf[i + 4..]).to_string() });
        }
    }
}

/// Bounded wait for the worker to reach the stub (the same posture as `ctl_lane::settle`); a worker
/// that never dials fails the test rather than hanging the suite.
fn until(seen: &Arc<Mutex<Vec<Req>>>, path: &str) -> Vec<Req> {
    let t0 = Instant::now();
    loop {
        let reqs = seen.lock().unwrap().clone();
        if reqs.iter().any(|r| r.path == path) || t0.elapsed() > Duration::from_secs(3) {
            return reqs;
        }
        thread::sleep(Duration::from_millis(2));
    }
}

fn control(port: u16) -> Control {
    let mut c = Control::open(Some(port), Fresh::default(), NOW).expect("a console over the stub");
    c.settle(2_000);
    c
}

/// `applySettings` paints the new value BEFORE `/api/settings` answers; a refusal reverts it.
#[test]
fn a_refused_settings_patch_reverts_the_optimistic_paint() {
    let (port, seen) = stub(500);
    let mut c = control(port);
    c.tap("nav:display/visual", NOW); // Visual style: reads /config/settings.json
    c.settle(2_000);
    assert_eq!(c.settings.weather_icon_style(), "soft", "the loaded document");

    c.tap("vis:icon:bold", NOW);
    // BEFORE the answer: 1.5.26's `applySettings({weatherIconStyle:"bold"})` already ran.
    assert_eq!(c.settings.weather_icon_style(), "bold", "the patch is painted optimistically");

    c.settle(2_000); // the 500 lands
    assert_eq!(c.settings.weather_icon_style(), "soft", "a refused save reverts to the snapshot");
    assert!(c.msg.contains("500"), "the server's line reaches #ctrlmsg: {:?}", c.msg);
    let reqs = until(&seen, "/api/settings");
    assert!(reqs.iter().any(|r| r.method == "POST" && r.body.contains("bold")), "the write still went out");
}

/// `POST /api/display/off` is submitted BEFORE the close, so the close's lane bump cannot stop it.
#[test]
fn screen_off_is_submitted_before_the_close_and_still_reaches_the_server() {
    let (port, seen) = stub(200);
    let mut c = control(port);
    c.tap("act:screenoff", NOW);
    assert!(c.closed, "`closeCtrl()` follows the submit (`control-system-actions.js:123-125`)");
    let reqs = until(&seen, "/api/display/off");
    let post = reqs.iter().find(|r| r.method == "POST" && r.path == "/api/display/off").expect("the screen-off POST reached the server");
    assert_eq!(post.body, "{}", "the empty object the JS sends");
}
