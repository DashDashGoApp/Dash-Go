#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX67-2 LIVE-LOOP gate — the Default-messages drawer's rows past the first screenful must be
//! REACHABLE: with the drawer open the page grows to hold the whole list, so a wheel to the end lands
//! on the LAST row and a press there posts that row's own toggle.
//!
//! Before FX67 the card body stopped at the 48 px drawer summary (`scene_build::
//! control_content_builtins::card` returned the summary's bottom), so every row past the first
//! screenful sat OUTSIDE the page's scroll range: `max_scroll()` could never reach it and the press
//! found no hit. 1.5.26 lets the list grow the page — `#ctrlbuiltins .builtinlist{max-height:none;
//! overflow:visible}` (`message-forms.css:147`), `.builtinlist-scroll{margin:0 10px 10px}`
//! (`panel-polish.css:39-43`) — measured by the `controlbuiltinsopen` capture (the drawer's own box
//! is 18 420 px tall for the 248-entry catalog, against 48 px closed).
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, RunOpts, StaticScene, run};
use serde_json::Value;
use tiny_skia::Pixmap;

const VP_W: usize = 1920;
const VP_H: usize = 1080;
const T0_EPOCH_MS: i64 = 1_781_050_400_000;

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    snaps: usize,
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { T0_EPOCH_MS + self.t as i64 }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        match self.queue.first().map(|(t, _)| *t) {
            Some(at) if at <= limit => self.t = self.t.max(at),
            _ => {
                std::thread::sleep(std::time::Duration::from_micros(200));
                if limit != u64::MAX {
                    self.t = limit;
                }
                return Vec::new();
            }
        }
        let mut out = Vec::new();
        while self.queue.first().is_some_and(|(t, _)| *t <= self.t) {
            out.push(self.queue.remove(0).1);
        }
        out
    }

    fn present(&mut self, _pm: &Pixmap, _rects: &[[i32; 4]]) {
        self.snaps += 1;
    }
}

fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, InputEvent::PointerDown { button: 1, x, y, t_ms: t }));
    q.push((t + 60, InputEvent::PointerUp { button: 1, x, y, t_ms: t + 60 }));
}

/// The captured dashboard's `span.moon[0]>svg[0]` box → (92, 1018.5).
const MOON: (f64, f64) = (92.0, 1018.5);

fn scene_path() -> String {
    format!("{}/fixtures/visual/scenes/dash_1920x1080.json", env!("CARGO_MANIFEST_DIR"))
}

/// Records `"METHOD PATH BODY"` for every request; answers the console's shell + card reads.
fn stub() -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("loopback stub");
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut c) = conn else { continue };
            let mut raw = Vec::new();
            let mut buf = [0u8; 8192];
            let head = loop {
                let Ok(n) = c.read(&mut buf) else { break String::new() };
                if n == 0 {
                    break String::new();
                }
                raw.extend_from_slice(&buf[..n]);
                if let Some(p) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    break String::from_utf8_lossy(&raw[..p]).to_string();
                }
            };
            if head.is_empty() {
                continue;
            }
            let body = raw.windows(4).position(|w| w == b"\r\n\r\n").map(|p| String::from_utf8_lossy(&raw[p + 4..]).to_string()).unwrap_or_default();
            let mut it = head.lines().next().unwrap_or("").split(' ');
            let method = it.next().unwrap_or("").to_string();
            let path = it.next().unwrap_or("").to_string();
            log.lock().unwrap().push(format!("{method} {path} {body}"));
            let answer = match path.split('?').next().unwrap_or("") {
                "/api/lock/status" => r#"{"enabled":false,"available":true,"timeout":"session","options":[]}"#,
                "/api/status" => r#"{"wifi":{},"profile":"balanced","profileLabel":"Balanced"}"#,
                "/api/compliments" => r#"{"messages":[{"id":1,"text":"Water the seedlings.","origin":"custom","weight":1}],"removedDefaults":[],"defaultsCleared":false}"#,
                _ => "{}",
            }
            .to_string();
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", answer.len(), answer);
            let _ = c.write_all(resp.as_bytes());
        }
    });
    (port, seen)
}

