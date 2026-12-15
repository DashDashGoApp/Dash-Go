#![allow(dead_code)]
//! FX24 test support — the harness the map gates share: a frame-recording headless host that polls
//! the event-map wake pipe like `XHost`, the loopback stub shaped like the Go server, and the
//! geometry read-backs (day cell, card point, the popup's panel and its map box).
//!
//! A MODULE, not a target: `tests/evmap_fast.rs` and `tests/evmap_pixels.rs` both declare
//! `mod evmap_support;`, so the wiring lives in one place.
//!
//! Three properties, each driven through the REAL `kiosk::run` loop with touch-shaped input:
//! 1. a COLD open presents the map within a couple of iterations of the press — the worker's answer
//!    wakes the loop (`evmap_wake`), it is not found by the 100 ms lane poll;
//! 2. a REPEAT open paints the map in the PRESS FRAME itself, with no second
//!    `/api/event-map-img` request at all (`evmap_cache`);
//! 3. the cached map's pixels are BYTE-IDENTICAL to the ones that came off the wire — the same
//!    composite, the same blit, asserted on the pixmap bytes and on the painted popup region.
//!
//! The tile body is `fixtures/svgmap/evmap_pal_520x220.svg`: the server's own grammar (a background
//! rect, six 256x256 tiles at fractional offsets, the four-primitive marker group) with PALETTE PNG
//! tiles — the codec the device's tile cache actually stores. Everything about it is synthetic; no
//! real map, place or coordinate appears in this file or in the fixture.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use dashgo_kiosk::data::model::{CalendarEvent, EventsCache};
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions::{self, Action, Date, TapGesture};
use dashgo_kiosk::kiosk::{regions, run, Host, Loader, RunOpts, SceneSource};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::event_map::MapState;
use dashgo_kiosk::scene_build::{build_popup_event_map, EventFacts};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};
use tiny_skia::Pixmap;

pub const VP: (f64, f64) = (1920.0, 1080.0);
/// The map globals are process-wide; one loop at a time.
static SERIAL: Mutex<()> = Mutex::new(());

pub fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel)
}

pub fn tile_body() -> Vec<u8> {
    std::fs::read(fix("fixtures/svgmap/evmap_pal_520x220.svg")).expect("the palette-tile fixture")
}

pub fn fonts() -> Option<String> {
    std::env::var("DASHGO_KIOSK_FONTS").ok()
}

pub fn replay() -> Replay {
    Replay::new(load_faces(&fonts().expect("fonts")))
}

pub fn capture(name: &str) -> Scene {
    let raw: Value = serde_json::from_slice(&std::fs::read(fix(&format!("fixtures/visual/scenes/{name}.json"))).expect("capture")).expect("json");
    Scene::from_json(&raw)
}

pub fn table() -> StyleTable {
    StyleTable::load(&fix("fixtures/visual/styles_1920x1080.json")).expect("S2 style table")
}

pub fn zone() -> Zone {
    Zone::load_default()
}

/// A frame the loop presented: wall ms since the run started, and the digest of `rect`.
#[derive(Clone, Copy)]
pub struct Snap {
    pub wall: u64,
    /// Digest of the popup panel (the whole surface, rounded corners excluded).
    pub panel: u64,
    /// Digest of the map's own `<img>` box inside the stage — the pixels D49-2 is about.
    pub stage: u64,
}

