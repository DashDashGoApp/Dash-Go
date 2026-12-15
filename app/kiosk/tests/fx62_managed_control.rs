#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX62-4 — the collided managed override's `Edit recurring schedule`/`Open Dashboard Control` route
//! (Q75).
//!
//! 1.5.26 (`app/ui/js/managed-schedules-popup.js:36-53`): both buttons are
//! `managedScheduleOpenControl()` — `DASH_CONTROL_PENDING_SECTION={page:"calendars",lazy:"schedules"}`,
//! `closeScrim()`, then `lazyOpenCtrl()/openCtrl()` and, once the console is interactive,
//! `ctrlOpenPendingSection()` switches to the Calendars page, opens the Household Schedules card and
//! `focusCtrlSection` scrolls it into the page port. `Done` is plain `closeScrim` (`:106`).
//!
//! The base painted all three and dismissed them (a NAMED GAP in `simplepop::managed_act`), so the
//! household's only route out of a collision ("manage the rule in Dashboard Control") went nowhere.
//!
//! Gate: through `kiosk::run` — a press on the agenda row opens the managed popup, a press on
//! `+2 days` produces the collision answer, and a press on `Edit recurring schedule` leaves the
//! console on the Calendars page with the Household Schedules card open and inside the page port.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{json, Value};
use tiny_skia::Pixmap;

use dashgo_kiosk::data::model::EventsCache;
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture};
use dashgo_kiosk::kiosk::overlay::OverlaySlot;
use dashgo_kiosk::kiosk::{simplepop, simplepop_lane, Host, Loader, RunOpts, SceneSource, run};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::simplepop_managed as man;
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, text_runs, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;

const VP: (f64, f64) = (1920.0, 1080.0);
/// Thursday, November 19 2026, 12:00 local (the payload's own pin).
const PIN: [i64; 6] = [2026, 10, 19, 12, 0, 0];
const UID: &str = "uid-trash";

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

fn jsonf(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

fn replay() -> Option<Replay> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(Replay::new(load_faces(&dir)))
}

fn zone() -> Zone { Zone::load_named("America/Chicago") }

/// The dashboard the taps run on: the shipped payload with OUR pin and ONE household-schedule event
/// (a timed event on the pinned day, so its agenda row and its chip both carry the uid).
struct Fx {
    data: DashboardData,
    seam: DashScene,
    table: StyleTable,
    chrome: CalChrome,
}

impl Fx {
    fn build(&self, rp: &mut Replay) -> Scene {
        let clock = self.seam.clock(true);
        let profile = self.table.profile.clone();
        build_dashboard(&self.data, &self.seam, VP, &profile, &clock, &zone(), &self.chrome, &self.table, rp).scene
    }
}

