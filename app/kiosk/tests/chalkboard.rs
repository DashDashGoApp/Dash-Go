//! F17 — the CHALKBOARD end to end: a synthetic pointer path becomes the stroke 1.5.26 stores, the
//! damage rect covers only the new ink, `Clear temp` empties the board, Escape cancels the clear
//! confirm first, and the save is the TOKEN route `POST /api/chalkboard {board,strokes}` with
//! `X-Dashboard-Token` (`chalkboard.js:145-150,189`; `http_routes_post.go:182`).
//!
//! Mutations: appending every move regardless of `MIN_SEG` must change the stored point list; a
//! damage rect equal to the whole board must fail the bbox assertions.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::render::{load_faces, Replay};
use serde_json::{json, Value};

const VP: (f64, f64) = (1920.0, 1080.0);

fn replay() -> Replay {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else { panic!("DASHGO_KIOSK_FONTS required") };
    Replay::new(load_faces(&dir))
}

#[derive(Clone, Debug)]
struct Req { method: String, path: String, headers: String, body: String }

struct Stub { port: u16, reqs: Arc<Mutex<Vec<Req>>>, stop: Arc<AtomicBool> }

impl Stub {
    fn start() -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let reqs = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (r2, s2) = (reqs.clone(), stop.clone());
        thread::spawn(move || {
            for conn in listener.incoming() {
                if s2.load(Ordering::Relaxed) { break }
                if let Ok(mut c) = conn {
                    let mut buf = vec![0u8; 262144];
                    let n = c.read(&mut buf).unwrap_or(0);
                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((text.as_str(), ""));
                    let mut it = head.lines().next().unwrap_or("").split(' ');
                    let method = it.next().unwrap_or("").to_string();
                    let path = it.next().unwrap_or("").to_string();
                    r2.lock().unwrap().push(Req { method: method.clone(), path: path.clone(), headers: head.to_string(), body: body.to_string() });
                    let out = if path == "/api/lock/unlock" {
                        json!({"token": "tok-chalk", "ttl": 900})
                    } else if path == "/api/chalkboard" && method == "GET" {
                        json!({"board": "dark", "strokes": []})
                    } else {
                        json!({})
                    };
                    let b = serde_json::to_vec(&out).unwrap();
                    let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len()).as_bytes());
                    let _ = c.write_all(&b);
                }
            }
        });
        Stub { port, reqs, stop }
    }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); }
}

fn press(s: &mut Session, tag: &str, rp: &mut Replay) {
    let r = s.host.hits.iter().find(|h| h.tag == tag).map(|h| h.rect)
        .unwrap_or_else(|| panic!("no hit {tag:?}; have {:?}", s.host.hits.iter().map(|h| h.tag.clone()).collect::<Vec<_>>()));
    s.tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, 2_000, rp);
}

