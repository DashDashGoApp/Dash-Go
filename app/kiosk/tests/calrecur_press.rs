#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F18c — the 'Manage recurring event' popup WIRED END TO END against a LOOPBACK STUB that behaves
//! like the 1.5.26 Go control server (`http_routes_public_post.go:54-70`,
//! `http_routes_post_calendar.go:44-50`).
//!
//! Proven here, one test per press, each with a MUTATION that must change the observable:
//! 1. the event popup's third button (`calendarWritebackEventActions`, `:138`) opens the manage
//!    surface for a capability with all three actions;
//! 2. `Edit this occurrence` -> the form in `scope:"occurrence"`, whose Save posts
//!    `/api/calendar/event/occurrence/update` with `uid` + `occurrenceMs`;
//! 3. `Edit entire series` -> `scope:"series"` -> `/api/calendar/event/series/update` (no
//!    `occurrenceMs`);
//! 4. `Skip this occurrence` -> `calendarWritebackConfirm(ev,"skip",occurrenceMs)`; its
//!    `Skip this date` posts the exact `{calUrl,uid,occurrenceMs}` to
//!    `/api/calendar/event/skip-occurrence`;
//! 5. `Back to event` -> the event popup is presented again (and with nothing underneath, it
//!    closes instead).
//!
//! Synthetic data only: fictional calendars, a fictional event title.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use dashgo_kiosk::data::model::CalendarEvent;
use dashgo_kiosk::kiosk::calwrite::{self as cw, Scope};
use dashgo_kiosk::kiosk::calwrite_write::Action;
use dashgo_kiosk::kiosk::overlay::{Overlay, OverlayKind, OverlaySlot};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::wbform;
use dashgo_kiosk::scene_build::{build_dashboard, build_popup_event, data_from_payload, DashScene, EventFacts};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;

const SRC: &str = "sample://cal/a";
const UID: &str = "sample-uid-1";
const OCC: i64 = 1_795_104_000_000;

#[derive(Clone, Debug)]
struct Req {
    method: String,
    path: String,
    body: String,
}

/// ONE listener for the whole test binary, with ONE log that each case CLEARS at start.
///
/// FX51: the control-server port is process-global (`msgopts::use_port`) and a write now leaves on
/// a worker thread, so a case that bound its OWN ephemeral port could have its POST dial a
/// neighbouring case's stub — exactly the `one write: []` flake this file showed. Pinning every case
/// to one listening port removes the class: there is only ever one socket to dial.
struct Stub {
    port: u16,
    log: Arc<Mutex<Vec<Req>>>,
}

fn shared() -> &'static (u16, Arc<Mutex<Vec<Req>>>) {
    static S: std::sync::OnceLock<(u16, Arc<Mutex<Vec<Req>>>)> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let log = Arc::new(Mutex::new(Vec::new()));
        let log2 = log.clone();
        let status = json!({ "enabled": true, "requirePin": false, "calendars": [
            { "source": SRC, "name": "Cal A", "provider": "caldav", "writable": true, "enabled": true,
              "sync": "", "state": "", "deleteAllowed": true } ] }).to_string();
        std::thread::spawn(move || loop {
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
                    let payload = if path == cw::STATUS_PATH { status.clone() } else { "{\"ok\":true}".to_string() };
                    let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}", payload.len()).as_bytes());
                }
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(2)),
            }
        });
        (port, log)
    })
}

impl Stub {
    fn start() -> Stub {
        let (port, log) = shared();
        log.lock().unwrap().clear();
        Stub { port: *port, log: log.clone() }
    }
    fn reqs(&self) -> Vec<Req> {
        self.log.lock().unwrap().clone()
    }
    fn writes(&self) -> Vec<Req> {
        self.reqs().into_iter().filter(|r| r.path != cw::STATUS_PATH).collect()
    }
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

static LOCK: Mutex<()> = Mutex::new(());

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn jsonf(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap() }

fn zone() -> Zone { Zone::load_named("America/Chicago") }

fn ev() -> CalendarEvent {
    let pay = jsonf(&fix("payload/calrecur.json"));
    CalendarEvent {
        id: "sample-id".into(),
        title: pay["event"]["title"].as_str().unwrap().into(),
        desc: pay["event"]["desc"].as_str().unwrap().into(),
        location: pay["event"]["location"].as_str().unwrap().into(),
        start_ms: pay["event"]["startMs"].as_i64().unwrap(),
        end_ms: pay["event"]["endMs"].as_i64(),
        all_day: false,
        uid: UID.into(),
        app_owner: String::new(),
        cal_name: "Cal A".into(),
        cal_color: "#7fd6a8".into(),
        cal_owner: String::new(),
        raw: pay["event"].clone(),
    }
}

fn cap_all() -> cw::Cap {
    let e = ev();
    cw::capability(Some(&e.raw["writeback"]), SRC, &cw::parse_status(&jsonf(&fix("payload/calrecur.json"))["status"])).expect("ready capability")
}

/// The base dashboard the popup composites over (frame + theme tokens), from the committed dash
/// fixture — the same posture `wbform_capture`/`dayadd_capture` use.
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
    _stub: Stub,
}

