//! A loopback control server answering from `fixtures/control_routes.json` (synthetic values only),
//! and the helpers that open the console on it and press what it painted.
#![allow(dead_code)]
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::render::{load_faces, Replay};
use serde_json::Value;

pub const NOW: i64 = 1_797_000_000_000;

pub fn replay() -> Replay {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must point at the device font dir");
    Replay::new(load_faces(&dir))
}

#[derive(Debug, Clone)]
pub struct Req {
    pub method: String,
    pub path: String,
    pub body: String,
    pub token: String,
}

pub struct Stub {
    pub port: u16,
    reqs: Arc<Mutex<Vec<Req>>>,
}

impl Stub {
    pub fn start() -> Stub {
        Stub::with(|_| {})
    }

    /// `edit` changes the routes before the server starts.
    pub fn with(edit: impl FnOnce(&mut Value)) -> Stub {
        let mut routes: Value = serde_json::from_str(include_str!("../fixtures/control_routes.json")).expect("routes");
        edit(&mut routes);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let reqs = Arc::new(Mutex::new(Vec::new()));
        let log = reqs.clone();
        std::thread::spawn(move || {
            for c in listener.incoming().flatten() {
                handle(c, &routes, &log);
            }
        });
        Stub { port, reqs }
    }

    /// The writes sent so far: `(path, body)`.
    pub fn posts(&self) -> Vec<(String, String)> {
        self.reqs.lock().unwrap().iter().filter(|r| r.method == "POST").map(|r| (r.path.clone(), r.body.clone())).collect()
    }

    /// Everything sent so far, in order.
    pub fn all(&self) -> Vec<Req> {
        self.reqs.lock().unwrap().clone()
    }

    /// Reads with no route in the fixture: a page asking for something the stub does not know.
    pub fn gets(&self) -> Vec<String> {
        self.reqs.lock().unwrap().iter().filter(|r| r.method == "GET").map(|r| r.path.clone()).collect()
    }
}

fn read_request(c: &mut TcpStream) -> Option<Req> {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = c.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        raw.extend_from_slice(&buf[..n]);
        if let Some(p) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&raw[..p]).to_string();
            let len: usize = head
                .lines()
                .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0)))
                .unwrap_or(0);
            while raw.len() < p + 4 + len {
                let n = c.read(&mut buf).ok()?;
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
            }
            let body = String::from_utf8_lossy(&raw[p + 4..]).to_string();
            let mut line = head.lines().next().unwrap_or("").split(' ');
            let method = line.next().unwrap_or("").to_string();
            let path = line.next().unwrap_or("").to_string();
            let token = head
                .lines()
                .find_map(|l| l.strip_prefix("X-Dashboard-Token:").map(|v| v.trim().to_string()))
                .unwrap_or_default();
            return Some(Req { method, path, body, token });
        }
    }
}

fn handle(mut c: TcpStream, routes: &Value, log: &Arc<Mutex<Vec<Req>>>) {
    let Some(req) = read_request(&mut c) else { return };
    let key = req.path.split('?').next().unwrap_or("").to_string();
    let (code, body) = match (req.method.as_str(), routes.get(&key)) {
        ("GET", Some(v)) => ("200 OK", v.to_string()),
        // `"POST /path"` in the routes answers a write with something other than a plain ok.
        ("POST", _) => ("200 OK", routes.get(format!("POST {key}")).map_or(r#"{"ok":true}"#.to_string(), |v| v.to_string())),
        _ => ("404 Not Found", r#"{"error":"unknown control endpoint"}"#.to_string()),
    };
    log.lock().unwrap().push(req);
    let head = format!("HTTP/1.1 {code}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    let _ = c.write_all(head.as_bytes()).and_then(|()| c.write_all(body.as_bytes()));
}

pub fn open(stub: &Stub, vp: (f64, f64), rp: &mut Replay) -> Session {
    let fresh = Fresh { cal_ok_ms: Some(NOW - 120_000), wx_ok_ms: Some(NOW - 480_000), events: 42, boot_ms: Some(NOW - 3 * 86_400_000) };
    let mut s = Session::open_control_at("dashboard-control", Some(stub.port), vp, "balanced", fresh, NOW, rp).expect("the console mounts");
    s.settle_ctl(2_000, rp);
    s
}

/// Press the painted control carrying `tag`, scrolling the page to it first when it is off screen.
pub fn tap_tag(s: &mut Session, rp: &mut Replay, tag: &str) {
    tap_tag_at(s, rp, tag, NOW);
}

pub fn tap_tag_at(s: &mut Session, rp: &mut Replay, tag: &str, now: i64) {
    for _ in 0..200 {
        let cb = s.control_build.as_ref().expect("built");
        if let Some(h) = cb.hits.iter().find(|h| h.tag == tag) {
            let (x, y) = (h.rect[0] + h.rect[2] / 2.0, h.rect[1] + h.rect[3] / 2.0);
            // Behind the keyboard: nobody can press it until the keyboard is put away.
            let hide = cb.hits.iter().rfind(|k| k.tag == "osk:key:hide").map(|k| k.rect);
            let covered = cb.hits.iter().rfind(|k| k.tag == "osk:panel").is_some_and(|k| k.within(x, y));
            if let (true, false, Some(r)) = (covered, tag.starts_with("osk:"), hide) {
                s.tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, now, rp);
                continue;
            }
            s.tap(x, y, now, rp);
            s.settle_ctl(2_000, rp);
            return;
        }
        if !s.wheel_control(false, rp) {
            break;
        }
    }
    let have: Vec<_> = s.control_build.as_ref().unwrap().hits.iter().map(|h| h.tag.clone()).collect();
    panic!("no control tagged {tag}; on screen: {have:?}");
}

/// Paint the session and write it to `$CX_SHOTS/<name>.png`.
pub fn shot(s: &Session, rp: &mut Replay, vp: (f64, f64), name: &str) {
    let Ok(dir) = std::env::var("CX_SHOTS") else { return };
    let base = serde_json::json!({ "viewport": { "w": vp.0, "h": vp.1 }, "items": [] });
    rp.paint(&dashgo_kiosk::render::Scene::from_json(&base).with_items(s.items.clone()));
    rp.pm.save_png(std::path::Path::new(&dir).join(format!("{name}.png"))).expect("png");
}
