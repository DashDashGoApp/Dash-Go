//! OT7 (P4) — the neighbour preload is OFF the open path, 400 ms behind the first paint.
//!
//! 1.5.26 `radarSchedulePrefetch` (`radar-overlay.js:170-177`, `RADAR_PREFETCH_DELAY_MS = 400` at
//! `:7`) starts `radarPrefetchFrames` from a `setTimeout` 400 ms after the overlay's first paint: the
//! two nearest OLDER frames are pulled into the image cache, never onto a layer. The native base
//! path did it SYNCHRONOUSLY inside `open_at` — 18 fetch+decodes, measured by OT4 as **86 ms of the
//! device's 326 ms open** — for frames the operator is not looking at.
//!
//! What this gate pins:
//! * the open asks for exactly the 3x3 base window + the selected frame (`9 + 9` tiles), and the
//!   other 18 arrive only after the delay;
//! * the shown frame is BYTE-IDENTICAL before and after the preload — the deferral moves when the
//!   neighbours' tiles arrive, never what is on the glass;
//! * the deferral has a wake (`wake_step_ms`) and cannot outlive its run (a close before the
//!   deadline drops the run with the pending preload in it, so a reopen cannot inherit it).
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use dashgo_kiosk::data::{radar, radar_tiles};
use dashgo_kiosk::kiosk::overlay::OverlaySlot;
use dashgo_kiosk::kiosk::radar_route::{self, PREFETCH_DELAY_MS};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use serde_json::json;
use tiny_skia::Pixmap;

const VP: (f64, f64) = (1920.0, 1080.0);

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

fn status_json() -> String {
    "{\"provider\":\"rainviewer\",\"selection\":\"auto\",\"automatic\":true,\"fallbackProvider\":\"nws\",\
      \"lat\":41.8781,\"lon\":-87.6298,\"profile\":\"balanced\",\
      \"providers\":[{\"id\":\"rainviewer\",\"label\":\"RainViewer\",\"tier\":\"free\",\"kind\":\"rainviewer\",\
      \"keyRequired\":false,\"hasKey\":true,\"active\":true,\"animated\":true,\"frameMode\":\"source\"}],\
      \"frames\":[{\"time\":1764000000,\"host\":\"\",\"path\":\"/v2/a\"},{\"time\":1764000600,\"host\":\"\",\"path\":\"/v2/b\"},{\"time\":1764001200,\"host\":\"\",\"path\":\"/v2/c\"}]}"
        .to_string()
}

