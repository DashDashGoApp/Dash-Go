#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX8e LIVE-LOOP gate — a FINGER DRAG scrolls the open app's body, a press on the weather alert
//! bar is inert UNDER an open surface, and a drag-scroll re-arms the surface's idle auto-close.
//!
//! 1.5.26 leaves this to the browser: every app body is `overflow-y:auto;touch-action:pan-y`
//! (`lists-dock.css:82,85`, `#listsapp #lists-body`, `#ctrlmain .ctrlpage` in `layout.css:62-78`),
//! so a touch drag pans it and the WHEEL only happens to work too. The kiosk answered the wheel
//! (`Session::wheel` → `host.scroll.scroll_by(±120)`) but a >24 px drag on a row fired nothing and
//! scrolled nothing (FX8a correctly stopped the tap, which exposed the missing pan).
//!
//! The alert bar is 1.5.26's `#scrim` case: `position:fixed;inset:0;z-index:110`
//! (`popups-alerts-maps.css:3-8`) sits OVER the `z-index:15` bar, and the bar's handlers are
//! `bindTap` on the bar itself (`settings-alerts.js:118,120-126`), so with a surface open a press on
//! the bar's area never reaches it. The kiosk ran the bar seam BEFORE the surface seam, so a press
//! on the bar's area docked/opened underneath the open popup.
//!
//! The idle auto-close is `armOverlayAutoClose`/`noteOverlayInput` (`popup-overlays.js:2,20-41`):
//! `POPUP_IDLE_MS = 3*60000`, armed when a surface opens and RE-ARMED on every
//! `pointerdown`/`touchstart`/`wheel`/`keydown` on the document — so a long scrolling read of the
//! day popup keeps it open.
//!
//! Every case drives the REAL `kiosk::run` (and `run_with_alerts`) with TOUCH events and asserts on
//! the frames the loop PRESENTED; all geometry is read back off the same builders the loop runs.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use dashgo_kiosk::data::alerts::Alert;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache};
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture};
use dashgo_kiosk::kiosk::{regions, Host, Loader, RunOpts, SceneSource, run, run_with_alerts};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};
use tiny_skia::Pixmap;

const VP: (f64, f64) = (1920.0, 1080.0);
/// Midday wall clock (2026-06-08T17:33Z): no night dim, no burn-in shift, deterministic pin.
const T0: i64 = 1_781_050_400_000;

/// The rotator/msgopts state dir is process-global; so is the map's open run. One test at a time.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}

fn replay() -> Replay {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must point at a font dir");
    Replay::new(load_faces(&dir))
}

fn table() -> StyleTable {
    StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table")
}

fn capture(name: &str) -> Scene {
    let raw: Value = serde_json::from_slice(&std::fs::read(fix(&format!("scenes/{name}.json"))).expect("capture")).expect("json");
    Scene::from_json(&raw)
}

fn zone() -> Zone {
    Zone::load_default()
}

fn today(z: &Zone) -> Date {
    let l = z.local(T0);
    Date::new(l.year as i32, l.month as u8, l.day as u8)
}

fn boxes(sc: &Scene) -> Vec<(String, [f64; 4])> {
    dashgo_kiosk::scene_build::box_items(sc).into_iter().map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect()
}

fn centre(r: [f64; 4]) -> (f64, f64) {
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

fn find<'a>(bs: &'a [(String, [f64; 4])], suffix: &str) -> [f64; 4] {
    bs.iter().find(|(o, _)| o.ends_with(suffix)).map(|(_, r)| *r).unwrap_or_else(|| panic!("no painted `{suffix}` box"))
}

// ---- the frame recorder ----------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Snap {
    t: u64,
    /// Whole-frame digest (3 px stride).
    full: u64,
    /// One digest per configured region, in the order the host was built with.
    region: Vec<u64>,
}

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    snaps: Vec<Snap>,
    rects: Vec<[i32; 4]>,
}

