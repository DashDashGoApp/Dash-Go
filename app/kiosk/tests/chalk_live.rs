//! F17 — the LIVE DRAG: a synthetic X11 pointer/touch stream through the SAME seam the frame loop
//! calls (`kiosk::app_input::pointer` → `frame_events::app_pointer`) becomes a stroke the 1.5.26
//! model stores, with BBOX-ONLY damage per move and a token save on release
//! (`chalkboard.js:84-90,125-127,189`).
//!
//! Non-vacuity: the stream carries a sub-threshold move (must append nothing and damage nothing) and
//! two real moves (each must append and damage only its own segment). Mutations: whole-board damage
//! would fail the bbox/area assertions; dropping the seam (feeding the events nowhere) leaves zero
//! strokes.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::app_input;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::frame_events;
use dashgo_kiosk::kiosk::overlay::OverlaySlot;
use dashgo_kiosk::render::{load_faces, Replay};

const VP: (f64, f64) = (1920.0, 1080.0);

fn replay() -> Replay {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else { panic!("DASHGO_KIOSK_FONTS required") };
    Replay::new(load_faces(&dir))
}

struct Stub { port: u16, reqs: Arc<Mutex<Vec<(String, String)>>>, stop: Arc<AtomicBool> }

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
                    r2.lock().unwrap().push((format!("{method} {path}"), format!("{head}\n{body}")));
                    let out = if path == "/api/lock/unlock" { serde_json::json!({"token": "tok-chalk", "ttl": 900}) }
                        else if path == "/api/chalkboard" && method == "GET" { serde_json::json!({"board": "dark", "strokes": []}) }
                        else { serde_json::json!({}) };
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

fn open(stub: &Stub, rp: &mut Replay) -> Session {
    let s = Session::open("chalkboard", Some(stub.port), VP, "lite", "basic", rp).expect("chalk session");
    s
}

/// The stroke the native build paints for the in-flight drawing (`svg#cbsvg` points).
/// FX38: the stroke in flight is PAINTED as `#cblive` segment items (1.5.26 draws it on the
/// `#cblive` canvas): the dot's centre, then each segment's end, in board coordinates.
fn live_points(s: &Session) -> Vec<[f64; 2]> {
    let attr = |svg: &str, k: &str| -> Option<f64> {
        let p = svg.find(&format!(" {k}=\""))? + k.len() + 3;
        svg[p..].split('"').next()?.parse().ok()
    };
    s.items.iter().filter(|it| it.owner.as_deref().is_some_and(|o| o.contains("canvas#cblive") && o.contains("~live")))
        .filter_map(|it| it.svg_src().map(str::to_string))
        .filter_map(|v| if v.contains("<circle") { Some([attr(&v, "cx")?, attr(&v, "cy")?]) } else { Some([attr(&v, "x2")?, attr(&v, "y2")?]) })
        .collect()
}

