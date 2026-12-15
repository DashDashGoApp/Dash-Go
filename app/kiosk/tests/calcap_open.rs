#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX58 — the calendar writeback CAPABILITY CHECK at event/day popup open.
//!
//! 1.5.26 (`app/ui/js/calendar-writeback.js`), the two lines this file gates:
//! * `calendarWritebackEventActions` (`:106-112`) returns a `<section hidden>` and fills it in
//!   `.then(...)` — so the event popup's FIRST frame paints WITHOUT the writeback section, and the
//!   section appears when `calendarWritebackStatus()` answers (`:113-144`).
//! * `calendarWritebackMountDayAdd` (`:165-170`) inserts the `+ Add event` row into the open day
//!   popup from the same promise — the day popup's first frame paints WITHOUT it.
//!
//! And the kiosk's own hard rule (`fx54_shared_rules.md`): the frame thread never waits for the
//! network. Before this chunk the popup BUILDERS called the registry synchronously — the press that
//! opened the popup blocked on a loopback GET (up to `CONNECT_TIMEOUT` 1.5 s / `READ_TIMEOUT` 5 s)
//! and the row painted in the opening frame, a frame 1.5.26 never paints that way.
//!
//! Proofs, in order:
//! 1. the event popup's open frame carries NO `calendar-writeback` item, while the registry stub
//!    holds its answer 400 ms — and opening it returns immediately (the base took the whole
//!    answer time inside `evtap::open`);
//! 2. the answer then rebuilds that popup into EXACTLY the surface the READY build paints
//!    (`evpop3`'s join in `tests/popup_event_capture.rs` is that surface's own gate) — same owner
//!    keys, same boxes, same runs;
//! 3. a registry with no writable calendar adds nothing at all (1.5.26 `root.remove()`, `:113`);
//! 4. the day popup's open frame carries no `+ Add event` row and gains it when the answer lands;
//! 5. the DEVICE path (`kiosk::run`, FakeHost): the day popup opens, frames keep presenting while
//!    the answer is held, and a press on the row that was NOT there at open reaches the create form
//!    — adoption needs no further press.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use serde_json::{json, Value};
use tiny_skia::Pixmap;

use dashgo_kiosk::data::model::EventsCache;
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture};
use dashgo_kiosk::kiosk::overlay::{compose_over, OverlaySlot};
use dashgo_kiosk::kiosk::{calcap, calwrite, daypop, evtap, msgopts, regions, Host, Loader, RunOpts, SceneSource, run};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{box_items, build_popup_event, text_run_boxes, EventFacts};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;

const VP: (f64, f64) = (1920.0, 1080.0);
/// Midday wall clock (2026-06-08T17:33Z): deterministic pin, no night dim.
const T0: i64 = 1_781_050_400_000;
const SRC: &str = "sample://cal/writeback";
const UID: &str = "uid-sample-review";

/// `calwrite::STATUS`, `msgopts`'s port and the capability lane are process-wide: one case at a time.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

fn replay() -> Option<Replay> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(Replay::new(load_faces(&dir)))
}

fn zone() -> Zone { Zone::load_default() }

