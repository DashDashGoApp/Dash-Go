#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX8a LIVE-LOOP gate — WHO owns TOUCH input while a surface is open, and what a RELEASE may do.
//!
//! 1.5.26 fires every control on the RELEASE: `tap.js:117-124` only records the press, and the tap
//! commits in `onPointerUp`/`onTouchEnd` (`:125-172`) inside `moveTol` (24 px, `:54`) and `holdMax`
//! and only when the scroll root did not move (`scrolledSinceDown`, `:95`). The day popup's cards
//! open from a delegated `click` (`day-popup.js:167-172`) on a `#popbody{touch-action:pan-y}`
//! (`day-timeline-popup.css:9-15`) — a touch that scrolled cancels it; the scrim closes on `click`
//! (`popup-overlays.js:191`). The chalkboard is the exception that PROVES the rule: its board binds
//! `touchstart`/`mousedown` (`chalkboard.js:56-57` → `down()`), so a stroke must open on the press.
//!
//! The kiosk's loop ran its whole press seam on the PRESS, which is why the owner's device:
//! * could not draw on the chalkboard (`surfaces::tap_app` ate the press before `app_input`);
//! * could not scroll the day popup's timeline — a drag that started on a card OPENED that card;
//! * acted on the Lists dock UNDER an open popup (the dock ran before the surface seam);
//! * leaked moves/wheels to the dashboard behind an open surface.
//!
//! Every case below drives the REAL `kiosk::run` over a committed capture, with the geometry read
//! back from the SAME builders the loop uses (never a hard-coded pixel), and asserts on the frames
//! the loop PRESENTED.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use dashgo_kiosk::data::model::{CalendarEvent, EventsCache};
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture};
use dashgo_kiosk::kiosk::{regions, Host, Loader, RunOpts, SceneSource, run};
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

/// The loop's own `today` (`frame.rs`: `zone.local(epoch)`), from the pinned clock.
fn today(z: &Zone) -> Date {
    let l = z.local(T0);
    Date::new(l.year as i32, l.month as u8, l.day as u8)
}

/// Every painted box of a scene, by owner key (`scene_build::box_items` — what `dock::hit`,
/// `popup_scroll` and `control_live_loop` read their geometry from).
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
    /// The present carried the FULL-screen damage rect (a rebuild, not a damage patch).
    full_dmg: bool,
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
        let full_dmg = rects.iter().any(|r| r[0] <= 0 && r[1] <= 0 && r[2] >= w as i32 && r[3] >= h);
        self.snaps.push(Snap { t: self.t, full, full_dmg, region });
    }
}

/// One `SceneSource` that paints a committed capture AND hands the loop a style table (a static
/// capture has none, so `surfaces::dispatch_app` could not build a single popup).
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

// ---- synthetic input -------------------------------------------------------------------------

fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, InputEvent::PointerDown { button: 1, x, y, t_ms: t }));
    q.push((t + 60, InputEvent::PointerUp { button: 1, x, y, t_ms: t + 60 }));
}

/// A touch DRAG: `path` is every point after the press, 40 ms apart, then the release.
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

fn between(snaps: &[Snap], from: u64, to: u64) -> Vec<&Snap> {
    snaps.iter().filter(|s| s.t >= from && s.t < to).collect()
}

// ---- synthetic payloads ---------------------------------------------------------------------

