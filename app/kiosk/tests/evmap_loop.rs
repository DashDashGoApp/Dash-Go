#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX8c LIVE-LOOP gate — the event popup's MAP must SWITCH style and detail through the real frame
//! loop with TOUCH input (owner device report: "the map shows a single map and does not switch").
//!
//! 1.5.26's contract (`event-maps.js`):
//! * `mapImageUrl(m,z,style)` (`:18-33`) resolves
//!   `m.styleStaticUrls[style][z]` → (`standard` only) `m.staticUrls[z]` → the
//!   `/api/event-map-img?lat=..&lon=..&z=..&style=..` route → `m.staticUrl`. The LAST fallback is the
//!   pre-signed URL and carries no zoom/style, so it may only answer when nothing else does;
//! * a `.mapstyle`/`.mapzoom` click reloads ONE image for the NEW pair (`:94-96`, `:80-88`);
//! * a click on the SELECTED button changes nothing and is consumed (`if(next===currentStyle)return`
//!   / `if(def.z===currentZoom)return`, `:94-96`);
//! * `#pop.eventpop` owns the only scroll root (`event-popup-compact.css:3-7`
//!   `max-height:calc(100vh - 24px);overflow-y:auto`), so a popup taller than the viewport scrolls
//!   and the toolbar travels with the content.
//!
//! Every case drives the REAL `kiosk::run` over the committed 1920x1080 capture with a loopback
//! stub shaped like the device server (`app/internal/maps/maps_geocode_cache.go:57-68`: BOTH
//! `styleStaticUrls` for standard/hybrid x 13/15/17 AND a `staticUrl` that is always
//! `z=15&style=standard`). The six tiles are synthetic SVGs (the grammar `data/svgmap.rs` accepts),
//! each a different flat colour, so "the pixels changed" is a real decode, not a hash of a URL.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use dashgo_kiosk::data::model::{CalendarEvent, EventsCache};
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture};
use dashgo_kiosk::kiosk::{regions, Host, Loader, RunOpts, SceneSource, run};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::event_map::MapChoice;
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};
use tiny_skia::Pixmap;

const VP: (f64, f64) = (1920.0, 1080.0);
/// Midday wall clock (2026-06-08T17:33Z): no night dim, no burn-in shift, deterministic pin.
const T0: i64 = 1_781_050_400_000;

/// The map's port/state globals are process-wide; one loop at a time.
static SERIAL: Mutex<()> = Mutex::new(());

/// The loop serialiser — and a COLD event-map cache. FX24 gives the map a process-wide
/// per-location cache, so a test that asserts "this open made these requests" must start without
/// one; clearing under the lock keeps the binary's tests from warming each other.
fn serial() -> MutexGuard<'static, ()> {
    let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    dashgo_kiosk::kiosk::evmap_cache::clear();
    g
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

// ---- the frame recorder (the `input_routing_loop` harness) -----------------------------------

#[derive(Clone, Debug)]
struct Snap {
    t: u64,
    /// Real milliseconds since the run started. FX10: the event-map reads run on a WORKER
    /// THREAD, so a queue-jumping virtual clock would finish the run before the thread ever
    /// answered — the host's waits are real and every snapshot carries its wall time, which is
    /// what proves the loop stayed responsive while a read was in flight.
    wall: u64,
    full: u64,
    region: Vec<u64>,
}

struct FakeHost {
    t: u64,
    wall0: std::time::Instant,
    queue: Vec<(u64, InputEvent)>,
    snaps: Vec<Snap>,
    rects: Vec<[i32; 4]>,
    /// FX15: the run's end (`RunOpts::seconds`) — a wait never outlives it, so a case whose answer
    /// lands on a minute-long clock deadline still ENDS instead of sleeping a real minute.
    end: u64,
    /// FX15: the present hook (see [`Hook`]), fired once.
    hook: Option<Hook>,
    fired: bool,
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
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms).min(self.end));
        match self.queue.first().map(|(t, _)| *t) {
            Some(at) if at <= limit => self.t = self.t.max(at),
            _ => {
                // FX10: a REAL wait. The event-map reads now answer on a worker thread, so a
                // virtual jump to the deadline would end the whole run before any thread's first
                // packet. Virtual time advances 1:1 with the wall clock, like the device's.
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
        while self.queue.first().is_some_and(|(t, _)| *t <= self.t) {
            out.push(self.queue.remove(0).1);
        }
        out
    }

    fn present(&mut self, pm: &Pixmap, _rects: &[[i32; 4]]) {
        let d = pm.data();
        let w = pm.width() as usize;
        let h = pm.height() as i32;
        let full = fold(d, w, 3, [0, 0, w as i32, h]);
        let region = self.rects.iter().map(|r| fold(d, w, 2, *r)).collect();
        let wall = self.wall0.elapsed().as_millis() as u64;
        self.snaps.push(Snap { t: self.t, wall, full, region });
        if self.fired || !self.hook.as_ref().is_some_and(|h| self.t >= h.after) {
            return;
        }
        self.fired = true;
        let Some(h) = self.hook.as_ref() else { return };
        let (release, hold) = (h.release.clone(), h.hold_ms);
        // FX15: the frame that PAINTS the skeleton lets the stub answer NOW, and then lingers the
        // way a Pi Zero's compose+present lingers: the worker's read, decode and delivery all
        // complete inside this present — i.e. after this iteration's `pickup` and before the next
        // iteration computes its deadline. That is the window the loop cannot see.
        release.store(true, Ordering::Relaxed);
        std::thread::sleep(std::time::Duration::from_millis(hold));
    }
}