fn fold(d: &[u8], w: usize, step: usize, r: [i32; 4]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let x0 = r[0].max(0) as usize;
    let y0 = r[1].max(0) as usize;
    let x1 = (r[2].max(0) as usize).min(w);
    let y1 = r[3].max(0) as usize;
    let mut y = y0;
    while y < y1 {
        let mut x = x0;
        while x < x1 {
            let o = (y * w + x) * 4;
            for c in 0..3 {
                h ^= d[o + c] as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            x += step;
        }
        y += step;
    }
    h
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }

    fn epoch_ms(&self) -> i64 { T0 }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        match self.queue.first().map(|(t, _)| *t) {
            Some(at) if at <= limit => self.t = self.t.max(at),
            _ => {
                std::thread::sleep(std::time::Duration::from_micros(100));
                if limit != u64::MAX { self.t = limit; }
                return Vec::new();
            }
        }
        let mut out = Vec::new();
        while self.queue.first().is_some_and(|(t, _)| *t <= self.t) {
            out.push(self.queue.remove(0).1);
        }
        out
    }

    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        let d = pm.data();
        let w = pm.width() as usize;
        let h = pm.height() as i32;
        let full = fold(d, w, 3, [0, 0, w as i32, h]);
        let region = self.rects.iter().map(|r| fold(d, w, 2, *r)).collect();
        let _ = rects;
        self.snaps.push(Snap { t: self.t, full, region });
    }
}

/// One `SceneSource` that paints a committed capture AND hands the loop a style table.
struct Cap {
    sc: Scene,
    table: StyleTable,
}

impl SceneSource for Cap {
    fn build(&mut self, _d: &DashboardData, _e: i64) -> (Scene, f64) {
        (self.sc.clone(), 0.0)
    }

    fn styles(&self) -> Option<&StyleTable> {
        Some(&self.table)
    }
}

#[allow(clippy::too_many_arguments)]
fn drive(sc: Scene, tb: StyleTable, data: Option<DashboardData>, q: Vec<(u64, InputEvent)>, rects: Vec<[i32; 4]>, secs: u64, port: Option<u16>) -> Vec<Snap> {
    let mut h = FakeHost { t: 0, queue: q, snaps: Vec::new(), rects };
    let mut src = Cap { sc, table: tb };
    let loader: Option<Loader> = data.map(|d| Arc::new(move || d.clone()) as Loader);
    let opts = RunOpts { port, seconds: Some(secs), scene: None, png: None, messages: None };
    let _ = run(&mut h, &opts, &mut src, loader);
    h.snaps
}

#[allow(clippy::too_many_arguments)]
fn drive_alerts(sc: Scene, tb: StyleTable, data: Option<DashboardData>, q: Vec<(u64, InputEvent)>, rects: Vec<[i32; 4]>, secs: u64, port: Option<u16>, alerts: Vec<Alert>) -> Vec<Snap> {
    let mut h = FakeHost { t: 0, queue: q, snaps: Vec::new(), rects };
    let mut src = Cap { sc, table: tb };
    let loader: Option<Loader> = data.map(|d| Arc::new(move || d.clone()) as Loader);
    let opts = RunOpts { port, seconds: Some(secs), scene: None, png: None, messages: None };
    let _ = run_with_alerts(&mut h, &opts, &mut src, loader, alerts);
    h.snaps
}

// ---- synthetic input -------------------------------------------------------------------------

fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, InputEvent::PointerDown { button: 1, x, y, t_ms: t }));
    q.push((t + 60, InputEvent::PointerUp { button: 1, x, y, t_ms: t + 60 }));
}

/// A TOUCH drag: `path` is every point after the press, 40 ms apart, then the release.
fn drag(q: &mut Vec<(u64, InputEvent)>, t: u64, id: u32, from: (f64, f64), path: &[(f64, f64)]) {
    q.push((t, InputEvent::TouchBegin { id, x: from.0, y: from.1, t_ms: t }));
    let mut at = t;
    for p in path {
        at += 40;
        q.push((at, InputEvent::TouchUpdate { id, x: p.0, y: p.1, t_ms: at }));
    }
    at += 40;
    let end = path.last().copied().unwrap_or(from);
    q.push((at, InputEvent::TouchEnd { id, x: end.0, y: end.1, t_ms: at }));
}

fn last_in(snaps: &[Snap], from: u64, to: u64) -> &Snap {
    snaps.iter().rev().find(|s| s.t >= from && s.t < to).unwrap_or_else(|| {
        panic!("no frame presented in [{from},{to}); presented: {:?}", snaps.iter().map(|s| s.t).collect::<Vec<_>>())
    })
}

// ---- synthetic payloads ---------------------------------------------------------------------