fn event(k: usize, start: i64, title: &str, location: &str) -> CalendarEvent {
    CalendarEvent {
        id: format!("id-{k}"),
        title: title.into(),
        desc: String::new(),
        location: location.into(),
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

/// `n` synthetic timed events on `day`, one per hour from 08:00 local.
fn day_data(day: Date, n: usize, location: &str) -> DashboardData {
    let z = zone();
    let start = z.utc_from_local_pick(day.y as i64, day.m as i64, day.d as i64, 8, 0, 0, false);
    let mut cache = EventsCache::default();
    cache.version = 7;
    cache.events = (0..n).map(|k| event(k, start + k as i64 * 3_600_000, &format!("Synthetic entry {k}"), location)).collect();
    let mut d = DashboardData::default();
    d.theme = "basic".into();
    d.settings.profile = "lite".into();
    d.settings.raw = json!({ "profile": "lite", "timezone": "America/Chicago", "showInteractiveMaps": true });
    d.events = cache;
    d
}

/// `test-cal` owns no writeback source, so the popup paints no `+ Add event` row and no Manage /
/// Delete actions: the geometry here is the read-only popup the device shows.

// ---- the day popup's geometry, from the SAME builder the loop runs --------------------------

struct Popup {
    panel: [f64; 4],
    body: [f64; 4],
    max: f32,
    /// A point on a painted EVENT CARD inside the body port (scan of `card_at`).
    card: (f64, f64),
    slot: dashgo_kiosk::kiosk::overlay::OverlaySlot,
    sc: Scene,
}

fn open_popup(data: &DashboardData, date: Date, base: &Scene, tb: &StyleTable, rp: &mut Replay) -> Popup {
    use dashgo_kiosk::kiosk::{daypop, overlay};
    let z = zone();
    let t = today(&z);
    let today_ms = z.utc_from_local_pick(t.y as i64, t.m as i64, t.d as i64, 0, 0, 0, false);
    let mut slot = overlay::OverlaySlot::new();
    assert!(daypop::open(&mut slot, data, &z, date, today_ms, tb, base, VP, rp), "the day popup builds");
    let painted = base.with_items(slot.active().expect("open").painted());
    let bs = boxes(&painted);
    let panel = find(&bs, "div.daytimelinepop#pop[0]");
    let (max, body) = { let s = slot.active().and_then(|o| o.scroll()).expect("a scroll port"); (s.max(), [s.body[0] as f64, s.body[1] as f64, s.body[2] as f64, s.body[3] as f64]) };
    // A card point: scan the body port for a point the slot ITSELF resolves to a card.
    let mut card = None;
    let mut y = body[1] + 6.0;
    while y < body[1] + body[3] - 6.0 && card.is_none() {
        let mut x = body[0] + 6.0;
        while x < body[0] + body[2] - 6.0 {
            if slot.active().is_some_and(|o| o.card_at(x, y).is_some()) {
                card = Some((x, y));
                break;
            }
            x += 12.0;
        }
        y += 6.0;
    }
    let card = card.expect("a painted event card inside the body port");
    Popup { panel, body, max, card, slot, sc: painted }
}

/// The day cell the tests press: the first painted `div.daycell` box that its own action table row
/// resolves to a `DayPopup` (never a hard-coded cell or pixel).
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

/// The painted toggle box for view `i` in the CURRENT view (`button.dt-viewbtn[i]`).
fn toggle_box(sc: &Scene, i: usize) -> Option<[f64; 4]> {
    boxes(sc).into_iter().find(|(o, _)| o.ends_with(&format!("button.dt-viewbtn[{i}]"))).map(|(_, r)| r)
}

// ---- the loopback control stub ---------------------------------------------------------------

struct Stub {
    port: u16,
    reqs: Arc<Mutex<Vec<(String, String)>>>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    fn start() -> Stub {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = l.local_addr().unwrap().port();
        let reqs = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (r2, s2) = (reqs.clone(), stop.clone());
        std::thread::spawn(move || {
            for conn in l.incoming() {
                if s2.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(mut c) = conn else { continue };
                let mut buf = vec![0u8; 262144];
                let n = c.read(&mut buf).unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let (head, body) = text.split_once("\r\n\r\n").unwrap_or((text.as_str(), ""));
                let mut it = head.lines().next().unwrap_or("").split(' ');
                let method = it.next().unwrap_or("").to_string();
                let path = it.next().unwrap_or("").to_string();
                r2.lock().unwrap().push((format!("{method} {path}"), body.to_string()));
                let out = match path.split('?').next().unwrap_or("") {
                    "/api/chalkboard" if method == "GET" => json!({ "board": "dark", "strokes": [] }),
                    "/api/chalkboard" => json!({ "saved": true }),
                    "/api/lock/unlock" => json!({ "token": "tok-fx8a", "ttl": 900 }),
                    "/api/lock/status" => json!({ "enabled": false }),
                    _ => json!({}),
                };
                let b = serde_json::to_vec(&out).unwrap();
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len()).as_bytes());
                let _ = c.write_all(&b);
            }
        });
        Stub { port, reqs, stop }
    }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); }
}

fn state_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("dgrun-fx8a-{tag}-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()));
    std::fs::create_dir_all(&d).expect("tmp dir");
    unsafe { std::env::set_var("DASHGO_KIOSK_STATE_DIR", &d) };
    d
}

// =============================================================================================
// (a) the CHALKBOARD paints a TOUCH stroke through the loop
// =============================================================================================

#[test]
fn a_touch_stroke_on_the_chalkboard_paints_through_the_loop() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("chalk");
    let stub = Stub::start();
    let mut rp = replay();
    let tile = {
        use dashgo_kiosk::scene_build::build_launcher_overlay;
        let build = build_launcher_overlay(&Value::Null, VP, "lite", &mut rp);
        let idx = dashgo_kiosk::kiosk::apps::APPS.iter().position(|a| a.id == "chalkboard").expect("registry id");
        let want = format!(">button.app-launcher-tile[{idx}]");
        let it = build.items.iter().find(|i| i.owner.as_deref().is_some_and(|o| o.ends_with(&want))).expect("the launcher paints the chalkboard tile");
        let [x0, y0, x1, y1] = it.bbox;
        [x0 as f64, y0 as f64, (x1 - x0) as f64, (y1 - y0) as f64]
    };
    let board = {
        use dashgo_kiosk::kiosk::app_route::Session;
        let s = Session::open("chalkboard", Some(stub.port), VP, "lite", "basic", &mut rp).expect("the chalkboard session mounts");
        s.chalk.as_ref().expect("chalk").board_rect
    };
    let (tx, ty) = centre(tile);
    let (bx, by) = (board[0] + 260.0, board[1] + 360.0);
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 200, 23.0, 1018.0); // `#cblaunch` in the captured dashboard
    press(&mut q, 900, tx, ty); // the chalkboard tile
    drag(&mut q, 1600, 7, (bx, by), &[(bx + 30.0, by + 10.0), (bx + 90.0, by + 40.0), (bx + 150.0, by + 60.0)]);
    let ink = [(bx - 20.0) as i32, (by - 20.0) as i32, (bx + 180.0) as i32, (by + 100.0) as i32];
    let snaps = drive(capture("dash_1920x1080"), table(), None, q, vec![ink], 2600, Some(stub.port));

    let base = last_in(&snaps, 0, 200).region[0];
    let up = last_in(&snaps, 900, 1600).region[0];
    assert_ne!(up, base, "the launcher tile opened the chalkboard through the loop");
    // THE BUG: the touch stroke must PAINT.
    let after = last_in(&snaps, 1600, 2600).region[0];
    assert_ne!(after, up, "a touch stroke across the board must paint ink through the loop");
    // ...and the stroke MODEL must be the polyline the board saved. FX38: 1.5.26 debounces the
    // save (`scheduleSave`, 5.2 s on lite) and `flush()`es on close — the run ends with the board
    // open, so the close-time flush posts it as the loop tears the session down (a detached POST).
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    let reqs = loop {
        let r = stub.reqs.lock().unwrap().clone();
        if r.iter().any(|(l, b)| l == "POST /api/chalkboard" && b.contains("\"pts\"")) || std::time::Instant::now() > deadline { break r }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let (_, body) = reqs.iter().find(|(l, b)| l == "POST /api/chalkboard" && b.contains("\"pts\"")).expect("the board saved the stroke");
    let pts: Value = serde_json::from_str(body).expect("the save body is JSON");
    let n = pts["strokes"][0]["pts"].as_array().map(|a| a.len()).unwrap_or(0);
    assert!(n > 1, "the stroke model has >1 point, got {n}: {body}");
}