/// FX15: the device's timing in one struct — the stub holds the tile until the frame presenting the
/// skeleton releases it, and that present blocks long enough for the answer to land inside it.
struct Hook {
    release: Arc<AtomicBool>,
    hold_ms: u64,
    /// Virtual time from which the hook fires (after every queued input is consumed).
    after: u64,
}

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

fn drive(sc: Scene, tb: StyleTable, data: Option<DashboardData>, q: Vec<(u64, InputEvent)>, rects: Vec<[i32; 4]>, secs: u64, port: Option<u16>) -> Vec<Snap> {
    drive_hooked(sc, tb, data, q, rects, secs, port, None)
}

#[allow(clippy::too_many_arguments)]
fn drive_hooked(sc: Scene, tb: StyleTable, data: Option<DashboardData>, q: Vec<(u64, InputEvent)>, rects: Vec<[i32; 4]>, secs: u64, port: Option<u16>, hook: Option<Hook>) -> Vec<Snap> {
    let mut h = FakeHost { t: 0, wall0: std::time::Instant::now(), queue: q, snaps: Vec::new(), rects, end: secs, hook, fired: false };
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

/// The last frame in `[from,to)`, or `None` when the loop presented nothing (no damage).
fn frame_in(snaps: &[Snap], from: u64, to: u64) -> Option<&Snap> {
    snaps.iter().rev().find(|s| s.t >= from && s.t < to)
}

fn between(snaps: &[Snap], from: u64, to: u64) -> Vec<&Snap> {
    snaps.iter().filter(|s| s.t >= from && s.t < to).collect()
}

fn last_in(snaps: &[Snap], from: u64, to: u64) -> &Snap {
    snaps.iter().rev().find(|s| s.t >= from && s.t < to).unwrap_or_else(|| {
        panic!("no frame presented in [{from},{to}); presented: {:?}", snaps.iter().map(|s| s.t).collect::<Vec<_>>())
    })
}

// ---- synthetic payloads ----------------------------------------------------------------------

fn event(k: usize, start: i64, title: &str, location: &str, desc: &str) -> CalendarEvent {
    CalendarEvent {
        id: format!("id-{k}"),
        title: title.into(),
        desc: desc.into(),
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
fn day_data(day: Date, n: usize, location: &str, desc: &str) -> DashboardData {
    let z = zone();
    let start = z.utc_from_local_pick(day.y as i64, day.m as i64, day.d as i64, 8, 0, 0, false);
    let mut cache = EventsCache::default();
    cache.version = 7;
    cache.events = (0..n).map(|k| event(k, start + k as i64 * 3_600_000, &format!("Synthetic entry {k}"), location, desc)).collect();
    let mut d = DashboardData::default();
    d.theme = "basic".into();
    d.settings.profile = "lite".into();
    d.settings.raw = json!({ "profile": "lite", "timezone": "America/Chicago", "showInteractiveMaps": true });
    d.events = cache;
    d
}

/// A point on a painted EVENT CARD inside the day popup's body port: a scan of the slot's own
/// `card_at`, never a hard-coded pixel.
fn card_point(data: &DashboardData, date: Date, base: &Scene, tb: &StyleTable, rp: &mut Replay) -> (f64, f64) {
    use dashgo_kiosk::kiosk::{daypop, overlay};
    let z = zone();
    let t = today(&z);
    let today_ms = z.utc_from_local_pick(t.y as i64, t.m as i64, t.d as i64, 0, 0, 0, false);
    let mut slot = overlay::OverlaySlot::new();
    assert!(daypop::open(&mut slot, data, &z, date, today_ms, tb, base, VP, rp), "the day popup builds");
    let s = slot.active().and_then(|o| o.scroll()).expect("the day popup has a body port");
    let body = [s.body[0] as f64, s.body[1] as f64, s.body[2] as f64, s.body[3] as f64];
    let mut y = body[1] + 6.0;
    while y < body[1] + body[3] - 6.0 {
        let mut x = body[0] + 6.0;
        while x < body[0] + body[2] - 6.0 {
            if slot.active().is_some_and(|o| o.card_at(x, y).is_some()) {
                return (x, y);
            }
            x += 12.0;
        }
        y += 6.0;
    }
    panic!("the day popup paints a card inside its body port");
}

/// The day cell the loop presses: the first painted `div.daycell` its own action table resolves to a
/// `DayPopup`.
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

// ---- the loopback control stub (the device server's own shape) --------------------------------

/// The synthetic coordinates: made up, and the same ones the stub echoes in `styleStaticUrls`.
const LAT: f64 = 12.345678;
const LON: f64 = -98.765432;

/// The `/api/event-map` answer: `styleStaticUrls` for both styles x 13/15/17 AND the `staticUrl`
/// the Go server always adds (`z=15&style=standard`) — the exact pair that made every reload ask
/// for the same tile.
fn meta_json() -> Value {
    let url = |z: u32, st: &str| format!("/api/event-map-img?lat={LAT:.6}&lon={LON:.6}&z={z}&style={st}");
    let by = |st: &str| json!({ "13": url(13, st), "15": url(15, st), "17": url(17, st) });
    json!({
        "ok": true,
        "label": "Synthetic Hall",
        "lat": LAT,
        "lon": LON,
        "defaultZoom": 15,
        "defaultStyle": "standard",
        "styleStaticUrls": { "standard": by("standard"), "hybrid": by("hybrid") },
        "staticUrl": url(15, "standard"),
    })
}

/// One flat-colour SVG composite in the grammar `data/svgmap.rs` accepts: six distinct colours, so
/// a decoded tile differs pixel-wise for every (style, zoom) the toolbar can ask for.
fn tile_svg(style: &str, z: u32) -> Vec<u8> {
    let (r, g, b) = match (style, z) {
        ("standard", 13) => (0x10u8, 0x20u8, 0x30u8),
        ("standard", 15) => (0x40, 0x50, 0x60),
        ("standard", 17) => (0x70, 0x80, 0x90),
        ("hybrid", 13) => (0xa0, 0xb0, 0xc0),
        ("hybrid", 15) => (0xd0, 0xe0, 0xf0),
        _ => (0x11, 0x66, 0xcc),
    };
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"26\" height=\"11\" viewBox=\"0 0 26 11\">\
         <rect width=\"100%\" height=\"100%\" fill=\"#{r:02x}{g:02x}{b:02x}\"/></svg>"
    )
    .into_bytes()
}

struct Stub {
    port: u16,
    reqs: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    /// `delay_ms` holds every `/api/event-map-img` answer back (the slow-provider case).
    fn start(delay_ms: u64) -> Stub {
        Stub::start_full(delay_ms, None)
    }

    /// FX15: the tile answer is held until `gate` is set — the frame that paints the skeleton
    /// releases it from inside its own `present`.
    fn start_gated(delay_ms: u64, gate: Arc<AtomicBool>) -> Stub {
        Stub::start_full(delay_ms, Some(gate))
    }

    fn start_full(delay_ms: u64, gate: Option<Arc<AtomicBool>>) -> Stub {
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
                let mut buf = vec![0u8; 65536];
                let n = c.read(&mut buf).unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let head = text.split("\r\n\r\n").next().unwrap_or("").to_string();
                let mut it = head.lines().next().unwrap_or("").split(' ');
                let method = it.next().unwrap_or("").to_string();
                let path = it.next().unwrap_or("").to_string();
                r2.lock().unwrap().push(format!("{method} {path}"));
                let route = path.split('?').next().unwrap_or("");
                let (ctype, body) = match route {
                    "/api/event-map" => ("application/json", serde_json::to_vec(&meta_json()).unwrap()),
                    "/api/event-map-img" => {
                        if let Some(g) = &gate {
                            // Wait for the paint that shows the skeleton, then answer inside it.
                            let t0 = std::time::Instant::now();
                            while !g.load(Ordering::Relaxed) && t0.elapsed() < std::time::Duration::from_secs(20) {
                                std::thread::sleep(std::time::Duration::from_millis(1));
                            }
                        }
                        if delay_ms > 0 {
                            std::thread::sleep(std::time::Duration::from_millis(delay_ms));
                        }
                        let q: Vec<(&str, &str)> = path.split('?').nth(1).unwrap_or("").split('&').filter_map(|p| p.split_once('=')).collect();
                        let get = |k: &str| q.iter().find(|(a, _)| *a == k).map(|(_, v)| *v).unwrap_or("");
                        ("image/svg+xml", tile_svg(get("style"), get("z").parse().unwrap_or(15)))
                    }
                    _ => ("application/json", b"{}".to_vec()),
                };
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
                let _ = c.write_all(&body);
            }
        });
        Stub { port, reqs, stop }
    }

    fn imgs(&self) -> Vec<String> {
        self.reqs.lock().unwrap().iter().filter(|l| l.starts_with("GET /api/event-map-img")).cloned().collect()
    }

    /// Every `/api/event-map*` request in order — the unrelated loopback long polls the loop also
    /// makes (`/api/oauth-display`, `/api/todo/stream`) are not this surface's business.
    fn evmaps(&self) -> Vec<String> {
        self.reqs.lock().unwrap().iter().filter(|l| l.contains("/api/event-map")).cloned().collect()
    }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); }
}