fn event(k: usize, start: i64, title: &str) -> CalendarEvent {
    CalendarEvent {
        id: format!("id-{k}"),
        title: title.into(),
        desc: String::new(),
        location: String::new(),
        start_ms: start,
        end_ms: Some(start + 45 * 60_000),
        all_day: false,
        uid: format!("uid-{k}"),
        app_owner: "test-cal".into(),
        cal_name: "Test".into(),
        cal_color: "#8ab4d4".into(),
        cal_owner: "test".into(),
        raw: Value::Null,
    }
}

fn day_data(day: Date, n: usize) -> DashboardData {
    let z = zone();
    let start = z.utc_from_local_pick(day.y as i64, day.m as i64, day.d as i64, 8, 0, 0, false);
    let mut cache = EventsCache::default();
    cache.version = 7;
    cache.events = (0..n).map(|k| event(k, start + k as i64 * 3_600_000, &format!("Synthetic entry {k}"))).collect();
    let mut d = DashboardData::default();
    d.theme = "basic".into();
    d.settings.profile = "lite".into();
    d.settings.raw = json!({ "profile": "lite", "timezone": "America/Chicago" });
    d.events = cache;
    d
}

/// The day cell the tests press: the first painted `div.daycell` box its own action table row
/// resolves to a `DayPopup`.
fn day_cell(sc: &Scene, z: &Zone) -> (String, [f64; 4], Date) {
    let cal = regions::detect_scene(sc, &[]).into_iter()
        .find(|g| g.name == "calendar").expect("the capture paints the calendar port");
    // FX19: a press is hit-tested against the frame as PAINTED — the port's items moved by its
    // live top (`hitscene::for_tap`) — and the loop opens the grid at the current week
    // (`snapback::restore_home`), so a cell sits `top` px HIGHER on screen than in the capture.
    // `scroll_to` clamps, so a capture shorter than the home offset opens at its own end.
    let top = actions::calendar_home_top(sc).min(cal.scroller.max());
    let port = cal.rect;
    for (o, r) in boxes(sc) {
        if !o.split('>').last().is_some_and(|s| s.starts_with("div.daycell")) || r[3] < 40.0 {
            continue;
        }
        let painted = [r[0], r[1] - top, r[2], r[3]];
        if painted[1] < port[1] as f64 + 2.0 || painted[1] + painted[3] > port[3] as f64 - 2.0 { continue; }
        if let Some(Action::DayPopup { date }) = actions::resolve(sc, today(z), &o, TapGesture::Tap) {
            return (o, painted, date);
        }
    }
    panic!("the capture paints a day cell that resolves to its popup")
}

// ---- the app body port + the launcher tile, from the SAME builders the loop runs -------------

/// The open app's panel, its `#<app>-body` scroll port, and the shell's chrome strip (the head).
struct Body {
    body: [f64; 4],
    max: f32,
    head: [f64; 4],
}

fn probe_body(slot_id: &str, port: u16, rp: &mut Replay) -> Body {
    use dashgo_kiosk::kiosk::app_route::Session;
    let mut s = Session::open(slot_id, Some(port), VP, "lite", "basic", rp).expect("the app session mounts");
    // FX40: Lists opens on its request lane ("Loading…"); the geometry probe needs the answer.
    s.settle_lanes(rp, 3_000);
    let sc = s.host.scroll.clone();
    assert!(sc.max() > 0.0, "{slot_id}: the body must overflow the port for this gate (content {} port {})", sc.content_h, sc.body[3]);
    let panel = s.host.panel;
    Body {
        body: [sc.body[0] as f64, sc.body[1] as f64, sc.body[2] as f64, sc.body[3] as f64],
        max: sc.max(),
        head: [panel[0] + 8.0, panel[1] + 6.0, panel[2] - 16.0, (sc.body[1] as f64 - panel[1] - 12.0).max(24.0)],
    }
}

/// The painted centre of the launcher's tile for `id` (`button.app-launcher-tile[i]`).
fn tile_centre(id: &str, rp: &mut Replay) -> (f64, f64) {
    use dashgo_kiosk::scene_build::build_launcher_overlay;
    let build = build_launcher_overlay(&Value::Null, VP, "lite", rp);
    let idx = dashgo_kiosk::kiosk::apps::APPS.iter().position(|a| a.id == id).expect("registry id");
    let want = format!(">button.app-launcher-tile[{idx}]");
    let it = build.items.iter().find(|i| i.owner.as_deref().is_some_and(|o| o.ends_with(&want))).expect("the launcher paints the tile");
    let [x0, y0, x1, y1] = it.bbox;
    ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0)
}