fn table() -> StyleTable { StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table") }

/// A committed dashboard capture — the scene the DEVICE path (case 5) presses its day cell on.
fn capture(name: &str) -> Scene {
    let raw: Value = serde_json::from_slice(&std::fs::read(fix(&format!("scenes/{name}.json"))).expect("capture")).expect("json");
    Scene::from_json(&raw)
}

/// The base display list the popup opens over: one `body` box is all `popup_event` needs (it reads
/// the viewport and the V2 owner root off it), and it keeps this gate free of the dashboard build.
fn base() -> Scene {
    let bc = json!(["rgb(232, 232, 234)", "rgb(232, 232, 234)", "rgb(232, 232, 234)", "rgb(232, 232, 234)"]);
    Scene::from_json(&json!({
        "bodyBg": "rgb(10, 10, 13)",
        "items": [{
            "k": "b", "owner": "html.profile-lite[0]>body[0]", "zp": [], "o": 0, "z": 0, "pos": 0, "op": 1,
            "clip": [0, 0, VP.0, VP.1], "r": [0, 0, VP.0, VP.1], "bg": "rgb(10, 10, 13)",
            "bw": [0, 0, 0, 0], "bs": ["none", "none", "none", "none"], "bc": bc, "rad": [0, 0, 0, 0]
        }]
    }))
}

/// The event the popup opens: a writeback CANDIDATE on a writable calendar, i.e. the row that owes
/// a section (`calendar-writeback.js:60-82`).
fn data() -> DashboardData {
    let z = zone();
    let start = z.utc_from_local_pick(2026, 6, 8, 9, 0, 0, false);
    let mut d = DashboardData::default();
    d.theme = "basic".into();
    d.settings.profile = "lite".into();
    d.settings.raw = json!({ "profile": "lite", "timezone": "America/Chicago" });
    d.events = EventsCache::from_value(&json!({ "events": [{
        "start": start, "end": start + 3_600_000, "title": "Sample review", "uid": UID,
        "allDay": false, "desc": "Synthetic note.",
        "cal": { "name": "Sample", "color": "#8ab4d4", "owner": "test" },
        "calUrl": SRC,
        "writeback": { "candidate": true, "canEdit": true, "canOccurrenceEdit": false,
                       "canSeriesEdit": false, "canSkip": false, "occurrenceMs": start }
    }]}));
    d
}

// ---- the registry stub (`/api/calendar/writeback/status`) --------------------------------------

struct Stub {
    port: u16,
    stop: Arc<AtomicBool>,
    hits: Arc<AtomicUsize>,
}

impl Stub {
    /// `writable` = the event's calendar answered `writable:true`; `hold_ms` = how long the server
    /// holds the answer (the promise 1.5.26 paints its first frame inside).
    fn start(writable: bool, hold_ms: u64) -> Stub {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind stub");
        let port = l.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let hits = Arc::new(AtomicUsize::new(0));
        let (s2, h2) = (stop.clone(), hits.clone());
        let cals = if writable {
            json!([{ "source": SRC, "name": "Sample", "provider": "caldav", "writable": true,
                     "enabled": true, "sync": "", "state": "", "deleteAllowed": true }])
        } else {
            json!([])
        };
        let status = json!({ "enabled": true, "requirePin": false, "calendars": cals }).to_string();
        std::thread::spawn(move || {
            for conn in l.incoming() {
                if s2.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(mut c) = conn else { continue };
                let mut buf = vec![0u8; 65536];
                let n = c.read(&mut buf).unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = text.split(' ').nth(1).unwrap_or("").to_string();
                let route = path.split('?').next().unwrap_or("");
                let payload = if route == calwrite::STATUS_PATH {
                    h2.fetch_add(1, Ordering::SeqCst);
                    if hold_ms > 0 {
                        std::thread::sleep(std::time::Duration::from_millis(hold_ms));
                    }
                    status.clone()
                } else {
                    "{\"ok\":true}".to_string()
                };
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}", payload.len()).as_bytes());
            }
        });
        Stub { port, stop, hits }
    }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); }
}

// ---- read-back helpers ------------------------------------------------------------------------

fn boxes(sc: &Scene) -> Vec<(String, [f64; 4])> {
    box_items(sc).into_iter().map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect()
}

fn runs(sc: &Scene) -> Vec<(String, String, [f32; 4])> {
    text_run_boxes(sc)
}

/// Every owner key the surface paints under `.calendar-writeback*` — the section, its note and its
/// buttons (empty = 1.5.26's `<section hidden>` frame).
fn wb_keys(sc: &Scene) -> Vec<String> {
    let mut v: Vec<String> = boxes(sc).into_iter().map(|(o, _)| o).filter(|o| o.contains("calendar-writeback")).collect();
    v.extend(runs(sc).into_iter().map(|(o, _, _)| o).filter(|o| o.contains("calendar-writeback")));
    v
}

fn open_event(slot: &mut OverlaySlot, d: &DashboardData, tb: &StyleTable, b: &Scene, rp: &mut Replay) -> std::time::Duration {
    let z = zone();
    let t0 = Instant::now();
    assert!(evtap::open(slot, d, UID, &z, Some(tb), b, rp), "the event popup builds");
    t0.elapsed()
}

