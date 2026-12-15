//! FX26f — the frame step's APP-PANEL repaint band, on the glass.
//!
//! `frame_step::step`'s app tick (`app_route::tick_open`, the Chore Wheel's spin tween) repaints the
//! open app's panel: `OverlaySlot::rect()` is the panel's `[x, y, w, h]` (`overlay.rs:95-100`), and
//! `regions::rect_damage` takes `[x0, y0, x1, y1]` (`regions.rs:186`). Passing the first through as
//! the second damages a WRONG-BUT-PLAUSIBLE box — a rect-only check ("some damage was presented")
//! passes, and the missing right/bottom part of the panel keeps stale pixels that no other frame
//! repairs while the tween runs.
//!
//! This gate is pixel-shaped: it drives the REAL `frame_step::step` over a live console-less app
//! (the wheel spin rebuilds the app every 33 ms), takes the damage the step asked for, and demands
//! that a `Replay::repaint(new, damage)` over it is BYTE-IDENTICAL to a full paint of the new scene.
//! Mutation (flip the call site back to `[x, y, w, h]`): the band assert fails, and so does the pixel
//! compare — the wheel's right-hand arc lies past the wrong band's right edge.
mod common;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use dashgo_kiosk::data::chores_api::{self, State};
use dashgo_kiosk::data::idletype::IdleType;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::frame_step;
use dashgo_kiosk::kiosk::idle_return::IdleReturn;
use dashgo_kiosk::kiosk::overlay::OverlaySlot;
use dashgo_kiosk::kiosk::regions::Region;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use serde_json::{json, Value};

const VP: (f64, f64) = (1920.0, 1080.0);
const TODAY: &str = "2026-11-19";

fn replay() -> Replay {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the kiosk font directory");
    };
    Replay::new(load_faces(&dir))
}

fn household() -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/payload/chore.json");
    let v: Value = serde_json::from_slice(&std::fs::read(p).expect("chore payload")).expect("json");
    v["state"].clone()
}

/// Minimal loopback control server: the wheel's `GET`/`POST /api/chore-wheel` and `{}` elsewhere.
struct Stub { port: u16 }

fn stub() -> Stub {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for c in l.incoming() {
            let Ok(mut c) = c else { continue };
            let Some((method, path, body)) = read(&mut c) else { continue };
            let out = route(&method, &path, &body);
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", out.len());
            let _ = c.write_all(head.as_bytes()).and_then(|()| c.write_all(out.as_bytes()));
        }
    });
    Stub { port }
}

fn read(c: &mut TcpStream) -> Option<(String, String, String)> {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = c.read(&mut buf).ok()?;
        if n == 0 { break }
        raw.extend_from_slice(&buf[..n]);
        if let Some(p) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&raw[..p]).to_string();
            let len: usize = head.lines()
                .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0)))
                .unwrap_or(0);
            while raw.len() < p + 4 + len {
                let n = c.read(&mut buf).ok()?;
                if n == 0 { break }
                raw.extend_from_slice(&buf[..n]);
            }
            let mut line = head.lines().next().unwrap_or("").split(' ');
            let method = line.next().unwrap_or("").to_string();
            let path = line.next().unwrap_or("").to_string();
            let body = String::from_utf8_lossy(&raw[p + 4..]).to_string();
            return Some((method, path, body));
        }
    }
    None
}

fn route(method: &str, path: &str, body: &str) -> String {
    let path = path.split('?').next().unwrap_or("");
    if path == chores_api::PATH {
        return match method {
            "GET" => household().to_string(),
            _ => State::normalize(&serde_json::from_str(body).unwrap_or(Value::Null)).to_value().to_string(),
        };
    }
    match path {
        "/api/lock/status" => r#"{"enabled":false,"available":true,"timeout":"session","options":[]}"#.into(),
        "/api/status" => r#"{"wifi":{},"profile":"balanced","profileLabel":"Balanced"}"#.into(),
        _ => "{}".into(),
    }
}

/// Open the wheel and press its spin control: the tween then rebuilds the app on every tick.
fn spinning(port: u16, rp: &mut Replay) -> Session {
    let mut s = Session::open_wheel("chore-wheel", Some(port), VP, "balanced", TODAY, rp).expect("the wheel mounts");
    let body = s.wheel_body.as_ref().expect("painted").clone();
    let spin = body.primary.iter().find(|(n, _)| *n == "spin-next").expect("a spin control").1;
    s.tap(spin[0] + 4.0, spin[1] + 4.0, 5_000, rp);
    assert!(s.wheel.as_ref().and_then(|w| w.spin.as_ref()).is_some(), "the spin is armed");
    s
}

/// The panel's `[x0, y0, x1, y1]` — the ONLY pixels an app-panel repaint may touch.
fn panel_band(panel: [f64; 4]) -> [i32; 4] {
    [panel[0] as i32, panel[1] as i32, (panel[0] + panel[2]) as i32, (panel[1] + panel[3]) as i32]
}

#[test]
fn the_spin_ticks_app_panel_band() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() { eprintln!("SKIP: no fonts"); return }
    let port = stub().port;
    let mut rp = replay();
    let mut app = Some(spinning(port, &mut rp));
    let panel = app.as_ref().unwrap().host.panel;
    let band = panel_band(panel);
    let mut ov = OverlaySlot::new();
    ov.open(app.as_ref().unwrap().overlay());
    let base = Scene::from_json(&json!({"bodyBg": "rgb(10,10,13)", "items": []}));
    let old = base.with_items(app.as_ref().unwrap().items.clone());
    let mut idle = IdleReturn::new(&base, &[] as &[Region]);
    let cfg = IdleType::default();
    let mut away = false;
    // One step inside the tween: `tick_open` samples the spin, rebuilds the app, and re-opens the
    // slot — the panel repaint is this step's damage.
    let out = frame_step::step(frame_step::Step {
        now: 5_100, regs: &mut [], scene: &base, idle: &mut idle, cfg: &cfg, suspended: false,
        painted: &[], vp: [VP.0 as i32, VP.1 as i32], away: &mut away, app: &mut app, ov: &mut ov,
        rp: &mut rp, now_ms: 5_100, table: None,
    });
    assert_eq!(out.damage, vec![band],
        "an app-panel repaint damages the panel box [x0,y0,x1,y1] = {band:?}, got {:?}", out.damage);
    // ...and those pixels are the whole story: repainting ONLY that band must equal a full paint.
    let new = base.with_items(app.as_ref().unwrap().items.clone());
    let mut a = replay();
    a.paint(&old);
    let mut b = replay();
    b.paint(&new);
    assert!(a.pm.data() != b.pm.data(), "the tween must actually change the panel's pixels");
    a.repaint(&new, &out.damage);
    let diff = a.pm.data().iter().zip(b.pm.data()).filter(|(x, y)| x != y).count();
    assert_eq!(diff, 0, "the panel band repaint must be byte-identical to the full repaint ({diff} bytes differ)");
}