fn fx() -> Fx {
    let z = zone();
    let start = z.utc_from_local_pick(2026, 11, 19, 9, 0, 0, false);
    let chip = json!({ "d": 0, "title": "Trash", "uid": UID, "h": 9, "mi": 0, "dur": 30 });
    let row = json!({
        "start": start, "end": start + 30 * 60_000, "title": "Trash", "uid": UID, "allDay": false,
        "cal": { "name": "Household", "color": "#8ab4d4", "owner": "test" },
        "calUrl": "sample://cal/household",
        "managedSchedule": { "ruleId": "trash-a", "nominalDate": "2026-11-19", "type": "schedule" }
    });
    let mut payload = jsonf(&fix("payload/dash.json"));
    payload["pin"] = json!(PIN);
    payload["events"] = json!([chip]);
    let mut data = data_from_payload(&payload);
    data.settings.raw = json!({ "timezone": "America/Chicago", "showSeconds": true });
    data.settings.show_seconds = true;
    data.theme = "basic".into();
    data.events = EventsCache::from_value(&json!({ "version": 11, "events": [row] }));
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let fs = FeedScene::load(fix("scenes/dash_1920x1080.json").to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let chrome = CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    Fx { data, seam: DashScene::from_payload(&payload), table, chrome }
}

/// The press point inside the agenda row painted for `title`: its title run's own glyph origin plus a
/// few pixels, which lands on the row (`event_taps`' `run_box` reads the same run).
fn agenda_row(sc: &Scene, title: &str) -> (f64, f64) {
    let (x, y) = text_runs(sc).into_iter()
        .find(|(o, t, _, _)| o.contains("div.agev") && t == title)
        .map(|(_, _, x, y)| (x, y))
        .unwrap_or_else(|| panic!("the agenda paints the `{title}` row"));
    (x as f64 + 10.0, y as f64 + 8.0)
}

/// A probe that runs the same presses off the loop, so the loop's presses land on painted pixels:
/// the `+2 days` shift, then (after the collision) `Edit recurring schedule`.
fn probe_points(info: &man::Info, tb: &StyleTable, b: &Scene, rp: &mut Replay) -> ([f64; 4], [f64; 4]) {
    let mut slot = OverlaySlot::new();
    simplepop::open_managed(&mut slot, info.clone(), "Trash", "Thursday, November 19", false, tb, b, rp);
    let shift = simplepop::witness_hits().into_iter().find(|(id, _)| man::shift_of(*id) == Some(2)).map(|(_, r)| r).expect("the +2 days shift");
    let z = zone();
    assert!(simplepop::tap(&mut slot, shift[0] + 2.0, shift[1] + 2.0, &z, 0, Some(tb), b, rp), "the shift press is consumed");
    assert!(simplepop_lane::wait(3_000, &mut slot, Some(tb), b, rp), "the override answer is adopted");
    let edit = simplepop::witness_hits().into_iter().find(|(id, _)| *id == man::ACT_EDIT).map(|(_, r)| r).expect("`Edit recurring schedule` after the collision");
    (shift, edit)
}

/// The stub: the console's gate + Overview, the Calendars page's reads, and the override POST that
/// answers COLLISION (the state this route exists for).
struct Stub { port: u16, stop: Arc<AtomicBool>, posts: Arc<Mutex<Vec<String>>> }

impl Stub {
    fn start() -> Stub {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind stub");
        let port = l.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let posts = Arc::new(Mutex::new(Vec::new()));
        let (s2, p2) = (stop.clone(), posts.clone());
        std::thread::spawn(move || {
            for conn in l.incoming() {
                if s2.load(Ordering::Relaxed) { break; }
                let Ok(mut c) = conn else { continue };
                let mut buf = vec![0u8; 65536];
                let n = c.read(&mut buf).unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let mut it = text.lines().next().unwrap_or("").split(' ');
                let method = it.next().unwrap_or("").to_string();
                let path = it.next().unwrap_or("").to_string();
                let route = path.split('?').next().unwrap_or("");
                if method == "POST" { p2.lock().unwrap().push(route.to_string()); }
                let body = match route {
                    "/api/lock/status" => r#"{"enabled":false,"available":true,"timeout":"session","options":[]}"#.to_string(),
                    "/api/status" => r#"{"wifi":{},"profile":"balanced","profileLabel":"Balanced"}"#.to_string(),
                    "/api/household-schedules" => r#"{"schedules":{}}"#.to_string(),
                    "/api/calendars/manage" => r#"{"calendars":[]}"#.to_string(),
                    "/api/household-schedules/override" => r#"{"adjustment":{"collision":true,"actualDate":"2026-11-20"}}"#.to_string(),
                    _ => "{}".to_string(),
                };
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
            }
        });
        Stub { port, stop, posts }
    }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); }
}

struct Rec {
    t: u64,
    q: Vec<(u64, InputEvent)>,
    end: u64,
    frames: Vec<u64>,
}

impl Host for Rec {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { zone().utc_from_local_pick(2026, 11, 19, 12, 0, 0, false) }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms).min(self.end));
        match self.q.first().map(|(t, _)| *t) {
            Some(at) if at <= limit => self.t = self.t.max(at),
            _ => {
                if limit != u64::MAX {
                    std::thread::sleep(std::time::Duration::from_millis(limit - self.t));
                    self.t = limit;
                } else {
                    std::thread::sleep(std::time::Duration::from_micros(100));
                }
                return Vec::new();
            }
        }
        let mut out = Vec::new();
        while self.q.first().is_some_and(|(t, _)| *t <= self.t) {
            out.push(self.q.remove(0).1);
        }
        out
    }
    fn present(&mut self, _pm: &Pixmap, _rects: &[[i32; 4]]) { self.frames.push(self.t); }
}

struct Src { sc: Scene, table: StyleTable }

impl SceneSource for Src {
    fn build(&mut self, _d: &DashboardData, _e: i64) -> (Scene, f64) { (self.sc.clone(), 0.0) }
    fn styles(&self) -> Option<&StyleTable> { Some(&self.table) }
}

fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, InputEvent::PointerDown { button: 1, x, y, t_ms: t }));
    q.push((t + 60, InputEvent::PointerUp { button: 1, x, y, t_ms: t + 60 }));
}

fn state_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("dgrun-fx62-{tag}-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()));
    std::fs::create_dir_all(&d).expect("tmp dir");
    // SAFETY: single-threaded test setup; the kiosk reads this once per process.
    unsafe { std::env::set_var("DASHGO_KIOSK_STATE_DIR", &d) }
    d
}

