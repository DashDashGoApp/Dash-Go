//! FX85b — a radar reopen inside the tile TTL must show the SAME pixels, and cost no request.
//!
//! On the device (OT4) a base radar reopen re-fetched and re-decoded all 36 tiles — 326 ms of a
//! button the operator perceives as instant, and 36 more slots of the control server's 90/minute
//! radar budget. 1.5.26 never paid that: its tiles went through WebKit's HTTP cache. Since OT7 (P5)
//! the base pool reads through `data::radar_tiles` — the same cache the Lite build uses (FX85c) — so
//! a reopen inside the tile's `max-age` is served from memory.
//!
//! This gate is the BYTE judgement of that change: the frame a cold open paints and the frame a warm
//! reopen paints are compared pixel for pixel, and a mutation (one cached tile body replaced) must
//! move them — otherwise the comparison is about nothing.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use dashgo_kiosk::data::{radar, radar_tiles};
use dashgo_kiosk::kiosk::overlay::OverlaySlot;
use dashgo_kiosk::kiosk::radar_route;
use dashgo_kiosk::render::{blend, load_faces, radar_compose, Replay, Scene};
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

fn tinted(r: u8, g: u8, b: u8) -> Vec<u8> {
    let mut p = Pixmap::new(256, 256).expect("tile");
    p.fill(tiny_skia::Color::from_rgba8(r, g, b, 255));
    p.encode_png().expect("png")
}