fn state_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("dgrun-fx8c-{tag}-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()));
    std::fs::create_dir_all(&d).expect("tmp dir");
    unsafe { std::env::set_var("DASHGO_KIOSK_STATE_DIR", &d) }
    d
}

// ---- the popup's own geometry, from the SAME builder the loop runs --------------------------

struct Geom {
    /// The five toolbar buttons in BUILT space (`evmap_tap::rect`).
    buttons: Vec<(MapChoice, [f64; 4])>,
    /// The boxes the SAME build painted for them, in the same order (`button.mapstyle[0..1]`,
    /// `button.mapzoom[0..2]`) — the hit table must equal these, not merely overlap them.
    painted: Vec<[f64; 4]>,
    /// The `.mapstage` box (the tile's home) — the digest region.
    stage: [f64; 4],
    /// The popup's panel box — the second digest region (the `.on` pair lives here).
    panel: [f64; 4],
}

/// Pre-build the event popup the loop will build, arm it exactly as the loop's tap seam does, and
/// read the geometry back from the ARMED table (never from layout maths).
fn geom(facts: &dashgo_kiosk::scene_build::EventFacts, base: &Scene, tb: &StyleTable, rp: &mut Replay) -> Geom {
    use dashgo_kiosk::kiosk::evmap_tap;
    use dashgo_kiosk::scene_build::{MapMeta, MapReady, MapState};
    let meta = Arc::new(MapMeta {
        label: "Synthetic Hall".into(),
        lat: Some(LAT),
        lon: Some(LON),
        default_zoom: Some(15),
        default_style: "standard".into(),
        static_url: format!("/api/event-map-img?lat={LAT:.6}&lon={LON:.6}&z=15&style=standard"),
        ..Default::default()
    });
    let px = dashgo_kiosk::data::svgmap_paint::decode(&tile_svg("standard", 15)).expect("the stub's SVG decodes");
    let state = MapState::Ready(MapReady::loading_cfg(meta, "").with_img(Arc::new(px)));
    let z = zone();
    let ev = dashgo_kiosk::scene_build::build_popup_event_map(facts, &state, &z, tb, base, rp);
    evmap_tap::arm(&ev, facts, &z, &state, tb, 0);
    let bs = boxes(&base.with_items(ev.items.clone()));
    let buttons = [MapChoice::Style(0), MapChoice::Style(1), MapChoice::Zoom(0), MapChoice::Zoom(1), MapChoice::Zoom(2)]
        .into_iter()
        .map(|c| (c, evmap_tap::rect(c).unwrap_or_else(|| panic!("the toolbar arms {c:?}"))))
        .collect();
    let painted = bs
        .iter()
        .filter(|(o, _)| o.contains(">button.mapstyle") || o.contains(">button.mapzoom"))
        .map(|(_, r)| *r)
        .collect();
    Geom { buttons, painted, stage: find(&bs, "div.mapstage[1]"), panel: ev.panel }
}

