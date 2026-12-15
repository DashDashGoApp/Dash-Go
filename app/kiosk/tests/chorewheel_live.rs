//! F14-live — the CHORE WHEEL wired into the LIVE LOOP: the launcher tile mounts the real app body
//! (`kiosk::app_route::Session::open("chore-wheel")`), a press on the painted spin control writes
//! the exact `/api/chore-wheel` body 1.5.26 sends, the write lands, the wheel is armed, and the
//! per-frame step samples the tween until it completes.
//!
//! The stub is a LOOPBACK control server (same shape as `tests/lists_app.rs`): GET answers the
//! household, POST records the body and answers the normalized state — so the bytes on the wire are
//! what the gate asserts, not a function's return value.
//!
//! 1.5.26 anchors: `openChoreWheel` (`chore-wheel.js:262-273`), `spinNext` + `saveChange("Locking
//! assignment…", …)` (`:200-208,209-212`), `armWheelSpin` (`:214-219`), `finishWheelSpin` and the
//! 2750 ms safety timer. Mutations: a wrong write body fails the byte compare, and a press on a
//! LOCKED control during the spin must not write twice.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use dashgo_kiosk::data::chores_api::{self, State};
use dashgo_kiosk::kiosk::app_route::{self, Session};
use dashgo_kiosk::kiosk::app_lanes;
use dashgo_kiosk::kiosk::apps;
use dashgo_kiosk::kiosk::overlay::OverlaySlot;
use dashgo_kiosk::kiosk::surfaces;
use dashgo_kiosk::render::{load_faces, Replay};
use serde_json::{json, Value};

const VP: (f64, f64) = (1920.0, 1080.0);
const TODAY: &str = "2026-11-19";

fn replay() -> Replay {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as the other gates)");
    };
    Replay::new(load_faces(&dir))
}

fn household() -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/payload/chore.json");
    let v: Value = serde_json::from_slice(&std::fs::read(p).expect("chore payload")).expect("json");
    v["state"].clone()
}

// ---- the stub control server ----------------------------------------------------------------

#[derive(Debug, Clone)]
struct Req {
    method: String,
    path: String,
    body: String,
}

struct Stub {
    port: u16,
    reqs: Arc<Mutex<Vec<Req>>>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    fn start() -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let reqs = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        {
            let (reqs, stop) = (reqs.clone(), stop.clone());
            thread::spawn(move || {
                for conn in listener.incoming() {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    if let Ok(c) = conn {
                        handle(c, &reqs);
                    }
                }
            });
        }
        Stub { port, reqs, stop }
    }

    fn reqs(&self) -> Vec<Req> {
        self.reqs.lock().unwrap().clone()
    }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); }
}

fn read_request(c: &mut TcpStream) -> Option<Req> {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = c.read(&mut buf).ok()?;
        if n == 0 {
            break;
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
            return Some(Req { method, path, body });
        }
    }
    None
}

fn handle(mut c: TcpStream, reqs: &Arc<Mutex<Vec<Req>>>) {
    let Some(req) = read_request(&mut c) else { return };
    let (status, body) = route(&req);
    reqs.lock().unwrap().push(req);
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    let _ = c.write_all(head.as_bytes()).and_then(|()| c.write_all(body.as_bytes()));
}

/// `http_routes_*.go`: `handlePublicPost` answers `/api/chore-wheel` with the NORMALIZED new state
/// (`chore-wheel.js:210` re-normalizes the response). The stub echoes the body back, which is what
/// the Go handler's write-then-read does for a valid payload.
fn route(req: &Req) -> (u16, String) {
    if req.path != chores_api::PATH {
        return (404, json!({"error": "unknown chore endpoint"}).to_string());
    }
    match req.method.as_str() {
        "GET" => (200, household().to_string()),
        "POST" => {
            let v: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
            if !v.is_object() {
                return (400, json!({"error": "body"}).to_string());
            }
            (200, State::normalize(&v).to_value().to_string())
        }
        _ => (405, json!({"error": "method"}).to_string()),
    }
}

// ---- helpers ---------------------------------------------------------------------------------

fn centre(items: &[Arc<dashgo_kiosk::render::Item>], suffix: &str) -> (f64, f64) {
    let want = format!(">{suffix}");
    let it = items
        .iter()
        .find(|i| i.owner.as_deref().is_some_and(|o| o.ends_with(&want)))
        .unwrap_or_else(|| panic!("no painted item ending with {want}; painted: {:?}", items.iter().filter_map(|i| i.owner.clone()).collect::<Vec<_>>()));
    let [x0, y0, x1, y1] = it.bbox;
    ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0)
}