// =============================================================================================
// (b) the day popup's TIMELINE: a drag that STARTS ON A CARD scrolls; a still press opens
// =============================================================================================

#[test]
fn a_timeline_drag_that_starts_on_a_card_scrolls_the_body_and_opens_nothing() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("daypop");
    let z = zone();
    let sc = capture("dash_1920x1080");
    let tb = table();
    let (_, cell, date) = day_cell(&sc, &z);
    let data = day_data(date, 14, "");
    let mut rp = replay();
    // The popup the loop will build, from the same builder. D52: the Balanced `initial`
    // (`day-popup.js:145`) already presents the TIMELINE on a timed day, so no toggle press is
    // needed; the switch below keeps the test honest if that initial view ever moves.
    let mut pop = open_popup(&data, date, &sc, &tb, &mut rp);
    assert!(pop.max >= 150.0, "the day overflows the 88vh body (List max scroll {})", pop.max);
    if pop.slot.active().and_then(|o| o.active_view()) != Some(0) {
        let tl = toggle_box(&pop.sc, 0).expect("the List view paints the Timeline toggle");
        dashgo_kiosk::kiosk::overlay::on_tap(&mut pop.slot, tl[0] + tl[2] / 2.0, tl[1] + tl[3] / 2.0);
    }
    assert_eq!(pop.slot.active().and_then(|o| o.active_view()), Some(0), "the popup presents the Timeline");
    pop.sc = sc.with_items(pop.slot.active().expect("open").painted());
    let panel = find(&boxes(&pop.sc), "div.daytimelinepop#pop[0]");
    let body = { let s = pop.slot.active().and_then(|o| o.scroll()).expect("a scroll port"); [s.body[0] as f64, s.body[1] as f64, s.body[2] as f64, s.body[3] as f64] };
    let max = pop.slot.active().and_then(|o| o.scroll()).map(|s| s.max()).unwrap_or(0.0);
    assert!(max >= 150.0, "the timeline body scrolls (max {max})");
    let mut card = None;
    // FX105: the still press lands 170 px above the card, so the card must sit low enough that the
    // press stays inside the port (the pinned header above it is not a card).
    let mut y = body[1] + 200.0;
    while y < body[1] + body[3] - 20.0 && card.is_none() {
        let mut x = body[0] + 8.0;
        while x < body[0] + body[2] - 8.0 {
            if pop.slot.active().is_some_and(|o| o.card_at(x, y).is_some()) {
                card = Some((x, y));
                break;
            }
            x += 10.0;
        }
        y += 8.0;
    }
    let (cx, cy) = card.expect("a timeline card is painted inside the body port");
    let head = [panel[0] as i32 + 8, panel[1] as i32 + 6, (panel[0] + panel[2]) as i32 - 8, body[1] as i32 - 6];
    let bod = [body[0] as i32 + 2, body[1] as i32 + 4, (body[0] + body[2]) as i32 - 2, (body[1] + body[3]) as i32 - 4];

    let (dx, dy) = centre(cell);
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 500, dx, dy); // the day popup — D52: it opens on the TIMELINE, no toggle needed
    drag(&mut q, 1700, 3, (cx, cy), &[(cx, cy - 60.0), (cx, cy - 120.0), (cx, cy - 170.0)]);
    press(&mut q, 2600, cx, cy - 170.0); // a still press on a card
    let snaps = drive(sc.clone(), table(), Some(data), q, vec![head, bod], 3600, None);

    // D52 removed the second press (the popup already presents the Timeline), so the "opened,
    // untouched" frame is the one the single press produced.
    let open = last_in(&snaps, 500, 1700);
    // THE BUG: the drag must MOVE THE BODY. The panel/head never move on a scroll, so the head
    // digest is the "same surface" witness and the body digest is the scroll witness.
    let scrolled = last_in(&snaps, 1700, 2600);
    assert_eq!(scrolled.region[0], open.region[0], "the day popup is still the surface: a drag that starts on a card opens NOTHING");
    assert_ne!(scrolled.region[1], open.region[1], "a >=150 px drag that starts on a card scrolls the timeline body");

    // THE SECOND BUG: a still press opens the card ON THE RELEASE — nothing while the finger is
    // down, the surface changes after it lifts.
    for s in between(&snaps, 2600, 2660) {
        assert_eq!(s.region[0], scrolled.region[0], "the card opened on the PRESS (frame at t={}): {s:?}", s.t);
    }
    let tapped = last_in(&snaps, 2660, 3600);
    assert_ne!(tapped.region[0], scrolled.region[0], "the card opened its event popup on the release");
}

