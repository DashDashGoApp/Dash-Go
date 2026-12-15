//! F20 — the radar overlay's LIVE gate against a throwaway loopback stub.
//!
//! What is asserted, in 1.5.26's terms:
//! * the EXACT tile request sequence at open (`radarProxyURL`, `radar-overlay.js:116`): the 3×3
//!   base window, the newest frame, then the two nearest OLDER frames — the bounded prefetch of
//!   `radarPrefetchFrames` (`:170-177`);
//! * PLAY advances frames at `radarFrameInterval()` (500 ms balanced, `:88`) on an INJECTED clock,
//!   wraps modulo the frame count (`:196`), and stops on pause/step/scrub/now (`:198-217`);
//! * a step/scrub lands on the frame the operator asked for, and loads only that frame's tiles;
//! * CLOSE (the × control), Escape's slot close, and the five-minute idle rule (`RADAR_IDLE_MS`,
//!   `:3`) all drop the surface AND the frame pool;
//! * the ERROR path: a status read that fails paints the error pill with 1.5.26's sentence;
//! * the damage rect of an advance is `#radarstage` ONLY — never the bar or the controls.
//!
//! Synthetic data only: generated solid-colour PNGs, a synthetic status object.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use dashgo_kiosk::data::radar;
use dashgo_kiosk::kiosk::overlay::OverlaySlot;
use dashgo_kiosk::kiosk::radar_route::{self, PREFETCH_DELAY_MS};
use dashgo_kiosk::render::{load_faces, Replay};
use tiny_skia::Pixmap;

/// A loopback control-server stub: `/api/radar/status`, `/api/radar/tile`, `/api/map/tile`.
struct Stub {
    port: u16,
    paths: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
}

fn png(r: u8, g: u8, b: u8) -> Vec<u8> {
    let mut p = Pixmap::new(256, 256).unwrap();
    p.fill(tiny_skia::Color::from_rgba8(r, g, b, 255));
    p.encode_png().unwrap()
}

/// RainViewer's real frame-index host, exactly what `/api/radar/status` now carries in each
/// `frames[]` item (`internal/weather/radar_frames.go` `radarFramesPayload`).
const RV_HOST: &str = "https://tilecache.rainviewer.com";

fn status_rv(frames: &[i64]) -> String {
    let fr: Vec<String> = frames
        .iter()
        .map(|t| format!("{{\"time\":{t},\"host\":\"{RV_HOST}\",\"path\":\"/v2/radar/{t}\"}}"))
        .collect();
    format!(
        "{{\"provider\":\"rainviewer\",\"selection\":\"auto\",\"automatic\":true,\"fallbackProvider\":\"nws\",\"lat\":41.8781,\"lon\":-87.6298,\"profile\":\"balanced\",\"providers\":[{{\"id\":\"rainviewer\",\"label\":\"RainViewer\",\"tier\":\"free · no key · global · observed history\",\"kind\":\"rainviewer\",\"keyRequired\":false,\"hasKey\":true,\"active\":true,\"animated\":true,\"frameMode\":\"source\"}}],\"frames\":[{fr}]}}",
        fr = fr.join(",")
    )
}

fn status_json(frames: &[i64], keyed_missing: bool) -> String {
    let fr: Vec<String> = frames
        .iter()
        .map(|t| format!("{{\"time\":{t},\"host\":\"{RV_HOST}\",\"path\":\"/v2/radar/{t}\"}}"))
        .collect();
    format!(
        "{{\"provider\":\"tomorrow\",\"selection\":\"auto\",\"automatic\":true,\"fallbackProvider\":\"nws\",\"lat\":41.8781,\"lon\":-87.6298,\"profile\":\"balanced\",\"providers\":[{{\"id\":\"rainviewer\",\"label\":\"RainViewer\",\"tier\":\"free · no key · global · observed history\",\"kind\":\"rainviewer\",\"keyRequired\":false,\"hasKey\":true,\"active\":false,\"animated\":true,\"frameMode\":\"source\"}},{{\"id\":\"tomorrow\",\"label\":\"Tomorrow.io\",\"tier\":\"key required · metered map tiles\",\"kind\":\"proxy\",\"keyRequired\":true,\"hasKey\":{},\"active\":true,\"animated\":false,\"frameMode\":\"latest\"}}],\"frames\":[{fr}]}}",
        !keyed_missing,
        fr = fr.join(",")
    )
}

