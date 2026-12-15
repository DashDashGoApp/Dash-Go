#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX62-2 — the calendar-writeback REGISTRY read at PRESS time is off the frame thread (Q70).
//!
//! 1.5.26 (`app/ui/js/calendar-event-form.js:128-131`):
//! `let status=options.status||null; if(!status)status=await calendarWritebackStatus();` — the read
//! comes FIRST, and the await leaves the surface under the popup exactly as it was; only the answer
//! opens the form (`if(!calendars.length)return;`). The kiosk answered the same question with the
//! BLOCKING door (`calwrite::status()`) from the press seam, so a cold cache froze input, the clock
//! and the glass for up to `CONNECT_TIMEOUT` 1.5 s / `READ_TIMEOUT` 5 s on the frame thread.
//!
//! Proofs:
//! 1. a cold-cache press returns at once, paints nothing new, and the registry read really left
//!    (the stub counted it); the answer then opens the form with the registry's own calendars.
//! 2. THE DEVICE PATH (`kiosk::run`, FakeHost): the day popup's `+ Add event` row is pressed while
//!    the cache is COLD (the test's host drops it exactly as `calwrite::invalidate` does after a
//!    write on the lane) and the stub holds the answer 600 ms — frames keep presenting through the
//!    hold and the form arrives with no further press.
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
use dashgo_kiosk::kiosk::overlay::{compose_over, OverlaySlot};
use dashgo_kiosk::kiosk::{actions, calcap, calwrite, calwrite_tap, daypop, msgopts, popup_lanes, regions, Host, Loader, RunOpts, SceneSource, run};
use dashgo_kiosk::kiosk::actions::{Action, Date};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{box_items, text_run_boxes};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;

const VP: (f64, f64) = (1920.0, 1080.0);
/// Midday wall clock (2026-06-08T17:33Z): deterministic pin, no night dim.
const T0: i64 = 1_781_050_400_000;
const SRC: &str = "sample://cal/writeback";

/// `calwrite::STATUS`, `msgopts`'s port and the lanes are process-wide: one case at a time.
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

fn capture(name: &str) -> Scene {
    let raw: Value = serde_json::from_slice(&std::fs::read(fix(&format!("scenes/{name}.json"))).expect("capture")).expect("json");
    Scene::from_json(&raw)
}

fn boxes(sc: &Scene) -> Vec<(String, [f64; 4])> {
    box_items(sc).into_iter().map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect()
}

// ---- the registry stub (`/api/calendar/writeback/status`) --------------------------------------

struct Stub {
    port: u16,
    stop: Arc<AtomicBool>,
    hits: Arc<AtomicUsize>,
    /// Set by the case when the read it cares about is due: from then on the stub HOLDS every answer.
    hold: Arc<AtomicBool>,
}

impl Stub {
    /// `hold_from` = the index of the first request the stub HOLDS for `hold_ms` (so a case can let
    /// the popup's own capability reads answer at once and hold the PRESS's read).
    fn start(hold_from: usize, hold_ms: u64) -> Stub {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind stub");
        let port = l.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let hits = Arc::new(AtomicUsize::new(0));
        let (s2, h2) = (stop.clone(), hits.clone());
        let hold = Arc::new(AtomicBool::new(false));
        let g2 = hold.clone();
        let status = json!({
            "enabled": true, "requirePin": false,
            "calendars": [{
                "source": SRC, "name": "Sample", "provider": "caldav", "writable": true,
                "enabled": true, "sync": "", "state": "", "deleteAllowed": true
            }]
        }).to_string();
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
                let mut hold = 0;
                let payload = if route == calwrite::STATUS_PATH {
                    let n = h2.fetch_add(1, Ordering::SeqCst);
                    if n >= hold_from || g2.load(Ordering::SeqCst) {
                        hold = hold_ms;
                    }
                    status.clone()
                } else {
                    "{\"ok\":true}".to_string()
                };
                if hold > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(hold));
                }
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}", payload.len()).as_bytes());
            }
        });
        Stub { port, stop, hits, hold }
    }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); }
}