fn status_json() -> String {
    // Three frames, 10 minutes apart: enough for the base grid + the two prefetched neighbours.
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
                } else if path.starts_with("/api/map/tile") {
                    ("image/png", tinted(30, 40, 50))
                } else {
                    h2.fetch_add(1, Ordering::Relaxed);
                    // A radar tile with a path-dependent tint, so a stale body is visible.
                    let t = path.split("t=").nth(1).and_then(|v| v.split('&').next()).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
                    ("image/png", tinted(200, (t % 251) as u8, 60))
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

/// The pixels the open radar paints: the slot's own items, painted into a full frame.
fn frame_of(slot: &OverlaySlot, rp: &mut Replay) -> Vec<u8> {
    let items = slot.active().expect("an open surface").items().to_vec();
    let sc = Scene::from_json(&json!({"bodyBg": "rgb(10,10,13)", "items": []})).with_items(items);
    rp.paint(&sc);
    rp.pm.data().to_vec()
}

/// The loop's own drain poll loop: the picture is composed by workers (OT7/P1), so the open returns
/// before it exists. The clock does not advance, which keeps the deferred preload out of the phase.
fn drive_to_picture(slot: &mut OverlaySlot, rp: &mut Replay, now: &mut i64) {
    *now += 20;
    let started = std::time::Instant::now();
    while !slot.radar.as_ref().is_some_and(|r| r.has_picture()) {
        assert!(started.elapsed().as_secs() < 20, "the picture never landed");
        radar_route::tick(slot, *now, rp);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// The OLD path's pixels, built here from scratch: every slot fetched DIRECTLY (`data::radar::
/// fetch_tile`, no cache), composed (`render::blend::compose_tile`) and upscaled/blitted exactly as
/// the workers do. The picture the kiosk shows must equal this byte for byte — that is the claim
/// the cache path (P5) and the picture path (P1) both rest on.
fn reference_picture(slot: &OverlaySlot, port: u16) -> Vec<u8> {
    use dashgo_kiosk::scene_build::radar as paint;
    let run = slot.radar.as_ref().expect("live");
    let f = run.frames[run.frame].clone();
    let ((ox, oy), (w, h)) = radar_compose::picture_box(run.stage);
    let mut pic = radar_compose::blank(w, h).expect("picture");
    let (rects, _) = paint::tile_rects(run.lat, run.lon, run.zoom, run.stage);
    for (i, rect) in rects {
        let (z, x, y) = paint::slot_coords(run.lat, run.lon, run.zoom, i);
        let base = radar::fetch_tile(port, &radar::base_tile_path(z, x, y));
        let over = radar::fetch_tile(port, &radar::tile_path(&run.provider, &f, z, x, y));
        if base.is_none() && over.is_none() {
            continue;
        }
        let c = blend::compose_tile(base.as_deref(), over.as_deref());
        if let Some(up) = radar_compose::upscale(rect, &c) {
            radar_compose::blit(&mut pic, (ox, oy), rect, &up);
        }
    }
    pic.data().to_vec()
}

fn differing(a: &[u8], b: &[u8]) -> (usize, i32) {
    let mut n = 0;
    let mut worst = 0;
    for (pa, pb) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
        let d = (0..3).map(|c| (pa[c] as i32 - pb[c] as i32).abs()).max().unwrap_or(0);
        if d > 0 {
            n += 1;
            worst = worst.max(d);
        }
    }
    (n, worst)
}

#[test]
fn a_warm_reopen_paints_the_same_pixels_and_asks_for_nothing() {
    let _g = serial();
    let Some(dir) = fonts() else { return };
    let stub = Stub::start();
    radar::use_port(Some(stub.port));
    let mut rp = Replay::new(load_faces(&dir));

    // COLD: the tile cache starts empty, so every tile comes off the control server.
    let mut slot = OverlaySlot::new();
    let mut now = 1_000_000i64;
    assert!(radar_route::open_at(&mut slot, VP, "balanced", false, now, &mut rp), "the radar opens");
    drive_to_picture(&mut slot, &mut rp, &mut now);
    let cold = frame_of(&slot, &mut rp);
    let cold_hits = stub.hits();
    let cold_paths: Vec<String> = slot.radar.as_ref().expect("live").requests.clone();
    // The stub counts RADAR tile bodies (its base-map answers are not part of that window).
    // OT7-5: only the slots the stage can SHOW are fetched (the top row of the 3x3 plan hangs off
    // the stage at 1920x929), so a frame is 6 tiles, not 9.
    assert!(cold_hits >= 6, "a cold open really fetched its frame ({cold_hits} radar tiles)");
    assert!(cold_paths.iter().any(|p| p.starts_with("/api/radar/tile")), "radar tiles were asked for");
    assert!(cold_paths.iter().any(|p| p.starts_with("/api/map/tile")), "base tiles were asked for");

    // EQUIVALENCE: the picture the cache+worker path produced IS the picture the old direct path
    // produces from the same URL — same bytes, same compose, same upscale, same 1:1 blit.
    let run = slot.radar.as_ref().expect("live");
    let shown = run.pic.as_ref().expect("a picture").px.data().to_vec();
    let reference = reference_picture(&slot, stub.port);
    let (ediff, eworst) = differing(&shown, &reference);
    // Same composite, same blends, same URL bytes. The picture resamples each slot ONCE at a
    // canonical origin while this reference resamples it at the slot's screen position, and
    // tiny-skia's bilinear inverse transform is fixed-point: the two differ by ONE channel step on
    // a few inked pixels (probe: 0 px at a shared origin, 1448 px of 921 600 at a 960 px shift).
    let stage_px = (run.stage[2] * run.stage[3]) as usize;
    eprintln!("P5 equivalence: {ediff} of {stage_px} px differ, worst channel {eworst}");
    assert!(eworst <= 1, "the resample delta is one channel step at most (worst {eworst})");
    assert!(ediff * 50 <= stage_px, "and confined to a few inked pixels ({ediff} of {stage_px})");

    // WARM: close and reopen inside the tiles' `max-age` — the cache answers, the server does not.
    let before_reopen = stub.hits();
    slot.close();
    let _ = radar_route::tick(&mut slot, now + 10, &mut rp);
    now += 20;
    assert!(radar_route::open_at(&mut slot, VP, "balanced", false, now, &mut rp), "the radar reopens");
    drive_to_picture(&mut slot, &mut rp, &mut now);
    let warm = frame_of(&slot, &mut rp);
    assert_eq!(stub.hits(), before_reopen, "a reopen inside the window fetches 0 tiles from the server");
    let (diff, worst) = differing(&cold, &warm);
    assert_eq!(diff, 0, "the warm reopen paints the cold frame byte for byte ({diff} px differ, worst channel {worst})");

    // MUTATION: the SAME comparison over a cache holding a different tile body must move pixels —
    // otherwise "byte identical" is a statement about two identical no-ops.
    // A slot the stage really shows: the 3x3 grid is two `tilePx` wide, so the corner slots hang
    // off the stage entirely and a change to one of them cannot move a visible pixel.
    let radar_paths: Vec<String> = cold_paths.iter().filter(|p| p.starts_with("/api/radar/tile")).cloned().collect();
    // OT7 (P4): the open path asks for the selected frame's 9 slots only — the two neighbours are
    // preloaded 400 ms later (`radar-overlay.js:170-177`) — so these nine ARE the painted grid.
    assert_eq!(radar_paths.len(), 6, "the 6 slots the stage shows, prefetch deferred");
    let (rects, _) = dashgo_kiosk::scene_build::radar::tile_rects(41.8781, -87.6298, 6, dashgo_kiosk::scene_build::radar::stage_rect(VP));
    let (cx, cy) = (960.0, dashgo_kiosk::scene_build::radar::stage_rect(VP)[1] + 464.0);
    let vis = rects.iter().position(|(_, r)| r[0] <= cx && r[0] + r[2] >= cx && r[1] <= cy && r[1] + r[3] >= cy)
        .expect("a slot covers the stage centre");
    let path = radar_paths[vis].clone();
    radar_tiles::remember(stub.port, &path, &tinted(255, 0, 255), 90_000, radar_tiles::clock().now_ms());
    slot.close();
    let _ = radar_route::tick(&mut slot, now + 10, &mut rp);
    now += 20;
    assert!(radar_route::open_at(&mut slot, VP, "balanced", false, now, &mut rp), "the radar reopens again");
    drive_to_picture(&mut slot, &mut rp, &mut now);
    let poisoned = frame_of(&slot, &mut rp);
    let (mdiff, mworst) = differing(&cold, &poisoned);
    assert!(mdiff > 1000, "mutation: one replaced tile body must move the frame ({mdiff} px, worst {mworst})");
    radar::use_port(None);
}