impl Geom {
    fn rect(&self, c: MapChoice) -> [f64; 4] {
        self.buttons.iter().find(|(k, _)| *k == c).map(|(_, r)| *r).expect("armed button")
    }
}

fn facts_of(data: &DashboardData, uid: &str) -> dashgo_kiosk::scene_build::EventFacts {
    let e = data.events.events.iter().find(|e| e.uid == uid).expect("event row");
    let mut f = dashgo_kiosk::scene_build::EventFacts::default();
    f.title = e.title.clone();
    f.start_ms = e.start_ms;
    f.end_ms = e.end_ms;
    f.all_day = e.all_day;
    f.location = e.location.clone();
    f.description = e.desc.clone();
    f.calendar = e.cal_name.clone();
    f
}

// ---- the expected tile URLs, spelled out (never derived from the code under test) ------------

const LOC: &str = "9 Synthetic Way";

fn url(z: u32, st: &str) -> String {
    format!("/api/event-map-img?lat=12.345678&lon=-98.765432&z={z}&style={st}")
}

fn line(z: u32, st: &str) -> String {
    format!("GET {}", url(z, st))
}

fn region(r: [f64; 4]) -> [i32; 4] {
    [r[0] as i32, r[1] as i32, (r[0] + r[2]) as i32, (r[1] + r[3]) as i32]
}

// =============================================================================================
// (a) + (b) + (d) Hybrid / Area / Street / Close / Standard switch the ONE tile, through the loop
// =============================================================================================

#[test]
fn style_and_zoom_taps_switch_the_tile_through_the_loop() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("switch");
    let stub = Stub::start(0);
    let z = zone();
    let sc = capture("dash_1920x1080");
    let tb = table();
    let (_, cell, date) = day_cell(&sc, &z);
    let data = day_data(date, 14, LOC, "Bring the synthetic pass.");
    let mut rp = replay();
    let card = card_point(&data, date, &sc, &tb, &mut rp);
    let g = geom(&facts_of(&data, "uid-0"), &sc, &tb, &mut rp);

    let (cx, cy) = centre(cell);
    let (hyb, area, close, std) = (g.rect(MapChoice::Style(1)), g.rect(MapChoice::Zoom(0)), g.rect(MapChoice::Zoom(2)), g.rect(MapChoice::Style(0)));
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 500, cx, cy); // the day popup
    press(&mut q, 1200, card.0, card.1); // the event popup, and its first tile
    press(&mut q, 1800, hyb[0] + 4.0, hyb[1] + 4.0); // Hybrid
    press(&mut q, 2400, area[0] + 4.0, area[1] + 4.0); // Area
    press(&mut q, 3000, close[0] + 4.0, close[1] + 4.0); // Close
    press(&mut q, 3600, close[0] + 4.0, close[1] + 4.0); // Close again (already selected)
    press(&mut q, 4200, std[0] + 4.0, std[1] + 4.0); // Standard
    let rects = vec![region(g.stage), region(g.panel)];
    let snaps = drive(sc.clone(), table(), Some(data), q, rects, 5000, Some(stub.port));

    let open = last_in(&snaps, 1260, 1800);
    let after_hyb = last_in(&snaps, 1860, 2400);
    let after_area = last_in(&snaps, 2460, 3000);
    let after_close = last_in(&snaps, 3060, 3600);
    let after_std = last_in(&snaps, 4260, 5000);

    // (a) ONE tile for the new pair, and the STAGE pixels really changed (a decoded SVG, not a URL).
    assert_ne!(after_hyb.region[0], open.region[0], "Hybrid must repaint the map stage (the tile changed)");
    assert_ne!(after_hyb.region[1], open.region[1], "Hybrid must move the `.on` pair in the toolbar");
    // (b) every zoom asks for ITS z, with the CURRENT style, and repaints.
    assert_ne!(after_area.region[0], after_hyb.region[0], "Area (13) must repaint the map stage");
    assert_ne!(after_area.region[1], after_hyb.region[1], "Area must move the `.on` pair");
    assert_ne!(after_close.region[0], after_area.region[0], "Close (17) must repaint the map stage");
    assert_ne!(after_close.region[1], after_area.region[1], "Close must move the `.on` pair");
    // (d) the ALREADY-SELECTED button: consumed, nothing reloaded, nothing repainted.
    for s in between(&snaps, 3660, 4200) {
        assert_eq!(s.region[0], after_close.region[0], "a press on the selected zoom must not touch the tile (frame at t={})", s.t);
        assert_eq!(s.region[1], after_close.region[1], "a press on the selected zoom must not touch the toolbar (frame at t={})", s.t);
    }
    assert_ne!(after_std.region[0], after_close.region[0], "Standard must repaint the map stage");

    // The request log is the whole story: one metadata read, then exactly one tile per CHANGE.
    assert_eq!(
        stub.evmaps(),
        vec![
            format!("GET /api/event-map?q={}", dashgo_kiosk::kiosk::evmap::encode(LOC)),
            line(15, "standard"),
            line(15, "hybrid"),
            line(13, "hybrid"),
            line(17, "hybrid"),
            line(17, "standard"),
        ],
        "one tile request per change, each with the NEW pair; the selected-button press sends nothing"
    );
    assert_eq!(
        evmap_tap_state(),
        Some(("standard".to_string(), 17)),
        "the popup's live map ends on the last pair it asked for"
    );
}