/// FNV fold over a rect of the presented pixmap — "are these the same pixels?" without keeping 8 MB.
pub fn fold(pm: &Pixmap, r: [i32; 4]) -> u64 {
    let d = pm.data();
    let w = pm.width() as usize;
    let (mut h, mut y) = (0xcbf2_9ce4_8422_2325u64, r[1].max(0) as usize);
    while y < r[3].min(pm.height() as i32) as usize {
        let mut x = r[0].max(0) as usize;
        while x < r[2].min(pm.width() as i32) as usize {
            let o = (y * w + x) * 4;
            for c in 0..4 {
                h ^= d[o + c] as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            x += 1;
        }
        y += 1;
    }
    h
}

pub struct RecHost {
    t0: std::time::Instant,
    queue: Vec<(u64, InputEvent)>,
    end: u64,
    rect: [i32; 4],
    stage: [i32; 4],
    snaps: Vec<Snap>,
}

impl RecHost {
    pub fn now(&self) -> u64 { self.t0.elapsed().as_millis() as u64 }
}

impl Host for RecHost {
    fn now_ms(&self) -> u64 { self.now() }

    /// Midday, pinned: night dim and the burn-in shift are settings-driven and would recolour the
    /// whole frame, making a pixel pin depend on the hour the suite runs at.
    fn epoch_ms(&self) -> i64 { T0_FALLBACK }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let now = self.now();
        let limit = timeout_ms.map_or(self.end, |ms| (now + ms).min(self.end));
        let until = self.queue.first().map_or(limit, |(t, _)| (*t).min(limit));
        // FX24: the wake pipe the X host polls. A byte means "a map answer landed": return NOW, so
        // the pickup happens in this iteration instead of on the 100 ms lane poll.
        if let Some(fd) = dashgo_kiosk::kiosk::evmap_wake::read_fd() {
            if until > now {
                let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
                // SAFETY: one initialised `pollfd`.
                if unsafe { libc::poll(&mut p, 1, (until - now) as i32) } > 0 && p.revents & libc::POLLIN != 0 {
                    dashgo_kiosk::kiosk::evmap_wake::drain();
                    return Vec::new();
                }
            }
        } else if until > now {
            std::thread::sleep(std::time::Duration::from_millis(until - now));
        }
        let now = self.now();
        let mut out = Vec::new();
        while self.queue.first().is_some_and(|(t, _)| *t <= now) {
            out.push(self.queue.remove(0).1);
        }
        out
    }

    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        if rects.is_empty() {
            return;
        }
        self.snaps.push(Snap { wall: self.now(), panel: fold(pm, self.rect), stage: fold(pm, self.stage) });
    }
}

/// A capture plus its style table (a popup cannot open without one).
pub struct Src {
    scene: Scene,
    table: StyleTable,
}

impl SceneSource for Src {
    fn build(&mut self, _d: &DashboardData, _e: i64) -> (Scene, f64) { (self.scene.clone(), 0.0) }
    fn styles(&self) -> Option<&StyleTable> { Some(&self.table) }
}

// ---- the loopback stub (the device server's own shape) ---------------------------------------

/// The `/api/event-map` answer: the styleStaticUrls table the Go server emits, and a `staticUrl`
/// (which `meta_from_json` requires when there are no coordinates — none here, on purpose).
pub fn meta_json() -> Value {
    let url = |z: u32, st: &str| format!("/api/event-map-img?z={z}&style={st}");
    json!({
        "ok": true,
        "label": "Synthetic Hall",
        "defaultZoom": 15,
        "defaultStyle": "standard",
        "styleStaticUrls": { "standard": { "15": url(15, "standard") }, "hybrid": { "15": url(15, "hybrid") } },
        "staticUrl": url(15, "standard"),
    })
}

pub struct Stub {
    pub port: u16,
    reqs: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    pub fn start() -> Stub {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = l.local_addr().unwrap().port();
        let reqs = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (r2, s2) = (reqs.clone(), stop.clone());
        let body = tile_body();
        std::thread::spawn(move || {
            for conn in l.incoming() {
                if s2.load(Ordering::Relaxed) { break; }
                let Ok(mut c) = conn else { continue };
                let mut buf = vec![0u8; 65536];
                let n = c.read(&mut buf).unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let mut it = text.split("\r\n\r\n").next().unwrap_or("").lines().next().unwrap_or("").split(' ');
                let _ = it.next();
                let path = it.next().unwrap_or("").to_string();
                r2.lock().unwrap().push(path.clone());
                let (ctype, out) = match path.split('?').next().unwrap_or("") {
                    "/api/event-map" => ("application/json", serde_json::to_vec(&meta_json()).unwrap()),
                    "/api/event-map-img" => ("image/svg+xml", body.clone()),
                    _ => ("application/json", b"{}".to_vec()),
                };
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", out.len()).as_bytes());
                let _ = c.write_all(&out);
            }
        });
        Stub { port, reqs, stop }
    }

    pub fn imgs(&self) -> usize {
        self.reqs.lock().unwrap().iter().filter(|p| p.starts_with("/api/event-map-img")).count()
    }

    pub fn metas(&self) -> usize {
        self.reqs.lock().unwrap().iter().filter(|p| p.starts_with("/api/event-map")).count()
    }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); }
}