impl Stub {
    fn start(status: Option<String>) -> Stub {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let paths = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (p2, s2) = (paths.clone(), stop.clone());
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
                p2.lock().unwrap().push(path.clone());
                let (code, ctype, body) = if path.starts_with("/api/radar/status") {
                    match &status {
                        Some(b) => ("200 OK", "application/json", b.clone().into_bytes()),
                        None => ("500 Internal Server Error", "application/json", b"{\"error\":\"boom\"}".to_vec()),
                    }
                } else if path.starts_with("/api/map/tile") {
                    ("200 OK", "image/png", png(24, 32, 40))
                } else if path.starts_with("/api/radar/tile") {
                    // Colour varies with the frame's `t` so a wrong frame is a wrong pixel.
                    let t = path.split("t=").nth(1).unwrap_or("now").to_string();
                    let v: u8 = t.chars().filter(|c| c.is_ascii_digit()).last().and_then(|c| c.to_digit(10)).unwrap_or(9) as u8;
                    ("200 OK", "image/png", png(200, 40 + v * 10, 60))
                } else {
                    ("404 Not Found", "text/plain", b"no".to_vec())
                };
                let head = format!("HTTP/1.1 {code}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = st.write_all(head.as_bytes());
                let _ = st.write_all(&body);
            }
        });
        Stub { port, paths, stop }
    }
    fn take_paths(&self) -> Vec<String> {
        std::mem::take(&mut *self.paths.lock().unwrap())
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Unblock `incoming()` with one throwaway connection.
        let _ = std::net::TcpStream::connect(("127.0.0.1", self.port));
    }
}