fn env() -> Env {
    // FX52/FX51: the writeback surface's globals (`CTX`, the armed `+ Add event` row) outlive a
    // case, so every case starts from "no surface is open".
    dashgo_kiosk::kiosk::calwrite_tap::reset();
    let stub = Stub::start();
    dashgo_kiosk::kiosk::msgopts::use_port(Some(stub.port));
    cw::invalidate();
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as wbform_capture)");
    };
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let mut rp = Replay::new(load_faces(&dir));
    let base = base_scene(&table, &mut rp);
    Env { table, rp, base, slot: OverlaySlot::new(), _stub: stub }
}

impl Drop for Env {
    fn drop(&mut self) {
        dashgo_kiosk::kiosk::msgopts::use_port(None);
        dashgo_kiosk::kiosk::calwrite_lane::bump(); // no answer survives the surface
        cw::invalidate();
        dashgo_kiosk::kiosk::calwrite_manage::reset();
    }
}

/// Open the EVENT popup with the three writeback buttons armed, then press `Manage recurring event`
/// through the frame loop's own seam (`calwrite_tap::overlay_action`).
fn open_via_event_popup(e: &mut Env) {
    let facts = EventFacts {
        title: "Boiler Check".into(),
        start_ms: OCC,
        end_ms: Some(OCC + 2_700_000),
        all_day: false,
        location: String::new(),
        description: String::new(),
        calendar: "Cal A".into(),
        writeback: true,
        writeback_recurring: true,
        writeback_pin: false,
        writeback_note: None,
        writeback_input: None,
    };
    let z = zone();
    let ev = build_popup_event(&facts, &z, &e.table, &e.base, &mut e.rp);
    cw::mark_event(&ev_());
    let hit = ev.hits.iter().find(|(id, _)| *id == 1).map(|(_, r)| *r).expect("the recurring button paints");
    e.slot.open(Overlay::new(OverlayKind::EventPopup, ev.items.clone(), ev.panel).with_dismiss(ev.close));
    let (x, y) = (hit[0] + hit[2] / 2.0, hit[1] + hit[3] / 2.0);
    assert!(dashgo_kiosk::kiosk::calwrite_tap::overlay_action(&mut e.slot, x, y, OCC, &z, &e.table, &e.base, &mut e.rp), "the press is consumed");
    // FX62: this popup was built by hand, so no capability was captured for it — 1.5.26 reads
    // `calendarWritebackStatus()` before `calendarWritebackRecurringManage` opens, and the kiosk does
    // the same on the lane, so the press only arms it. Settle it exactly as the frame step would.
    assert!(dashgo_kiosk::kiosk::calwrite_open::wait(6_000, &mut e.slot, &e.table, &e.base, &mut e.rp), "the registry answer opens the surface");
    assert!(dashgo_kiosk::kiosk::calwrite_manage::is_open(), "Manage recurring event opens the manage surface");
}

fn tap_manage(e: &mut Env, id: u16) {
    let r = dashgo_kiosk::kiosk::calwrite_manage::witness_button(id).expect("the button paints");
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    assert!(
        dashgo_kiosk::kiosk::calwrite_tap::tap(&mut e.slot, x, y, OCC, &zone(), &e.table, &e.base, &mut e.rp),
        "the press on {id} is consumed"
    );
    // FX51: the frame loop drains the lane every frame; a test that presses twice must too.
    dashgo_kiosk::kiosk::calwrite_lane::wait(6_000, &mut e.slot, &e.table, &e.base, &mut e.rp);
}

// ---------------------------------------------------------------- 1. the wiring

#[test]
fn the_event_popups_third_button_opens_the_manage_surface() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut e = env();
    open_via_event_popup(&mut e);
    let caps = dashgo_kiosk::kiosk::calwrite_manage::witness_caps().expect("caps");
    assert_eq!(caps, (true, true, true), "all three actions, from the capability");
    assert_eq!(dashgo_kiosk::kiosk::calwrite_manage::witness_button(dashgo_kiosk::scene_build::wbmanage::B_BACK).is_some(), true);
    // MUTATION: without a recurrence capability the event popup paints NO third button, so the same
    // press falls through to the slot's dismiss rules instead of opening this surface.
    let facts = EventFacts {
        title: "Boiler Check".into(),
        start_ms: OCC,
        end_ms: None,
        all_day: false,
        location: String::new(),
        description: String::new(),
        calendar: "Cal A".into(),
        writeback: true,
        writeback_recurring: false,
        writeback_pin: false,
        writeback_note: None,
        writeback_input: None,
    };
    let z = zone();
    let ev = build_popup_event(&facts, &z, &e.table, &e.base, &mut e.rp);
    assert!(ev.hits.iter().all(|(id, _)| *id != 1), "INERT mutation: the recurring button still paints without the capability");
}