// =============================================================================================
// 1 + 2. the open frame has no section, it never waits for the registry, and the answer lands on
//        exactly the READY surface
// =============================================================================================

#[test]
fn an_event_popup_paints_without_its_writeback_section_until_the_answer_lands() {
    let _g = serial();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let stub = Stub::start(true, 400);
    calwrite::invalidate();
    calcap::clear();
    msgopts::use_port(Some(stub.port));
    let (d, b, tb) = (data(), base(), table());
    let mut slot = OverlaySlot::new();
    let took = open_event(&mut slot, &d, &tb, &b, &mut rp);

    // (a) THE FRAME THREAD DID NOT WAIT. The stub holds its answer 400 ms; the base read it inline
    // (`calwrite::status()` inside the builder) and this assertion saw ~400 ms.
    assert!(took.as_millis() < 150, "opening the popup must not wait for the registry (took {} ms; the stub held it 400 ms)", took.as_millis());
    // (b) THE FIRST FRAME IS 1.5.26's: no section, no note, no buttons.
    let opened = compose_over(&b, &slot);
    assert!(wb_keys(&opened).is_empty(), "the open frame paints no writeback items: {:?}", wb_keys(&opened));

    // (c) THE ANSWER ARRIVES AND IS ADOPTED WITH NO PRESS (`calcap::poll` does this per frame).
    assert!(calcap::wait(4_000, &mut slot, &tb, &b, &mut rp), "the registry answered and repainted the popup");
    let after = compose_over(&b, &slot);
    let keys = wb_keys(&after);
    assert!(keys.iter().any(|o| o.ends_with("section.calendar-writeback-actions[0]")), "the READY section is appended: {keys:?}");
    assert!(keys.iter().any(|o| o.ends_with("button.calendar-writeback-btn.primary[0]")), "Manage event");
    assert!(keys.iter().any(|o| o.ends_with("button.calendar-writeback-btn.danger[1]")), "Delete event");
    assert!(runs(&after).iter().any(|(_, s, _)| s == "Dashboard edits save locally first. Remote calendar sync follows."),
        "the section's own note is painted");

    // (d) THE ADOPTED SURFACE IS THE READY BUILD, box for box and run for run — the `evpop3`
    // capture gate (`tests/popup_event_capture.rs`) is that build's own witness.
    let facts = EventFacts { writeback: true, writeback_recurring: false, writeback_pin: false, ..evtap::facts(&d, UID).unwrap() };
    let ready = build_popup_event(&facts, &zone(), &tb, &b, &mut rp);
    let ready_scene = b.with_items(ready.items.clone());
    // Compare the POPUP subtree only (the base's own body box is in both, at a different index).
    let popup = |v: Vec<(String, [f64; 4])>| { let mut x: Vec<_> = v.into_iter().filter(|(o, _)| o.contains("div.show#scrim[7]")).collect(); x.sort_by(|a, b| a.0.cmp(&b.0)); x };
    assert!(!popup(boxes(&ready_scene)).is_empty(), "the READY reference paints");
    assert_eq!(popup(boxes(&after)), popup(boxes(&ready_scene)), "the adopted popup is the READY build, box for box");
    let text = |v: Vec<(String, String, [f32; 4])>| { let mut x: Vec<_> = v.into_iter().filter(|(o, _, _)| o.contains("div.show#scrim[7]")).collect(); x.sort_by(|a, b| a.0.cmp(&b.0)); x };
    assert_eq!(text(runs(&after)), text(runs(&ready_scene)), "… and run for run");
}

// =============================================================================================
// 3. a registry with NO writable calendar adds nothing (1.5.26 `root.remove()`, `:113`)
// =============================================================================================

#[test]
fn a_registry_without_a_writable_calendar_leaves_the_popup_alone() {
    let _g = serial();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let stub = Stub::start(false, 0);
    calwrite::invalidate();
    calcap::clear();
    msgopts::use_port(Some(stub.port));
    let (d, b, tb) = (data(), base(), table());
    let mut slot = OverlaySlot::new();
    assert!(evtap::open(&mut slot, &d, UID, &zone(), Some(&tb), &b, &mut rp));
    let stamp = slot.stamp();
    // The answer lands (the read really happened) and NOTHING is repainted.
    assert!(stub.hits.load(Ordering::SeqCst) >= 1 || calcap::has_inflight(), "the capability read went out");
    assert!(!calcap::wait(4_000, &mut slot, &tb, &b, &mut rp), "no writable calendar ⇒ nothing to add");
    assert_eq!(slot.stamp(), stamp, "the surface was not rebuilt");
    assert!(wb_keys(&compose_over(&b, &slot)).is_empty(), "still no section");
}