/// The live map's `(style, zoom)` after the loop, or `None` when no map is armed.
fn evmap_tap_state() -> Option<(String, u32)> {
    use dashgo_kiosk::scene_build::MapState;
    match dashgo_kiosk::kiosk::evmap_tap::state() {
        Some(MapState::Ready(r)) => Some((r.style, r.zoom)),
        _ => None,
    }
}

// =============================================================================================
// (c) the popup SCROLLED (`#pop.eventpop` is its own scroll root) still switches
// =============================================================================================

#[test]
fn a_scrolled_popup_keeps_the_map_buttons_under_the_finger() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("scrolled");
    let stub = Stub::start(0);
    let z = zone();
    let sc = capture("dash_1920x1080");
    let tb = table();
    let (_, cell, date) = day_cell(&sc, &z);
    // A description long enough that `#pop.eventpop` must scroll: 1.5.26's only scroll root
    // (`event-popup-compact.css:3-7`).
    let desc = "Synthetic detail line for the scrolled popup. ".repeat(60);
    let data = day_data(date, 14, LOC, &desc);
    let mut rp = replay();
    let card = card_point(&data, date, &sc, &tb, &mut rp);
    let g = geom(&facts_of(&data, "uid-0"), &sc, &tb, &mut rp);
    let hyb = g.rect(MapChoice::Style(1));
    let scroll = 150.0; // 3 x 50 px of finger travel: < `moveTol`? no — a drag, not a tap

    let (cx, cy) = centre(cell);
    let (mx, my) = centre(g.stage);
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 500, cx, cy);
    press(&mut q, 1200, card.0, card.1);
    // The user scrolls the popup to bring the map into view: a DRAG inside the panel.
    drag(&mut q, 1800, 3, (mx, my), &[(mx, my - 50.0), (mx, my - 100.0), (mx, my - scroll)]);
    // ...then taps Hybrid where it is PAINTED now (the built box, shifted by the scroll).
    press(&mut q, 2600, hyb[0] + 4.0, hyb[1] + 4.0 - scroll);
    let rects = vec![region(g.stage), region(g.panel)];
    let snaps = drive(sc.clone(), table(), Some(data), q, rects, 3400, Some(stub.port));

    let open = last_in(&snaps, 1260, 1800);
    let scrolled = frame_in(&snaps, 1800, 2600).unwrap_or_else(|| panic!(
        "a drag inside the event popup must scroll it (`#pop.eventpop` is 1.5.26's scroll root); the loop presented nothing after the drag: {:?}",
        snaps.iter().map(|s| s.t).collect::<Vec<_>>()
    ));
    let tapped = last_in(&snaps, 2660, 3400);
    // THE BUG: a drag inside `#pop.eventpop` must move its content (it is 1.5.26's scroll root).
    assert_ne!(scrolled.region[1], open.region[1], "a drag inside the event popup must scroll it (`#pop.eventpop` is the scroll root)");
    assert_ne!(scrolled.region[0], open.region[0], "the map block travels with the scrolled content");
    // THE SECOND BUG: the press resolves against what is PAINTED now, not the arm-time copy.
    assert_ne!(tapped.region[0], scrolled.region[0], "Hybrid, tapped at its SCROLLED position, must reload the tile");
    assert_eq!(
        stub.imgs(),
        vec![line(15, "standard"), line(15, "hybrid")],
        "the scrolled tap asks for the new style at the CURRENT zoom"
    );
}

// =============================================================================================
// (e) a tile that never lands: the READ IS A WORKER (FX10) — the loop paints the skeleton, stays
//     responsive while the read is in flight, and lands on `img.onerror` when it finally fails
// =============================================================================================