// ---- the loopback control stub ---------------------------------------------------------------

struct Stub {
    port: u16,
    stop: Arc<AtomicBool>,
}

impl Stub {
    /// `n` synthetic tasks per local list (`local-todo` and `local-grocery`).
    fn start(n: usize) -> Stub {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = l.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let s2 = stop.clone();
        std::thread::spawn(move || {
            for conn in l.incoming() {
                if s2.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(mut c) = conn else { continue };
                let mut buf = vec![0u8; 262144];
                let nread = c.read(&mut buf).unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..nread]).to_string();
                let head = text.split("\r\n\r\n").next().unwrap_or("");
                let mut it = head.lines().next().unwrap_or("").split(' ');
                let method = it.next().unwrap_or("").to_string();
                let path = it.next().unwrap_or("").to_string();
                let tasks = |list: &str, disp: &str| {
                    json!({ "version": 9, "listId": list, "displayName": disp,
                            "tasks": (0..n).map(|k| json!({"id": format!("t{k}"), "title": format!("Synthetic task {k}"), "status": "notStarted"})).collect::<Vec<_>>() })
                };
                let out = match (method.as_str(), path.split('?').next().unwrap_or("")) {
                    ("GET", "/api/todo/status") => json!({
                        "map": { "todo": "local-todo", "grocery": "local-grocery" },
                        "lists": [ { "id": "local-todo", "displayName": "To Do", "origin": "local" },
                                   { "id": "local-grocery", "displayName": "Grocery", "origin": "local" } ],
                        "syncActive": false, "people": []
                    }),
                    ("GET", "/api/todo/lists/local-todo/tasks") => tasks("local-todo", "To Do"),
                    ("GET", "/api/todo/lists/local-grocery/tasks") => tasks("local-grocery", "Grocery"),
                    _ => json!({}),
                };
                let b = serde_json::to_vec(&out).unwrap();
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len()).as_bytes());
                let _ = c.write_all(&b);
            }
        });
        Stub { port, stop }
    }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); }
}

fn state_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("dgrun-fx8e-{tag}-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()));
    std::fs::create_dir_all(&d).expect("tmp dir");
    unsafe { std::env::set_var("DASHGO_KIOSK_STATE_DIR", &d) }
    d
}

// =============================================================================================
// (A) a TOUCH DRAG scrolls the open app's body — Lists, Grocery and a Control page
// =============================================================================================

#[test]
fn a_touch_drag_scrolls_the_lists_and_grocery_app_bodies() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("appdrag");
    let stub = Stub::start(40);
    let sc = capture("dash_1920x1080");
    let z = zone();
    let (_, cell, date) = day_cell(&sc, &z);
    let _ = cell;
    let launch = find(&boxes(&sc), ">button.cb-launch#cblaunch[0]");
    let (lx, ly) = centre(launch);
    for slot_id in ["todo", "grocery"] {
        let mut rp = replay();
        let b = probe_body(slot_id, stub.port, &mut rp);
        assert!(b.max >= 200.0, "{slot_id}: the body must scroll by >=200 px for this gate (max {})", b.max);
        let (tx, ty) = tile_centre(slot_id, &mut rp);
        let (bx, by) = centre(b.body);
        let body_r = [b.body[0] as i32, b.body[1] as i32, (b.body[0] + b.body[2]) as i32, (b.body[1] + b.body[3]) as i32];
        let head_r = [b.head[0] as i32, b.head[1] as i32, (b.head[0] + b.head[2]) as i32, (b.head[1] + b.head[3]) as i32];
        let mut q: Vec<(u64, InputEvent)> = Vec::new();
        press(&mut q, 300, lx, ly); // `#cblaunch`
        press(&mut q, 900, tx, ty); // the app's launcher tile
        // A 200 px finger drag UP inside the body: WebKit's `pan-y` scrolls the content DOWN.
        drag(&mut q, 1600, 11, (bx, by), &[(bx, by - 60.0), (bx, by - 120.0), (bx, by - 200.0)]);
        // Past the end: two long drags that must clamp at `scrollHeight - clientHeight`.
        drag(&mut q, 3000, 12, (bx, by), &[(bx, by - 1200.0), (bx, by - 2800.0)]);
        drag(&mut q, 4000, 13, (bx, by), &[(bx, by - 900.0)]);
        let snaps = drive(sc.clone(), table(), Some(day_data(date, 3)), q.clone(), vec![body_r, head_r], 5200, Some(stub.port));
        let opened = last_in(&snaps, 900, 1600);
        // No frame after the drag = the drag did nothing at all (the bug): that is `opened` itself.
        let dragged = snaps.iter().rev().find(|s| s.t >= 1600).unwrap_or(opened);
        // THE BUG: a touch drag inside the body must MOVE it (and only the body: the shell chrome,
        // `#listsapp`'s head, is outside `#lists-body` and never translates).
        assert_ne!(dragged.region[0], opened.region[0], "{slot_id}: a 200 px touch drag inside the body scrolls it");
        assert_eq!(dragged.region[1], opened.region[1], "{slot_id}: the shell chrome does not scroll");
        // Clamped: once at the end, a longer drag cannot move the picture at all (`scrollTop` clamps,
        // and `overscroll-behavior:contain` chains nothing to the page behind).
        let at_end = snaps.iter().rev().find(|s| s.t >= 3000).unwrap_or(opened);
        assert!(b.max < 3200.0, "{slot_id}: the gate needs a real end inside 3900 px of travel (max {})", b.max);
        for s in snaps.iter().filter(|s| s.t > 4000) {
            assert_eq!(s.full, at_end.full, "{slot_id}: a drag past the end changed the frame at t={}", s.t);
        }
        assert_ne!(at_end.region[0], opened.region[0], "{slot_id}: the clamped drag did scroll");
    }
}