struct Stub {
    port: u16,
    hits: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    fn start() -> Stub {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = l.local_addr().expect("addr").port();
        let stop = Arc::new(AtomicBool::new(false));
        let hits = Arc::new(AtomicUsize::new(0));
        let (s2, h2) = (stop.clone(), hits.clone());
        let body = status_json().into_bytes();
        std::thread::spawn(move || {
            for stream in l.incoming() {
                if s2.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(mut st) = stream else { continue };
                let mut buf = [0u8; 4096];
                let n = st.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                let (ctype, body): (&str, Vec<u8>) = if path.starts_with("/api/radar/status") {
                    ("application/json", body.clone())
                } else {
                    h2.fetch_add(1, Ordering::Relaxed);
                    let mut p = Pixmap::new(256, 256).expect("tile");
                    // Frame-dependent tint: the preload's tiles are not the shown frame's.
                    let t = path.split("t=").nth(1).and_then(|v| v.split('&').next()).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
                    let v = (t % 200) as u8;
                    p.fill(tiny_skia::Color::from_rgba8(v, 120, 200 - v, 255));
                    ("image/png", p.encode_png().expect("png"))
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nCache-Control: private, max-age=90\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = st.write_all(head.as_bytes());
                let _ = st.write_all(&body);
            }
        });
        Stub { port, hits, stop }
    }

    fn hits(&self) -> usize {
        self.hits.load(Ordering::Relaxed)
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = std::net::TcpStream::connect(("127.0.0.1", self.port));
    }
}

/// Drain the picture workers: the open returns before the frame's picture exists (OT7/P1), and the
/// clock is held still so the 400 ms preload cannot fire inside the phase being measured.
fn drive_to_picture(slot: &mut OverlaySlot, rp: &mut Replay, now: i64) {
    let started = std::time::Instant::now();
    while !slot.radar.as_ref().is_some_and(|r| r.has_picture()) {
        assert!(started.elapsed().as_secs() < 20, "the picture never landed");
        radar_route::tick(slot, now, rp);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

fn frame_of(slot: &OverlaySlot, rp: &mut Replay) -> Vec<u8> {
    let items = slot.active().expect("an open surface").items().to_vec();
    let sc = Scene::from_json(&json!({"bodyBg": "rgb(10,10,13)", "items": []})).with_items(items);
    rp.paint(&sc);
    rp.pm.data().to_vec()
}

#[test]
fn the_neighbour_preload_waits_400_ms_and_changes_no_pixel() {
    let _g = serial();
    let Some(dir) = fonts() else { return };
    let stub = Stub::start();
    radar::use_port(Some(stub.port));
    let mut rp = Replay::new(load_faces(&dir));
    let mut slot = OverlaySlot::new();
    let t0 = 1_000_000;
    assert!(radar_route::open_at(&mut slot, VP, "balanced", false, t0, &mut rp), "the radar opens");

    // The open asked for the stage's base window + the selected frame, and NOTHING else. (Three
    // workers claim slots concurrently, so the COUNTS are the witness; OT7-5 renders only the
    // slots the stage can show, so 6 of the plan's 9 survive at 1920x1080.)
    drive_to_picture(&mut slot, &mut rp, t0 + 20);
    let run = slot.radar.as_ref().expect("live");
    let radar_paths = run.requests.iter().filter(|p| p.starts_with("/api/radar/tile")).count();
    let base_paths = run.requests.iter().filter(|p| p.starts_with("/api/map/tile")).count();
    assert_eq!((base_paths, radar_paths), (6, 6), "the open fetched its own visible window + frame only");
    assert_eq!(stub.hits(), 12, "12 tiles on the open path, not 36");
    assert_eq!(run.prefetch_at, t0 + PREFETCH_DELAY_MS, "the neighbour preload is scheduled 400 ms out");
    let before = frame_of(&slot, &mut rp);

    // The loop is told to wake for it, and the deadline is the deferral's own.
    let wake = radar_route::wake_step_ms(&slot).expect("a pending preload is a wake");
    assert!(wake <= PREFETCH_DELAY_MS as u64, "wake {wake} ms, deferral {PREFETCH_DELAY_MS} ms");

    // BEFORE the deadline: still 18 tiles, nothing fetched.
    let _ = radar_route::tick(&mut slot, t0 + PREFETCH_DELAY_MS - 1, &mut rp);
    assert_eq!(stub.hits(), 12, "nothing is fetched before the 400 ms deadline");

    // AT the deadline: the two nearest older frames' tiles arrive…
    let _ = radar_route::tick(&mut slot, t0 + PREFETCH_DELAY_MS, &mut rp);
    assert_eq!(stub.hits(), 12 + 12, "the two nearest older frames' tiles land after the delay");
    let run = slot.radar.as_ref().expect("live");
    assert_eq!(run.prefetch_at, 0, "the preload fires once");
    assert_eq!(run.frame, 2, "and it did not move the selected frame");
    // …and the picture on the glass is byte-identical to the one the open painted.
    let after = frame_of(&slot, &mut rp);
    assert_eq!(before, after, "the deferral moves WHEN the neighbours arrive, not WHAT is shown");
    radar::use_port(None);
}

/// A close before the deadline takes the pending preload with it: the run is dropped, so a reopen
/// can never inherit a timer from a closed overlay (`radarCancelPrefetch`, `:170`).
#[test]
fn a_close_before_the_deadline_drops_the_pending_preload() {
    let _g = serial();
    let Some(dir) = fonts() else { return };
    let stub = Stub::start();
    radar::use_port(Some(stub.port));
    let mut rp = Replay::new(load_faces(&dir));
    let mut slot = OverlaySlot::new();
    let t0 = 1_000_000;
    assert!(radar_route::open_at(&mut slot, VP, "balanced", false, t0, &mut rp), "the radar opens");
    drive_to_picture(&mut slot, &mut rp, t0 + 20);
    assert_eq!(stub.hits(), 12);
    slot.close();
    let _ = radar_route::tick(&mut slot, t0 + PREFETCH_DELAY_MS + 1, &mut rp);
    assert_eq!(stub.hits(), 12, "a closed overlay's preload never fires");
    radar::use_port(None);
}