#[test]
fn a_list_drag_that_starts_on_a_card_scrolls_the_body_and_opens_nothing() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("daypoplist");
    let z = zone();
    let sc = capture("dash_1920x1080");
    let tb = table();
    let (_, cell, date) = day_cell(&sc, &z);
    let data = day_data(date, 14, "");
    let mut rp = replay();
    // The List is the LITE tier's initial view (`day-popup.js:145`), so this is `pop.active`.
    let pop = open_popup(&data, date, &sc, &tb, &mut rp);
    let (panel, body) = (pop.panel, pop.body);
    let (cx, cy) = pop.card;
    let head = [panel[0] as i32 + 8, panel[1] as i32 + 6, (panel[0] + panel[2]) as i32 - 8, body[1] as i32 - 6];
    let bod = [body[0] as i32 + 2, body[1] as i32 + 4, (body[0] + body[2]) as i32 - 2, (body[1] + body[3]) as i32 - 4];
    let (dx, dy) = centre(cell);
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 500, dx, dy);
    drag(&mut q, 1200, 5, (cx, cy), &[(cx, cy - 80.0), (cx, cy - 160.0)]);
    let snaps = drive(sc.clone(), table(), Some(data), q, vec![head, bod], 2000, None);
    let open = last_in(&snaps, 500, 1200);
    let scrolled = last_in(&snaps, 1200, 2000);
    assert_eq!(scrolled.region[0], open.region[0], "the day popup is still the surface: the List drag opened NOTHING");
    assert_ne!(scrolled.region[1], open.region[1], "a >=150 px List drag that starts on a card scrolls the body");
}

// =============================================================================================
// (c) the Lists dock does not act UNDER an open surface
// =============================================================================================

#[test]
fn a_dock_press_under_an_open_surface_does_not_act_on_the_dock() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("dock");
    let z = zone();
    let sc = capture("dock_1920x1080");
    let (_, cell, date) = day_cell(&sc, &z);
    let ticker = find(&boxes(&sc), "button.listsdock-ticker[0]");
    let (kx, ky) = centre(ticker);
    // The data the loop needs for the dock to be LIVE (`dock::visible` + `has_open_items`).
    let summary: Value = serde_json::from_slice(&std::fs::read(fix("payload/dockexp.json")).expect("dock payload")).expect("json");
    let mut data = day_data(date, 14, "");
    data.settings.raw = json!({ "profile": "lite", "timezone": "America/Chicago", "todo": { "dashboardDock": true } });
    data.todo_dock.raw = summary["summary"].clone();
    let (dx, dy) = centre(cell);
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 500, dx, dy); // open the day popup
    press(&mut q, 1600, kx, ky); // the dock's ticker, UNDER the open popup
    let snaps = drive(sc.clone(), table(), Some(data), q, vec![], 2400, None);

    let base = last_in(&snaps, 0, 500).full;
    let popup = last_in(&snaps, 500, 1600);
    assert_ne!(popup.full, base, "the day popup is open: {popup:?}");
    // THE BUG: on 1.5.26 the scrim covers the dock, so the press belongs to the SURFACE (a tap
    // outside the panel closes it on the release, `popup-overlays.js:191`) — the dock never acts.
    for s in between(&snaps, 1600, 1660) {
        assert!(!s.full_dmg, "a dock press under an open surface rebuilt the frame at t={} (the dock expanded): {s:?}", s.t);
    }
    let after = last_in(&snaps, 1660, 2400);
    assert_eq!(after.full, base, "the scrim press closed the popup and the dock stayed exactly as it was: {after:?}");
}

// =============================================================================================
// (d) nothing behind an open surface sees pointer input
// =============================================================================================

#[test]
fn wheel_and_motion_behind_an_open_surface_never_reach_the_dashboard() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("seep");
    let z = zone();
    let sc = capture("dash_1920x1080");
    let (_, cell, date) = day_cell(&sc, &z);
    let data = day_data(date, 14, "");
    let (dx, dy) = centre(cell);
    // A scrollable dashboard region, measured off the SAME detector the loop runs (`regions::
    // detect_scene`): a wheel notch over it is what used to scroll the page behind the scrim
    // (`refresh::scroll_feed`). The extent precondition keeps the case non-vacuous.
    let regs = dashgo_kiosk::kiosk::regions::detect_scene(&sc, &[]);
    let (g, max) = regs.iter().map(|g| (g, g.scroller.max())).max_by(|a, b| a.1.total_cmp(&b.1)).expect("the capture paints scroll regions");
    assert!(!regs.is_empty(), "the capture paints scroll regions");
    let (wx, wy) = (((g.rect[0] + g.rect[2]) / 2.0) as f64, ((g.rect[1] + g.rect[3]) / 2.0) as f64);
    assert!(max > 100.0, "region `{}` must be scrollable for this gate (max {max})", g.name);
    let cal = [g.rect[0] as i32, g.rect[1] as i32, g.rect[2] as i32, g.rect[3] as i32];
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 500, dx, dy);
    q.push((1200, InputEvent::Wheel { x: wx, y: wy, up: false }));
    q.push((1400, InputEvent::Wheel { x: wx, y: wy, up: false }));
    q.push((1500, InputEvent::TouchUpdate { id: 9, x: wx + 30.0, y: wy + 60.0, t_ms: 1500 }));
    q.push((1520, InputEvent::TouchUpdate { id: 9, x: wx + 60.0, y: wy + 120.0, t_ms: 1520 }));
    q.push((1540, InputEvent::PointerMove { button: 0, x: wx + 90.0, y: wy + 180.0, t_ms: 1540 }));
    q.push((1560, InputEvent::TouchEnd { id: 9, x: wx + 90.0, y: wy + 180.0, t_ms: 1560 }));
    let snaps = drive(sc.clone(), table(), Some(data), q, vec![cal], 2200, None);

    let popup = last_in(&snaps, 500, 1200);
    // Under `pauseWhileOpen` (F27b-2) an open surface presents NOTHING of the dashboard's own work,
    // so "no frame after the input" is the strongest possible pass. Compare against the LAST frame
    // presented after the wheel/move (or the popup frame itself when the loop stayed silent).
    let later: Vec<&Snap> = snaps.iter().filter(|s| s.t > 1560).collect();
    let after = later.last().copied().unwrap_or(popup);
    // THE BUG: the calendar must not scroll and nothing may repaint behind the open popup.
    assert_eq!(after.region[0], popup.region[0], "the calendar region behind the popup did not move (no dashboard scroll); frames {:?}", snaps.iter().map(|s| s.t).collect::<Vec<_>>());
    assert_eq!(after.full, popup.full, "the frame is unchanged: a wheel/move behind a surface reaches nothing; frames {:?}", snaps.iter().map(|s| s.t).collect::<Vec<_>>());
}