#[test]
fn a_pointer_drag_draws_live_with_bbox_only_damage_and_saves_on_release() {
    let mut rp = replay();
    let stub = Stub::start();
    let mut s = open(&stub, &mut rp);
    s.auth.as_mut().unwrap().unlock("1234").expect("unlock");
    let b = s.chalk.as_ref().unwrap().board_rect;
    let mut ov = OverlaySlot::new();
    ov.open(s.overlay());
    let mut app = Some(s);
    let (x, y) = (b[0] + 200.0, b[1] + 300.0);

    let steps: Vec<InputEvent> = vec![
        InputEvent::PointerDown { button: 1, x, y, t_ms: 1_000 },
        InputEvent::PointerMove { button: 0, x: x + 1.0, y, t_ms: 1_008 },      // < MIN_SEG
        InputEvent::PointerMove { button: 0, x: x + 10.0, y: y + 10.0, t_ms: 1_016 },
        InputEvent::PointerMove { button: 0, x: x + 40.0, y: y + 10.0, t_ms: 1_032 },
        InputEvent::PointerUp { button: 1, x: x + 40.0, y: y + 10.0, t_ms: 1_040 },
    ];
    let stamp0 = ov.stamp();
    // 1. press: consumed (a drag opened), no damage yet
    let d = app_input::pointer(&steps[0], &mut ov, &mut app, &mut rp).expect("press is the app's");
    assert!(d.is_empty(), "a press damages nothing");
    assert_ne!(ov.stamp(), stamp0, "the slot repainted the opened stroke");
    let stamp1 = ov.stamp();
    assert_eq!(app.as_ref().unwrap().chalk.as_ref().unwrap().current().map(|c| c.pts.len()), Some(1));
    // 2. sub-threshold move: NOT consumed, no point, no ink
    assert!(app_input::pointer(&steps[1], &mut ov, &mut app, &mut rp).is_none(), "sub-threshold move is not a drag step");
    assert_eq!(app.as_ref().unwrap().chalk.as_ref().unwrap().current().unwrap().pts.len(), 1);
    // 3. a real move: one point, damage = the new segment's bbox, and the ink is IN the built svg
    let d1 = app_input::pointer(&steps[2], &mut ov, &mut app, &mut rp).expect("move").pop().unwrap();
    assert!(d1[0] <= x + 9.0 && d1[1] <= y + 9.0 && d1[2] >= x + 10.0 && d1[3] >= y + 10.0, "damage covers the segment {d1:?}");
    let area = (d1[2] - d1[0]) * (d1[3] - d1[1]);
    assert!(area < b[2] * b[3] * 0.01, "damage is the stroke bbox ({area:.0} px²), not the board");
    assert!(d1[2] < b[0] + b[2] - 100.0, "damage does not reach the board edge: {d1:?}");
    // FX15 (2): a MOVE is an in-place item swap — the surface's generation must NOT move, or the
    // loop would take the whole-frame damage path for one segment.
    assert_eq!(ov.stamp(), stamp1, "a drag step must not re-open the surface (that is a full-frame damage)");
    assert!(app_input::drag_flush(app.as_mut().unwrap(), &mut ov, &mut rp), "the frame step flushes the parked build");
    let live = live_points(app.as_ref().unwrap());
    assert_eq!(live, vec![[200.0, 300.0], [210.0, 310.0]], "the live stroke is painted in BOARD coordinates");
    // 4. the second move grows the ink and its damage
    let d2 = app_input::pointer(&steps[3], &mut ov, &mut app, &mut rp).expect("move").pop().unwrap();
    assert!(d2[2] >= x + 40.0, "second segment damage {d2:?}");
    assert!(app_input::drag_flush(app.as_mut().unwrap(), &mut ov, &mut rp), "the second frame flushes its own build");
    assert_eq!(live_points(app.as_ref().unwrap()).len(), 3);
    // 5. release: committed, simplified (4 pts < 5 → untouched), saved through the token route
    let d3 = app_input::pointer(&steps[4], &mut ov, &mut app, &mut rp).expect("release");
    // FX38: the release is an in-place swap — the loop's display-list diff damages exactly what
    // changed (the stroke's own items + the status run), never the whole panel.
    assert!(d3.is_empty(), "the release names no whole-panel damage: {d3:?}");
    assert_eq!(ov.stamp(), stamp1, "the release does not re-open the surface");
    assert!(!stub.reqs.lock().unwrap().iter().any(|(l, _)| l == "POST /api/chalkboard"), "no POST on the release (scheduleSave)");
    app.as_mut().unwrap().chalk_flush_now(&mut rp);
    let rp_now = &app.as_ref().unwrap();
    assert!(rp_now.chalk.as_ref().unwrap().current().is_none(), "no stroke in flight");
    assert_eq!(rp_now.chalk.as_ref().unwrap().strokes.len(), 1);
    assert_eq!(rp_now.chalk.as_ref().unwrap().status, "Saved");
    let reqs = stub.reqs.lock().unwrap().clone();
    let (_, post) = reqs.iter().find(|(l, _)| l == "POST /api/chalkboard").expect("save POST");
    assert!(post.contains("X-Dashboard-Token: tok-chalk"), "chalkboard saves through the dashboard token");
    assert!(post.contains("\"pts\":[[200.0,300.0],[210.0,310.0],[240.0,310.0]]"), "board-local payload: {post}");
}

