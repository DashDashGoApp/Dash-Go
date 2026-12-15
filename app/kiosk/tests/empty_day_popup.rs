#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX15 (4) — EVERY day cell opens its day popup, empty or not (the owner's own ruling for
//! Dash-Go 2.0.0, a deliberate deviation from 1.5.26: `calendar-grid-rows.js:130-133` binds the
//! cell's click only when the day HAS events, so `+ Add event` was unreachable from the grid).
//!
//! 1.5.26's own empty-day surface is `day-popup.js:151-154`: the same `#pop.daytimelinepop` chrome,
//! a `div.dt-popup-session` holding ONE `div.dt-empty` "No events." (no view bar — `dtBuildViewBar`
//! is only built on the `else` branch), plus `calendarWritebackMountDayAdd`'s `+ Add event` row
//! when any calendar is writable. The native builder refused the day outright (`PopupDay::empty()`
//! → `daypop::open` false → the loop kept its `ACTION DayPopup … (emitted)` line), which is what
//! this file proves fixed:
//!
//! 1. a device-path LOOP case: touch-press an empty day cell, then the `+ Add event` row, and the
//!    create form opens ON THAT DAY (its POST payload's `startMs` is that day's 09:00);
//! 2. the surface itself: `.dt-empty` "No events.", the head's "0 events", NO `.dt-viewbar`, and
//!    the writeback row only when a calendar is writable;
//! 3. an empty day with NO writable calendar still opens (`.dt-empty` alone), and a press where the
//!    row would be opens nothing.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{json, Value};
use tiny_skia::Pixmap;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture};
use dashgo_kiosk::kiosk::overlay::{compose_over, OverlaySlot};
use dashgo_kiosk::kiosk::regions;
use dashgo_kiosk::kiosk::{calcap, calwrite, daypop, msgopts, Host, Loader, RunOpts, SceneSource, run};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;

const VP: (f64, f64) = (1920.0, 1080.0);
/// Midday wall clock (2026-06-08T17:33Z): no night dim, no burn-in shift, deterministic pin.
const T0: i64 = 1_781_050_400_000;
const SRC: &str = "sample://cal/empty-day";

/// `calwrite::STATUS` is process-wide, and so is `msgopts`'s port: one case at a time.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

fn replay() -> Option<Replay> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(Replay::new(load_faces(&dir)))
}