// =============================================================================================
// (e) the interactive map pans through the loop
// =============================================================================================

#[test]
fn the_interactive_map_pans_through_the_loop() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("map");
    dashgo_kiosk::kiosk::map_route::clear();
    let stub = Stub::start();
    let z = zone();
    let sc = capture("dash_1920x1080");
    let tb = table();
    let (_, cell, date) = day_cell(&sc, &z);
    let data = day_data(date, 6, "Sample Park");
    let mut rp = replay();
    let (cx, cy) = open_popup(&data, date, &sc, &tb, &mut rp).card;
    // The event popup's `.locbtn` (`event-popup.js:39-42` → `openInteractiveMap`), from the SAME
    // builder the card tap runs (`evtap::open`), so the press lands on the painted button.
    // The `.locbtn` gate is the process-global the loop seeds at startup from the settings
    // (`data::map::use_enabled(resolve_enabled(...))`); seed it here so the paint matches.
    dashgo_kiosk::data::map::use_enabled(true);
    dashgo_kiosk::data::map::use_port(Some(stub.port));
    let loc = {
        use dashgo_kiosk::kiosk::{evtap, evmap, overlay};
        use dashgo_kiosk::scene_build::build_popup_event_map;
        let uid = data.events.events.iter().find(|e| !e.location.is_empty()).expect("a located event").uid.clone();
        let mut slot = overlay::OverlaySlot::new();
        assert!(evtap::open(&mut slot, &data, &uid, &z, Some(&tb), &sc, &mut rp), "the event popup builds");
        // FX10: the open popup is the Loading SKELETON; ~a stub-fetch later `pickup` swaps the
        // landed state in and the content below `.eventmap` reflows — exactly like 1.5.26's
        // `img.onload` growing the live element. The press at t=1700 (600 ms after the open) must
        // land on the button AS PAINTED THEN: collect the same state the loop's pickup collects.
        let seq = evmap::lane_seq();
        let mut landed = None;
        for _ in 0..100 {
            if let Some(st) = evmap::take(seq) { landed = Some(st); break; }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        // Nothing landed in time: the loop would still be on the skeleton, so its geometry is the
        // right one too.
        let items = match &landed {
            Some(st) => {
                let facts = evtap::facts(&data, &uid).expect("the located card's facts");
                build_popup_event_map(&facts, st, &z, &tb, &sc, &mut rp).items
            }
            None => slot.active().expect("open").painted(),
        };
        let built = sc.with_items(items);
        boxes(&built).into_iter().filter(|(o, _)| o.contains(">button.locbtn[")).map(|(_, r)| r).next().expect("the event popup paints `.locbtn`")
    };
    let (lx, ly) = centre(loc);
    let stage = dashgo_kiosk::scene_build::map::geom(VP).stage;
    let (sx, sy) = ((stage[0] + stage[2] / 2.0) as f64, (stage[1] + stage[3] / 2.0) as f64);
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    let (dx, dy) = centre(cell);
    press(&mut q, 500, dx, dy); // the day popup
    press(&mut q, 1100, cx, cy); // the event popup of the located card
    press(&mut q, 1700, lx, ly); // `.locbtn` → the interactive map
    drag(&mut q, 2300, 4, (sx, sy), &[(sx + 60.0, sy - 40.0), (sx + 120.0, sy - 80.0)]);
    q.sort_by_key(|(t, _)| *t);
    let snaps = drive(sc.clone(), table(), Some(data), q, vec![], 3200, Some(stub.port));
    assert!(!snaps.is_empty(), "the loop presented frames");
    // THE BUG: the map must be OPEN and the touch drag must PAN it (the stage tracker arms on the
    // press — a live map's drag begins under the finger — and every move feeds it).
    assert!(dashgo_kiosk::kiosk::map_route::live_centre().is_some(), "`.locbtn` opened the interactive map through the loop");
    let pan = dashgo_kiosk::kiosk::map_route::live_pan().expect("the map run is live");
    assert!(pan.0.abs() > 1.0 || pan.1.abs() > 1.0, "a touch drag on the map stage pans it, pan={pan:?}");
    dashgo_kiosk::kiosk::map_route::clear();
}

// =============================================================================================
// (f) the MESSAGE OPTIONS popup's own buttons fire through the loop
// =============================================================================================