#[test]
fn a_touch_drag_uses_the_touch_threshold_and_the_frame_seam() {
    let mut rp = replay();
    let stub = Stub::start();
    let s = open(&stub, &mut rp);
    let b = s.chalk.as_ref().unwrap().board_rect;
    let mut ov = OverlaySlot::new();
    ov.open(s.overlay());
    let mut app = Some(s);
    let (x, y) = (b[0] + 300.0, b[1] + 400.0);
    let vp = [VP.0 as i32, VP.1 as i32];
    let mut damage: Vec<[i32; 4]> = Vec::new();
    // The frame path: frame_events::app_pointer reduces the app's rects to int damage.
    let touch = vec![
        InputEvent::TouchBegin { id: 4, x, y, t_ms: 2_000 },
        InputEvent::TouchUpdate { id: 4, x: x + 1.0, y, t_ms: 2_010 },   // > 0.7 TOUCH_MIN_SEG
        InputEvent::TouchEnd { id: 4, x: x + 1.0, y, t_ms: 2_020 },
    ];
    assert!(frame_events::app_pointer(&touch[0], &mut ov, &mut app, &mut rp, &mut damage, vp));
    assert!(frame_events::app_pointer(&touch[1], &mut ov, &mut app, &mut rp, &mut damage, vp), "a touch move past 0.7 px appends");
    assert_eq!(app.as_ref().unwrap().chalk.as_ref().unwrap().current().unwrap().pts.len(), 2);
    assert_eq!(damage.len(), 1, "one damage rect per appended move: {damage:?}");
    assert_eq!(app.as_ref().unwrap().chalk.as_ref().unwrap().strokes.len(), 0, "not committed before the release");
    assert!(frame_events::app_pointer(&touch[2], &mut ov, &mut app, &mut rp, &mut damage, vp));
    assert_eq!(app.as_ref().unwrap().chalk.as_ref().unwrap().strokes.len(), 1);
    // 2 px of travel: 1.0 px appends for a touch, and the actual point is the touchend's
    assert_eq!(app.as_ref().unwrap().chalk.as_ref().unwrap().strokes[0].pts, vec![[300.0, 400.0], [301.0, 400.0]]);
}

#[test]
fn a_press_outside_the_board_is_not_a_drag() {
    let mut rp = replay();
    let stub = Stub::start();
    let s = open(&stub, &mut rp);
    let b = s.chalk.as_ref().unwrap().board_rect;
    let mut ov = OverlaySlot::new();
    ov.open(s.overlay());
    let mut app = Some(s);
    // The head strip (the tools row) is above the board: the press keeps its tap meaning.
    let ev = InputEvent::PointerDown { button: 1, x: b[0] + 40.0, y: b[1] - 30.0, t_ms: 1 };
    assert!(app_input::pointer(&ev, &mut ov, &mut app, &mut rp).is_none());
    assert!(app.as_ref().unwrap().chalk.as_ref().unwrap().current().is_none());
}

// =============================================================================================
// FX38 — the chalkboard's stroke-end and timestamp contracts
// =============================================================================================

fn scene_of(s: &Session) -> dashgo_kiosk::render::Scene {
    dashgo_kiosk::render::Scene::from_json(&serde_json::json!({ "bodyBg": "rgb(0,0,0)", "items": [] })).with_items(s.items.clone())
}

fn stroke(app: &mut Option<Session>, ov: &mut OverlaySlot, rp: &mut Replay, x: f64, y: f64, t0: u64) {
    let evs = [
        InputEvent::TouchBegin { id: 3, x, y, t_ms: t0 },
        InputEvent::TouchUpdate { id: 3, x: x + 30.0, y: y + 8.0, t_ms: t0 + 16 },
        InputEvent::TouchUpdate { id: 3, x: x + 60.0, y: y + 20.0, t_ms: t0 + 32 },
        InputEvent::TouchEnd { id: 3, x: x + 60.0, y: y + 20.0, t_ms: t0 + 48 },
    ];
    for ev in &evs {
        app_input::pointer(ev, ov, app, rp);
        app_input::drag_flush(app.as_mut().unwrap(), ov, rp);
    }
}

/// 1.5.26 stamps `createdAt = now()` / `expiresAt = now() + 2 days` in EPOCH ms and persists them;
/// its own `fadePass` (and the web fallback) reads them back. The port used the input pump's
/// monotonic stamp (ms since the kiosk started), so a native stroke saved as 1970 — the web
/// runtime's first `fadePass` would delete every one of them.
#[test]
fn fx38_strokes_carry_epoch_timestamps() {
    let mut rp = replay();
    let stub = Stub::start();
    let s = open(&stub, &mut rp);
    let b = s.chalk.as_ref().unwrap().board_rect;
    let mut ov = OverlaySlot::new();
    ov.open(s.overlay());
    let mut app = Some(s);
    let wall = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    stroke(&mut app, &mut ov, &mut rp, b[0] + 300.0, b[1] + 200.0, 1_000);
    let st = app.as_ref().unwrap().chalk.as_ref().unwrap().strokes[0].clone();
    assert!((st.created_at - wall).abs() < 60_000, "createdAt is the wall clock (epoch ms), got {} vs {wall}", st.created_at);
    assert_eq!(st.expires_at - st.created_at, 2 * 86_400_000, "expiresAt = createdAt + 2 days");
}