// =============================================================================================
// 4. the DAY popup: no `+ Add event` row on its open frame, the row lands with the answer
// =============================================================================================

#[test]
fn a_day_popup_gains_its_add_row_when_the_answer_lands() {
    let _g = serial();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let stub = Stub::start(true, 400);
    calwrite::invalidate();
    calcap::clear();
    msgopts::use_port(Some(stub.port));
    let z = zone();
    let l = z.local(T0);
    let today = Date::new(l.year as i32, l.month as u8, l.day as u8);
    let b = base();
    let tb = table();
    let mut d = DashboardData::default();
    d.theme = "basic".into();
    d.settings.profile = "lite".into();
    d.settings.raw = json!({ "profile": "lite", "timezone": "America/Chicago" });
    let mut slot = OverlaySlot::new();
    let mut regs = regions::detect_scene(&b, &[]);
    let t0 = Instant::now();
    let line = daypop::dispatch(&Action::DayPopup { date: today }, &mut slot, &d, &z, today, Some(&tb), &b, &b, VP, &mut regs, &mut rp);
    let took = t0.elapsed();
    assert!(line.is_empty(), "the day opens silently, got {line:?}");
    assert!(took.as_millis() < 150, "opening the day popup must not wait for the registry (took {} ms)", took.as_millis());
    let opened = compose_over(&b, &slot);
    let row = "div.calendar-writeback-day-add[0]";
    assert!(!boxes(&opened).iter().any(|(o, _)| o.ends_with(row)), "the open frame paints no `+ Add event` row");

    assert!(calcap::wait(4_000, &mut slot, &tb, &b, &mut rp), "the row was mounted from the answer");
    let after = compose_over(&b, &slot);
    let add = boxes(&after).into_iter().find(|(o, _)| o.ends_with(row)).expect("`calendarWritebackMountDayAdd`").1;
    // 1.5.26 inserts it as `#popbody`'s FIRST child: `.dt-empty` is pushed below it.
    let empty = boxes(&after).into_iter().find(|(o, _)| o.ends_with("div.dt-empty[0]")).expect("`div.dt-empty`").1;
    assert!(empty[1] >= add[1] + add[3], "the `.dt-empty` line follows the row: row {add:?} line {empty:?}");
}

// =============================================================================================
// 5. the DEVICE path: frames keep presenting while the answer is held, and the row works
// =============================================================================================

struct Rec {
    t: u64,
    q: Vec<(u64, InputEvent)>,
    end: u64,
    frames: Vec<u64>,
}

impl Host for Rec {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { T0 }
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

struct Cap { sc: Scene, table: StyleTable }

impl SceneSource for Cap {
    fn build(&mut self, _d: &DashboardData, _e: i64) -> (Scene, f64) { (self.sc.clone(), 0.0) }
    fn styles(&self) -> Option<&StyleTable> { Some(&self.table) }
}

fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, InputEvent::PointerDown { button: 1, x, y, t_ms: t }));
    q.push((t + 60, InputEvent::PointerUp { button: 1, x, y, t_ms: t + 60 }));
}

fn state_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("dgrun-fx58-{tag}-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()));
    std::fs::create_dir_all(&d).expect("tmp dir");
    // SAFETY: single-threaded test setup; the kiosk reads this once per process.
    unsafe { std::env::set_var("DASHGO_KIOSK_STATE_DIR", &d) }
    d
}