/// The captured dashboard PLUS one synthetic `#comptext` value item: the real capture carries no
/// compliment lane, and without one the rotation block has nothing to paint into (a pure test
/// fixture — the committed capture is untouched).
fn with_lane(sc: Scene) -> Scene {
    // `msgtext::MAX_LINES` (2) is the lane's SLOT count: `Lane::place` always lays the plan out as
    // exactly that many value items (`msglane.rs:84-97`), so the fixture paints two slots.
    let slot = |i: usize| json!({
        "k": "v", "op": 1.0, "pos": i, "r": [60.0, 970.0 + i as f64 * 34.0, 1400.0, 34.0],
        "ff": "dejavu sans", "fw": "400", "fs": 30.0, "ls": 0.0,
        "c": "rgb(255, 255, 255)", "text": "A quiet synthetic lane line.",
        "owner": format!("html.profile-lite[0]>body[0]>div#app[4]>section.has-app-launcher#compliment[1]>div#comptext[1]>span.l[{i}]"),
        "ta": "left"
    });
    let extra = Scene::from_json(&json!({ "bodyBg": "rgb(10,10,13)", "items": [slot(0), slot(1)] }));
    let mut items = sc.items.clone();
    items.extend(extra.items.iter().cloned());
    sc.with_items(items)
}

/// The lane region of the captured dashboard (`section.has-app-launcher#compliment`).
fn lane_rect(sc: &Scene) -> [i32; 4] {
    let r = find(&boxes(sc), "section.has-app-launcher#compliment[1]");
    [r[0] as i32, r[1] as i32, (r[0] + r[2]) as i32, (r[1] + r[3]) as i32]
}

fn msg_data() -> DashboardData {
    let mut d = DashboardData::default();
    d.theme = "basic".into();
    d.settings.profile = "lite".into();
    d.settings.raw = json!({ "profile": "lite", "timezone": "America/Chicago" });
    d.messages.compliment_texts = vec!["A quiet synthetic lane line.".into(), "Another synthetic lane line.".into()];
    d.messages.compliment_total = 2.0;
    // The PICKER reads the compliments DOCUMENT (`messages/pool.rs:140-170`): two custom rows, so a
    // forced pick has something renderable to choose (the pool is not `compliment_texts`).
    d.messages.raw_compliments = json!({ "total": 2, "messages": [
        { "id": "m1", "text": "A quiet synthetic lane line.", "category": "kindness", "origin": "custom" },
        { "id": "m2", "text": "Another synthetic lane line.", "category": "kindness", "origin": "custom" }
    ] });
    d
}

/// The painted rectangle of the message popup's button whose owner key ends with `suffix`
/// (`…>button.msgpopbtn.primary[0]` for Skip once, `…ghost[3]` for Cancel) — built by the SAME
/// `msgopts::open` the loop runs, with the same text it hands it.
fn msg_button(suffix: &str) -> [f64; 4] {
    use dashgo_kiosk::kiosk::{msgopts, overlay};
    let mut rp = replay();
    let tb = table();
    let sc = capture("dash_1920x1080");
    let data = msg_data();
    let mut slot = overlay::OverlaySlot::new();
    assert!(msgopts::open(&mut slot, &msgopts::first_text(&data), Some(&tb), &sc, &mut rp), "the message popup builds");
    let painted = sc.with_items(slot.active().expect("open").painted());
    let r = boxes(&painted).into_iter().find(|(o, _)| o.ends_with(suffix)).map(|(_, r)| r).unwrap_or_else(|| panic!("the popup paints {suffix}"));
    r
}

/// Triple-tap the lane (`attachTaps({maxTaps:3,gap:800})`, `messages-options.js:196-224`) then
/// press a popup button — through the real loop.
fn msg_run(button: &str, secs: u64) -> Vec<Snap> {
    let sc = with_lane(capture("dash_1920x1080"));
    let b = msg_button(button);
    let (bx, by) = centre(b);
    let lane = find(&boxes(&sc), "section.has-app-launcher#compliment[1]");
    let (lx, ly) = (600.0, lane[1] + lane[3] / 2.0);
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 {
        press(&mut q, 300 + i * 200, lx, ly);
    }
    press(&mut q, 1400, bx, by);
    // Region 0 = the LANE (the rotation's witness), region 1 = a CORNER the popup's scrim dims
    // (the "is the surface still up" witness), both outside each other.
    drive(sc.clone(), table(), Some(msg_data()), q, vec![lane_rect(&sc), [0, 0, 240, 160]], secs, None)
}

#[test]
fn the_message_popups_skip_once_closes_it_and_rotates_the_lane() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("msgskip");
    let snaps = msg_run("button.msgpopbtn.primary[0]", 2200);
    let base = last_in(&snaps, 0, 300).clone();
    let popup = last_in(&snaps, 700, 1400).clone();
    assert_ne!(popup.region[1], base.region[1], "the lane's triple tap opened the message popup through the loop (its scrim dims the corner)");
    // THE BUG: the four buttons are painted INSIDE the panel, so `on_tap` swallowed every press on
    // them. `Skip once` must close the popup AND force the next pick on the same wake
    // (`messages-options.js:166`: `closeScrim(); forceNextCompliment();`).
    let after = last_in(&snaps, 1460, 2200).clone();
    assert_eq!(after.region[1], base.region[1], "the popup closed (the scrim is gone): {after:?}");
    assert_ne!(after.region[0], base.region[0], "the lane rotated on that wake: {after:?}");
}

#[test]
fn the_message_popups_cancel_closes_it_without_rotating() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("msgcancel");
    let snaps = msg_run("button.msgpopbtn.ghost[3]", 2200);
    let base = last_in(&snaps, 0, 300).clone();
    let popup = last_in(&snaps, 700, 1400).clone();
    assert_ne!(popup.region[1], base.region[1], "the popup opened through the loop");
    let after = last_in(&snaps, 1460, 2200).clone();
    assert_eq!(after.region[1], base.region[1], "`Cancel` closed the popup (`closeScrim()` only)");
    assert_eq!(after.region[0], base.region[0], "and the lane did NOT rotate: {after:?}");
    assert_eq!(after.full, base.full, "nothing else repainted: {after:?}");
}

