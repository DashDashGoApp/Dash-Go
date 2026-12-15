#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX65 — the app-calendar GROUP popup's (chores / maintenance / routines) opening day read is off
//! the frame thread, and the popup paints 1.5.26's PRE-ANSWER body while it is out.
//!
//! 1.5.26 (`app-calendar-actions.js:73-186`) commits a `popupOpenTransaction` surface carrying the
//! intro (`Checking chores…` / `Checking maintenance tasks…` / `Checking person-centered routine
//! checklists…`), the calendar cell's own titles as read-only `Checking…` rows (chores/maintenance
//! only) and the `appgroup-open-action` button — and only THEN awaits
//! `appCalendarActionRequest("/api/<owner>/day?date=…")`, whose `.then(render)` replaces the body.
//! The await never freezes the page, and a close aborts the read (`:23-30`).
//!
//! The kiosk read the day with a BLOCKING `http::get` from the press seam, so the tap that opened
//! the popup froze input, the clock and the glass for the whole read. Proofs:
//!
//! 1. the SEAM: the press returns at once, paints the pre-answer body (the open action and the
//!    cell's own `Checking…` rows — no `article.appgroup-action-row`), the read really left, a
//!    second press on the same chip while it is out reuses it (ONE request per popup key), and the
//!    answer replaces the body with the server's day;
//! 2. THE DEVICE PATH (`kiosk::run`, FakeHost): the chip is pressed while the stub HOLDS the answer
//!    — the loop keeps presenting, every frame it presents during the hold is the PRE-ANSWER body,
//!    the press does not wait, and the answer paints the rows with no further press;
//! 3. closing before the answer drops it: no frame ever paints a day row, and the lane counts the
//!    stale answer as dropped (1.5.26's `AbortController`).
//!
//! The lane, the popup context and the `msgopts` port are process-global: one case at a time.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tiny_skia::Pixmap;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture};
use dashgo_kiosk::kiosk::overlay::{compose_over, OverlaySlot};
use dashgo_kiosk::kiosk::{msgopts, popup_lanes, regions, simplepop, Host, Loader, RunOpts, SceneSource, run};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::simplepop_dates::Day;
use dashgo_kiosk::scene_build::simplepop_writes::ROW_BASE;
use dashgo_kiosk::scene_build::{box_items, text_runs};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;

/// Midday wall clock (2026-06-08T17:33Z): deterministic pin, no night dim.
const T0: i64 = 1_781_050_400_000;

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}

fn replay() -> Option<Replay> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(Replay::new(load_faces(&dir)))
}

fn zone() -> Zone {
    Zone::load_default()
}

fn table() -> StyleTable {
    StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table")
}

fn capture(name: &str) -> Scene {
    let raw: Value = serde_json::from_slice(&std::fs::read(fix(&format!("scenes/{name}.json"))).expect("capture")).expect("json");
    Scene::from_json(&raw)
}

/// The base dashboard the popup paints over: the SAME build `tests/simple_popup_capture.rs` joins.
fn base_scene(tb: &StyleTable, rp: &mut Replay) -> Scene {
    use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, DashScene};
    use dashgo_kiosk::visual::feed::Scene as FeedScene;
    let payload: Value = serde_json::from_slice(&std::fs::read(fix("payload/dash.json")).expect("payload")).expect("json");
    let fs = FeedScene::load(fix("scenes/dash_1920x1080.json").to_str().unwrap());
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let chrome = dashgo_kiosk::scene_build::keys::CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    let (vw, vh) = (tb.viewport[0] as f64, tb.viewport[1] as f64);
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let z = zone();
    build_dashboard(&data, &seam, (vw, vh), "lite", &clock, &z, &chrome, tb, rp).scene
}

/// Every painted text run of the OVERLAID frame, in paint order.
fn texts(base: &Scene, slot: &OverlaySlot) -> Vec<String> {
    text_runs(&compose_over(base, slot)).into_iter().map(|(_, t, _, _)| t).collect()
}

/// The popup's painted hit ids, in paint order.
fn hit_ids() -> Vec<u16> {
    simplepop::witness_hits().into_iter().map(|(id, _)| id).collect()
}