fn table() -> StyleTable { StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table") }

fn capture(name: &str) -> Scene {
    let raw: Value = serde_json::from_slice(&std::fs::read(fix(&format!("scenes/{name}.json"))).expect("capture")).expect("json");
    Scene::from_json(&raw)
}

fn zone() -> Zone { Zone::load_default() }

fn today(z: &Zone) -> Date {
    let l = z.local(T0);
    Date::new(l.year as i32, l.month as u8, l.day as u8)
}

/// The dashboard data every case runs on: the event cache is EMPTY, so EVERY day is a day with no
/// events — the whole point of this chunk.
fn empty_data() -> DashboardData {
    let mut d = DashboardData::default();
    d.theme = "basic".into();
    d.settings.profile = "lite".into();
    d.settings.raw = json!({ "profile": "lite", "timezone": "America/Chicago" });
    d
}

/// The day cell the loop presses: the first `div.daycell` its own action table resolves to its own
/// popup (empty or not: this chunk's whole point), with the date the popup must be for.
///
/// FX19: the box returned is the cell's PAINTED box, not its capture box. A press is hit-tested
/// against the frame as painted — every region item moved by the port's live top
/// (`regions::blit`/`hitscene::for_tap`) — and the loop opens the grid at the current week
/// (`snapback::restore_home` → `actions::calendar_home_top`), so the capture's own y is `top` px
/// below where that cell is on screen. Cells whose painted box the port does not show are skipped.
fn day_cell(sc: &Scene, z: &Zone) -> (String, [f64; 4], Date) {
    let cal = regions::detect_scene(sc, &[]).into_iter()
        .find(|g| g.name == "calendar").expect("the capture paints the calendar port");
    // `scroll_to` clamps: a capture with fewer rows than the home offset opens at its own end.
    let top = actions::calendar_home_top(sc).min(cal.scroller.max());
    let port = cal.rect;
    for (o, r) in boxes(sc) {
        if !o.split('>').last().is_some_and(|s| s.starts_with("div.daycell")) || r[3] < 40.0 {
            continue;
        }
        let painted = [r[0], r[1] - top, r[2], r[3]];
        if painted[1] < port[1] as f64 + 2.0 || painted[1] + painted[3] > port[3] as f64 - 2.0 {
            continue;
        }
        if let Some(Action::DayPopup { date }) = actions::resolve(sc, today(z), &o, TapGesture::Tap) {
            return (o, painted, date);
        }
    }
    panic!("the capture paints a day cell that resolves to its popup");
}

fn boxes(sc: &Scene) -> Vec<(String, [f64; 4])> {
    dashgo_kiosk::scene_build::box_items(sc).into_iter().map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect()
}

fn runs(sc: &Scene) -> Vec<(String, String, [f64; 4])> {
    dashgo_kiosk::scene_build::text_run_boxes(sc).into_iter().map(|(o, t, r)| (o, t, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect()
}

fn centre(r: [f64; 4]) -> (f64, f64) { (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0) }

fn find<'a>(bs: &'a [(String, [f64; 4])], suffix: &str) -> Option<[f64; 4]> {
    bs.iter().find(|(o, _)| o.ends_with(suffix)).map(|(_, r)| *r)
}

// ---- the writeback registry stub (the device server's `/api/calendar/writeback/status`) --------

struct Stub {
    port: u16,
    stop: Arc<AtomicBool>,
}

impl Stub {
    /// `writable` decides whether the status has one ACTIVE calendar (⇒ `calwrite::day_add()`).
    fn start(writable: bool) -> Stub {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind stub");
        let port = l.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let s2 = stop.clone();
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
                let payload = if route == calwrite::STATUS_PATH { status.clone() } else { "{\"ok\":true}".to_string() };
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}", payload.len()).as_bytes());
            }
        });
        Stub { port, stop }
    }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); }
}

// ---- the frame recorder: no pixmaps needed, only WHICH frame painted and WHEN ----------------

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

fn drive(sc: Scene, tb: StyleTable, data: DashboardData, q: Vec<(u64, InputEvent)>, secs: u64, port: Option<u16>) -> Vec<u64> {
    let mut h = Rec { t: 0, q, end: secs, frames: Vec::new() };
    let mut src = Cap { sc, table: tb };
    let loader: Option<Loader> = Some(Arc::new(move || data.clone()));
    let opts = RunOpts { port, seconds: Some(secs), scene: None, png: None, messages: None };
    let _ = run(&mut h, &opts, &mut src, loader);
    h.frames
}

fn state_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("dgrun-fx15-{tag}-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()));
    std::fs::create_dir_all(&d).expect("tmp dir");
    // SAFETY: single-threaded test setup; the kiosk reads this once per process.
    unsafe { std::env::set_var("DASHGO_KIOSK_STATE_DIR", &d) }
    d
}

// ---- the surface, built by the loop's OWN seam -------------------------------------------------

/// Run `daypop::dispatch` for `date` over the capture and hand back the slot plus the composed
/// scene — the production build, not a layout re-derivation.
///
/// FX58: `calendarWritebackMountDayAdd` mounts the row from a PROMISE
/// (`calendar-writeback.js:165-170`), so the frame the popup OPENED on paints without it and the
/// row arrives when the registry answers — adopted with no further press. [`open_day`] settles
/// that answer (`calcap::wait`, the same fold `calcap::poll` runs per frame) so the surface it
/// hands back is the one the reader ends up looking at.
fn open_day(date: Date, data: &DashboardData, base: &Scene, tb: &StyleTable, rp: &mut Replay) -> (OverlaySlot, Scene) {
    let z = zone();
    let t = today(&z);
    let today_ms = z.utc_from_local_pick(t.y as i64, t.m as i64, t.d as i64, 0, 0, 0, false);
    let mut slot = OverlaySlot::new();
    let mut regs = regions::detect_scene(base, &[]);
    let line = daypop::dispatch(&Action::DayPopup { date }, &mut slot, data, &z, t, Some(tb), base, base, VP, &mut regs, rp);
    assert!(line.is_empty(), "the empty day's popup opens silently, got {line:?}");
    // The row is NOT in the frame that opened the popup — that is 1.5.26's first frame.
    let opened = compose_over(base, &slot);
    assert!(find(&boxes(&opened), "div.calendar-writeback-day-add[0]").is_none(),
        "the open frame paints no `+ Add event` row: `calendarWritebackMountDayAdd` appends it");
    let _ = calcap::wait(2_000, &mut slot, tb, base, rp);
    let composed = compose_over(base, &slot);
    (slot, composed)
}