// ---------------------------------------------------------------- 2. occurrence edit

#[test]
fn edit_this_occurrence_saves_on_the_occurrence_route() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut e = env();
    open_via_event_popup(&mut e);
    tap_manage(&mut e, dashgo_kiosk::scene_build::wbmanage::B_OCCURRENCE);
    let (_, _, scope) = dashgo_kiosk::kiosk::calwrite_tap::witness_state().expect("the form is up");
    assert_eq!(scope, Scope::Occurrence);
    let payload = dashgo_kiosk::kiosk::calwrite_tap::witness_payload(&zone()).expect("payload");
    assert_eq!(payload["uid"], json!(UID));
    assert_eq!(payload["occurrenceMs"], json!(OCC));
    // Save (the form's own button) posts on the occurrence route.
    let r = dashgo_kiosk::kiosk::calwrite_tap::witness_button(wbform::B_SAVE).expect("Save paints");
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    assert!(dashgo_kiosk::kiosk::calwrite_tap::tap(&mut e.slot, x, y, OCC, &zone(), &e.table, &e.base, &mut e.rp));
    // FX51: the write leaves on the request lane — fold the answer the way the frame loop does.
    dashgo_kiosk::kiosk::calwrite_lane::wait(6_000, &mut e.slot, &e.table, &e.base, &mut e.rp);
    let w = e._stub.writes();
    assert_eq!(w.len(), 1, "one write: {w:?}");
    assert_eq!(w[0].method, "POST");
    assert_eq!(w[0].path, "/api/calendar/event/occurrence/update");
    assert!(w[0].body.contains("\"occurrenceMs\":1795104000000"), "body carries the occurrence: {}", w[0].body);
    assert!(w[0].body.contains(&format!("\"uid\":\"{UID}\"")), "body carries the uid: {}", w[0].body);
    // MUTATION: the SAME form in `Scope::Single` posts on the plain update route and carries no
    // occurrence — so the assertion above is decided by the scope the press chose.
    let mut f = cw::Form {
        event: Some((UID.into(), SRC.into())),
        scope: Scope::Single,
        occurrence_ms: OCC,
        calendars: cw::active(&cw::status().unwrap()).into_iter().cloned().collect(),
        source: SRC.into(),
        all_day: false,
        values: wbform::Values::default(),
        options_open: false,
        more_open: false,
        error: None,
        fields: Vec::new(),
        osk: Default::default(),
    };
    f.values = wbform::Values { title: "Boiler Check".into(), start_date: "2026-11-19".into(), start_time: "10:00".into(), end_date: "2026-11-19".into(), end_time: "10:45".into(), location: String::new(), notes: String::new() };
    assert_eq!(f.path(), cw::UPDATE, "INERT mutation: single scope still posts the occurrence route");
}

// ---------------------------------------------------------------- 3. series edit

#[test]
fn edit_entire_series_saves_on_the_series_route() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut e = env();
    open_via_event_popup(&mut e);
    tap_manage(&mut e, dashgo_kiosk::scene_build::wbmanage::B_SERIES);
    let (_, _, scope) = dashgo_kiosk::kiosk::calwrite_tap::witness_state().expect("the form is up");
    assert_eq!(scope, Scope::Series);
    assert!(dashgo_kiosk::kiosk::calwrite_tap::witness_payload(&zone()).unwrap().get("occurrenceMs").is_none());
    let r = dashgo_kiosk::kiosk::calwrite_tap::witness_button(wbform::B_SAVE).expect("Save paints");
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    assert!(dashgo_kiosk::kiosk::calwrite_tap::tap(&mut e.slot, x, y, OCC, &zone(), &e.table, &e.base, &mut e.rp));
    // FX51: the write leaves on the request lane — fold the answer the way the frame loop does.
    dashgo_kiosk::kiosk::calwrite_lane::wait(6_000, &mut e.slot, &e.table, &e.base, &mut e.rp);
    let w = e._stub.writes();
    assert_eq!(w.len(), 1, "one write: {w:?}");
    assert_eq!(w[0].path, "/api/calendar/event/series/update");
    assert!(!w[0].body.contains("occurrenceMs"), "a series edit carries no occurrence: {}", w[0].body);
    // MUTATION: with `canSeriesEdit` false the card paints the advanced-repeat NOTE and no button,
    // so this press cannot exist at all.
    let cap = cw::Cap { can_series_edit: false, ..cap_all() };
    open_manage_with(&mut e, &cap);
    assert!(dashgo_kiosk::kiosk::calwrite_manage::witness_button(dashgo_kiosk::scene_build::wbmanage::B_SERIES).is_none(), "INERT mutation: the series button still paints");
}