// ---- the day-read stub --------------------------------------------------------------------------

/// A loopback control server: answers `/api/<owner>/day?date=…` with `day`, HOLDS it `hold_ms`
/// while counting, and answers everything else with `{}`.
struct Stub {
    port: u16,
    reads: Arc<Mutex<Vec<String>>>,
    helds: Arc<AtomicUsize>,
    /// True while the stub is sitting on a held answer: the loop's frames land inside this window.
    holding: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    fn start(hold_ms: u64, day: Value) -> Stub {
        Stub::start_gated(hold_ms, day, None)
    }

    /// A stub whose held answer is released by an EVENT (`gate`), not by the clock: the case that
    /// closes the popup before the answer sets the gate from the loop's own post-close frame, so
    /// the answer really crosses the close on a loaded machine instead of racing a fixed hold.
    /// `hold_ms` (when set) is a wall-clock CAP on the wait; the gate normally wins.
    fn start_gated(hold_ms: u64, day: Value, gate: Option<Arc<AtomicBool>>) -> Stub {
        let l = TcpListener::bind(("127.0.0.1", 0)).expect("bind stub");
        let port = l.local_addr().unwrap().port();
        let reads = Arc::new(Mutex::new(Vec::new()));
        let helds = Arc::new(AtomicUsize::new(0));
        let holding = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let (r2, h2, g2, s2) = (reads.clone(), helds.clone(), holding.clone(), stop.clone());
        std::thread::spawn(move || {
            for conn in l.incoming() {
                if s2.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(mut c) = conn else { continue };
                let mut buf = vec![0u8; 1 << 16];
                let n = c.read(&mut buf).unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let line = text.lines().next().unwrap_or("").to_string();
                let path = line.split(' ').nth(1).unwrap_or("/").to_string();
                r2.lock().unwrap().push(line);
                let body = if path.contains("/day?date=") {
                    h2.fetch_add(1, Ordering::SeqCst);
                    if hold_ms > 0 || gate.is_some() {
                        g2.store(true, Ordering::SeqCst);
                        let cap = if hold_ms > 0 { hold_ms } else { 10_000 };
                        let t0 = std::time::Instant::now();
                        // Hold until the gate opens (the popup really closed) or the cap expires.
                        while gate.as_ref().is_none_or(|g| !g.load(Ordering::SeqCst))
                            && t0.elapsed().as_millis() < cap as u128
                        {
                            std::thread::sleep(std::time::Duration::from_millis(1));
                        }
                        g2.store(false, Ordering::SeqCst);
                    }
                    day.to_string()
                } else {
                    "{}".into()
                };
                let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        Stub { port, reads, helds, holding, stop }
    }

    fn requests(&self) -> Vec<String> {
        self.reads.lock().unwrap().clone()
    }

    /// Only the day reads (the loop's own todo/oauth streams hit the same stub).
    fn day_reads(&self) -> Vec<String> {
        self.requests().into_iter().filter(|l| l.contains("/day?date=")).collect()
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The chore day payload: one assigned chore with its server identifier (`render(items)`).
fn chore_day() -> Value {
    json!({"items": [{"assignmentId": "a7", "choreName": "Dishes", "personName": "Alex", "status": "assigned"}], "completed": 0})
}

// =============================================================================================
// 1. the SEAM: the press paints the pre-answer body, then the answer replaces it
// =============================================================================================

#[test]
fn the_press_paints_the_pre_answer_body_and_the_answer_replaces_it() {
    let _g = serial();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let stub = Stub::start(1_200, chore_day());
    msgopts::use_port(Some(stub.port));
    let tb = table();
    let base = base_scene(&tb, &mut rp);
    let (date, today) = (Day::new(2026, 7, 21), Day::new(2026, 7, 24));
    // The calendar cell's own titles, which 1.5.26 hands to `appCalendarActionPendingRows`.
    let titles = vec!["Dishes".to_string(), "Dishes".to_string(), "  ".to_string()];
    let mut slot = OverlaySlot::new();

    // THE PRESS. On the base this call was `group_payload` — a blocking GET the stub holds 1.2 s.
    let t0 = Instant::now();
    assert!(simplepop::open_group(&mut slot, "chore-wheel", date, &titles, today, &tb, &base, &mut rp), "the group popup opens");
    let took = t0.elapsed();
    assert!(took.as_millis() < 150, "the press must not wait for the day read (took {} ms; the stub holds it 1.2 s)", took.as_millis());
    assert!(slot.is_open(), "the popup is up in the press frame");
    // 1.5.26's PRE-ANSWER body: `Checking chores…`, the cell's own titles as read-only rows (DEDUPED
    // and blank-skipped, `:13-22`), and the open action. Nothing actionable is painted yet.
    let body = texts(&base, &slot);
    assert!(body.iter().any(|t| t == "Checking chores…"), "the pre-answer intro: {body:?}");
    assert!(body.iter().any(|t| t == "Dishes"), "the cell's own title stands in: {body:?}");
    assert!(body.iter().any(|t| t == "Open Chore Wheel"), "the popup's own action: {body:?}");
    assert_eq!(hit_ids().iter().filter(|i| **i >= ROW_BASE).count(), 0, "no day row exists before the answer");
    assert_eq!(hit_ids(), vec![500, 400], "one pending row and the open action");

    // THE READ REALLY LEFT (`/api/chore-wheel/day?date=…`, `:86`), and it was not waited for.
    for _ in 0..4_000 {
        if !stub.day_reads().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(stub.day_reads(), vec![format!("GET /api/chore-wheel/day?date={} HTTP/1.1", date.iso())]);
    assert_eq!(stub.helds.load(Ordering::SeqCst), 1, "the stub really held the read");
    // A second press on the SAME chip while its read is out reuses that read: ONE request per
    // popup key (`req_lane`'s own refusal), and the pending body is repainted.
    assert!(simplepop::open_group(&mut slot, "chore-wheel", date, &titles, today, &tb, &base, &mut rp), "the second press re-opens it");
    assert_eq!(stub.day_reads().len(), 1, "one read in flight for one popup key: {:?}", stub.requests());

    // THE ANSWER (`render(payload)`, `:88`): `{n} chore · {done} complete.` and the real rows.
    let mut painted = false;
    for _ in 0..6_000 {
        if popup_lanes::poll(&mut slot, Some(&tb), &base, &mut rp) {
            painted = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(painted, "the day answer is adopted by the frame seam");
    let body = texts(&base, &slot);
    assert!(body.iter().any(|t| t == "1 chore · 0 complete."), "the intro is the server's count: {body:?}");
    assert!(!body.iter().any(|t| t == "Checking chores…"), "the pre-answer intro is gone: {body:?}");
    // FIDELITY: the day row is a real `article.appgroup-action-row` (the writes hang off it), with
    // the payload's title and the server's own status line.
    let items = slot.active().expect("open").painted();
    assert!(items.iter().any(|i| i.owner.as_deref().is_some_and(|o| o.contains("article.appgroup-action-row"))), "a real row, not a placeholder");
    assert!(body.iter().any(|t| t == "Dishes — Alex"), "the chore and its person: {body:?}");
    assert_eq!(hit_ids(), vec![ROW_BASE, 400], "the row is the popup's write target + the open action");
    msgopts::use_port(None);
}

// =============================================================================================
// 1b. the read's own DEADLINE: a server that never answers cannot wedge the popup's key
// =============================================================================================

#[test]
fn a_server_that_never_answers_cannot_wedge_the_key() {
    let _g = serial();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    // The stub never answers inside the client's own budget: one `http::get` is bounded by
    // `data::http::TOTAL_DEADLINE` (3 s), headers and body together.
    let stub = Stub::start(6_000, chore_day());
    msgopts::use_port(Some(stub.port));
    let tb = table();
    let base = base_scene(&tb, &mut rp);
    let (date, today) = (Day::new(2026, 7, 21), Day::new(2026, 7, 24));
    let mut slot = OverlaySlot::new();
    assert!(simplepop::open_group(&mut slot, "chore-wheel", date, &[], today, &tb, &base, &mut rp));
    assert_eq!(simplepop::witness_group_reads().0, 1, "the read is out");
    let mut painted = false;
    for _ in 0..9_000 {
        if popup_lanes::poll(&mut slot, Some(&tb), &base, &mut rp) {
            painted = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(painted, "the read gives up on its own and the popup repaints");
    // `.catch`: the transport's own line has no `error` of its own, so the popup's sentence stands.
    let body = texts(&base, &slot);
    assert!(body.iter().any(|t| t == "Chores are unavailable."), "the failed-read sentence: {body:?}");
    assert!(!body.iter().any(|t| t == "Checking chores…"), "it is not left hanging on the intro: {body:?}");
    assert_eq!(simplepop::witness_group_reads().0, 0, "the popup key is free again");
    msgopts::use_port(None);
}

// =============================================================================================
// 2. the DEVICE PATH: a held day read never stops the loop, and the body still arrives
// =============================================================================================

/// The EVENT a case ends on. The stub holds its answer on another thread and the reply crosses a
/// loopback socket, so a fixed virtual deadline raced the machine: under load the run could end
/// before the open popup painted its row, or before the closed popup's stale answer was polled.
enum Done {
    /// The answer reached the glass (a presented frame carries a day row).
    Row,
    /// The lane's stale-drop counter passed this value (the close's `bump` dropped the answer).
    Dropped(u64),
}

/// The frame record: what the glass showed, frame by frame, with the press's own return time.
struct Rec {
    t: u64,
    q: Vec<(u64, InputEvent)>,
    end: u64,
    /// Every presented frame: (the stub was holding the answer, the popup's hit ids, the loop's
    /// virtual clock). The clock lets a case scope itself to frames ITS OWN press produced — the
    /// popup context and its hit witness are process-global, so a case that ran earlier can leave
    /// a painted surface behind (the cases are serialised, not ordered).
    frames: Vec<(bool, Vec<u16>, u64)>,
    press_at: Option<Instant>,
    press_ms: Option<u128>,
    holding: Arc<AtomicBool>,
    done: Done,
    /// Wall-clock hang guard for the end-extension below (never reached on a healthy machine).
    give_up: Instant,
    /// Set once a frame has been presented AFTER the case's close press (virtual ms): the stub's
    /// held answer is released then, so the answer is guaranteed to cross the close on any load.
    release_after: Option<(u64, Arc<AtomicBool>)>,
}

impl Rec {
    fn satisfied(&self) -> bool {
        match self.done {
            Done::Row => self.frames.iter().any(|(_, ids, _)| ids.iter().any(|i| *i >= ROW_BASE)),
            Done::Dropped(n) => simplepop::witness_group_reads().1 > n,
        }
    }
}

impl Host for Rec {
    fn now_ms(&self) -> u64 {
        self.t
    }
    fn epoch_ms(&self) -> i64 {
        T0
    }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        if let Some(t0) = self.press_at.take() {
            if self.press_ms.is_none() {
                self.press_ms = Some(t0.elapsed().as_millis());
            }
        }
        // The run ends on the EVENT this case asserts (`Done`), not on a virtual deadline: while
        // the answer is still out the run keeps getting 300 ms at a time, so a loaded machine
        // cannot finish the run before the row paints or the stale answer is polled. The 20 s
        // wall-clock cap is a hang guard — if the answer never came, the case's own assertion
        // fails rather than the run spinning.
        if !self.satisfied() && self.give_up.elapsed() < Duration::from_secs(20) && self.t + 300 >= self.end {
            self.end = self.t + 300;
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
        if !out.is_empty() && self.press_ms.is_none() && self.press_at.is_none() {
            self.press_at = Some(Instant::now());
        }
        out
    }
    fn present(&mut self, _pm: &Pixmap, rects: &[[i32; 4]]) {
        if rects.is_empty() {
            return;
        }
        if let Some((after, release)) = &self.release_after
            && self.t > *after {
                release.store(true, Ordering::SeqCst);
            }
        self.frames.push((self.holding.load(Ordering::SeqCst), hit_ids(), self.t));
    }
}

struct Src {
    sc: Scene,
    table: StyleTable,
}

impl SceneSource for Src {
    fn build(&mut self, _d: &DashboardData, _e: i64) -> (Scene, f64) {
        (self.sc.clone(), 0.0)
    }
    fn styles(&self) -> Option<&StyleTable> {
        Some(&self.table)
    }
}

fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, InputEvent::PointerDown { button: 1, x, y, t_ms: t }));
    q.push((t + 60, InputEvent::PointerUp { button: 1, x, y, t_ms: t + 60 }));
}

fn state_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "dgrun-fx65-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()
    ));
    std::fs::create_dir_all(&d).expect("tmp dir");
    // SAFETY: single-threaded test setup; the kiosk reads this once per process.
    unsafe { std::env::set_var("DASHGO_KIOSK_STATE_DIR", &d) }
    d
}

fn data() -> DashboardData {
    let mut d = DashboardData::default();
    d.settings.raw = json!({ "profile": "lite", "timezone": "America/Chicago" });
    d.settings.profile = "lite".into();
    // Seconds shown: the loop wakes every clock second, so a held answer is adopted in the window.
    d.settings.show_seconds = true;
    d
}

/// The app-calendar GROUP chip a tap would fire: its PAINTED centre, the day it opens and its owner.
/// The capture predates the `~g<owner>` mark, so the chip's painted label names the group — exactly
/// what `group_label` falls back to (`actions.rs:309-321`).
fn group_chip(sc: &Scene) -> ((f64, f64), Date, String) {
    let z = zone();
    let l = z.local(T0);
    let today = Date::new(l.year as i32, l.month as u8, l.day as u8);
    let cal = regions::detect_scene(sc, &[]).into_iter().find(|g| g.name == "calendar").expect("the capture paints the calendar port");
    let top = actions::calendar_home_top(sc).min(cal.scroller.max());
    let port = cal.rect;
    for (o, r) in box_items(sc) {
        let Some(leaf) = o.split('>').last() else { continue };
        if !leaf.starts_with("div.ev.appcalgroup") {
            continue;
        }
        let painted = [r[0] as f64, r[1] as f64 - top, r[2] as f64, r[3] as f64];
        if painted[1] < port[1] as f64 + 2.0 || painted[1] + painted[3] > port[3] as f64 - 2.0 {
            continue;
        }
        if let Some(Action::AppGroupPopup { date, group }) = actions::resolve(sc, today, &o, TapGesture::Tap) {
            let owner = dashgo_kiosk::scene_build::simplepop_group::GROUPS
                .iter()
                .find(|(o, label, _)| *o == group || *label == group)
                .map(|(o, _, _)| (*o).to_string());
            if let Some(owner) = owner {
                return ((painted[0] + painted[2] / 2.0, painted[1] + painted[3] / 2.0), date, owner);
            }
        }
    }
    panic!("the capture paints an app-calendar group chip that resolves to its popup");
}

#[test]
fn the_loop_presents_the_pre_answer_body_while_the_day_read_is_held() {
    let _g = serial();
    let Some(_rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let _dir = state_dir("hold");
    // The day read is HELD 1.5 s, so frames fall inside the hold whatever the clock cadence.
    let stub = Stub::start(1_500, chore_day());
    msgopts::use_port(Some(stub.port));
    let sc = capture("dash_1920x1080");
    let tb = table();
    let (chip, date, owner) = group_chip(&sc);
    let want = format!("GET /api/{owner}/day?date={} HTTP/1.1", Day::new(date.y as i64, date.m as i64, date.d as i64).iso());

    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 600, chip.0, chip.1);
    let mut h = Rec { t: 0, q, end: 3_400, frames: Vec::new(), press_at: None, press_ms: None, holding: stub.holding.clone(), done: Done::Row, give_up: Instant::now(), release_after: None };
    let mut src = Src { sc, table: tb };
    let d = data();
    let loader: Option<Loader> = Some(Arc::new(move || d.clone()));
    let opts = RunOpts { port: Some(stub.port), seconds: Some(3_400), scene: None, png: None, messages: None };
    let _ = run(&mut h, &opts, &mut src, loader);

    // THE READ REALLY LEFT, once, and the stub really held it.
    assert_eq!(stub.day_reads(), vec![want.clone()], "exactly one day read for the chip's own owner and day");
    assert!(stub.helds.load(Ordering::SeqCst) >= 1, "the stub held the answer");
    // THE FRAME THREAD DID NOT WAIT. On the base the press blocked inside `group_payload` for the
    // whole 1.5 s the stub held the answer, so no frame reached the glass inside the hold.
    let press_ms = h.press_ms.expect("the chip's press reached the loop");
    assert!(press_ms < 400, "the press returned to the loop before the day answered (took {press_ms} ms; the stub held it 1.5 s)");
    // … and every frame presented INSIDE the hold is 1.5.26's pre-answer body: the open action and
    // no day row at all.
    let held: Vec<&(bool, Vec<u16>, u64)> = h.frames.iter().filter(|(holding, ..)| *holding).collect();
    assert!(!held.is_empty(), "the loop presented while the read was held (frames: {})", h.frames.len());
    for (_, ids, _) in &held {
        assert_eq!(*ids, vec![400], "the pre-answer body paints the open action and no day row ({ids:?})");
    }
    // THE ANSWER painted the full body with no further press: `render(payload)`'s row, which is the
    // popup's own write target.
    let ids = hit_ids();
    assert!(ids.iter().any(|i| *i >= ROW_BASE), "the day row is painted once the answer lands ({ids:?})");
    assert!(ids.contains(&400), "and the popup's own action is still there ({ids:?})");
    assert!(h.frames.iter().any(|(_, ids, _)| ids.iter().any(|i| *i >= ROW_BASE)), "a presented frame carried the row");
    msgopts::use_port(None);
}

// =============================================================================================
// 3. closing before the answer drops it (1.5.26's `AbortController`)
// =============================================================================================

#[test]
fn closing_before_the_answer_drops_it() {
    let _g = serial();
    let Some(_rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let _dir = state_dir("close");
    // The answer is released by the EVENT (a frame presented after the close press), not by a
    // wall-clock hold: the loop's virtual clock can lag real time on a loaded machine, so a fixed
    // 1.5 s hold could let the answer land BEFORE the close and the case would prove nothing.
    let gate = Arc::new(AtomicBool::new(false));
    let stub = Stub::start_gated(0, chore_day(), Some(gate.clone()));
    msgopts::use_port(Some(stub.port));
    let sc = capture("dash_1920x1080");
    let tb = table();
    let (chip, _, _) = group_chip(&sc);
    let dropped0 = simplepop::witness_group_reads().1;

    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 600, chip.0, chip.1);
    // A press OUTSIDE the panel closes the popup while its read is still out.
    press(&mut q, 1_100, 8.0, 8.0);
    let mut h = Rec { t: 0, q, end: 3_400, frames: Vec::new(), press_at: None, press_ms: None, holding: stub.holding.clone(), done: Done::Dropped(dropped0), give_up: Instant::now(), release_after: Some((1_100, gate)) };
    let mut src = Src { sc, table: tb };
    let d = data();
    let loader: Option<Loader> = Some(Arc::new(move || d.clone()));
    let opts = RunOpts { port: Some(stub.port), seconds: Some(3_400), scene: None, png: None, messages: None };
    let _ = run(&mut h, &opts, &mut src, loader);

    assert!(stub.day_reads().len() >= 1, "the press still dialled its read");
    assert!(stub.helds.load(Ordering::SeqCst) >= 1, "and the stub held it past the close");
    // THE ANSWER NEVER PAINTED: no frame this case's own press produced carried a day row. (Frames
    // before the press are excluded: the popup context and its hit witness are process-global, so
    // a case that happened to run earlier in this binary can leave a painted surface behind.)
    let own: Vec<&(bool, Vec<u16>, u64)> = h.frames.iter().filter(|(_, _, t)| *t >= 600).collect();
    assert!(!own.is_empty(), "the press's own frames were presented: {:?}", h.frames);
    assert!(own.iter().all(|(_, ids, _)| ids.iter().all(|i| *i < ROW_BASE)), "a closed popup never adopts its late answer: {:?}", h.frames);
    assert!(simplepop::witness_hits().is_empty(), "the popup stayed closed");
    // The lane counted the crossing answer as STALE (the `bump` at close drops it).
    let dropped = simplepop::witness_group_reads().1 - dropped0;
    assert!(dropped >= 1, "the answer landed after the close and was dropped (dropped {dropped})");
    msgopts::use_port(None);
}

// =============================================================================================
// 4. the bodies themselves: routines' placeholder, the `.catch` arm, the cell's own titles
// =============================================================================================

#[test]
fn the_pre_answer_and_failed_bodies_are_the_js_ones() {
    let _g = serial();
    use dashgo_kiosk::scene_build::simplepop::{Block, TextCls};
    use dashgo_kiosk::scene_build::simplepop_group;
    let date = Day::new(2026, 7, 21);
    let today = Day::new(2026, 7, 24);
    let intro = |s: &dashgo_kiosk::scene_build::simplepop::Spec| match s.blocks.first() {
        Some(Block::Text(TextCls::GroupNote, t)) => t.clone(),
        other => panic!("the group popup's first block is its note: {other:?}"),
    };
    // Routines paint NO placeholder rows: a per-person card cannot be previewed from a flat title
    // (`:145-150`), so the honest note stands with the host EMPTY.
    let src = simplepop_group::routines_spec("Routines", "Open Routines", "Tuesday, July 21", &Value::Null);
    assert_eq!(intro(&src), "Checking person-centered routine checklists…");
    assert_eq!(src.blocks.len(), 2, "the note and the open action — an empty host: {:?}", src.blocks);
    // … while an ANSWER with no people keeps the post-answer sentence.
    let none = simplepop_group::routines_spec("Routines", "Open Routines", "Tuesday, July 21", &json!({"people": []}));
    assert_eq!(intro(&none), "No routines are due.");
    // The `.catch` arm (`:94`): the intro becomes the sentence and the pending rows STAY (that path
    // never clears the host).
    let titles = vec!["Dishes".to_string()];
    let failed = simplepop_group::failed_spec("chore-wheel", "Chores", "Open Chore Wheel", "Tuesday, July 21", "Chores are unavailable.", &titles, date, today);
    assert_eq!(intro(&failed), "Chores are unavailable.");
    assert!(failed.blocks.iter().any(|b| matches!(b, Block::Buttons { buttons, .. } if buttons.iter().any(|b| b.label == "Dishes"))), "the pending row survives the failure");
    // The pre-answer body of each owner, from `pending_spec`.
    let chores = simplepop_group::pending_spec("chore-wheel", "Chores", "Open Chore Wheel", "Tuesday, July 21", &titles, date, today);
    assert_eq!(intro(&chores), "Checking chores…");
    let maint = simplepop_group::pending_spec("maintenance", "Maintenance", "Open Maintenance Tracker", "Tuesday, July 21", &titles, date, today);
    assert_eq!(intro(&maint), "Checking maintenance tasks…");

    // `appCalendarActionPendingRows`' input: the cell's own events for that owner and local day,
    // deduped by title, blanks dropped (`:13-22`).
    let z = zone();
    let start = z.utc_from_local_pick(2026, 7, 21, 9, 0, 0, false);
    let mut d = DashboardData::default();
    d.events = dashgo_kiosk::data::model::EventsCache::from_value(&json!({"events": [
        {"title": "Dishes", "start": start, "appOwner": "chore-wheel"},
        {"title": "Dishes", "start": start + 3_600_000, "appOwner": "chore-wheel"},
        {"title": "  ", "start": start, "appOwner": "chore-wheel"},
        {"title": "Gutter flush", "start": start, "appOwner": "maintenance"},
        {"title": "Dishes", "start": z.utc_from_local_pick(2026, 7, 22, 9, 0, 0, false), "appOwner": "chore-wheel"}
    ]}));
    assert_eq!(simplepop_group::event_titles(&d, "chore-wheel", date, &z), vec!["Dishes".to_string()], "same owner, same LOCAL day, one entry per title");
}