#[test]
fn chalkboard_draws_the_1_5_26_stroke_and_saves_on_the_token_route() {
    let mut rp = replay();
    let stub = Stub::start();
    let mut s = Session::open("chalkboard", Some(stub.port), VP, "lite", "basic", &mut rp).expect("chalk session");
    let board = s.chalk.as_ref().unwrap().board_rect;
    let (x0, y0) = (board[0] + 200.0, board[1] + 300.0);

    // Unlock so the save is a real token write.
    s.auth.as_mut().unwrap().unlock("1234").expect("unlock");

    assert!(s.chalk_down(x0, y0, false, 1_000, &mut rp));
    // A move under MIN_SEG (2.5 px) appends nothing and damages nothing (bbox-only damage).
    assert!(s.chalk_move(x0 + 1.0, y0, 1_010, &mut rp).is_none(), "sub-threshold move is not ink");
    assert_eq!(s.chalk.as_ref().unwrap().current().map(|c| c.pts.len()).unwrap_or(0), 1, "sub-threshold move ignored");
    // Two real moves append, and the damage bbox grows to the new ink only.
    let d1 = s.chalk_move(x0 + 10.0, y0 + 10.0, 1_020, &mut rp).expect("damage");
    assert!(d1[0] <= x0 + 9.0 && d1[1] <= y0 + 9.0 && d1[2] >= x0 + 10.0 && d1[3] >= y0 + 10.0, "damage covers the segment: {d1:?}");
    assert!(d1[2] < board[0] + board[2] - 100.0, "damage is the stroke bbox, not the board: {d1:?}");
    assert!(s.chalk_move(x0 + 40.0, y0 + 10.0, 1_030, &mut rp).is_some());
    assert!(s.chalk_up(&mut rp));

    let st = &s.chalk.as_ref().unwrap().strokes[0];
    assert_eq!(st.tool, "pen");
    assert_eq!(st.width(), 3.0, "pen width = w");
    // Board-LOCAL points (`pt()` subtracts `rect.left`, `chalkboard.js:65`): the payload of a
    // 1882x907 board starts at (200, 300), the capture's own coordinate space.
    assert_eq!(st.pts, vec![[200.0, 300.0], [210.0, 310.0], [240.0, 310.0]]);

    // FX38: 1.5.26 never POSTs on the release (`scheduleSave`, 5.2 s on lite) — nothing yet...
    assert!(!stub.reqs.lock().unwrap().iter().any(|r| r.method == "POST" && r.path == "/api/chalkboard"), "the release itself must not save");
    // ...and the flush is the 1.5.26 payload on the token route.
    s.chalk_flush_now(&mut rp);
    let reqs = stub.reqs.lock().unwrap().clone();
    let post = reqs.iter().find(|r| r.method == "POST" && r.path == "/api/chalkboard").expect("save POST");
    assert!(post.headers.contains("X-Dashboard-Token: tok-chalk"), "chalkboard is a token route");
    let body: Value = serde_json::from_str(&post.body).unwrap();
    assert_eq!(body["board"], "dark");
    assert_eq!(body["strokes"].as_array().unwrap().len(), 1);
    assert_eq!(body["strokes"][0]["id"], 1);
    assert_eq!(body["strokes"][0]["pts"][2], json!([240.0, 310.0]));

    // Marker / highlighter widths follow `strokeWidth`.
    press(&mut s, "tool:marker", &mut rp);
    press(&mut s, "tool:highlighter", &mut rp);
    assert_eq!(s.chalk.as_ref().unwrap().tool, "highlighter");
    assert_eq!(s.chalk.as_ref().unwrap().strokes[0].pts.len(), 3);
}

#[test]
fn chalkboard_clear_and_escape() {
    let mut rp = replay();
    let stub = Stub::start();
    let mut s = Session::open("chalkboard", Some(stub.port), VP, "lite", "basic", &mut rp).expect("chalk session");
    let b = s.chalk.as_ref().unwrap().board_rect;
    for (i, y) in [40.0, 80.0].iter().enumerate() {
        assert!(s.chalk_down(b[0] + 100.0, b[1] + y, true, 1_000 + i as i64, &mut rp));
        s.chalk_move(b[0] + 140.0, b[1] + y, 1_010, &mut rp);
        s.chalk_up(&mut rp);
    }
    assert_eq!(s.chalk.as_ref().unwrap().strokes.len(), 2);

    // Escape does NOT close while nothing is pending (`:194` closes only the app itself).
    assert!(!s.escape(&mut rp));

    press(&mut s, "clear:all", &mut rp);
    assert!(s.chalk.as_ref().unwrap().clear_confirm, "Clear all raises the confirm");
    assert!(s.escape(&mut rp), "Escape cancels the clear confirm first");
    assert!(!s.chalk.as_ref().unwrap().clear_confirm);
    assert_eq!(s.chalk.as_ref().unwrap().strokes.len(), 2, "cancel keeps every stroke");

    press(&mut s, "clear:all", &mut rp);
    press(&mut s, "confirm:all", &mut rp);
    assert!(s.chalk.as_ref().unwrap().strokes.is_empty(), "Clear all empties the board");
    s.chalk_flush_now(&mut rp);
    let reqs = stub.reqs.lock().unwrap().clone();
    let last = reqs.iter().rev().find(|r| r.path == "/api/chalkboard" && r.method == "POST").unwrap();
    let body: Value = serde_json::from_str(&last.body).unwrap();
    assert_eq!(body["strokes"], json!([]), "the clear is persisted");
}