/// The release must not repaint the board: the committed stroke keeps painting as its own
/// segments, the board svg is untouched, so the loop's display-list diff is the stroke's area.
#[test]
fn fx38_a_release_damages_the_stroke_not_the_board() {
    let mut rp = replay();
    let stub = Stub::start();
    let s = open(&stub, &mut rp);
    let b = s.chalk.as_ref().unwrap().board_rect;
    let mut ov = OverlaySlot::new();
    ov.open(s.overlay());
    let mut app = Some(s);
    // a first stroke, folded, so the board svg already holds ink
    stroke(&mut app, &mut ov, &mut rp, b[0] + 300.0, b[1] + 200.0, 1_000);
    app.as_mut().unwrap().chalk.as_mut().unwrap().settle_all_now();
    app.as_mut().unwrap().rebuild(&mut rp);
    // the second stroke: down + moves, then the release
    let (x, y) = (b[0] + 900.0, b[1] + 500.0);
    for ev in [InputEvent::TouchBegin { id: 4, x, y, t_ms: 5_000 }, InputEvent::TouchUpdate { id: 4, x: x + 40.0, y: y + 10.0, t_ms: 5_016 }] {
        app_input::pointer(&ev, &mut ov, &mut app, &mut rp);
        app_input::drag_flush(app.as_mut().unwrap(), &mut ov, &mut rp);
    }
    let before = scene_of(app.as_ref().unwrap());
    app_input::pointer(&InputEvent::TouchEnd { id: 4, x: x + 40.0, y: y + 10.0, t_ms: 5_032 }, &mut ov, &mut app, &mut rp);
    let after = scene_of(app.as_ref().unwrap());
    let dmg = dashgo_kiosk::render::damage::diff_damage(&before, &after);
    let area: i64 = dmg.iter().map(|r| ((r[2] - r[0]) as i64) * ((r[3] - r[1]) as i64)).sum();
    let board = (b[2] * b[3]) as i64;
    assert!(area * 20 < board, "the release damages under 5% of the board ({area} of {board} px): {dmg:?}");
    assert_eq!(app.as_ref().unwrap().chalk.as_ref().unwrap().pending().len(), 1, "the new stroke waits to fold");
}

/// `scheduleSave` (`chalkboard.js:164`): one timer, armed by the FIRST dirtying edit, LITE 5.2 s.
#[test]
fn fx38_the_save_is_debounced_like_schedule_save() {
    use dashgo_kiosk::kiosk::chalk_save::{Saver, LITE_SAVE_DELAY_MS, SAVE_DELAY_MS};
    let mut sv = Saver::default();
    sv.schedule(10_000, true, true, None);
    assert_eq!(sv.due, Some(10_000 + LITE_SAVE_DELAY_MS));
    sv.schedule(12_000, true, true, None);
    assert_eq!(sv.due, Some(10_000 + LITE_SAVE_DELAY_MS), "a later edit does not push the timer");
    assert!(sv.step(10_000 + LITE_SAVE_DELAY_MS - 1, true, true, || serde_json::Value::Null).is_none());
    assert!(sv.due.is_some(), "not due yet");
    let mut base = Saver::default();
    base.schedule(0, false, true, None);
    assert_eq!(base.due, Some(SAVE_DELAY_MS), "base profile: 1.5 s");
    let mut scratch = Saver::default();
    scratch.schedule(0, true, false, None);
    assert_eq!(scratch.due, None, "a scratch (non-persistent) board never arms a save");
}

/// The ~7 MB board raster may sit in the svg cache only while the board is open.
#[test]
fn fx38_the_board_svg_budget_is_released_when_the_board_closes() {
    let mut rp = replay();
    let stub = Stub::start();
    let s = open(&stub, &mut rp);
    rp.paint(&scene_of(&s));
    let svg = |rp: &Replay| rp.cache_usage().into_iter().find(|u| u.0 == "svg").map(|u| u.1).unwrap_or(0);
    assert!(svg(&rp) > 4 << 20, "the board layer is cached while open: {} bytes", svg(&rp));
    drop(s);
    app_input::idle(&mut rp);
    assert!(svg(&rp) <= 1 << 20, "closing the board gives the memory back: {} bytes", svg(&rp));
}