#[test]
fn edit_recurring_schedule_opens_dashboard_control_on_the_household_schedules_card() {
    let _g = serial();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let _dir = state_dir("managed-ctl");
    let stub = Stub::start();
    dashgo_kiosk::kiosk::msgopts::use_port(Some(stub.port));
    dashgo_kiosk::kiosk::managed_control::clear();
    let f = fx();
    let sc = f.build(&mut rp);
    let tb = f.table.clone();
    let row = agenda_row(&sc, "Trash");
    let info = man::info(&json!({ "managedSchedule": { "ruleId": "trash-a", "nominalDate": "2026-11-19" } })).expect("the metadata gate accepts it");
    let (_shift, edit) = probe_points(&info, &tb, &sc, &mut rp);

    // The loop: the agenda row at 400 ms opens the MANAGED popup (`event-popup.js:54-60`), `+2 days`
    // at 1 200 ms produces the collision, `Edit recurring schedule` at 2 600 ms takes the route.
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 400, row.0, row.1);
    press(&mut q, 1_200, _shift[0] + 2.0, _shift[1] + 2.0);
    press(&mut q, 2_600, edit[0] + 2.0, edit[1] + 2.0);
    let mut h = Rec { t: 0, q, end: 5_600, frames: Vec::new() };
    let mut src = Src { sc: sc.clone(), table: tb };
    let loader: Option<Loader> = Some(Arc::new(move || f.data.clone()));
    let opts = RunOpts { port: Some(stub.port), seconds: Some(5_600), scene: None, png: None, messages: None };
    let _ = run(&mut h, &opts, &mut src, loader);

    // The override really left the device (`managedSchedulePost`, `:99`).
    assert!(stub.posts.lock().unwrap().iter().any(|p| p == "/api/household-schedules/override"),
        "the collision was produced by a real override POST: {:?}", stub.posts.lock().unwrap());
    // The popup closed and Dashboard Control opened on the Household Schedules card.
    let applied = dashgo_kiosk::kiosk::managed_control::witness_applied()
        .expect("`Edit recurring schedule` opened Dashboard Control (`managedScheduleOpenControl`)");
    let (tab, cal_open, scroll, in_band) = applied;
    assert_eq!(tab, "calendars", "the console switched to the Calendars page (`DASH_CONTROL_PENDING_SECTION.page`)");
    assert_eq!(cal_open, Some(5), "the Household Schedules card is OPEN (`lazy:\"schedules\"`)");
    assert!(in_band, "the card sits inside the page port after `focusCtrlSection` (scrollTop {scroll})");
    assert!(!dashgo_kiosk::kiosk::managed_control::waiting(), "the pending section is consumed once");
    assert!(h.frames.iter().any(|t| *t > 2_700), "the loop kept painting the console: {:?}", h.frames);
    dashgo_kiosk::kiosk::managed_control::clear();
    dashgo_kiosk::kiosk::msgopts::use_port(None);
}

/// `Done` stays what it is in 1.5.26: `closeScrim` and nothing else (`:106`) — no console, no route.
#[test]
fn done_still_only_dismisses() {
    let _g = serial();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let stub = Stub::start();
    dashgo_kiosk::kiosk::msgopts::use_port(Some(stub.port));
    dashgo_kiosk::kiosk::managed_control::clear();
    let f = fx();
    let sc = f.build(&mut rp);
    let tb = f.table.clone();
    let z = zone();
    let info = man::info(&json!({ "managedSchedule": { "ruleId": "trash-a", "nominalDate": "2026-11-19" } })).unwrap();
    let mut slot = OverlaySlot::new();
    simplepop::open_managed(&mut slot, info.clone(), "Trash", "Thursday, November 19", false, &tb, &sc, &mut rp);
    let shift = simplepop::witness_hits().into_iter().find(|(id, _)| man::shift_of(*id) == Some(2)).map(|(_, r)| r).unwrap();
    assert!(simplepop::tap(&mut slot, shift[0] + 2.0, shift[1] + 2.0, &z, 0, Some(&tb), &sc, &mut rp));
    assert!(simplepop_lane::wait(3_000, &mut slot, Some(&tb), &sc, &mut rp), "the collision answer is adopted");
    let done = simplepop::witness_hits().into_iter().find(|(id, _)| *id == man::ACT_DONE).map(|(_, r)| r).expect("Done box");
    assert!(simplepop::tap(&mut slot, done[0] + 2.0, done[1] + 2.0, &z, 0, Some(&tb), &sc, &mut rp));
    assert!(!slot.is_open(), "`Done` closes the popup (`closeScrim`, `:106`)");
    assert!(!dashgo_kiosk::kiosk::managed_control::waiting(), "`Done` owes no console route");
    dashgo_kiosk::kiosk::msgopts::use_port(None);
}

/// The action table itself: the agenda row of a managed event resolves through the kiosk's own table.
#[test]
fn the_agenda_row_resolves_to_its_event() {
    let Some(mut rp) = replay() else { return };
    let f = fx();
    let sc = f.build(&mut rp);
    let run = agenda_row(&sc, "Trash");
    let today = Date::new(2026, 11, 19);
    let key = dashgo_kiosk::kiosk::regions::hit(&sc, run.0, run.1).expect("the press lands on the row");
    let act = actions::resolve(&sc, today, &key, TapGesture::Tap).expect("the row resolves");
    assert!(matches!(act, Action::AgendaEventPopup { .. }), "an agenda row is an AgendaEventPopup: {act:?}");
}