// =============================================================================================
// (B) a press on the weather ALERT BAR acts on nothing while a surface is open
// =============================================================================================

fn one_alert(now: i64) -> Alert {
    Alert {
        event: "Severe Thunderstorm Warning".into(),
        severity: "severe".into(),
        area: "Sample County".into(),
        headline: "Damaging wind gusts expected.".into(),
        desc: "Move indoors.".into(),
        instruction: String::new(),
        ends_ms: Some(now + 3_600_000),
    }
}

#[test]
fn a_press_on_the_alert_bar_under_an_open_popup_changes_nothing() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("bargate");
    let mut rp = replay();
    let sc = capture("dash_1920x1080");
    let z = zone();
    let tb = table();
    let (_, cell, date) = day_cell(&sc, &z);
    // The LIVE feed the refresh path feeds the bar from (`refresh.rs` -> `gated_active`): without
    // it the bar's list empties on the first data load and this gate would pass vacuously.
    let mut data = day_data(date, 14);
    data.weather.raw = json!({ "alerts": [ {
        "event": "Severe Thunderstorm Warning", "severity": "Severe", "areaDesc": "Sample County",
        "headline": "Damaging wind gusts expected.", "description": "Move indoors.",
        "ends": T0 + 3_600_000
    } ] });
    // The bar's painted HIDE (`.abdock`) box, from the SAME painter the loop mounts.
    let mut bar = dashgo_kiosk::kiosk::alertbar::AlertBar::with_alerts(vec![one_alert(T0)]);
    bar.mounted(&sc, T0, &z, &tb, &mut rp).expect("the banner mounts on the capture");
    let dock = bar.dock_box().expect(".abdock (HIDE) box");
    let panel = {
        use dashgo_kiosk::kiosk::{daypop, overlay};
        let t = today(&z);
        let today_ms = z.utc_from_local_pick(t.y as i64, t.m as i64, t.d as i64, 0, 0, 0, false);
        let mut slot = overlay::OverlaySlot::new();
        assert!(daypop::open(&mut slot, &data, &z, date, today_ms, &tb, &sc, VP, &mut rp), "the day popup builds");
        slot.active().expect("open").rect()
    };
    let (dx, dy) = centre(cell);
    // 0 = the bar's own band (top of the frame), 1 = the day popup's panel.
    let bar_r = [0, 0, VP.0 as i32, (dock[1] + dock[3] + 6.0) as i32];
    let pop_r = [panel[0] as i32, panel[1] as i32, (panel[0] + panel[2]) as i32, (panel[1] + panel[3]) as i32];
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 500, dx, dy); // the day popup
    // A press+release on HIDE with the popup open: 1.5.26's `#scrim` (z 110) covers the bar (z 15),
    // so this is a SCRIM press — it closes the popup and never reaches `.abdock`.
    press(&mut q, 1300, dock[0] + 2.0, dock[1] + 2.0);
    let snaps = drive_alerts(sc.clone(), table(), Some(data), q, vec![bar_r, pop_r], 2400, None, vec![one_alert(T0)]);
    let before = last_in(&snaps, 0, 500);
    let open = last_in(&snaps, 500, 1300);
    assert_ne!(open.region[0], before.region[0], "the bar is up and the popup paints over the frame: {open:?}");
    assert_ne!(open.region[1], before.region[1], "the day popup is open");
    // The press's own frame is presented AT the press time; anything later (1720 = the release) or
    // nothing at all means the frame did not change again.
    let after = snaps.iter().rev().find(|s| s.t >= 1300).unwrap_or_else(|| snaps.last().expect("frames"));
    // THE BUG: on af94ee6 the bar seam ran FIRST, so this press docked the bar (BAR -> TAB) UNDER
    // the open popup and left the popup up.
    assert_eq!(after.region[0], before.region[0], "a press on the bar's area under an open surface left the BANNER exactly as it was (no HIDE/dock flip)");
    assert_eq!(after.region[1], before.region[1], "the scrim press dismissed the day popup");
}

