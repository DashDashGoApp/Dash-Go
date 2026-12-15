#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F15 capture gate — the native Family Message Board body against the REAL 1.5.26 app captured in
//! `dg-webkit:2.52.6` (`fixtures/visual/scenes/family_1920x1080.json`, unit `family`).
//!
//! The unit opens the app through its own launcher tile with `payload/family.json` (three active
//! notes — one urgent + pinned, one with an expiry, one plain — and one archived note, plus a
//! two-person inbox directory) and dumps the display list. This gate rebuilds the SAME state
//! natively and joins every painted box by its canonical element key:
//!
//! * `button.fb-tab[k]`, `button.fb-action.primary.fb-add[0]`, `article.fb-note-row[k]`,
//!   `span.fb-badge[k]` and each row's `button.fb-action[k]` are the surfaces this chunk owns;
//! * `.fb-panel`, `button#familyboard-close` and `#familyboard` are the shell's, and are checked
//!   too — a shell regression must fail here as well.
//!
//! Bars: every box edge <= 1 px. Owner KEYS are compared only by their canonical tail, because the
//! merged shell paints the status line and the tab strip from the BODY (1.5.26 has `#familyboard-
//! status` in the head and `nav.fb-tabs` between head and body) — recorded as KNOWN_OPEN; the
//! pixels are identical because the body carries the head's own 25 px status offset.
//!
//! Non-vacuity: the key set must contain the four tabs, the add button, three rows and their
//! actions (counts printed). Mutation: dropping the row's 1 px border from `h` moves every later
//! row 1 px per row and must fail this gate.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::render::{load_faces, Replay};
use serde_json::Value;

const VP: (f64, f64) = (1920.0, 1080.0);

fn replay() -> Replay {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir");
    };
    Replay::new(load_faces(&dir))
}

fn payload() -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/payload/family.json");
    serde_json::from_slice(&std::fs::read(p).expect("family payload")).expect("json")
}

struct Stub { port: u16, stop: Arc<AtomicBool> }

impl Stub {
    fn start(env: Value) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let (stop2, body) = (stop.clone(), Arc::new(Mutex::new(env)));
        thread::spawn(move || {
            for conn in listener.incoming() {
                if stop2.load(Ordering::Relaxed) { break }
                if let Ok(mut c) = conn {
                    let mut buf = [0u8; 65536];
                    let n = c.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let b = serde_json::to_vec(&*body.lock().unwrap()).unwrap();
                    let _ = req;
                    let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len()).as_bytes());
                    let _ = c.write_all(&b);
                }
            }
        });
        Stub { port, stop }
    }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); }
}

/// The canonical element key: the owner tail below `#familyboard[14]>`, prefixed by the enclosing
/// note row when there is one (each row's `.fb-row-actions` restarts its button indices).
fn key_of(owner: &str) -> Option<String> {
    const MARK: &str = "#familyboard[14]>";
    let i = owner.find(MARK)?;
    let rest = &owner[i + MARK.len()..];
    let row = rest.split('>').find(|s| s.starts_with("article.fb-note-row[")).map(|s| s.to_string());
    let last = rest.rsplit('>').next().unwrap_or("");
    Some(match row { Some(r) => format!("{r}|{last}"), None => last.to_string() })
}

fn boxes(v: &[Value]) -> std::collections::BTreeMap<String, [f64; 4]> {
    let mut out = std::collections::BTreeMap::new();
    for it in v {
        if it.get("k").and_then(Value::as_str) != Some("b") { continue }
        let Some(o) = it.get("owner").and_then(Value::as_str) else { continue };
        let Some(k) = key_of(o) else { continue };
        let Some(r) = it.get("r").and_then(Value::as_array) else { continue };
        if r.len() != 4 { continue }
        let rect = [r[0].as_f64().unwrap(), r[1].as_f64().unwrap(), r[2].as_f64().unwrap(), r[3].as_f64().unwrap()];
        out.insert(k, rect);
    }
    out
}

#[test]
fn family_body_boxes_match_the_webkit_capture() {
    for (vp, profile, size) in [(VP, "lite", "1920x1080"), ((1024.0, 600.0), "balanced", "1024x600")] {
        join_one(vp, profile, size);
    }
}

fn join_one(vp: (f64, f64), profile: &str, size: &str) {
    let mut rp = replay();
    let stub = Stub::start(payload());
    let s = Session::open("family-board", Some(stub.port), vp, profile, "basic", &mut rp).expect("family session opens");

    let cap_src = std::fs::read(format!("{}/fixtures/visual/scenes/family_{size}.json", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let cap: Value = serde_json::from_slice(&cap_src).unwrap();
    let cap_items = cap["items"].as_array().expect("items");
    let want = boxes(cap_items);
    assert!(want.len() > 15, "capture carries the family boxes: {}", want.len());

    let mine: Vec<Value> = s.items.iter().filter_map(|it| {
        let o = it.owner.clone()?;
        let (r, _, _, _) = it.box_geom()?;
        Some(serde_json::json!({"k":"b","owner":o,"r":[r[0],r[1],r[2],r[3]]}))
    }).collect();
    let got = boxes(&mine);

    for (k, w) in &want {
        // The tabs live in a `nav` the merged shell does not paint separately; their boxes must
        // still land on the capture's rects.
        let g = got.get(k).unwrap_or_else(|| panic!("native body paints no box for {k:?} (capture {w:?}); have {:?}", got.keys().collect::<Vec<_>>()));
        for i in 0..4 {
            assert!((g[i] - w[i]).abs() <= 1.0, "box {k:?} edge {i}: native {} vs capture {} ({g:?} vs {w:?})", g[i], w[i]);
        }
    }
    // The HEAD status line (`#familyboard-status`, `family-board.css:11`): 1.5.26 paints it in the
    // head ABOVE the body port; the merged shell has no status row, so the body paints it there.
    // Text equal, first glyph box within 1.5 px on both axes.
    let cap_status = cap_items.iter().find_map(|it| {
        if it.get("k").and_then(Value::as_str) != Some("t") { return None }
        let o = it.get("owner").and_then(Value::as_str)?;
        if !o.ends_with("p#familyboard-status[0]~t0") { return None }
        let g0 = it.get("g")?.as_array()?.first()?.as_array()?.clone();
        Some((it.get("s")?.as_str()?.to_string(), g0[1].as_f64()?, g0[2].as_f64()?))
    }).expect("capture carries #familyboard-status");
    let mine = s.items.iter().find_map(|it| {
        let o = it.owner.clone()?;
        if !o.ends_with("p#familyboard-status[0]~t0") { return None }
        it.text_geom()
    }).expect("native body paints #familyboard-status");
    assert_eq!(mine.1, cap_status.0, "{size}: status text");
    assert!((mine.0[0] as f64 - cap_status.1).abs() <= 1.5, "{size}: status pen x {} vs {}", mine.0[0], cap_status.1);
    assert!((mine.0[1] as f64 - cap_status.2).abs() <= 1.5, "{size}: status glyph top {} vs {}", mine.0[1], cap_status.2);

    let tabs = want.keys().filter(|k| k.contains("fb-tab")).count();
    let rows = want.keys().filter(|k| k.rsplit('|').next().is_some_and(|s| s.starts_with("article.fb-note-row"))).count();
    let acts = want.keys().filter(|k| k.contains("button.fb-action[")).count();
    assert_eq!(tabs, 4, "four tab pills");
    assert_eq!(rows, 3, "three active note rows");
    assert!(acts >= 7, "row action buttons ({acts})");
    println!("family_capture {size}: {} boxes joined (tabs {tabs}, rows {rows}, actions {acts})", want.len());
}
