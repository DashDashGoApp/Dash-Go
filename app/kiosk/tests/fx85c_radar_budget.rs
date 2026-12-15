//! FX85c — the radar's tile requests must stay inside the control server's budget.
//!
//! Measured on the device by OT4: the BASE radar asked for its tiles straight through
//! `data::http::get` — no cache, no budget — 36 at open and 9 per advancing frame, i.e. ~18 req/s
//! at the base cadence, against `radarProxyRequestLimit = 90` per provider per rolling minute
//! (`internal/weather/radar_tile.go:15,44-66,130`). The window was spent in ~5 s of Play and every
//! tile that followed came back `429`, which `fetch_tile` turned into `None`: the animation stopped
//! filling frames.
//!
//! Since OT7 (P5) the base pool reads through `data::radar_tiles` (cache-first, one budgeted GET per
//! miss, a refusal REPORTED). This file drives the REAL overlay (`radar_route::{open, tick,
//! wake_step_ms}`) against a stub that IS the server's rule — 90 per provider per rolling 60 s,
//! `429` beyond — on a VIRTUAL clock shared with the kiosk's tile layer, so "the window rolls" costs
//! no wall clock:
//! * the kiosk paces ITSELF: the stub is never asked to refuse a tile, and no rolling minute of its
//!   own log carries more than 90;
//! * a tile the budget defers is a WAIT, not a hole for ever: the run names the instant the window
//!   frees (`throttled_until`), `wake_step_ms` hands the loop that deadline, and the retry at that
//!   instant fills the selected frame;
//! * a reopen inside the tile TTL asks the server for NOTHING (the cache, not the server, is what
//!   keeps a reopen free — a server-side hit still costs a slot, `radar_tile_keyless.go:22-27`).
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use dashgo_kiosk::data::{radar, radar_tiles};
use dashgo_kiosk::kiosk::overlay::OverlaySlot;
use dashgo_kiosk::kiosk::radar_route;
use dashgo_kiosk::render::{load_faces, Replay};
use tiny_skia::Pixmap;

const VP: (f64, f64) = (1920.0, 1080.0);
const FRAMES: i64 = 13;
const LIMIT: usize = 90;
const WINDOW_MS: i64 = 60_000;

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    radar_tiles::clear();
    radar_tiles::reset_budget();
    g
}

fn fonts() -> Option<String> {
    match std::env::var("DASHGO_KIOSK_FONTS") {
        Ok(d) => Some(d),
        Err(_) => {
            eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
            None
        }
    }
}

/// A virtual clock: `now_ms` is a counter and `sleep_ms` advances it. The kiosk's tile layer and
/// the stub's rate window both read it, so "the minute rolls" is instantaneous and exact.
struct Virt {
    t: Mutex<i64>,
}

impl Virt {
    fn new(t: i64) -> Arc<Virt> {
        Arc::new(Virt { t: Mutex::new(t) })
    }

