#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F26 — the calendar-writeback CONFIRM panel's rejected-write path, against a LOOPBACK STUB
//! that behaves like the 1.5.26 Go control server (a 4xx with an `error` text).
//!
//! Contract (quoted, v1.5.26 `app/ui/js/calendar-writeback.js`):
//! * `calendarWritebackConfirm` (`:145-163`) offers `Keep event` + `Delete permanently` /
//!   `Skip this date`. The action button is disabled while the POST runs.
//! * on FAILURE the catch at `:163` is `button.disabled=false;calendarWritebackShowError(root,
//!   error.message);` — the panel STAYS and the server's message is painted into it;
//! * `calendarWritebackShowError` (`:50-53`) appends `el("div","calendar-writeback-note error",
//!   message)` to the panel root at `13px/1.38` (`calendar-writeback.css:5-8`): 10/12 padding,
//!   1 px `--danger` border with a 4 px left bar, radius 10, `--panel` background, `--fg` copy.
//!
//! Before F26 the native runtime replaced its state with an empty `WbForm` on `Err` — the panel
//! vanished instead of reporting. These tests fail if that returns (mutation: make the `Err` arm
//! return `true` so the surface closes, or leave `ctx.note` unset).
//!
//! Synthetic data only: a fictional calendar, event and error text.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use dashgo_kiosk::data::model::CalendarEvent;
use dashgo_kiosk::kiosk::calwrite::{self as cw, Scope};
use dashgo_kiosk::kiosk::calwrite_write::Action;
use dashgo_kiosk::kiosk::overlay::OverlaySlot;
use dashgo_kiosk::kiosk::{calwrite_tap, msgopts};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::wbform;
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;

const SRC: &str = "sample://cal/a";
const UID: &str = "sample-uid-1";
const OCC: i64 = 1_795_104_000_000;
const REJECT: &str = "Sample calendar rejected this change.";

#[derive(Clone, Debug)]
struct Req {
    method: String,
    path: String,
    body: String,
}

struct Stub {
    port: u16,
    log: Arc<Mutex<Vec<Req>>>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    /// `status` / `payload` answer every non-status POST (e.g. 400 + `{"error": …}`).
    fn start(code: u16, payload: &str) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let log = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (log2, stop2) = (log.clone(), stop.clone());
        let status = json!({ "enabled": true, "requirePin": false, "calendars": [
            { "source": SRC, "name": "Cal A", "provider": "caldav", "writable": true, "enabled": true,
              "sync": "", "state": "", "deleteAllowed": true } ] }).to_string();
        let payload = payload.to_string();
        std::thread::spawn(move || {
            while !stop2.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut s, _)) => {
                        s.set_nonblocking(false).unwrap();
                        let mut raw = Vec::new();
                        let mut buf = [0u8; 4096];
                        loop {
                            let n = s.read(&mut buf).unwrap_or(0);
                            if n == 0 {
                                break;
                            }
                            raw.extend_from_slice(&buf[..n]);
                            if let Some(end) = find(&raw, b"\r\n\r\n") {
                                let head = String::from_utf8_lossy(&raw[..end]).to_string();
                                let len: usize = head
                                    .lines()
                                    .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().to_string()))
                                    .and_then(|v| v.parse().ok())
                                    .unwrap_or(0);
                                if raw.len() >= end + 4 + len {
                                    break;
                                }
                            }
                        }
                        let text = String::from_utf8_lossy(&raw).to_string();
                        let mut parts = text.splitn(2, "\r\n");
                        let first = parts.next().unwrap_or("").to_string();
                        let rest = parts.next().unwrap_or("");
                        let body = match rest.split_once("\r\n\r\n") {
                            Some((_, b)) => b.to_string(),
                            None => String::new(),
                        };
                        let mut it = first.split(' ');
                        let method = it.next().unwrap_or("").to_string();
                        let path = it.next().unwrap_or("").to_string();
                        log2.lock().unwrap().push(Req { method, path: path.clone(), body });
                        let (c, payload) = if path == cw::STATUS_PATH {
                            (200u16, status.clone())
                        } else {
                            (code, payload.clone())
                        };
                        let reason = if c == 200 { "OK" } else { "Bad Request" };
                        let _ = s.write_all(
                            format!(
                                "HTTP/1.1 {c} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                                payload.len()
                            )
                            .as_bytes(),
                        );
                    }
                    Err(_) => std::thread::sleep(std::time::Duration::from_millis(2)),
                }
            }
        });
        Stub { port, log, stop }
    }

    fn writes(&self) -> Vec<Req> {
        self.log.lock().unwrap().iter().filter(|r| r.path != cw::STATUS_PATH).cloned().collect()
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

static LOCK: Mutex<()> = Mutex::new(());

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}
fn jsonf(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}
fn zone() -> Zone {
    Zone::load_named("America/Chicago")
}