#[test]
fn a_held_tile_paints_the_skeleton_and_keeps_the_loop_alive() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("held");
    // Past the loopback client's 5 s read timeout (`data/http.rs:14`): the answer never lands
    // inside the run. What the loop must still DO meanwhile: paint the skeleton, take input
    // (here: a scrim press that CLOSES the popup), and let the late answer drain harmlessly.
    let stub = Stub::start(6_000);
    let z = zone();
    let sc = capture("dash_1920x1080");
    let tb = table();
    let (_, cell, date) = day_cell(&sc, &z);
    let data = day_data(date, 14, LOC, "");
    let mut rp = replay();
    let card = card_point(&data, date, &sc, &tb, &mut rp);
    let g = geom(&facts_of(&data, "uid-0"), &sc, &tb, &mut rp);
    let (cx, cy) = centre(cell);
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 500, cx, cy);
    press(&mut q, 1200, card.0, card.1);
    // Mid-flight the user taps out. This press is the responsiveness probe the damage-driven
    // harness can actually see (a poll wake with no damage presents no frame).
    press(&mut q, 4000, 10.0, 10.0);
    let snaps = drive(sc.clone(), table(), Some(data), q, vec![region(g.stage)], 7000, Some(stub.port));

    // 1. The map block PAINTED while the read was still in flight — 1.5.26's skeleton is painted
    //    for at least one frame (`event-popup.js:73`, the recorded divergence). The synchronous
    //    loop showed no intermediate frame at all: the popup's first frame already carried the
    //    failed state, six seconds after the press.
    let base = last_in(&snaps, 0, 500);
    let skel = last_in(&snaps, 1260, 3900);
    assert_ne!(skel.region[0], base.region[0], "the popup's map block painted while the read was in flight (1.5.26's skeleton, event-popup.js:73)");

    // 2. The loop stayed RESPONSIVE while the read was in flight: the mid-flight scrim press is
    //    handled in its own frame window. The synchronous port blocked the frame loop for the
    //    whole 5 s read timeout — under that design this press would only land at t≈6200.
    let closed = frame_in(&snaps, 4060, 4600).unwrap_or_else(|| panic!(
        "the scrim press mid-flight must close the popup within its frame window; frames: {:?}",
        snaps.iter().map(|s| (s.t, s.wall)).collect::<Vec<_>>()
    ));
    assert_ne!(closed.region[0], skel.region[0], "the scrim press mid-flight must close the popup (the stage returns to the dashboard)");

    // 3. The late `img.onerror` (t≈6200, after the read's 5 s timeout) lands on a CLOSED popup:
    //    the frame step drops the lingering answer instead of rebuilding the surface. The only
    //    frames after the close are the base dashboard's own one-second clock ticks (the popup
    //    covered them while it was up) — their MAP STAGE digest never changes.
    for s in between(&snaps, 4600, 7000) {
        assert_eq!(s.region[0], closed.region[0], "a late map answer must never repaint a closed popup (stage digest moved at t={})", s.t);
    }
    assert!(dashgo_kiosk::kiosk::evmap_tap::state().is_none(), "the closed popup leaves no armed map — the late answer neither lands nor revives");
    assert_eq!(stub.imgs(), vec![line(15, "standard")], "exactly one tile attempt (no retry after the close)");
}

// =============================================================================================
// the URL the popup dials: `mapImageUrl`'s precedence, on the DEVICE server's own payload
// =============================================================================================

#[test]
fn map_image_url_prefers_the_style_zoom_pair_over_static_url() {
    use dashgo_kiosk::scene_build::MapReady;
    use std::sync::Arc;
    let m = dashgo_kiosk::kiosk::evmap::meta_from_json(&meta_json()).expect("the stub's metadata paints");
    let base = MapReady::loading_cfg(Arc::new(m), "");
    assert_eq!((base.style.as_str(), base.zoom), ("standard", 15));
    // `mapImageUrl(m,z,style)` (`event-maps.js:18-33`) reads `styleStaticUrls[style][z]` FIRST; the
    // pre-signed `staticUrl` is the LAST fallback, because it carries no style and no zoom.
    let mut hyb = base.clone();
    hyb.style = "hybrid".into();
    hyb.zoom = 17;
    assert_eq!(hyb.image_url(), url(17, "hybrid"), "styleStaticUrls[hybrid][17] wins over staticUrl");
    let mut area = base.clone();
    area.zoom = 13;
    assert_eq!(area.image_url(), url(13, "standard"), "styleStaticUrls[standard][13]");
    assert_eq!(base.image_url(), url(15, "standard"), "styleStaticUrls[standard][15] for the opening tile");
    // `m.staticUrls[z]` is the SECOND branch, standard only (`:23-27`).
    let mut v = meta_json();
    v.as_object_mut().unwrap().remove("styleStaticUrls");
    v["staticUrls"] = json!({ "13": url(13, "standard"), "15": url(15, "standard"), "17": url(17, "standard") });
    let m = dashgo_kiosk::kiosk::evmap::meta_from_json(&v).expect("meta");
    let mut r = MapReady::loading_cfg(Arc::new(m), "");
    r.zoom = 17;
    assert_eq!(r.image_url(), url(17, "standard"), "staticUrls[17] when there is no styleStaticUrls");
    // ...and a HYBRID with no styleStaticUrls falls through to the lat/lon route, never to a
    // standard-only static URL (`if(style===\"standard\" && m.staticUrls)`, `:23`).
    r.style = "hybrid".into();
    assert_eq!(r.image_url(), url(17, "hybrid"), "a hybrid never borrows the standard staticUrls entry");
    // No `staticUrls`/`styleStaticUrls`/lat-lon at all: the pre-signed URL is all that is left.
    let m = dashgo_kiosk::kiosk::evmap::meta_from_json(&json!({ "ok": true, "staticUrl": "/api/event-map-img?lat=1.000000&lon=2.000000&z=15&style=standard" })).expect("meta");
    assert_eq!(MapReady::loading_cfg(Arc::new(m), "").image_url(), "/api/event-map-img?lat=1.000000&lon=2.000000&z=15&style=standard");
}