fn has(items: &[Arc<dashgo_kiosk::render::Item>], needle: &str) -> bool {
    items.iter().any(|i| i.owner.as_deref().is_some_and(|o| o.contains(needle)))
}

/// Mount the wheel through the launcher tile exactly as `frame.rs` does (`Session::open` picks the
/// live path from the tile's id), then return the session.
fn open_from_tile(stub: &Stub, rp: &mut Replay) -> (OverlaySlot, Session) {
    let mut slot = OverlaySlot::new();
    let base = dashgo_kiosk::render::Scene::from_json(&json!({"bodyBg": "rgb(10,10,13)", "items": []}));
    let data = dashgo_kiosk::data::DashboardData::default();
    assert!(surfaces::open(&mut slot, &data, VP, rp), "the launcher opens");
    let ix = apps::APPS.iter().position(|a| a.id == "chore-wheel").unwrap();
    let (tx, ty) = centre(slot.active().unwrap().items(), &format!("button.app-launcher-tile[{ix}]"));
    let mut app: Option<Session> = None;
    let zone = dashgo_kiosk::time::tz::Zone::load_default();
    assert!(surfaces::tap_app(&mut slot, tx, ty, &zone, None, &base, VP, "balanced", "basic", true, rp, &mut app, Some(stub.port), 1_000));
    let s = app.expect("the Chore Wheel tile mounts the LIVE app");
    (slot, s)
}

/// The same session with `todayKey()` PINNED: the spin's winner is a function of the day, so the
/// write-body gate pins it (the tile path above uses the host's own day, like the device does).
fn open_pinned(stub: &Stub, rp: &mut Replay) -> Session {
    app_route::Session::open_wheel("chore-wheel", Some(stub.port), VP, "balanced", TODAY, rp).expect("the wheel mounts")
}

#[test]
fn the_tile_opens_the_real_chore_body() {
    let stub = Stub::start();
    let mut rp = replay();
    let (_slot, s) = open_from_tile(&stub, &mut rp);
    // The GET happened against the app's own route, exactly once.
    let reqs = stub.reqs();
    assert_eq!(reqs.len(), 1, "one GET on open: {:?}", reqs);
    assert_eq!((reqs[0].method.as_str(), reqs[0].path.as_str()), ("GET", "/api/chore-wheel"));
    // The painted body is the WHEEL, not the F8 placeholder: the shell's own body key and the
    // app's controls are in the display list.
    assert!(has(&s.items, "cw-body"), "the shell mounted the wheel body");
    assert!(has(&s.items, "cw-close"), "the close control is painted");
    assert!(s.items.iter().any(|i| i.owner.as_deref().is_some_and(|o| o.contains("cw-wheel"))), "the wheel itself is painted");
    let body = s.wheel_body.as_ref().expect("the body was painted");
    assert!(!body.primary.is_empty(), "the primary actions are hit boxes");
    assert!(s.wheel.as_ref().unwrap().state.people.len() == 4, "the household came off the wire");
}