fn ev() -> CalendarEvent {
    let pay = jsonf(&fix("payload/calrecur.json"));
    CalendarEvent {
        id: "sample-id".into(),
        title: pay["event"]["title"].as_str().unwrap().into(),
        desc: String::new(),
        location: String::new(),
        start_ms: pay["event"]["startMs"].as_i64().unwrap(),
        end_ms: None,
        all_day: false,
        uid: UID.into(),
        app_owner: String::new(),
        cal_name: "Cal A".into(),
        cal_color: "#7fd6a8".into(),
        cal_owner: String::new(),
        raw: json!({ "calUrl": SRC }),
    }
}

fn base_scene(table: &StyleTable, rp: &mut Replay) -> Scene {
    let payload = jsonf(&fix("payload/dash.json"));
    let fs = FeedScene::load(fix("scenes/dash_1920x1080.json").to_str().unwrap());
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let head_h = port[1] - wrap[1];
    let chrome = dashgo_kiosk::scene_build::keys::CalChrome { wrap, port, head_h, snapback: true, row0_top: port[1] };
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    build_dashboard(&data, &seam, (1920.0, 1080.0), "lite", &clock, &zone(), &chrome, table, rp).scene
}

struct Env {
    table: StyleTable,
    rp: Replay,
    base: Scene,
    slot: OverlaySlot,
    stub: Stub,
}

fn env(code: u16, payload: &str) -> Env {
    // The writeback surface's globals outlive a case (FX52); start from "no surface is open".
    calwrite_tap::reset();
    let stub = Stub::start(code, payload);
    msgopts::use_port(Some(stub.port));
    cw::invalidate();
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as wbform_capture)");
    };
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let mut rp = Replay::new(load_faces(&dir));
    let base = base_scene(&table, &mut rp);
    Env { table, rp, base, slot: OverlaySlot::new(), stub }
}

impl Drop for Env {
    fn drop(&mut self) {
        msgopts::use_port(None);
        cw::invalidate();
    }
}

impl Env {
    fn centre(&self, id: u16) -> (f64, f64) {
        let r = calwrite_tap::witness_button(id).expect("the button paints");
        (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
    }
    fn tap(&mut self, id: u16) -> bool {
        let (x, y) = self.centre(id);
        let z = zone();
        let out = calwrite_tap::tap(&mut self.slot, x, y, OCC, &z, &self.table, &self.base, &mut self.rp);
        // FX51: the write leaves on the request lane — fold its answer here, the way the frame loop
        // does. A press that wrote nothing has nothing in flight and settles at once.
        dashgo_kiosk::kiosk::calwrite_lane::wait(2_000, &mut self.slot, &self.table, &self.base, &mut self.rp);
        out
    }
}

/// A rejected delete KEEPS the panel and paints the server's `error` text into it — 1.5.26's
/// catch at `calendar-writeback.js:163` + `calendarWritebackShowError` (`:50-53`).
#[test]
fn rejected_delete_paints_the_error_note_and_keeps_the_panel() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut e = env(400, &json!({ "error": REJECT }).to_string());
    let z = zone();
    let ev = ev();
    assert!(calwrite_tap::open_confirm(&mut e.slot, &ev, Action::Delete, 0, &z, &e.table, &e.base, &mut e.rp), "the confirm panel opens");
    assert!(!calwrite_tap::witness_note_painted(), "no note before the write runs");
    let keep = calwrite_tap::witness_button(wbform::B_KEEP).expect("Keep event paints");
    let del = calwrite_tap::witness_button(wbform::B_DELETE).expect("Delete permanently paints");