// ---------------------------------------------------------------- 4. skip

#[test]
fn skip_this_occurrence_confirms_then_posts_the_exact_skip_request() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut e = env();
    open_via_event_popup(&mut e);
    tap_manage(&mut e, dashgo_kiosk::scene_build::wbmanage::B_SKIP);
    // `calendarWritebackConfirm(ev,"skip",occurrenceMs)` — the CONFIRM panel, nothing posted yet.
    let keep = dashgo_kiosk::kiosk::calwrite_tap::witness_button(wbform::B_KEEP).expect("Keep event paints");
    assert!(e._stub.writes().is_empty(), "opening the confirmation posts nothing");
    let (title, copy) = Action::Skip.copy("Boiler Check", "Cal A", "Thu, Nov 19");
    assert_eq!(title, "Skip this occurrence?");
    assert_eq!(copy, "Skip Thu, Nov 19 only. Future occurrences remain unchanged.");
    assert_eq!(Action::Skip.button(), "Skip this date");
    let _ = keep;
    let r = dashgo_kiosk::kiosk::calwrite_tap::witness_button(wbform::B_DELETE).expect("the action button paints");
    assert!(r[2] > 0.0);
    assert_eq!(
        dashgo_kiosk::kiosk::calwrite_tap::witness_button(wbform::B_KEEP).unwrap()[1],
        r[1],
        "both confirm buttons share one row"
    );
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    assert!(dashgo_kiosk::kiosk::calwrite_tap::tap(&mut e.slot, x, y, OCC, &zone(), &e.table, &e.base, &mut e.rp));
    // FX51: the skip leaves on the request lane; a success closes the surface in the adoption.
    dashgo_kiosk::kiosk::calwrite_lane::wait(6_000, &mut e.slot, &e.table, &e.base, &mut e.rp);
    let w = e._stub.writes();
    assert_eq!(w.len(), 1, "one write: {w:?}");
    assert_eq!(w[0].path, "/api/calendar/event/skip-occurrence");
    assert_eq!(w[0].body, format!("{{\"calUrl\":\"{SRC}\",\"uid\":\"{UID}\",\"occurrenceMs\":{OCC}}}"));
    assert_eq!(e.slot.is_open(), false, "a successful skip closes the surface");
    // MUTATION: a DIFFERENT occurrence changes the body — the value travels from the capability.
    let other = cw::Cap { occurrence_ms: OCC + 86_400_000, ..cap_all() };
    let body = dashgo_kiosk::kiosk::calwrite_write::skip_payload(UID, SRC, other.occurrence_ms).to_string();
    assert!(body.contains(&format!("\"occurrenceMs\":{}", OCC + 86_400_000)), "INERT mutation: {body}");
}

// ---------------------------------------------------------------- 5. back

#[test]
fn back_to_event_presents_the_event_popup_again() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut e = env();
    open_via_event_popup(&mut e);
    assert!(dashgo_kiosk::kiosk::calwrite_manage::witness_back(), "the event popup underneath was kept");
    tap_manage(&mut e, dashgo_kiosk::scene_build::wbmanage::B_BACK);
    assert!(!dashgo_kiosk::kiosk::calwrite_manage::is_open(), "the manage surface is gone");
    assert_eq!(e.slot.active().map(|o| o.kind()), Some(OverlayKind::EventPopup), "the event popup is presented again");
    // MUTATION: opened with NOTHING underneath (no event popup in the slot), `Back to event` cannot
    // restore one — the press closes instead, and no Back snapshot exists.
    let mut e2 = env();
    open_manage_with(&mut e2, &cap_all());
    assert!(!dashgo_kiosk::kiosk::calwrite_manage::witness_back(), "INERT mutation: a Back snapshot exists without an event popup");
    tap_manage(&mut e2, dashgo_kiosk::scene_build::wbmanage::B_BACK);
    assert_eq!(e2.slot.is_open(), false, "with nothing underneath the press closes the surface");
}

/// Open the surface directly (no event popup underneath) — the mutation harness for tests 3/5.
fn open_manage_with(e: &mut Env, cap: &cw::Cap) {
    let z = zone();
    assert!(dashgo_kiosk::kiosk::calwrite_manage::open(&mut e.slot, &ev_(), cap, &z, &e.table, &e.base, &mut e.rp));
}

fn ev_() -> CalendarEvent { ev() }