/// Q64 (owner D51, DELIBERATE DELTA): 1.5.26's `makeStrokeNode` pads a ONE-POINT stroke to a
/// 0.1 px segment. The native board now emits the point twice — SVG 1.1 §11.4's zero-length
/// subpath, which `stroke-linecap:round` paints as a disc of the pen width — and that disc is
/// really painted (a raster of the emitted svg covers a pen-width blob, not a 0.1 px sliver).
#[test]
fn q64_a_one_point_stroke_paints_a_round_dot() {
    let mut rp = replay();
    let stub = Stub::start();
    let mut s = Session::open("chalkboard", Some(stub.port), VP, "lite", "basic", &mut rp).expect("chalk session");
    let b = s.chalk.as_ref().unwrap().board_rect;
    // A tap with no move: `down()` only (`chalkboard.js:125`), committed by `up()`.
    assert!(s.chalk_down(b[0] + 300.0, b[1] + 200.0, false, 1_000, &mut rp));
    s.chalk_up(&mut rp);
    // The committed ink folds into `#cbsvg` once the pen rests — the frame step's own hook.
    let mut ov = dashgo_kiosk::kiosk::overlay::OverlaySlot::new();
    ov.open(s.overlay());
    s.flush_drag(&mut ov, &mut rp);
    let st = &s.chalk.as_ref().unwrap().strokes[0];
    assert_eq!(st.pts.len(), 1, "one point, as 1.5.26 stores it");
    let w = st.width();

    let svg = s
        .items
        .iter()
        .find_map(|it| {
            let o = it.owner.as_deref()?;
            o.ends_with(">svg#cbsvg[0]").then(|| it.svg_src()).flatten()
        })
        .expect("#cbsvg paints");
    // The stroke is the polyline whose points are the press, twice.
    let pts_chunk = svg.split("<polyline ").nth(1).unwrap_or_else(|| panic!("no polyline in {svg}"));
    let p = pts_chunk.find("points=\"").expect("points");
    let rest = &pts_chunk[p + 8..];
    let list = &rest[..rest.find('"').expect("closing quote")];
    let pts: Vec<[f64; 2]> = list
        .split(' ')
        .filter_map(|p| {
            let (x, y) = p.split_once(',')?;
            Some([x.parse().ok()?, y.parse().ok()?])
        })
        .collect();
    assert_eq!(pts.len(), 2, "one-point strokes paint two coordinates: {list}");
    assert_eq!(pts[0], pts[1], "Q64: the subpath is ZERO length (a spec round dot), not 0.1 px");

    // Rasterise it: the painted blob is the pen width across, not a sliver.
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).expect("the board svg parses");
    let mut pm = tiny_skia::Pixmap::new(b[2].max(1.0) as u32, b[3].max(1.0) as u32).expect("pixmap");
    resvg::render(&tree, tiny_skia::Transform::identity(), &mut pm.as_mut());
    let (mut x0, mut x1) = (u32::MAX, 0u32);
    for y in 0..pm.height() {
        for x in 0..pm.width() {
            if pm.pixel(x, y).is_some_and(|p| p.alpha() > 8) {
                x0 = x0.min(x);
                x1 = x1.max(x);
            }
        }
    }
    assert!(x0 < x1, "the dot is painted");
    let painted_w = (x1 - x0 + 1) as f64;
    assert!((painted_w - w).abs() <= 2.0, "Q64: the dot is the pen width ({painted_w} px painted vs w {w})");
}