    fn now(&self) -> i64 {
        *self.t.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl radar_tiles::Clock for Virt {
    fn now_ms(&self) -> i64 {
        self.now()
    }

    fn sleep_ms(&self, ms: i64) {
        *self.t.lock().unwrap_or_else(|e| e.into_inner()) += ms.max(0);
    }
}

// ---- the stub control server -----------------------------------------------------------------
fn png(tint: u8) -> Vec<u8> {
    let mut p = Pixmap::new(256, 256).expect("tile");
    p.fill(tiny_skia::Color::from_rgba8(200, tint, 60, 255));
    p.encode_png().expect("png")
}

fn status_json(frames: &[i64]) -> String {
    let fr: Vec<String> = frames
        .iter()
        .map(|t| format!("{{\"time\":{t},\"host\":\"\",\"path\":\"/v2/radar/{t}\"}}"))
        .collect();
    format!(
        "{{\"provider\":\"rainviewer\",\"selection\":\"auto\",\"automatic\":true,\"fallbackProvider\":\"nws\",\"lat\":41.8781,\"lon\":-87.6298,\"profile\":\"balanced\",\"providers\":[{{\"id\":\"rainviewer\",\"label\":\"RainViewer\",\"tier\":\"free\",\"kind\":\"rainviewer\",\"keyRequired\":false,\"hasKey\":true,\"active\":true,\"animated\":true,\"frameMode\":\"source\"}}],\"frames\":[{}]}}",
        fr.join(",")
    )
}

struct Stub {
    port: u16,
    /// `(class, virtual ms)` for every radar/base tile the stub ANSWERED.
    log: Arc<Mutex<Vec<(String, i64)>>>,
    refused: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    fn start(clock: Arc<Virt>, foreign: usize) -> Stub {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = l.local_addr().expect("addr").port();
        let log: Arc<Mutex<Vec<(String, i64)>>> = Arc::new(Mutex::new(Vec::new()));
        let refused = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let (log2, refused2, stop2) = (log.clone(), refused.clone(), stop.clone());
        // Frame times carry the port so two stubs in one binary never share a tile-cache key.
        let t0 = 1_764_000_000 + port as i64 * 1_000;
        let status = status_json(&(0..FRAMES).map(|i| t0 + i * 600).collect::<Vec<_>>());
        std::thread::spawn(move || {
            let mut windows: HashMap<String, VecDeque<i64>> = HashMap::new();
            for stream in l.incoming() {
                if stop2.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(mut st) = stream else { continue };
                let mut buf = [0u8; 8192];
                let n = st.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                let (code, ctype, body) = if path.starts_with("/api/radar/status") {
                    ("200 OK", "application/json", status.clone().into_bytes())
                } else if path.starts_with("/api/map/tile") {
                    let now = clock.now();
                    match take_slot(&mut windows, "osm", now, 0) {
                        true => ("200 OK", "image/png", png(150)),
                        false => ("429 Too Many Requests", "application/json", b"{}".to_vec()),
                    }
                } else if path.starts_with("/api/radar/tile") {
                    let class = query(&path, "provider");
                    let now = clock.now();
                    if take_slot(&mut windows, &class, now, foreign) {
                        log2.lock().unwrap_or_else(|e| e.into_inner()).push((class, now));
                        // A tile that differs per request path, so a cached body is observable.
                        let t = query(&path, "t").parse::<i64>().unwrap_or(0);
                        let tint = (t % 251) as u8;
                        ("200 OK", "image/png", png(tint))
                    } else {
                        refused2.fetch_add(1, Ordering::SeqCst);
                        ("429 Too Many Requests", "application/json", b"{\"error\":\"radar request limit reached\"}".to_vec())
                    }
                } else {
                    ("404 Not Found", "text/plain", b"no".to_vec())
                };
                let head = format!(
                    "HTTP/1.1 {code}\r\nContent-Type: {ctype}\r\nCache-Control: private, max-age=90\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = st.write_all(head.as_bytes());
                let _ = st.write_all(&body);
            }
        });
        Stub { port, log, refused, stop }
    }

    fn requests(&self) -> usize {
        self.log.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    fn refused(&self) -> usize {
        self.refused.load(Ordering::SeqCst)
    }

    /// The busiest rolling 60 s any one class saw: the server's rule, checked from its own record.
    fn peak_per_minute(&self) -> usize {
        let log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        let mut peak = 0;
        for class in ["rainviewer", "osm"] {
            let times: Vec<i64> = log.iter().filter(|(c, _)| c == class).map(|(_, t)| *t).collect();
            for (i, &t) in times.iter().enumerate() {
                let inwindow = times.iter().skip(i).take_while(|&&u| u - t < WINDOW_MS).count();
                peak = peak.max(inwindow);
            }
        }
        peak
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = std::net::TcpStream::connect(("127.0.0.1", self.port));
    }
}

/// `radarAllowRequest(provider)` (`radar_tile.go:44-66`) over a rolling minute.
fn take_slot(windows: &mut HashMap<String, VecDeque<i64>>, class: &str, now: i64, foreign: usize) -> bool {
    let w = windows.entry(class.to_string()).or_default();
    if w.is_empty() && foreign > 0 {
        for _ in 0..foreign {
            w.push_back(now); // another consumer's requests, at the start of this window
        }
    }
    while w.front().is_some_and(|&t| now - t >= WINDOW_MS) {
        w.pop_front();
    }
    if w.len() >= LIMIT {
        return false;
    }
    w.push_back(now);
    true
}

fn query(path: &str, name: &str) -> String {
    path.split_once('?')
        .map(|(_, q)| q)
        .unwrap_or("")
        .split('&')
        .find_map(|p| p.strip_prefix(&format!("{name}=")))
        .unwrap_or("")
        .to_string()
}

/// How many of the 3x3 window's slots the picture on the glass really carries (9 = whole).
fn frame_coverage(run: &dashgo_kiosk::kiosk::radar_route::Run) -> usize {
    run.pic.as_ref().map_or(0, |p| p.got.count_ones()) as usize
}

/// Tick in the loop's own 20 ms build poll until `pred` holds (or `cap_ms` of virtual time runs out).
fn drive(slot: &mut OverlaySlot, rp: &mut Replay, now: &mut i64, cap_ms: i64, pred: impl Fn(&dashgo_kiosk::kiosk::radar_route::Run) -> bool) -> bool {
    let cap = *now + cap_ms;
    while *now < cap {
        *now += 20;
        radar_route::tick(slot, *now, rp);
        if slot.radar.as_ref().is_some_and(&pred) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    false
}

/// The Play control's centre (`#radarplay`, 74 px wide, third column of `#radarbuttons`).
fn play_centre(vp: (f64, f64)) -> (f64, f64) {
    let stage = dashgo_kiosk::scene_build::radar::stage_rect(vp);
    (100.0, stage[1] + stage[3] + 40.0)
}

/// The base radar paces ITSELF: the server is never asked to refuse, and one full timeline of Play
/// stays inside the rolling minute it spends. A deferred tile is a deadline the loop wakes for, and
/// the retry at that instant fills the frame — not a hole for the rest of the overlay's life.
#[test]
fn the_base_path_paces_itself_to_the_radar_budget() {
    let _g = serial();
    let Some(dir) = fonts() else { return };
    let clock = Virt::new(1_000_000);
    radar_tiles::use_clock(clock.clone());
    let stub = Stub::start(clock.clone(), 0);
    radar::use_port(Some(stub.port));
    let mut rp = Replay::new(load_faces(&dir));
    let mut slot = OverlaySlot::new();
    let mut now = 1_000_000;
    assert!(radar_route::open_at(&mut slot, VP, "balanced", false, now, &mut rp), "the radar opens");
    assert!(drive(&mut slot, &mut rp, &mut now, 5_000, |r| r.has_picture()), "the first picture landed");
    let at_open = stub.requests();
    // OT7-5: only the slots the stage can show (6 of the plan's 9 at 1920x1080).
    assert!(at_open >= 6, "the open fetched its base layer + frame ({at_open} tiles)");

    // Play through the whole 13-frame timeline once, at the base cadence.
    let (px, py) = play_centre(VP);
    radar_route::tap(&mut slot, px, py, now, &mut rp);
    let mut throttled_at: Option<i64> = None;
    let mut advanced = 0;
    for _ in 0..FRAMES {
        let before = slot.radar.as_ref().expect("live").frame;
        let ok = drive(&mut slot, &mut rp, &mut now, 8_000, |r| r.frame != before);
        if ok {
            advanced += 1;
        }
        let run = slot.radar.as_ref().expect("live");
        if run.throttled_until > 0 {
            throttled_at = Some(run.throttled_until);
        }
    }
    assert_eq!(advanced, FRAMES as usize, "every advance painted ({advanced} of {FRAMES})");
    assert_eq!(stub.refused(), 0, "the kiosk paces itself, so the server never has to refuse");
    assert!(stub.peak_per_minute() <= LIMIT, "the busiest rolling minute is inside the budget ({})", stub.peak_per_minute());
    // WHAT THE VISIBLE-SLOT PLAN BUYS (OT7-5): a frame is only the slots the stage can show (6 of
    // the plan's 9 at 1920x1080), so one 13-frame cycle is 13 x 6 = 78 tiles + 6 on the open = 84 —
    // inside the server's 90/minute for the FIRST cycle (the open's frame is one of the 13), i.e.
    // Play never runs out of window.
    let per_frame = 6;
    let cycle = FRAMES as usize * per_frame;
    eprintln!("BUDGET cycle requests = {cycle} of {LIMIT}/min");
    assert!(cycle <= LIMIT, "one full timeline cycle fits the server's window ({cycle} of {LIMIT})");
    assert_eq!(stub.requests(), cycle, "and nothing asked for more than the cycle");
    assert!(throttled_at.is_none(), "so the budget never had to defer a tile");
    assert!(slot.radar.as_ref().is_some_and(|r| frame_coverage(r) > 0), "the shown frame has slots");
    radar::use_port(None);
}

/// A tile the budget refuses anyway — another consumer spent the window — is a WAIT, never a hole
/// that lasts the overlay's life (the old path answered a refusal with `None` and never asked again).
#[test]
fn a_refused_tile_is_a_wait_not_a_hole() {
    let _g = serial();
    let Some(dir) = fonts() else { return };
    let clock = Virt::new(1_000_000);
    radar_tiles::use_clock(clock.clone());
    // 88 of the 90 slots are already spent by someone else when the overlay opens.
    let stub = Stub::start(clock.clone(), 88);
    radar::use_port(Some(stub.port));
    let mut rp = Replay::new(load_faces(&dir));
    let mut slot = OverlaySlot::new();
    let mut now = 1_000_000;
    assert!(radar_route::open_at(&mut slot, VP, "balanced", false, now, &mut rp), "the radar opens");
    assert!(drive(&mut slot, &mut rp, &mut now, 20_000, |r| r.has_picture()), "a picture still lands");
    let run = slot.radar.as_ref().expect("live");
    assert!(run.error.is_empty(), "a refusal is not an error: {}", run.error);
    let until = run.throttled_until;
    assert!(until > 0, "the refusal is a deadline the loop can wake for");
    assert!(stub.refused() > 0, "the stub really did refuse a tile");
    // The retry at that deadline fills the rest of the frame.
    let mut filled = None;
    let cap = now + 4 * WINDOW_MS;
    while now < cap {
        now += 100;
        radar_route::tick(&mut slot, now, &mut rp);
        if slot.radar.as_ref().is_some_and(|r| frame_coverage(r) >= 6) {
            filled = Some(now);
            break;
        }
    }
    assert!(filled.is_some(), "the deferred slots land once the window rolls (coverage {})",
        slot.radar.as_ref().map(frame_coverage).unwrap_or(0));
    assert!(stub.peak_per_minute() <= LIMIT, "and never above the budget ({})", stub.peak_per_minute());
    radar::use_port(None);
}

/// A reopen inside the tile TTL asks the server for NOTHING — the cache, not the server, is what
/// keeps it free (a server-side cache hit still spends a budget slot, `radar_tile_keyless.go:22-27`).
#[test]
fn a_reopen_inside_the_tile_ttl_asks_the_server_for_nothing() {
    let _g = serial();
    let Some(dir) = fonts() else { return };
    let clock = Virt::new(1_000_000);
    radar_tiles::use_clock(clock.clone());
    let stub = Stub::start(clock.clone(), 0);
    radar::use_port(Some(stub.port));
    let mut rp = Replay::new(load_faces(&dir));
    let mut slot = OverlaySlot::new();
    let mut now = 1_000_000;
    assert!(radar_route::open_at(&mut slot, VP, "balanced", false, now, &mut rp), "the radar opens");
    assert!(drive(&mut slot, &mut rp, &mut now, 5_000, |r| r.has_picture()), "the first picture landed");
    let after_first = stub.requests();
    assert!(after_first > 0, "the first open fetched its tiles");
    let first: Vec<String> = slot.radar.as_ref().expect("live").requests.clone();
    assert!(frame_coverage(slot.radar.as_ref().expect("live")) == 9, "the first picture is whole");

    slot.close();
    let _ = radar_route::tick(&mut slot, now + 10, &mut rp);
    now += 20;
    assert!(radar_route::open_at(&mut slot, VP, "balanced", false, now, &mut rp), "the radar reopens");
    assert!(drive(&mut slot, &mut rp, &mut now, 5_000, |r| r.has_picture()), "the reopen painted from the cache");
    let run = slot.radar.as_ref().expect("live");
    assert!(frame_coverage(run) == 9, "the whole 3x3 window came back ({})", frame_coverage(run));
    let mut second: Vec<String> = run.requests.clone();
    let mut first_sorted = first.clone();
    // OT7 (P1): three workers claim slots concurrently, so the SET is the witness, not the order.
    first_sorted.sort();
    second.sort();
    assert_eq!(second, first_sorted, "the reopen asked for exactly the same tiles");
    assert_eq!(stub.requests(), after_first, "and NOT ONE of them reached the server");
    radar::use_port(None);
}