/// The day cell the loop presses: the first `div.daycell` its own action table resolves to its own
/// popup, with the date the popup must be for. FX19: the box is the cell's PAINTED box (every
/// region item moved by the port's live top), so the press lands on the pixels the loop presents.
fn day_cell(sc: &Scene, z: &Zone) -> ([f64; 4], Date) {
    let cal = regions::detect_scene(sc, &[]).into_iter()
        .find(|g| g.name == "calendar").expect("the capture paints the calendar port");
    let top = actions::calendar_home_top(sc).min(cal.scroller.max());
    let port = cal.rect;
    let l = z.local(T0);
    let today = Date::new(l.year as i32, l.month as u8, l.day as u8);
    for (o, r) in boxes(sc) {
        if !o.split('>').last().is_some_and(|s| s.starts_with("div.daycell")) || r[3] < 40.0 {
            continue;
        }
        let painted = [r[0], r[1] - top, r[2], r[3]];
        if painted[1] < port[1] as f64 + 2.0 || painted[1] + painted[3] > port[3] as f64 - 2.0 {
            continue;
        }
        if let Some(Action::DayPopup { date }) = actions::resolve(sc, today, &o, TapGesture::Tap) {
            return (painted, date);
        }
    }
    panic!("the capture paints a day cell that resolves to its popup");
}

#[test]
fn the_loop_presents_while_the_registry_is_held_and_the_row_arrives_without_a_press() {
    let _g = serial();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let _dir = state_dir("row");
    // The stub holds the registry 600 ms — the promise 1.5.26 paints its first frame inside.
    let stub = Stub::start(true, 600);
    calwrite::invalidate();
    calcap::clear();
    msgopts::use_port(Some(stub.port));
    let z = zone();
    let sc = capture("dash_1920x1080");
    let tb = table();
    let (cell, date) = day_cell(&sc, &z);
    let mut d = DashboardData::default();
    d.theme = "basic".into();
    d.settings.profile = "lite".into();
    // Seconds shown: the loop wakes on every clock second, so the lane's answer is picked up by a
    // frame step inside this test's window (a held answer must never be waited for).
    d.settings.show_seconds = true;
    d.settings.raw = json!({ "profile": "lite", "timezone": "America/Chicago" });

    // The row's box, read off a probe that runs the SAME build off the loop: the press below must
    // land on pixels, never on layout arithmetic.
    let l = z.local(T0);
    let today = Date::new(l.year as i32, l.month as u8, l.day as u8);
    let mut probe = OverlaySlot::new();
    let mut regs = regions::detect_scene(&sc, &[]);
    assert!(daypop::dispatch(&Action::DayPopup { date }, &mut probe, &d, &z, today, Some(&tb), &sc, &sc, VP, &mut regs, &mut rp).is_empty());
    assert!(calcap::wait(4_000, &mut probe, &tb, &sc, &mut rp), "the probe's answer mounted the row");
    let add = boxes(&compose_over(&sc, &probe)).into_iter()
        .find(|(o, _)| o.ends_with("div.calendar-writeback-day-add[0]>button.calendar-writeback-btn.primary[0]"))
        .expect("the row's button box").1;
    let (ax, ay) = (add[0] + add[2] / 2.0, add[1] + add[3] / 2.0);

    // The loop: the day cell is pressed at 500 ms and the ROW at 1600 ms. Nothing happens in
    // between — so the row can only be live if the answer was adopted by the frame step.
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 500, cell[0] + cell[2] / 2.0, cell[1] + cell[3] / 2.0);
    press(&mut q, 2_400, ax, ay);
    let mut h = Rec { t: 0, q, end: 3_200, frames: Vec::new() };
    let mut src = Cap { sc, table: table() };
    let loader: Option<Loader> = Some(Arc::new(move || d.clone()));
    let opts = RunOpts { port: Some(stub.port), seconds: Some(3_200), scene: None, png: None, messages: None };
    let _ = run(&mut h, &opts, &mut src, loader);
    // The held answer did not stop the loop: frames present between the open and the row's press.
    assert!(h.frames.iter().any(|t| *t > 560 && *t < 2_400), "frames keep presenting while the answer is held: {:?}", h.frames);
    // … and the row that was NOT painted at open is live at 1600 ms: the press reaches the form.
    let payload = dashgo_kiosk::kiosk::calwrite_tap::witness_payload(&z)
        .expect("the `+ Add event` row opened the create form with no further press");
    assert_eq!(payload["startMs"], json!(z.utc_from_local_pick(date.y as i64, date.m as i64, date.d as i64, 9, 0, 0, false)),
        "the form is for the day the popup showed");
}