// =============================================================================================
// FX45: a SECOND FINGER under an open surface neither pans its body nor fires the first finger's tap
// =============================================================================================

#[test]
fn a_second_finger_does_not_fire_the_first_fingers_armed_tap() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("twofinger");
    let z = zone();
    let sc = capture("dash_1920x1080");
    let tb = table();
    let (_, cell, date) = day_cell(&sc, &z);
    let data = day_data(date, 14, "");
    let mut rp = replay();
    let pop = open_popup(&data, date, &sc, &tb, &mut rp);
    let (panel, body) = (pop.panel, pop.body);
    let (cx, cy) = pop.card;
    let head = [panel[0] as i32 + 8, panel[1] as i32 + 6, (panel[0] + panel[2]) as i32 - 8, body[1] as i32 - 6];
    let (dx, dy) = centre(cell);
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 500, dx, dy); // the day popup
    // finger A rests on a card; finger B lands on the SAME card, lifts, and A stays down
    q.push((1200, InputEvent::TouchBegin { id: 7, x: cx, y: cy, t_ms: 1200 }));
    q.push((1250, InputEvent::TouchBegin { id: 8, x: cx + 4.0, y: cy + 2.0, t_ms: 1250 }));
    q.push((1300, InputEvent::TouchEnd { id: 8, x: cx + 4.0, y: cy + 2.0, t_ms: 1300 }));
    q.push((1350, InputEvent::TouchUpdate { id: 8, x: cx + 4.0, y: cy + 90.0, t_ms: 1350 }));
    // A lifts inside moveTol/holdMax: THAT release is the tap
    q.push((1700, InputEvent::TouchEnd { id: 7, x: cx, y: cy, t_ms: 1700 }));
    let snaps = drive(sc.clone(), table(), Some(data), q, vec![head], 2600, None);
    let open = last_in(&snaps, 500, 1200);
    for s in between(&snaps, 1250, 1700) {
        assert_eq!(s.region[0], open.region[0], "a second finger's release fired the first finger's tap (frame at t={})", s.t);
    }
    let tapped = last_in(&snaps, 1700, 2600);
    assert_ne!(tapped.region[0], open.region[0], "the owning finger's release still opens the card");
}

// =============================================================================================
// FX38c: the chalkboard's FILL tool works through the loop (it used to paint a dot)
// =============================================================================================

#[test]
fn the_chalkboard_fill_tool_floods_a_drawn_shape_through_the_loop() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("chalkfill");
    let stub = Stub::start();
    let mut rp = replay();
    let tile = {
        use dashgo_kiosk::scene_build::build_launcher_overlay;
        let build = build_launcher_overlay(&Value::Null, VP, "lite", &mut rp);
        let idx = dashgo_kiosk::kiosk::apps::APPS.iter().position(|a| a.id == "chalkboard").expect("registry id");
        let want = format!(">button.app-launcher-tile[{idx}]");
        let it = build.items.iter().find(|i| i.owner.as_deref().is_some_and(|o| o.ends_with(&want))).expect("chalkboard tile");
        let [x0, y0, x1, y1] = it.bbox;
        [x0 as f64, y0 as f64, (x1 - x0) as f64, (y1 - y0) as f64]
    };
    let (board, fill_btn) = {
        use dashgo_kiosk::kiosk::app_route::Session;
        let s = Session::open("chalkboard", Some(stub.port), VP, "lite", "basic", &mut rp).expect("chalk session");
        let b = s.chalk.as_ref().expect("chalk").board_rect;
        let g = dashgo_kiosk::scene_build::chalk_layout::geom(VP.0, VP.1, false, &mut rp);
        (b, g.tool[3])
    };
    let (tx, ty) = centre(tile);
    let (x0, y0, s) = (board[0] + 300.0, board[1] + 200.0, 240.0);
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 200, 23.0, 1018.0);
    press(&mut q, 900, tx, ty);
    drag(&mut q, 1600, 9, (x0, y0), &[(x0 + s / 2.0, y0), (x0 + s, y0), (x0 + s, y0 + s / 2.0), (x0 + s, y0 + s), (x0 + s / 2.0, y0 + s), (x0, y0 + s), (x0, y0 + s / 2.0), (x0, y0)]);
    let (fx, fy) = centre(fill_btn);
    press(&mut q, 2400, fx, fy);
    press(&mut q, 3000, x0 + s / 2.0, y0 + s / 2.0);
    // a corner of the square's INTERIOR, well away from the press (a dot there would not reach it)
    let inside = [(x0 + 20.0) as i32, (y0 + 20.0) as i32, (x0 + 70.0) as i32, (y0 + 70.0) as i32];
    // The device's LITE profile: at 1920x1080 1.5.26's own base-profile fill grid (scale .56 ->
    // 1054x508 = 535k cells) is over its 480k cap, so Fill only ever worked on lite (Quirks).
    let data = day_data(today(&zone()), 0, "");
    let snaps = drive(capture("dash_1920x1080"), table(), Some(data), q, vec![inside], 3800, Some(stub.port));
    let before = last_in(&snaps, 2400, 3000).region[0];
    let after = last_in(&snaps, 3000, 3800).region[0];
    assert_ne!(after, before, "a Fill press inside the drawn square paints the fill through the loop");
}


// =============================================================================================
// (g) FX109 — the interactive map's BUTTONS fire through the loop (touch taps), and the keyboard
//     is docked until the search field is pressed
// =============================================================================================