// =============================================================================================
// 1. the DEVICE path: an empty day cell opens its popup and its `+ Add event` row reaches the
//    create form for THAT day
// =============================================================================================

#[test]
fn an_empty_days_add_row_opens_the_create_form_for_that_day() {
    let _g = serial();
    // FX52: the writeback surface's globals outlive a case in one process.
    dashgo_kiosk::kiosk::calwrite_tap::reset();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let _dir = state_dir("add");
    let stub = Stub::start(true);
    calwrite::invalidate();
    msgopts::use_port(Some(stub.port)); // the direct build reads the registry through this port
    assert!(calwrite::day_add(), "one active calendar ⇒ the row is mounted");
    let z = zone();
    let sc = capture("dash_1920x1080");
    let tb = table();
    let (_, cell, date) = day_cell(&sc, &z);
    let data = empty_data();
    // The row's box comes from the SAME builder the loop runs (armed, never re-derived).
    let (_, composed) = open_day(date, &data, &sc, &tb, &mut rp);
    let add = find(&boxes(&composed), "div.calendar-writeback-day-add[0]>button.calendar-writeback-btn.primary[0]")
        .expect("the writable registry paints the `+ Add event` row");
    let (cx, cy) = centre(cell);
    let (ax, ay) = centre(add);
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 500, cx, cy); // the day cell — a day with NO events
    press(&mut q, 1_200, ax, ay); // its `+ Add event` row
    let frames = drive(sc.clone(), table(), data, q, 2_600, Some(stub.port));

    let opened = frames.iter().find(|t| **t >= 560 && **t < 1_200).unwrap_or_else(|| {
        panic!("an empty day cell must open its popup; the loop presented no frame after the press: {frames:?}")
    });
    assert!(*opened >= 560, "the popup's frame is the press's own");
    let payload = dashgo_kiosk::kiosk::calwrite_tap::witness_payload(&z).expect(
        "the `+ Add event` row opens the create form (no form was up: the row was never reachable)",
    );
    let want = z.utc_from_local_pick(date.y as i64, date.m as i64, date.d as i64, 9, 0, 0, false);
    assert_eq!(payload["startMs"], json!(want), "the form is for the day that was tapped ({date:?}), at 09:00 local");
    assert_eq!(payload["calUrl"], json!(SRC), "and for the writable calendar the registry offered");
    assert!(frames.iter().any(|t| *t >= 1_200), "the form itself then paints: {frames:?}");
}

// =============================================================================================
// 2. the surface: `.dt-empty` "No events.", the day's own head, NO view bar, the writeback row
// =============================================================================================