#[test]
fn the_armed_button_boxes_are_the_painted_boxes() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let sc = capture("dash_1920x1080");
    let tb = table();
    let z = zone();
    let (_, _, date) = day_cell(&sc, &z);
    let data = day_data(date, 14, LOC, "");
    let mut rp = replay();
    let g = geom(&facts_of(&data, "uid-0"), &sc, &tb, &mut rp);
    use dashgo_kiosk::kiosk::evmap_tap;
    assert_eq!(g.painted.len(), 5, "two style + three zoom buttons are painted");
    for ((c, armed), painted) in g.buttons.iter().zip(g.painted.iter()) {
        // The painted box is f32 (the display list) and the armed one f64: equal to a sub-pixel.
        for k in 0..4 {
            assert!((armed[k] - painted[k]).abs() < 0.02, "{c:?}: the hit table must BE the painted box (a 1 px drift makes the press land beside the button): armed {armed:?} vs painted {painted:?}");
        }
        let r = evmap_tap::rect(*c).expect("armed");
        assert!((r[0] - painted[0]).abs() < 0.02 && (r[1] - painted[1]).abs() < 0.02, "{c:?}: `rect()` reads the same table the press uses");
    }
    // ...and the centre of a painted box resolves to that button, the point beside it does not.
    for (c, painted) in g.buttons.iter().map(|(c, _)| *c).zip(g.painted.iter()) {
        let (cx, cy) = centre(*painted);
        assert_eq!(evmap_tap::hit_at(cx, cy), Some(c), "{c:?} is hit at its painted centre");
        assert_eq!(evmap_tap::hit_at(painted[0] - 2.0, cy), None, "the 2 px left of {c:?} is outside the painted box");
    }
    evmap_tap::clear();
}

// =============================================================================================
// FX15 (1): the answer that lands AFTER this iteration's pickup must still reach the popup
// =============================================================================================
//
// Device report: "The maps appear to not be loading now. They state 'Maps will load after event
// details' and then does not appear to proceed." FX10's lane is polled, but the loop computes its
// wake deadline at the TOP of an iteration and collects the answer LATER in the same iteration
// (`frame_step::step` → `evmap_tap::pickup`). A delivery that lands in between is parked with
// `INFLIGHT` already 0, so `wake_at` used to answer `None` and the loop slept to whatever else it
// was waiting for — on a device with `showSeconds` off that is a whole MINUTE, and the popup keeps
// its skeleton until the owner happens to touch the screen again.

/// The lane with an answer parked and NOTHING in flight: exactly the state the loop reads when a
/// delivery landed between its `pickup` and its next deadline.
#[test]
fn a_parked_answer_is_a_reason_to_wake() {
    let _g = serial();
    use dashgo_kiosk::kiosk::evmap;
    // No control port: `start` answers `Off` on the spot, so `INFLIGHT` is 0 the moment it returns.
    evmap::use_port(None);
    let seq = evmap::start("Synthetic Hall");
    assert_eq!(
        evmap::wake_at(1_000),
        Some(1_100),
        "an undelivered answer must keep the loop waking (the deadline is computed BEFORE the frame \
         step's pickup, so a delivery landing in between parks on the lane with INFLIGHT at 0)"
    );
    assert!(
        matches!(evmap::take(seq), Some(dashgo_kiosk::scene_build::MapState::Off)),
        "the parked answer is still collectable by the frame step"
    );
    assert_eq!(evmap::wake_at(2_000), None, "an empty lane with nothing in flight adds no wake");
}

/// The device's own timing, end to end: the tile is served while the frame that paints the skeleton
/// is still presenting (a Pi Zero spends a large share of an iteration in compose+paint+present),
/// the seconds are hidden (the clock deadline is a whole minute), and the owner never touches the
/// screen again. The popup must still swap the tile for the skeleton.
#[test]
fn a_tile_that_lands_while_the_frame_paints_still_reaches_the_popup() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("parked");
    let release = Arc::new(AtomicBool::new(false));
    let stub = Stub::start_gated(0, release.clone());
    let z = zone();
    let sc = capture("dash_1920x1080");
    let tb = table();
    let (_, cell, date) = day_cell(&sc, &z);
    // The lite device profile: seconds HIDDEN (`showSeconds` off), so `next_clock` is a minute out
    // and the missed wake is not a 1 s hiccup but the owner's "it never loads".
    let mut data = day_data(date, 3, LOC, "");
    data.settings.show_seconds = false;
    let mut rp = replay();
    let card = card_point(&data, date, &sc, &tb, &mut rp);
    let g = geom(&facts_of(&data, "uid-0"), &sc, &tb, &mut rp);
    let (cx, cy) = centre(cell);
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 500, cx, cy); // the day popup
    press(&mut q, 1010, card.0, card.1); // the event popup: `MapState::Loading` + the worker read
    let hook = Hook { release, hold_ms: 400, after: 1_000 };
    let rects = vec![region(g.stage), region(g.panel)];
    let snaps = drive_hooked(sc.clone(), table(), Some(data), q, rects, 4_000, Some(stub.port), Some(hook));

    // 1. The press painted the SKELETON (`event-popup.js:73`): the stub has the tile READ but has
    //    not answered yet — the frame that paints it is the one that lets the answer out.
    let skel = last_in(&snaps, 1_000, 1_100);
    // 2. The answer landed during that present. The popup must pick it up on its own — no further
    //    input, no clock second to rescue it.
    let tile = frame_in(&snaps, 1_100, 4_000).unwrap_or_else(|| {
        panic!(
            "the tile landed while the frame painted, and nothing woke the loop afterwards: the popup keeps its skeleton. Frames: {:?}",
            snaps.iter().map(|s| (s.t, s.wall)).collect::<Vec<_>>()
        )
    });
    assert_ne!(tile.region[0], skel.region[0], "the map stage must swap the skeleton for the decoded tile");
    assert_ne!(tile.region[1], skel.region[1], "the popup panel follows the new map block");
    assert_eq!(stub.imgs(), vec![line(15, "standard")], "exactly one tile read for the one task");
}