// ---- the popup's geometry, read off the builders (never re-derived) --------------------------

pub const LOC: &str = "9 Synthetic Way";

/// The facts the loop's event popup is built from — the SAME row `data_on` serves, so the
/// reference popup below is the popup the press paints, down to the formatted time.
pub fn facts_of(data: &DashboardData) -> EventFacts {
    let e = &data.events.events[0];
    let mut f = EventFacts::default();
    f.title = e.title.clone();
    f.start_ms = e.start_ms;
    f.end_ms = e.end_ms;
    f.all_day = e.all_day;
    f.location = e.location.clone();
    f.description = e.desc.clone();
    f.calendar = e.cal_name.clone();
    f
}

/// The reference popup: the same builder the loop mounts, over the same capture, with the map
/// already decoded. Returns the panel rect (the digest region) and the painted pixmap.
pub fn reference(base: &Scene, tb: &StyleTable, map: &MapState, data: &DashboardData) -> ([i32; 4], [i32; 4], Pixmap) {
    let mut rp = replay();
    let ev = build_popup_event_map(&facts_of(data), map, &zone(), tb, base, &mut rp);
    let scene = base.with_items(ev.items.clone());
    // The map's OWN painted box (`div.mapstage[1]>img[0]`), read back off the built items.
    let img = dashgo_kiosk::scene_build::box_items(&scene).into_iter()
        .filter(|(o, _)| o.ends_with("div.mapstage[1]>img[0]"))
        .map(|(_, r)| r)
        .next_back()
        .expect("the map stage paints its <img>");
    let stage = [img[0] as i32 + 2, img[1] as i32 + 2, (img[0] + img[2]) as i32 - 2, (img[1] + img[3]) as i32 - 2];
    let mut r2 = replay();
    r2.paint(&scene);
    // Inset past the panel's rounded corners: outside them the pixels are the scrim over whatever
    // the surface replaced, which is the loop's business, not the map's.
    let p = &ev.panel;
    let i = 24.0;
    let r = [(p[0] + i) as i32, (p[1] + i) as i32, (p[0] + p[2] - i) as i32, (p[1] + p[3] - i) as i32];
    (r, stage, r2.pm.clone())
}

/// The reference state: the palette-tile fixture decoded through the same painter the worker uses.
pub fn wire_state() -> MapState {
    let px = dashgo_kiosk::data::svgmap_paint::decode(&tile_body()).expect("the fixture decodes");
    let meta = Arc::new(dashgo_kiosk::scene_build::MapMeta { default_zoom: Some(15), default_style: "standard".into(), static_url: "/api/event-map-img".into(), ..Default::default() });
    MapState::Ready(dashgo_kiosk::scene_build::MapReady::loading_cfg(meta, "standard").with_img(Arc::new(px)))
}

/// One painted `div.daycell` (current week first) — the press that opens the day popup.
pub fn day_cell(scene: &Scene) -> ((f64, f64), Date) {
    let z = zone();
    let mut regs = regions::detect_scene(scene, &[]);
    dashgo_kiosk::kiosk::snapback::restore_home(&mut regs, scene, None);
    let tap = dashgo_kiosk::kiosk::hitscene::for_tap(scene, &regs).unwrap_or_else(|| scene.clone());
    let cal = regs.iter().find(|g| g.name == "calendar").expect("calendar region");
    let today = z.local(crate::T0_FALLBACK);
    let today = Date::new(today.year as i32, today.month as u8, today.day as u8);
    let mut cells = Vec::new();
    for (o, r) in dashgo_kiosk::scene_build::box_items(scene) {
        if !o.split('>').last().is_some_and(|s| s.starts_with("div.daycell")) || r[3] < 40.0 { continue; }
        let painted = [r[0] as f64, r[1] as f64 - cal.scroller.top(), r[2] as f64, r[3] as f64];
        let c = (painted[0] + painted[2] / 2.0, painted[1] + painted[3] / 2.0);
        if regions::hit(&tap, c.0, c.1).as_deref() != Some(o.as_str()) { continue; }
        if let Some(Action::DayPopup { date }) = actions::resolve(scene, today, &o, TapGesture::Tap) {
            cells.push((c, date, o.contains("#currentweek")));
        }
    }
    cells.sort_by_key(|c| !c.2);
    let (cell, date, _) = *cells.first().expect("a painted day cell");
    (cell, date)
}