/// One finger TAP: press, a 2 px jitter (real panels report one), release.
fn touch_tap(q: &mut Vec<(u64, InputEvent)>, t: u64, id: u32, r: [f64; 4]) {
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    q.push((t, InputEvent::TouchBegin { id, x, y, t_ms: t }));
    q.push((t + 30, InputEvent::TouchUpdate { id, x: x + 2.0, y: y + 1.0, t_ms: t + 30 }));
    q.push((t + 70, InputEvent::TouchEnd { id, x: x + 2.0, y: y + 1.0, t_ms: t + 70 }));
}

/// The located card's `.locbtn` (the press that opens the map), as `the_interactive_map_pans_…`
/// resolves it.
fn locbtn(data: &DashboardData, z: &Zone, tb: &StyleTable, sc: &Scene, rp: &mut Replay) -> [f64; 4] {
    use dashgo_kiosk::kiosk::{evtap, evmap, overlay};
    use dashgo_kiosk::scene_build::build_popup_event_map;
    let uid = data.events.events.iter().find(|e| !e.location.is_empty()).expect("a located event").uid.clone();
    let mut slot = overlay::OverlaySlot::new();
    assert!(evtap::open(&mut slot, data, &uid, z, Some(tb), sc, rp), "the event popup builds");
    let seq = evmap::lane_seq();
    let mut landed = None;
    for _ in 0..100 {
        if let Some(st) = evmap::take(seq) { landed = Some(st); break; }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let items = match &landed {
        Some(st) => build_popup_event_map(&evtap::facts(data, &uid).expect("facts"), st, z, tb, sc, rp).items,
        None => slot.active().expect("open").painted(),
    };
    boxes(&sc.with_items(items)).into_iter().filter(|(o, _)| o.contains(">button.locbtn[")).map(|(_, r)| r).next().expect("`.locbtn` painted")
}

/// Open the map through the loop, then touch-tap `taps` (hit, at) in order; returns nothing — the
/// caller reads the live run.
fn map_taps(taps: &[[f64; 4]]) {
    let stub = Stub::start();
    let z = zone();
    let sc = capture("dash_1920x1080");
    let tb = table();
    let (_, cell, date) = day_cell(&sc, &z);
    let data = day_data(date, 6, "Sample Park");
    let mut rp = replay();
    let (cx, cy) = open_popup(&data, date, &sc, &tb, &mut rp).card;
    dashgo_kiosk::data::map::use_enabled(true);
    dashgo_kiosk::data::map::use_port(Some(stub.port));
    let (lx, ly) = centre(locbtn(&data, &z, &tb, &sc, &mut rp));
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    let (dx, dy) = centre(cell);
    press(&mut q, 500, dx, dy);
    press(&mut q, 1100, cx, cy);
    press(&mut q, 1700, lx, ly);
    for (n, r) in taps.iter().enumerate() {
        touch_tap(&mut q, 2500 + 600 * n as u64, 20 + n as u32, *r);
    }
    q.sort_by_key(|(t, _)| *t);
    let end = 3200 + 600 * taps.len() as u64;
    let _ = drive(sc, table(), Some(data), q, vec![], end, Some(stub.port));
}

#[test]
fn fx109_the_interactive_maps_buttons_fire_through_the_loop() {
    use dashgo_kiosk::kiosk::map_route;
    use dashgo_kiosk::scene_build::map::MapHit;
    let _g = serial();
    assert!(std::env::var("DASHGO_KIOSK_FONTS").is_ok(), "DASHGO_KIOSK_FONTS is required (a skipped gate proves nothing)");
    let _dir = state_dir("map-fx109");
    // The hit boxes as the live surface paints them: docked (opened on a query), then raised.
    let mut rp = replay();
    dashgo_kiosk::data::map::use_enabled(true);
    let mut slot = dashgo_kiosk::kiosk::overlay::OverlaySlot::new();
    assert!(map_route::open(&mut slot, VP, "Sample Park", &mut rp));
    assert_eq!(map_route::keyboard_up(), Some(false), "opened on a query, the keyboard is DOCKED");
    assert!(map_route::hit_rect(MapHit::Key(0, 0)).is_none(), "a docked keyboard paints no key");
    let h = |x| map_route::hit_rect(x).expect("painted");
    let (plus, wide, field, close) = (h(MapHit::ZoomIn), h(MapHit::Preset(0)), h(MapHit::Field), h(MapHit::Close));
    assert!(close[3] >= 44.0, "Close is a full-height touch target, not 1.5.26's 22 px: {close:?}");
    assert!(map_route::tap(&mut slot, field[0] + 4.0, field[1] + 4.0, 2_000, &mut rp));
    assert_eq!(map_route::keyboard_up(), Some(true), "the field raises the keyboard");
    let key = h(MapHit::Key(1, 0));
    map_route::clear();

    // 1. + then Wide (the preset wins: z=8), the field, one key — every one through the LOOP.
    map_taps(&[plus, wide, field, key]);
    assert!(map_route::live_centre().is_some(), "the map is still open");
    assert_eq!(map_route::live_zoom(), Some(8), "+ then the Wide preset both fired (15 -> 16 -> 8)");
    assert_eq!(map_route::keyboard_up(), Some(true), "the field press raised the keyboard");
    let buf = map_route::buffer_text().unwrap_or_default();
    assert!(buf.starts_with("Sample Park") && buf.chars().count() == "Sample Park".len() + 1, "the key typed one character: {buf:?}");
    map_route::clear();

    // 2. Close fires.
    map_taps(&[close]);
    assert!(map_route::live_centre().is_none(), "`× Close` closed the map through the loop");
    map_route::clear();
    dashgo_kiosk::data::map::use_port(None);
}