    assert!(e.tap(wbform::B_DELETE), "the press is consumed (the surface does not eat it as a close)");

    let w = e.stub.writes();
    assert_eq!(w.len(), 1, "one write: {w:?}");
    assert_eq!(w[0].method, "POST");
    assert_eq!(w[0].path, "/api/calendar/event/delete");
    assert!(w[0].body.contains(UID), "the body carries the uid: {}", w[0].body);
    assert_eq!(calwrite_tap::witness_note().as_deref(), Some(REJECT), "the server's error text is the note");
    assert!(calwrite_tap::witness_note_painted(), "div.calendar-writeback-note.error is painted");
    assert!(calwrite_tap::is_open(), "the panel stays up");
    let del2 = calwrite_tap::witness_button(wbform::B_DELETE).expect("the action button is still there");
    // The panel re-centres around the taller body (the note is a grid row BELOW the action row),
    // so the buttons keep their size and move up with the panel top — never out of the panel.
    assert!((del2[2] - del[2]).abs() < 0.5 && (del2[3] - del[3]).abs() < 0.5, "the button keeps its size");
    assert!(del2[1] < keep[1], "the panel grew: its centred top moved up by half the note row");
    assert!(del2[1] > 0.0 && del2[1] + del2[3] < 1080.0, "and it is still on screen");
}

/// A rejected SKIP takes the same path (`:155-157` posts skip-occurrence).
#[test]
fn rejected_skip_paints_the_error_note_and_keeps_the_panel() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut e = env(409, &json!({ "error": REJECT }).to_string());
    let z = zone();
    let ev = ev();
    assert!(calwrite_tap::open_confirm(&mut e.slot, &ev, Action::Skip, OCC, &z, &e.table, &e.base, &mut e.rp));
    assert!(e.tap(wbform::B_DELETE), "Skip this date is the danger button too");
    let w = e.stub.writes();
    assert_eq!(w.len(), 1, "one write: {w:?}");
    assert_eq!(w[0].path, "/api/calendar/event/skip-occurrence");
    assert_eq!(calwrite_tap::witness_note().as_deref(), Some(REJECT));
    assert!(calwrite_tap::witness_note_painted());
    assert!(calwrite_tap::is_open());
}

/// A SUCCESSFUL write differs: the panel closes and no note is ever painted (guards the mutation
/// "always paint the note / never close").
#[test]
fn accepted_delete_closes_without_a_note() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut e = env(200, "{\"ok\":true}");
    let z = zone();
    let ev = ev();
    assert!(calwrite_tap::open_confirm(&mut e.slot, &ev, Action::Delete, 0, &z, &e.table, &e.base, &mut e.rp));
    assert!(e.tap(wbform::B_DELETE));
    assert_eq!(e.stub.writes().len(), 1);
    assert!(!calwrite_tap::is_open(), "a success closes the panel");
    assert!(!calwrite_tap::witness_note_painted());
    assert_eq!(calwrite_tap::witness_note(), None);
}

/// `Keep event` closes without a write (the panel's own exit) — the other half of the mutation.
#[test]
fn keep_event_closes_without_a_write() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut e = env(400, &json!({ "error": REJECT }).to_string());
    let z = zone();
    let ev = ev();
    assert!(calwrite_tap::open_confirm(&mut e.slot, &ev, Action::Delete, 0, &z, &e.table, &e.base, &mut e.rp));
    assert!(e.tap(wbform::B_KEEP));
    assert!(e.stub.writes().is_empty(), "Keep posts nothing");
    assert!(!calwrite_tap::is_open());
}

/// Silence the unused-`Scope` import when the compiler asks (kept for the ev()/type parity with
/// the other writeback tests).
#[allow(dead_code)]
fn _scope() -> Scope {
    Scope::Single
}