/// The card point inside the day popup for `date` that opens the PROBE event's popup — read back off
/// the painted popup, never derived from layout maths.
pub fn card_point(scene: &Scene, tb: &StyleTable, data: &DashboardData, date: Date) -> (f64, f64) {
    let z = zone();
    let today = z.local(T0_FALLBACK);
    let today = Date::new(today.year as i32, today.month as u8, today.day as u8);
    let mut rp = replay();
    let mut slot = dashgo_kiosk::kiosk::overlay::OverlaySlot::new();
    let today_ms = z.utc_from_local_pick(today.y as i64, today.m as i64, today.d as i64, 0, 0, 0, false);
    assert!(dashgo_kiosk::kiosk::daypop::open(&mut slot, data, &z, date, today_ms, tb, scene, VP, &mut rp), "the day popup builds");
    let s = slot.active().and_then(|o| o.scroll()).expect("a body port");
    let body = [s.body[0] as f64, s.body[1] as f64, s.body[2] as f64, s.body[3] as f64];
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mut y = body[1] + 2.0;
    while y < body[1] + body[3] - 2.0 {
        let mut x = body[0] + 2.0;
        while x < body[0] + body[2] - 2.0 {
            if slot.active().and_then(|o| o.card_at(x, y)).is_some() {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
            x += 4.0;
        }
        y += 4.0;
    }
    assert!(x0 <= x1, "the day popup paints the probe's card");
    ((x0 + x1) / 2.0, (y0 + y1) / 2.0)
}

/// `T0` lives in the test's own module scope below; this is the reference point `press_points` uses.
pub const T0_FALLBACK: i64 = 1_781_050_400_000;

pub fn data_on(date: Date) -> DashboardData {
    let z = zone();
    let start = z.utc_from_local_pick(date.y as i64, date.m as i64, date.d as i64, 9, 0, 0, false);
    let mut d = DashboardData::default();
    d.theme = "basic".into();
    d.settings.profile = "lite".into();
    d.settings.raw = json!({ "profile": "lite", "mapImageStyle": "standard" });
    let mut cache = EventsCache::default();
    cache.version = 7;
    cache.events = vec![CalendarEvent {
        id: "probe-0".into(),
        title: "Synthetic entry".into(),
        desc: "Probe card.".into(),
        location: LOC.into(),
        start_ms: start,
        end_ms: Some(start + 30 * 60_000),
        all_day: false,
        uid: "probe-0".into(),
        app_owner: "probe".into(),
        cal_name: "Probe".into(),
        cal_color: "#8ab4d4".into(),
        cal_owner: "probe".into(),
        raw: Value::Null,
    }];
    d.events = cache;
    d
}

pub fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, at: (f64, f64)) {
    q.push((t, InputEvent::PointerDown { button: 1, x: at.0, y: at.1, t_ms: t }));
    q.push((t + 60, InputEvent::PointerUp { button: 1, x: at.0, y: at.1, t_ms: t + 60 }));
}

pub fn state_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("dgfx24-{tag}-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()));
    std::fs::create_dir_all(&d).expect("tmp dir");
    // SAFETY: the test holds `serial()` and no other test in this binary reads it concurrently.
    unsafe { std::env::set_var("DASHGO_KIOSK_STATE_DIR", &d) };
    d
}

/// Drive the loop with a press script; returns every presented frame it recorded.
pub fn drive(script: &[(u64, (f64, f64))], secs: u64, port: u16, rect: [i32; 4], stage: [i32; 4], data: &DashboardData) -> Vec<Snap> {
    let sc = capture("dash_1920x1080");
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for (t, at) in script { press(&mut q, *t, *at); }
    let mut h = RecHost { t0: std::time::Instant::now(), queue: q, end: secs, rect, stage, snaps: Vec::new() };
    let mut src = Src { scene: sc, table: table() };
    let d = data.clone();
    let loader: Option<Loader> = Some(Arc::new(move || d.clone()) as Loader);
    let opts = RunOpts { port: Some(port), seconds: Some(secs), scene: None, png: None, messages: None };
    let _ = run(&mut h, &opts, &mut src, loader);
    h.snaps
}