// =============================================================================================
// (C) a drag-scroll re-arms the surface idle auto-close
// =============================================================================================

/// The day popup's body port + a point on a painted card (`popscroll`), from the day builder.
fn popup_geometry(data: &DashboardData, date: Date, base: &Scene, tb: &StyleTable, rp: &mut Replay) -> ([f64; 4], [f64; 4], (f64, f64)) {
    use dashgo_kiosk::kiosk::{daypop, overlay};
    let z = zone();
    let t = today(&z);
    let today_ms = z.utc_from_local_pick(t.y as i64, t.m as i64, t.d as i64, 0, 0, 0, false);
    let mut slot = overlay::OverlaySlot::new();
    assert!(daypop::open(&mut slot, data, &z, date, today_ms, tb, base, VP, rp), "the day popup builds");
    let o = slot.active().expect("open");
    let panel = o.rect();
    let s = o.scroll().expect("a scroll port");
    let body = [s.body[0] as f64, s.body[1] as f64, s.body[2] as f64, s.body[3] as f64];
    let mut card = None;
    let mut y = body[1] + 8.0;
    while y < body[1] + body[3] - 20.0 && card.is_none() {
        let mut x = body[0] + 8.0;
        while x < body[0] + body[2] - 8.0 {
            if slot.active().is_some_and(|o| o.card_at(x, y).is_some()) {
                card = Some((x, y));
                break;
            }
            x += 10.0;
        }
        y += 8.0;
    }
    (panel, body, card.expect("a painted card inside the body port"))
}

#[test]
fn a_drag_scroll_re_arms_the_surface_idle_close() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("surfidle");
    let sc = capture("dash_1920x1080");
    let z = zone();
    let tb = table();
    let (_, cell, date) = day_cell(&sc, &z);
    let data = day_data(date, 14);
    let mut rp = replay();
    let (panel, body, (cx, cy)) = popup_geometry(&data, date, &sc, &tb, &mut rp);
    assert!(body[3] > 60.0, "the popup body port is painted");
    let pop_r = [panel[0] as i32, panel[1] as i32, (panel[0] + panel[2]) as i32, (panel[1] + panel[3]) as i32];
    let (dx, dy) = centre(cell);

    // 1. NO input after the press: `POPUP_IDLE_MS` (3 min) closes the surface.
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 500, dx, dy);
    let idle = drive(sc.clone(), table(), Some(data.clone()), q, vec![pop_r], 200_000, None);
    let open = last_in(&idle, 500, 2_000);
    assert_ne!(open.region[0], idle[0].region[0], "the day popup opened");
    let closed = idle.last().expect("frames");
    assert_eq!(closed.region[0], idle[0].region[0], "3 minutes with no input closes the surface (`POPUP_IDLE_MS`); last frame {closed:?}");

    // 2. A drag-scroll at t = 100 s RE-ARMS it (`noteOverlayInput` -> `armOverlayAutoClose`): the
    // popup must still be open well past the original 180 s deadline.
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 500, dx, dy);
    drag(&mut q, 100_000, 21, (cx, cy), &[(cx, cy - 60.0), (cx, cy - 150.0)]);
    let read = drive(sc.clone(), table(), Some(data), q, vec![pop_r], 200_000, None);
    let still = read.last().expect("frames");
    assert_ne!(still.region[0], read[0].region[0],
        "a drag-scroll re-arms the surface idle timer: the popup is still open at 200 s (frames {:?})",
        read.iter().map(|s| s.t).collect::<Vec<_>>());
}