/// One walk of the console's own hit table: `("wheel", n)` is `n` notches down, anything else is a
/// press on that hit. Returns each step's rect and the page's reachable scroll extent at the end.
fn walk(port: u16, steps: &[(&str, usize)]) -> (Vec<[f64; 4]>, f64) {
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::app_route::Session;
    use dashgo_kiosk::render::{load_faces, Replay};
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let mut s = Session::open_control_at("dashboard-control", Some(port), (VP_W as f64, VP_H as f64), "full", Fresh::default(), T0_EPOCH_MS, &mut rp)
        .expect("the console mounts");
    let mut boxes = Vec::new();
    for (tag, n) in steps {
        if *tag == "wheel" {
            for _ in 0..*n {
                s.wheel_control(false, &mut rp);
            }
            boxes.push([0.0; 4]);
            continue;
        }
        let r = s
            .control_build
            .as_ref()
            .expect("painted")
            .hits
            .iter()
            .find(|h| &h.tag == *tag)
            .unwrap_or_else(|| panic!("no `{tag}` hit"))
            .rect;
        boxes.push(r);
        s.tap_control(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, T0_EPOCH_MS, &mut rp);
    }
    let max = s.control_build.as_ref().expect("painted").max_scroll();
    (boxes, max)
}

/// Open the drawer, wheel to the very end, press the LAST row's toggle: the loop must put that row's
/// own `defaults/toggle` body on the wire (its key is the row's normalised text).
#[test]
fn the_last_default_row_is_reachable_and_its_toggle_posts() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let builtins = dashgo_kiosk::data::default_builtins::values();
    let n = builtins.len();
    assert!(n > 40, "the catalog is far taller than one screenful: {n}");
    let last = format!("msg:toggle:{}", n - 1);
    let text = builtins[n - 1].get("text").and_then(Value::as_str).unwrap_or("").to_string();
    // The row's key is `normMsgText(d.text)` (`control-content-osk.js:103,252`).
    let key = text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    assert!(!key.is_empty(), "the last row has a text");
    // One notch is 120 px, so this covers any plausible list height; the page clamps at its end.
    let notches = 400usize;
    let steps: Vec<(&str, usize)> = vec![
        ("tab:content", 0),
        ("sec:content:5", 0),
        // The drawer's summary sits at 1050 px on the unscrolled page — its 48 px box runs past the
        // port's bottom edge, so one notch brings it inside the hit table before it can be pressed
        // (the `controlbuiltins` capture pins exactly that geometry).
        ("wheel", 1),
        ("msg:drawer", 0),
        ("wheel", notches),
        (&last, 0),
    ];
    let (port, seen) = stub();
    let (boxes, max) = walk(port, &steps);
    // The page really does grow: the drawer's list is ~18 000 px, so the reachable extent is far
    // past the 287 px the CLOSED card pins (`control_messages_surface`).
    assert!(max > 10_000.0, "an OPEN drawer gives the page its rows back (max scroll {max})");
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 {
        press(&mut q, 100 + i * 180, MOON.0, MOON.1);
    }
    let mut t = 900;
    for (i, (tag, count)) in steps.iter().enumerate() {
        if *tag == "wheel" {
            for _ in 0..*count {
                q.push((t, InputEvent::Wheel { x: 960.0, y: 600.0, up: false }));
            }
        } else {
            let r = boxes[i];
            press(&mut q, t, r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        }
        t += 400;
    }
    let mut h = FakeHost { t: 0, queue: q, snaps: 0 };
    let mut src = StaticScene::load(&scene_path()).expect("captured dashboard scene");
    let opts = RunOpts { port: Some(port), seconds: Some(30_000), scene: None, png: None, messages: None };
    let _ = run(&mut h, &opts, &mut src, None);
    assert!(h.snaps > 0, "the loop presented frames");
    let log = seen.lock().unwrap().clone();
    let hit = log
        .iter()
        .find(|r| r.starts_with("POST /api/compliments/defaults/toggle "))
        .unwrap_or_else(|| {
            let got: Vec<&str> = log.iter().filter_map(|r| r.split(' ').nth(1)).collect();
            panic!("the last row's toggle never reached the wire; the stub saw {got:?}")
        });
    let body: Value = serde_json::from_str(hit.splitn(3, ' ').nth(2).unwrap_or("{}")).expect("the POST body is JSON");
    assert_eq!(body.get("key").and_then(Value::as_str), Some(key.as_str()), "the pressed row's own key: {body}");
    assert_eq!(body.get("removed").and_then(Value::as_bool), Some(true), "an `Added` row toggles to removed: {body}");
    assert_eq!(body.get("allKeys").and_then(Value::as_array).map(|a| a.len()), Some(n), "`allKeys` carries the whole catalog: {body}");
}