/// A day popup opened over the capture (the seam case's starting surface).
fn day_base() -> DashboardData {
    let mut d = DashboardData::default();
    d.theme = "basic".into();
    d.settings.profile = "lite".into();
    d.settings.raw = json!({ "profile": "lite", "timezone": "America/Chicago" });
    d.events = EventsCache::from_value(&json!({ "events": [] }));
    d
}

// =============================================================================================
// 1. the SEAM: a cold cache never blocks the press, and the answer opens the form
// =============================================================================================

#[test]
fn a_cold_cache_press_dials_the_registry_and_paints_nothing_new() {
    let _g = serial();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let stub = Stub::start(1, 400);
    calwrite::invalidate();
    calcap::clear();
    calwrite_tap::reset();
    msgopts::use_port(Some(stub.port));
    let (b, tb, z) = (capture("dash_1920x1080"), table(), zone());
    let d = day_base();
    // A DAY POPUP is the surface the press comes from (`+ Add event`).
    let mut slot = OverlaySlot::new();
    let l = z.local(T0);
    let today = Date::new(l.year as i32, l.month as u8, l.day as u8);
    let mut regs = regions::detect_scene(&b, &[]);
    let line = daypop::dispatch(&Action::DayPopup { date: today }, &mut slot, &d, &z, today, Some(&tb), &b, &b, VP, &mut regs, &mut rp);
    assert!(line.is_empty(), "the day opens silently, got {line:?}");
    let before = compose_over(&b, &slot);
    let stamp = slot.stamp();
    assert!(calwrite::cached().is_none(), "the cache really is cold");

    // THE PRESS. On the base this call was `calwrite::status()` — a blocking GET the stub holds 400 ms.
    let t0 = Instant::now();
    let day_ms = z.utc_from_local_pick(l.year, l.month as i64, l.day as i64, 0, 0, 0, false);
    assert!(calwrite_tap::open_create(&mut slot, Some(day_ms), &z, T0, &tb, &b, &mut rp), "the press is consumed");
    let took = t0.elapsed();
    assert!(took.as_millis() < 150, "the press must not wait for the registry (took {} ms; the stub holds it 400 ms)", took.as_millis());
    // 1.5.26 paints the surface under the popup until the answer lands: nothing moved.
    assert_eq!(slot.stamp(), stamp, "the press frame paints no new surface");
    let after = compose_over(&b, &slot);
    assert_eq!(boxes(&before).len(), boxes(&after).len(), "the frame is the surface the press came from");
    assert!(calwrite_tap::witness_payload(&z).is_none(), "no form is up yet");
    // THE READ REALLY LEFT (`calendarWritebackStatus` is one fetch), and it was NOT waited for.
    let mut opened = false;
    for _ in 0..4_000 {
        popup_lanes::poll(&mut slot, Some(&tb), &b, &mut rp);
        if calwrite_tap::witness_payload(&z).is_some() {
            opened = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(opened, "the answer opened the surface");
    assert!(stub.hits.load(Ordering::SeqCst) >= 1, "the registry read was dialled, not skipped");
    let payload = calwrite_tap::witness_payload(&z).expect("the create form is up");
    assert_eq!(payload["title"], json!(""), "a new event");
    assert_eq!(payload["allDay"], json!(false));
    let (_, source, _) = calwrite_tap::witness_state().expect("the form's state");
    assert_eq!(source, SRC, "the form's calendar is the row the registry answered");
    let _ = T0;
    let _ = text_run_boxes(&after);
    drop(stub);
    calwrite_tap::reset();
    msgopts::use_port(None);
}

// =============================================================================================
// 2. the DEVICE PATH: a held registry answer never stops the loop, and the form still arrives
// =============================================================================================

struct Rec {
    t: u64,
    q: Vec<(u64, InputEvent)>,
    end: u64,
    frames: Vec<u64>,
    /// The press whose arrival drops the registry cache (the test's own "a write landed on the lane").
    drop_cache_at: u64,
    dropped: bool,
    /// The stub's gate: set with the drop, so the PRESS's read is the one the server holds.
    hold: Arc<AtomicBool>,
    /// How long the press took to come back to the loop: the time from handing the row's press to
    /// the frame thread to the frame thread asking for input again. The base blocked inside
    /// `open_create` on `calwrite::status()`, so this is >= the whole held answer.
    press_ms: Option<u128>,
    press_at: Option<std::time::Instant>,
}

impl Host for Rec {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { T0 }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        if let Some(t0) = self.press_at.take() {
            if self.press_ms.is_none() {
                self.press_ms = Some(t0.elapsed().as_millis());
            }
        }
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
        // `calwrite_form::save` / `delete` / `calwrite_write::skip` drop the cache from the LANE
        // worker the moment a write succeeds (`calwrite::invalidate`). This is that drop, landed
        // just before the press that must not wait for the re-read.
        if !self.dropped && !out.is_empty() && self.t >= self.drop_cache_at {
            self.dropped = true;
            calwrite::invalidate();
            self.hold.store(true, Ordering::SeqCst);
            self.press_at = Some(std::time::Instant::now());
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

/// The day cell the loop presses (its PAINTED box, with the date the popup must be for).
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

use dashgo_kiosk::kiosk::actions::TapGesture;

#[test]
fn the_loop_presents_while_the_form_registry_read_is_held() {
    let _g = serial();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let _dir = state_dir("reg");
    // The day popup's OWN capability reads (one per press event) answer at once; the ROW's read —
    // the press under test — is HELD 2 s, so frames fall inside the hold whatever the clock cadence.
    let stub = Stub::start(usize::MAX, 1_500);
    calwrite::invalidate();
    calcap::clear();
    calwrite_tap::reset();
    msgopts::use_port(Some(stub.port));
    let z = zone();
    let sc = capture("dash_1920x1080");
    let tb = table();
    let (cell, date) = day_cell(&sc, &z);
    let mut d = day_base();
    // Seconds shown: the loop wakes every clock second, so a held answer is adopted inside the window.
    d.settings.show_seconds = true;

    // The `+ Add event` row's box, read off a probe that runs the SAME build off the loop.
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

    // The loop: the day cell at 500 ms, the ROW at 1600 ms — the host drops the registry cache at
    // 1000 ms (a write landed on the lane), so the row's press finds it COLD.
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 500, cell[0] + cell[2] / 2.0, cell[1] + cell[3] / 2.0);
    press(&mut q, 2_400, ax, ay);
    let mut h = Rec { t: 0, q, end: 4_200, frames: Vec::new(), drop_cache_at: 2_400, dropped: false, hold: stub.hold.clone(), press_ms: None, press_at: None };
    let mut src = Src { sc, table: table() };
    let loader: Option<Loader> = Some(Arc::new(move || d.clone()));
    let opts = RunOpts { port: Some(stub.port), seconds: Some(4_200), scene: None, png: None, messages: None };
    let _ = run(&mut h, &opts, &mut src, loader);

    // The press really dialled its OWN registry read: the two reads before it are the day popup's
    // (one per press event, `daypop::open` → `calcap::arm_day`), this one is the row's.
    assert!(stub.hits.load(Ordering::SeqCst) >= 3, "the press's own registry read went out (hits {})", stub.hits.load(Ordering::SeqCst));
    assert!(h.dropped, "the host dropped the registry cache before the row's press");
    // THE FRAME THREAD DID NOT WAIT: the loop got control back at once (its own cadence is ~50 ms
    // while a request is out). On the base the press blocked inside `open_create` on
    // `calwrite::status()` for the whole 1.5 s the stub held the answer.
    let press_ms = h.press_ms.expect("the row's press reached the loop");
    assert!(press_ms < 400, "the press returned to the loop before the registry answered (took {press_ms} ms; the stub held it 1.5 s)");
    // … and the form arrived with no further press.
    let payload = calwrite_tap::witness_payload(&z)
        .expect("the `+ Add event` row opened the create form once the registry answered");
    assert_eq!(payload["startMs"], json!(z.utc_from_local_pick(date.y as i64, date.m as i64, date.d as i64, 9, 0, 0, false)),
        "the form is for the day the popup showed");
    calwrite_tap::reset();
    msgopts::use_port(None);
}