// =============================================================================================
// (A2) the same drag on a Dashboard Control page (`#ctrlmain .ctrlpage`, `layout.css:62-78`)
// =============================================================================================

/// The console's painted hit boxes (`tag -> [x, y, w, h]`) for a session opened exactly as the
/// loop opens it (`Session::open_control`), plus its page port and `max_scroll`.
struct Console {
    hits: Vec<(String, [f64; 4])>,
}

fn console_at(port: u16, rp: &mut Replay) -> Console {
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::app_route::Session;
    let s = Session::open_control_at("dashboard-control", Some(port), VP, "full", Fresh::default(), 1_797_000_000_000, rp)
        .expect("the console mounts");
    let b = s.control_build.expect("the console painted");
    let _ = (b.page, b.max_scroll());
    Console { hits: b.hits.iter().map(|h| (h.tag.clone(), h.rect)).collect() }
}

/// The first tab whose page actually scrolls: the console paints every `tab:<slug>` in the rail and
/// the page's own extent decides. `None` when the 1080p console fits every page (the gate then
/// reports that it has no scroll root rather than pretending to test one).
fn scroll_tab(port: u16, rp: &mut Replay) -> Option<(String, [f64; 4], [f64; 4])> {
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::app_route::Session;
    let tags: Vec<(String, [f64; 4])> = console_at(port, rp).hits.into_iter().filter(|(t, _)| t.starts_with("tab:")).collect();
    for (tag, r) in tags {
        let mut s = Session::open_control_at("dashboard-control", Some(port), VP, "full", Fresh::default(), 1_797_000_000_000, rp).expect("console");
        let _ = s.tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, 1_797_000_000_000, rp);
        let Some(b) = s.control_build.as_ref() else { continue };
        if b.max_scroll() > 200.0 {
            return Some((tag, r, b.page));
        }
    }
    None
}

#[test]
fn a_touch_drag_scrolls_a_control_page() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("ctrldrag");
    let stub = Stub::start(4);
    let mut rp = replay();
    let Some((tag, tab, page)) = scroll_tab(stub.port, &mut rp) else {
        eprintln!("NOTE: no Control page overflows 1080p, so the console has no scroll root here");
        return;
    };
    let (tx, ty) = centre(tab);
    let (bx, by) = centre(page);
    let page_r = [page[0] as i32, page[1] as i32, (page[0] + page[2]) as i32, (page[1] + page[3]) as i32];
    // The rail is fixed chrome (`#ctrlrail`): it must not translate with the page's scroll.
    let rail_r = [(page[0] + 2.0) as i32, (page[1] - 26.0).max(0.0) as i32, (page[0] + page[2] - 2.0) as i32, (page[1] - 2.0) as i32];
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 {
        press(&mut q, 100 + i * 180, 92.0, 1018.5); // the moon triple-tap (`boot.js:79`)
    }
    press(&mut q, 1500, tx, ty); // the scrollable page's tab
    drag(&mut q, 2200, 31, (bx, by), &[(bx, by - 80.0), (bx, by - 200.0)]);
    let snaps = drive(capture("dash_1920x1080"), table(), Some(day_data(today(&zone()), 3)), q, vec![page_r, rail_r], 5200, Some(stub.port));
    let _ = &tag;
    let shown = snaps.iter().rev().find(|s| s.t >= 1500 && s.t < 2200).unwrap_or_else(|| panic!("no frame after the tab press: {:?}", snaps.iter().map(|s| s.t).collect::<Vec<_>>()));
    let dragged = snaps.iter().rev().find(|s| s.t >= 2200).unwrap_or(shown);
    assert_ne!(dragged.region[0], shown.region[0], "a 200 px touch drag inside `#ctrlmain .ctrlpage` scrolls the console page");
    assert_eq!(dragged.region[1], shown.region[1], "the console's tab rail is fixed chrome and does not scroll");
}