// =============================================================================================
// FX20: the OWNER'S DEVICE SETTINGS — `showInteractiveMaps:false`, so the press paints the
// `MapState::Loading` skeleton (NO `.maptoolbar`, hence no `EventPopup::map_origin`) and no
// `.locbtn` either. The worker's answer must STILL reach the popup.
// =============================================================================================
//
// Device report (after FX15): "The maps still do not load." The press DID start the task and the
// server DID answer (a 200 `image/svg+xml` composite that decodes — `data/svgmap.rs`); what failed
// is the COLLECTION. `event_map::paint` paints a toolbar only for a `Ready` map, so the skeleton
// frame exposes no `map_origin`; `evmap_tap::arm` used `map_origin` (or `.locbtn`) as its only
// reason to remember the popup, and with `showInteractiveMaps` off there is no `.locbtn`, so the
// arm was CLEARED. `pickup` then took the "no event popup is waiting" branch and DRAINED the lane —
// the decoded tile was thrown away and the skeleton stayed up for as long as the popup was open.

#[test]
fn a_skeleton_frame_without_a_toolbar_still_collects_the_tile() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("mapsdisabled");
    // The device's own timing: the Pi's loopback read + decode outlast one frame, so the frame that
    // paints the skeleton is presented BEFORE the answer exists. The gate holds the tile until that
    // present releases it (`Hook`), exactly like a cold ~300 ms read.
    let release = Arc::new(AtomicBool::new(false));
    let stub = Stub::start_gated(0, release.clone());
    let z = zone();
    let sc = capture("dash_1920x1080");
    let tb = table();
    let (_, cell, date) = day_cell(&sc, &z);
    let mut data = day_data(date, 3, LOC, "");
    // The device's own config (`config/settings.json`: profile `lite`, `showInteractiveMaps` off,
    // `mapImageStyle` standard). This is what makes `.locbtn` disappear from the popup.
    data.settings.raw = json!({
        "profile": "lite",
        "timezone": "America/Chicago",
        "showInteractiveMaps": false,
        "mapImageStyle": "standard",
        "showSeconds": true,
    });
    let mut rp = replay();
    let card = card_point(&data, date, &sc, &tb, &mut rp);
    let g = geom(&facts_of(&data, "uid-0"), &sc, &tb, &mut rp);
    let (cx, cy) = centre(cell);
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 500, cx, cy); // the day popup
    press(&mut q, 1200, card.0, card.1); // the event popup: the skeleton + one worker task
    let rects = vec![region(g.stage), region(g.panel)];
    let hook = Hook { release, hold_ms: 0, after: 1_000 };
    let snaps = drive_hooked(sc.clone(), table(), Some(data), q, rects, 4_000, Some(stub.port), Some(hook));

    // The press painted the skeleton (1.5.26's `Map loads after event details…`), and the tile is
    // released by THAT present — the next frame carries the answer.
    let skel = last_in(&snaps, 1_260, 1_300);
    // ...and the answer must land on it by itself, with no further input.
    let tile = frame_in(&snaps, 1_300, 4_000).unwrap_or_else(|| {
        panic!(
            "the worker answered but the popup never picked the tile up: `arm` dropped the popup \
             because the skeleton frame paints no toolbar and `showInteractiveMaps` is off, so \
             `pickup` drained the lane. Frames: {:?}",
            snaps.iter().map(|s| (s.t, s.wall)).collect::<Vec<_>>()
        )
    });
    // The skeleton block and the answered block are different surfaces (the map block's height, its
    // toolbar and the tile), so the frame the answer produces cannot be the skeleton's.
    assert_ne!(tile.full, skel.full, "the map must replace the skeleton (the popup repainted)");
    assert_eq!(stub.imgs(), vec![line(15, "standard")], "exactly one tile read for the one task");
    let armed = match dashgo_kiosk::kiosk::evmap_tap::state() {
        Some(dashgo_kiosk::scene_build::MapState::Ready(r)) => r,
        _ => panic!("the open popup must hold the answered map (`MapState::Ready`), not the skeleton/off"),
    };
    assert!(armed.img.is_some(), "the popup holds the DECODED tile (the earliest image, `img.onload`)");
    assert_eq!((armed.style.as_str(), armed.zoom), ("standard", 15), "the opening pair the device asks for");
    dashgo_kiosk::kiosk::evmap_tap::clear();
}