/// Drive the loop until the radar's stage picture has landed (OT7/P1: the workers compose it, so
/// the open returns before it exists). Every wake is the loop's own 20 ms build poll.
fn drive_to_picture(slot: &mut OverlaySlot, rp: &mut Replay, now: &mut i64) {
    // The clock does NOT advance: the picture must land on the loop's own drain polls, and holding
    // the timestamp keeps the deferred preload (400 ms) out of the phase being measured.
    let at = *now + 20;
    *now = at;
    let started = std::time::Instant::now();
    while !slot.radar.as_ref().is_some_and(|r| r.has_picture()) {
        assert!(started.elapsed().as_secs() < 20, "the picture never landed");
        radar_route::tick(slot, at, rp);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

fn replay() -> Replay {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font dir");
    Replay::new(load_faces(&dir))
}

const VP: (f64, f64) = (1920.0, 1080.0);

/// The loopback port is process-global (`data::radar::use_port`), so the live tests serialize.
static PORT_LOCK: Mutex<()> = Mutex::new(());
fn lock() -> std::sync::MutexGuard<'static, ()> { PORT_LOCK.lock().unwrap_or_else(|e| e.into_inner()) }

/// The 3×3 window of `/api/radar/tile` paths for one frame, in `tile_slots` order.
/// The slots the stage can actually SHOW (OT7-5 renders only those: the top row of the 3x3 plan
/// hangs off a 1920x929 stage entirely), in plan order.
fn live_slots() -> Vec<usize> {
    use dashgo_kiosk::render::radar_compose::{tile_step, visible_tile};
    let stage = dashgo_kiosk::scene_build::radar::stage_rect(VP);
    let (rects, tile_px) = dashgo_kiosk::scene_build::radar::tile_rects(41.8781, -87.6298, 6, stage);
    let step = tile_step(tile_px);
    rects.iter().filter(|(_, r)| visible_tile(*r, stage, step).is_some()).map(|(i, _)| *i).collect()
}

fn base_paths() -> Vec<String> {
    live_slots()
        .iter()
        .map(|i| {
            let (z, x, y) = dashgo_kiosk::scene_build::radar::slot_coords(41.8781, -87.6298, 6, *i);
            radar::base_tile_path(z, x, y)
        })
        .collect()
}

fn frame_paths(provider: &str, time: i64) -> Vec<String> {
    let f = radar::Frame { time, host: String::new(), path: String::new() };
    live_slots()
        .iter()
        .map(|i| {
            let (z, x, y) = dashgo_kiosk::scene_build::radar::slot_coords(41.8781, -87.6298, 6, *i);
            radar::tile_path(provider, &f, z, x, y)
        })
        .collect()
}

#[test]
fn radar_url_shapes_are_1_5_26() {
    // `radarProxyURL` order + encoding (`radar-overlay.js:116`).
    let f = radar::Frame { time: 1764000000, host: String::new(), path: String::new() };
    assert_eq!(radar::tile_path("tomorrow", &f, 6, 16, 24), "/api/radar/tile?provider=tomorrow&z=6&x=16&y=24&t=1764000000");
    assert_eq!(radar::tile_path("custom_xyz", &radar::Frame::latest(), 7, 1, 2), "/api/radar/tile?provider=custom_xyz&z=7&x=1&y=2&t=now");
    // The OSM base map is the server's `/api/map/tile` proxy (`handleMapTile`).
    assert_eq!(radar::base_tile_path(6, 16, 24), "/api/map/tile?z=6&x=16&y=24");
    // The server's `frames` shape carries RainViewer's own `host` + `path` through untouched.
    let st3 = radar::status_from_json(&serde_json::from_str(&status_rv(&[1764000000, 1764000300])).unwrap()).unwrap();
    assert_eq!(st3.frames[0].host, RV_HOST);
    assert_eq!(st3.frames[0].path, "/v2/radar/1764000000");
    assert_eq!(st3.frames[1].t(), "1764000300");
    // `radarFallbackProvider` stacks a keyless keyed provider back to RainViewer (:180).
    let st = radar::status_from_json(&serde_json::from_str(&status_json(&[10, 20, 30], true)).unwrap()).unwrap();
    assert_eq!(radar::fallback_provider(&st), "rainviewer");
    let st2 = radar::status_from_json(&serde_json::from_str(&status_json(&[10, 20, 30], false)).unwrap()).unwrap();
    assert_eq!(radar::fallback_provider(&st2), "tomorrow");
    // Frames: a status WITHOUT a frame index is one LATEST frame (`radarFrameCount`); with one it
    // is authoritative.
    let mut bare = st2.clone();
    bare.frames.clear();
    assert_eq!(radar::frames_for(&bare, "tomorrow"), vec![radar::Frame::latest()]);
    assert_eq!(radar::frames_for(&st2, "tomorrow").len(), 3);
    assert!(!radar::can_animate(true, true, 3), "lite never animates");
    assert!(radar::can_animate(false, true, 3));
    assert!(!radar::can_animate(false, false, 3));
}

#[test]
fn radar_overlay_live() {
    let _g = lock();
    let stub = Stub::start(Some(status_rv(&[1764000000, 1764000100, 1764000200, 1764000300])));
    radar::use_port(Some(stub.port));
    let mut rp = replay();
    let mut slot = OverlaySlot::new();
    assert!(radar_route::open_at(&mut slot, VP, "balanced", true, 1_000_000, &mut rp));
    assert!(slot.is_open());

    // --- the picture's requests --------------------------------------------
    // OT7 (P1): three workers claim the 3x3 slots concurrently and each slot writes its own rect,
    // so the composition is order-free and the SET is the witness (`take_paths` keeps arrival
    // order; the open's own status read is still first because it precedes the build).
    let mut p0 = stub.take_paths();
    assert_eq!(p0[0], "/api/radar/status", "the open reads status first");
    let mut now = 1_000_000;
    drive_to_picture(&mut slot, &mut rp, &mut now);
    let mut got: Vec<String> = p0.drain(1..).collect();
    got.extend(stub.take_paths());
    let mut want: Vec<String> = base_paths();
    want.extend(frame_paths("rainviewer", 1764000300)); // newest frame
    got.sort();
    want.sort();
    assert_eq!(got, want, "the 3x3 base window + the selected frame");
    assert_eq!(got.len(), 6 + 6, "the stage's 6 base slots + the selected frame's 6");

    // --- the run's own state ------------------------------------------------
    let run = slot.radar.as_ref().expect("the radar run is live");
    assert_eq!(run.frames.len(), 4);
    assert_eq!(run.frame, 3, "1.5.26 opens on the NEWEST frame");
    assert!(!run.playing);
    assert!(run.can_animate());
    assert!(run.error.is_empty());
    assert_eq!(radar_route::wake_step_ms(&slot), Some(PREFETCH_DELAY_MS as u64 - 20), "the preload's deadline");

    // --- the DEFERRED preload (OT7/P4) ------------------------------------
    assert!(!radar_route::tick(&mut slot, 1_000_000 + PREFETCH_DELAY_MS - 1, &mut rp), "under the deadline: nothing");
    assert!(stub.take_paths().is_empty(), "and not one request before it");
    assert!(!radar_route::tick(&mut slot, 1_000_000 + PREFETCH_DELAY_MS, &mut rp), "the preload shows nothing new");
    let mut pre: Vec<String> = Vec::new();
    pre.extend(frame_paths("rainviewer", 1764000200)); // nearest older
    pre.extend(frame_paths("rainviewer", 1764000100)); // second nearest older
    let mut got_pre = stub.take_paths();
    got_pre.sort();
    pre.sort();
    assert_eq!(got_pre, pre, "the two nearest older frames, 400 ms after the paint");
    assert_eq!(radar_route::wake_step_ms(&slot), None, "nothing is pending any more");

    // --- play advances at 500 ms, wrapping --------------------------------
    let t0 = 1_000_000 + PREFETCH_DELAY_MS;
    let (px, py) = play_center(&slot);
    assert!(radar_route::tap(&mut slot, px, py, t0, &mut rp));
    assert!(slot.radar.as_ref().unwrap().playing);
    assert!(radar_route::wake_step_ms(&slot).is_some(), "a build in flight is a wake");
    // Frame 0 is the ONLY one outside the preload window, so this is the one on-demand build. The
    // shown frame waits for its picture (OT7/P1) and the press's step lands with it.
    let mut n0 = t0;
    assert!(drive_to_frame(&mut slot, &mut rp, &mut n0, 0, 2_000), "play's first step lands");
    let mut f0 = stub.take_paths();
    f0.sort();
    let mut want0 = frame_paths("rainviewer", 1764000000);
    want0.sort();
    assert_eq!(f0, want0, "the on-demand frame's tiles");
    // The cadence is the presentation clock: each next picture shows ~500 ms after the last one,
    // and comes from the TILE CACHE (the preload warmed it), so no request is made.
    let mut at = n0;
    for want in [1usize, 2, 3, 0] {
        let mut t = at;
        assert!(drive_to_frame(&mut slot, &mut rp, &mut t, want, 2_000), "the animation reached frame {want}");
        assert!(t - at >= 480, "the cadence really waited ({} ms)", t - at);
        at = t;
        assert!(stub.take_paths().is_empty(), "prefetched frames decode once: no new request");
    }

    // --- the damage rect is #radarstage ONLY ------------------------------
    let stage = radar_route::stage_rect(&slot).expect("stage");
    let want_stage = dashgo_kiosk::scene_build::radar::stage_rect(VP);
    assert_eq!(stage, want_stage);
    assert!(stage[1] > 0.0 && stage[3] + stage[1] < VP.1, "stage excludes the bar and the controls");
    let dmg = dashgo_kiosk::kiosk::regions::rect_damage([stage[0] as f32, stage[1] as f32, stage[2] as f32, stage[3] as f32], [VP.0 as i32, VP.1 as i32]);
    assert!(dmg.iter().all(|r| r[1] >= stage[1] as i32 && r[3] <= (stage[1] + stage[3]) as i32), "damage stays in the viewport: {dmg:?}");

    // --- pause ------------------------------------------------------------
    assert!(radar_route::tap(&mut slot, px, py, 1_000_600, &mut rp));
    assert!(!slot.radar.as_ref().unwrap().playing);
    assert!(!radar_route::tick(&mut slot, 1_002_000, &mut rp), "paused: the clock does nothing");
    assert_eq!(slot.radar.as_ref().unwrap().frame, 0);

    // --- step -------------------------------------------------------------
    let (nx, ny) = button_center(&slot, "radarnext");
    assert!(radar_route::tap(&mut slot, nx, ny, 1_003_000, &mut rp));
    assert_eq!(slot.radar.as_ref().unwrap().frame, 1, "next steps exactly one frame");
    let (px2, py2) = button_center(&slot, "radarprev");
    assert!(radar_route::tap(&mut slot, px2, py2, 1_003_100, &mut rp));
    assert_eq!(slot.radar.as_ref().unwrap().frame, 0, "prev steps back");
    assert!(!slot.radar.as_ref().unwrap().playing);

    // --- scrub ------------------------------------------------------------
    let scrub = slot.radar.as_ref().unwrap().hits.iter().find(|(h, _)| *h == dashgo_kiosk::scene_build::radar::RadarHit::Scrub).unwrap().1;
    // 100% of the track → the newest frame.
    assert!(radar_route::tap(&mut slot, scrub[0] + scrub[2] - 2.0, scrub[1] + scrub[3] / 2.0, 1_004_000, &mut rp));
    assert_eq!(slot.radar.as_ref().unwrap().frame, 3, "scrub to the end selects the newest frame");
    assert!(radar_route::tap(&mut slot, scrub[0] + 14.0, scrub[1] + scrub[3] / 2.0, 1_004_100, &mut rp));
    assert_eq!(slot.radar.as_ref().unwrap().frame, 0, "scrub to the start selects the oldest");

    // --- now --------------------------------------------------------------
    let (wx, wy) = button_center(&slot, "radarnow");
    assert!(radar_route::tap(&mut slot, wx, wy, 1_005_000, &mut rp));
    assert_eq!(slot.radar.as_ref().unwrap().frame, 3);

    // --- idle close (RADAR_IDLE_MS = 5 min) -------------------------------
    assert!(!radar_route::tick(&mut slot, 1_005_000 + radar_route::IDLE_MS - 1, &mut rp), "just under the idle window");
    assert!(radar_route::tick(&mut slot, 1_005_000 + radar_route::IDLE_MS, &mut rp), "idle: closes and repaints");
    assert!(!slot.is_open());
    assert!(slot.radar.is_none(), "the frame pool is dropped with the surface");

    // --- the × control ----------------------------------------------------
    assert!(radar_route::open_at(&mut slot, VP, "balanced", true, 2_000_000, &mut rp));
    let (cx, cy) = button_center(&slot, "radarclose");
    assert!(radar_route::tap(&mut slot, cx, cy, 2_000_100, &mut rp));
    assert!(!slot.is_open());
    assert!(slot.radar.is_none());
    radar::use_port(None);
}

/// Multi-frame play over the SERVER'S real `frames` shape: each item carries
/// RainViewer's `host`/`path`, and the kiosk's tile request is the server's own
/// `t`-addressed keyless proxy query for that frame. Two frames keep the
/// prefetch window at one frame, so every request in the sequence is asserted.
#[test]
fn radar_multi_frame_play_real_frames_shape() {
    let _g = lock();
    let stub = Stub::start(Some(status_rv(&[1764000000, 1764000300])));
    radar::use_port(Some(stub.port));
    let mut rp = replay();
    let mut slot = OverlaySlot::new();
    assert!(radar_route::open_at(&mut slot, VP, "balanced", true, 3_000_000, &mut rp));

    let run = slot.radar.as_ref().expect("run");
    assert_eq!(run.frames.len(), 2, "both indexed frames are selectable");
    assert_eq!(run.frames[0].host, RV_HOST);
    assert_eq!(run.frames[0].path, "/v2/radar/1764000000");
    assert_eq!(run.frames[1].path, "/v2/radar/1764000300");
    assert_eq!(run.frame, 1, "opens on the newest frame");

    // The open reads status and nothing else; the workers then ask for the 3x3 base window and the
    // frame it shows (OT7/P1: the set is the witness, the workers claim slots concurrently).
    let mut p0 = stub.take_paths();
    assert_eq!(p0[0], "/api/radar/status", "the open reads status first");
    let mut now = 3_000_000;
    drive_to_picture(&mut slot, &mut rp, &mut now);
    let mut got: Vec<String> = p0.drain(1..).collect();
    got.extend(stub.take_paths());
    let mut want: Vec<String> = base_paths();
    want.extend(frame_paths("rainviewer", 1764000300));
    got.sort();
    want.sort();
    assert_eq!(got, want, "the open asks for its own base window + the frame it shows");
    assert!(!got.iter().any(|p| p.contains("t=1764000000")), "the neighbour is not on the open path");
    // OT7 (P4): the one older frame is preloaded 400 ms after the open paint, as its own phase.
    assert!(!radar_route::tick(&mut slot, 3_000_000 + PREFETCH_DELAY_MS, &mut rp), "the preload shows nothing new");
    let mut pre = stub.take_paths();
    pre.sort();
    let mut want_pre = frame_paths("rainviewer", 1764000000);
    want_pre.sort();
    assert_eq!(pre, want_pre, "the deferred neighbour frame");

    // PLAY cycles 1 → 0 → 1 with no further requests: both frames are in the tile cache.
    let tp = 3_000_000 + PREFETCH_DELAY_MS + 1;
    let (px, py) = play_center(&slot);
    assert!(radar_route::tap(&mut slot, px, py, tp, &mut rp));
    let mut t = tp;
    assert!(drive_to_frame(&mut slot, &mut rp, &mut t, 0, 2_000), "play's first step lands on frame 0");
    assert!(stub.take_paths().is_empty(), "a prefetched frame needs no request");
    assert!(drive_to_frame(&mut slot, &mut rp, &mut t, 1, 2_000), "and back to frame 1");
    assert!(stub.take_paths().is_empty(), "wraps modulo two frames");
    // The stamp of each frame is 1.5.26's label, driven by the real `time`.
    assert!(!slot.radar.as_ref().unwrap().stamp(t).contains("Latest available"));
    radar::use_port(None);
    drop(slot);
}

#[test]
fn radar_error_path() {
    let _g = lock();
    let stub = Stub::start(None); // /api/radar/status → 500
    radar::use_port(Some(stub.port));
    let mut rp = replay();
    let mut slot = OverlaySlot::new();
    assert!(radar_route::open_at(&mut slot, VP, "balanced", true, 0, &mut rp), "the overlay still opens");
    let run = slot.radar.as_ref().expect("run");
    assert!(run.error.starts_with("Radar unavailable \u{2014}"), "error pill text: {}", run.error);
    assert!(!run.busy, "the busy pill is cleared");
    // The error pill is painted (its owner key is in the display list).
    let has_pill = slot.active().unwrap().items().iter().any(|i| i.owner.as_deref().is_some_and(|o| o.ends_with("div#radarerror[0]")));
    assert!(has_pill, "the error pill paints");
    radar::use_port(None);
    drop(stub);
}

/// The centre of a `button#<id>` box, read off the run's hit table (screen px).
fn button_center(slot: &OverlaySlot, id: &str) -> (f64, f64) {
    let run = slot.radar.as_ref().unwrap();
    let key = match id {
        "radarclose" => dashgo_kiosk::scene_build::radar::RadarHit::Close,
        "radarplay" => dashgo_kiosk::scene_build::radar::RadarHit::Play,
        "radarnext" => dashgo_kiosk::scene_build::radar::RadarHit::Next,
        "radarprev" => dashgo_kiosk::scene_build::radar::RadarHit::Prev,
        "radarnow" => dashgo_kiosk::scene_build::radar::RadarHit::Now,
        _ => panic!("no such control"),
    };
    let r = run.hits.iter().find(|(h, _)| *h == key).map(|(_, r)| *r).expect("control painted");
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

/// Drive the loop in its own 20 ms build poll until `frame` is `want` and its transition settled.
fn drive_to_frame(slot: &mut OverlaySlot, rp: &mut Replay, now: &mut i64, want: usize, within_ms: i64) -> bool {
    let cap = *now + within_ms;
    while *now < cap {
        *now += 20;
        radar_route::tick(slot, *now, rp);
        if slot.radar.as_ref().is_some_and(|r| r.frame == want && r.fade.is_none()) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    false
}

fn play_center(slot: &OverlaySlot) -> (f64, f64) { button_center(slot, "radarplay") }