#[test]
fn a_spin_posts_the_exact_body_then_arms_the_tween() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = open_pinned(&stub, &mut rp);
    let body = s.wheel_body.as_ref().expect("painted").clone();
    let spin = body.primary.iter().find(|(n, _)| *n == "spin-next").expect("a spin control").1;
    let before = s.builds;
    assert_eq!(s.tap(spin[0] + 4.0, spin[1] + 4.0, 5_000, &mut rp), dashgo_kiosk::kiosk::osk_host::TapOut::Edited);
    assert!(s.builds > before, "the press repainted the body");
    // FX51: the POST leaves on the wheel's request lane — the press paints `Locking assignment…`
    // and returns. Fold the answer at the SAME virtual tick, so the spin arms where the press was.
    assert!(app_lanes::settle_at(&mut s, &mut rp, 2_000, 5_000), "the write's answer landed");
    let reqs = stub.reqs();
    let post = reqs.iter().find(|r| r.method == "POST").expect("the spin POSTs");
    assert_eq!(post.path, "/api/chore-wheel");
    let sent: Value = serde_json::from_str(&post.body).unwrap();
    // The exact 1.5.26 body: `normalize(state.data)` after `makeAssignment(...,"spin")`.
    let st = State::normalize(&household());
    let chore = st.next_due(TODAY).expect("a due chore").clone();
    let ix = chores_api::FairIndex::build(&st, TODAY);
    let winner = chores_api::choose_fair_candidate(&st, &ix, &chore, TODAY, "").expect("a winner").clone();
    let fresh = chores_api::spin_write_body(&st, &chore, &winner, TODAY).1;
    assert_eq!(sent, fresh, "the POST body must be the exact normalized spin write");
    // ...and the new assignment is the LAST one, tagged `spin` (the JS `makeAssignment` source).
    let last = sent["assignments"].as_array().unwrap().last().unwrap();
    assert_eq!(last["source"], "spin");
    assert_eq!(last["date"], TODAY);
    assert_eq!(last["choreId"], "c2");
    assert_eq!(last["personId"], "p4");
    // Armed: the transition started at this press, and the loop is told to sample at 33 ms.
    let w = s.wheel.as_ref().unwrap();
    let sp = w.spin.as_ref().expect("a spin");
    assert_eq!(sp.started, Some(5_000), "armed at the press's own tick");
    assert_eq!(sp.phase, "spinning");
    assert_eq!(s.wake_step_ms(), Some(dashgo_kiosk::kiosk::apps::chorewheel::SPIN_STEP as u64));
    // The tween advances: three ticks rebuild the frame and the frame values move.
    let a0 = w.frame(5_000).unwrap().angle_deg;
    let mut last_angle = a0;
    let mut moved = 0;
    for t in [5_100, 5_500, 6_000, 7_000] {
        let before = s.builds;
        s.tick(t, &mut rp);
        assert!(s.builds > before, "a spinning tick repaints");
        let a = s.wheel.as_ref().unwrap().frame(t).unwrap().angle_deg;
        assert!(a > last_angle, "the wheel turns forward: {a} after {last_angle} at {t}");
        last_angle = a;
        moved += 1;
    }
    assert_eq!(moved, 4);
    // `finishWheelSpin` at the transition's own duration: the spin completes and stops sampling.
    s.tick(5_000 + dashgo_kiosk::anim::SPIN_MS, &mut rp);
    assert_eq!(s.wheel.as_ref().unwrap().spin.as_ref().unwrap().phase, "complete");
    assert_eq!(s.wake_step_ms(), None, "no wake cadence once the tween is done");
}

#[test]
fn a_second_spin_while_spinning_does_not_write_again() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = open_pinned(&stub, &mut rp);
    let body = s.wheel_body.as_ref().expect("painted").clone();
    let spin = body.primary.iter().find(|(n, _)| *n == "spin-next").unwrap().1;
    s.tap(spin[0] + 4.0, spin[1] + 4.0, 5_000, &mut rp);
    assert!(app_lanes::settle_at(&mut s, &mut rp, 2_000, 5_000), "the write's answer landed");
    let writes = stub.reqs().iter().filter(|r| r.method == "POST").count();
    assert_eq!(writes, 1);
    // `if(spinInProgress())return` (chore-wheel.js:201): the press is swallowed, no second POST.
    s.tap(spin[0] + 4.0, spin[1] + 4.0, 5_100, &mut rp);
    assert_eq!(stub.reqs().iter().filter(|r| r.method == "POST").count(), 1, "no second write");
    // MUTATION CONTROL: the same press once the spin is COMPLETE writes again, so the guard above
    // is the spin state and not the hit test.
    s.tick(5_000 + dashgo_kiosk::anim::SPIN_MS, &mut rp);
    let body = s.wheel_body.as_ref().unwrap().clone();
    let spin = body.primary.iter().find(|(n, _)| *n == "spin-next").unwrap().1;
    s.tap(spin[0] + 4.0, spin[1] + 4.0, 9_000, &mut rp);
    assert!(app_lanes::settle_at(&mut s, &mut rp, 2_000, 9_000), "the second write's answer landed");
    assert_eq!(stub.reqs().iter().filter(|r| r.method == "POST").count(), 2, "a completed spin unlocks the control");
}

#[test]
fn a_press_outside_the_panel_dismisses_the_app() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut slot = OverlaySlot::new();
    let base = dashgo_kiosk::render::Scene::from_json(&json!({"bodyBg": "rgb(10,10,13)", "items": []}));
    let data = dashgo_kiosk::data::DashboardData::default();
    assert!(surfaces::open(&mut slot, &data, VP, &mut rp));
    let ix = apps::APPS.iter().position(|a| a.id == "chore-wheel").unwrap();
    let (tx, ty) = centre(slot.active().unwrap().items(), &format!("button.app-launcher-tile[{ix}]"));
    let mut app: Option<Session> = None;
    let zone = dashgo_kiosk::time::tz::Zone::load_default();
    surfaces::tap_app(&mut slot, tx, ty, &zone, None, &base, VP, "balanced", "basic", true, &mut rp, &mut app, Some(stub.port), 1_000);
    assert!(app.is_some());
    assert_eq!(app.as_mut().unwrap().tap(2.0, 2.0, 1_100, &mut rp), dashgo_kiosk::kiosk::osk_host::TapOut::Outside);
    assert!(app_route::has_body("chore-wheel"));
}