#[test]
fn an_empty_day_paints_no_events_and_no_view_bar() {
    let _g = serial();
    // FX52: the writeback surface's globals outlive a case in one process.
    dashgo_kiosk::kiosk::calwrite_tap::reset();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let stub = Stub::start(true);
    calwrite::invalidate();
    msgopts::use_port(Some(stub.port));
    assert!(calwrite::day_add(), "one active calendar ⇒ the row is mounted");
    let z = zone();
    let sc = capture("dash_1920x1080");
    let tb = table();
    let (_, _, date) = day_cell(&sc, &z);
    let (slot, composed) = open_day(date, &empty_data(), &sc, &tb, &mut rp);
    assert!(slot.is_open(), "the empty day opens a surface at all");
    let bs = boxes(&composed);
    let empty = find(&bs, "div.dt-empty[0]").expect("`div.dt-empty` (`day-popup.js:153`)");
    let text = runs(&composed).into_iter().find(|(o, _, _)| o.ends_with("div.dt-empty[0]~t0"));
    let (_, body, _) = text.expect("`.dt-empty` paints its own text run");
    assert_eq!(body, "No events.", "1.5.26's copy, verbatim");
    assert!(empty[2] <= panel_w(&bs) && empty[3] > 0.0, "the line box sits inside the panel: {empty:?}");
    // The head is the day's own: `#popwhen` counts ZERO events (`popupOpenTransaction`).
    let when = runs(&composed).into_iter().find(|(o, _, _)| o.ends_with("div#popwhen[1]~t0"));
    assert_eq!(when.map(|(_, t, _)| t), Some("0 events".to_string()), "the head counts the day's own events");
    // NO view bar: `showDayPopup` returns before `dtBuildViewBar` on this branch (`:151-154`).
    assert!(find(&bs, "div.dt-viewbar[0]").is_none(), "an empty day has no Timeline/List bar");
    assert!(find(&bs, "div.dt-viewtoggle[0]").is_none(), "and no toggle");
    // The writeback row IS there (a calendar is writable) — first child of `.dt-popup-session`.
    let add = find(&bs, "div.calendar-writeback-day-add[0]").expect("`calendarWritebackMountDayAdd`");
    assert!(empty[1] >= add[1] + add[3], "the `.dt-empty` line follows the row in the session: row {add:?} line {empty:?}");
    assert!(find(&bs, "div.dt-list-card[0]").is_none() && find(&bs, "div.dt-event[0]").is_none(), "no cards on an empty day");
}

fn panel_w(bs: &[(String, [f64; 4])]) -> f64 { find(bs, "div.daytimelinepop#pop[0]").map(|r| r[2]).unwrap_or(0.0) }

// =============================================================================================
// 3. NO writable calendar: the popup still opens, `.dt-empty` alone, and the row is not there
// =============================================================================================

#[test]
fn an_empty_day_with_no_writable_calendar_still_opens_without_the_row() {
    let _g = serial();
    // FX52: the writeback surface's globals outlive a case in one process.
    dashgo_kiosk::kiosk::calwrite_tap::reset();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let stub = Stub::start(false);
    calwrite::invalidate();
    msgopts::use_port(Some(stub.port));
    assert!(!calwrite::day_add(), "no active calendar ⇒ no writeback row");
    let z = zone();
    let sc = capture("dash_1920x1080");
    let tb = table();
    let (_, _, date) = day_cell(&sc, &z);
    let data = empty_data();
    let (mut slot, composed) = open_day(date, &data, &sc, &tb, &mut rp);
    let bs = boxes(&composed);
    assert!(slot.is_open(), "the popup opens with or without a writable calendar");
    assert!(find(&bs, "div.dt-empty[0]").is_some(), "`.dt-empty` is the whole body");
    assert!(find(&bs, "div.calendar-writeback-day-add[0]").is_none(), "no writable calendar ⇒ no `+ Add event` row");
    // A press where the row would have been belongs to the slot's own rules: nothing opens.
    let panel = find(&bs, "div.daytimelinepop#pop[0]").expect("panel");
    let (x, y) = (panel[0] + panel[2] - 60.0, panel[1] + 100.0);
    assert!(!dashgo_kiosk::kiosk::calwrite_tap::tap(&mut slot, x, y, T0, &z, &tb, &sc, &mut rp), "no form opens");
    assert!(dashgo_kiosk::kiosk::calwrite_tap::witness_payload(&z).is_none(), "and none is armed");
    // The device path agrees: the empty cell still opens a surface on the loop.
    let _dir = state_dir("nowrite");
    let (cx, cy) = centre(day_cell(&sc, &z).1);
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 500, cx, cy);
    let frames = drive(sc.clone(), table(), data, q, 1_400, None);
    assert!(frames.iter().any(|t| *t >= 560), "an empty day with no writable calendar still opens its popup: {frames:?}");
}
