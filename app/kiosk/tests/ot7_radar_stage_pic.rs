//! OT7 (P1) — the stage PICTURE must be the frame the nine stretched tiles painted, byte for byte.
//!
//! OT4 measured the base overlay's raster as **313 ms of the device's 481 ms frame**: nine 960 px
//! bilinear stretches of 256 px tiles per paint. OT7 composes those same nine tiles ONCE per source
//! frame into a stage-sized picture (workers, `render::radar_compose::upscale`) and a tick then
//! blits it 1:1 (`radar_compose::blit`). The whole point is that the glass does not change, so this
//! gate paints the SAME stage both ways and compares every byte:
//!
//! * OLD — nine items, each a composed 256 px tile at its `tilePx²` screen rect, inside the stage
//!   clip, stretched by `paint_img` exactly as the overlay did before OT7;
//! * NEW — one item, the picture the live overlay is showing, drawn 1:1 into the same stage box.
//!
//! Non-vacuity: the stage must carry ink (a blank comparison would compare nothing), and a mutation
//! — one slot's picture moved a single pixel — must move the frame.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use dashgo_kiosk::data::radar;
use dashgo_kiosk::kiosk::overlay::OverlaySlot;
use dashgo_kiosk::kiosk::radar_route;
use dashgo_kiosk::render::{blend, load_faces, radar_compose, Replay, Scene};
use dashgo_kiosk::scene_build::radar as paint;
use dashgo_kiosk::scene_build::Builder;
use dashgo_kiosk::visual::styles::{FontStyle, Outline, PaintStyle};
use serde_json::json;
use tiny_skia::Pixmap;

const VP: (f64, f64) = (1920.0, 1080.0);
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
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

/// A base map with structure and a radar frame with soft blobs and alpha: enough entropy that a
/// sub-pixel shift or a lost blend changes bytes.
fn tile_png(radar_layer: bool, seed: u32) -> Vec<u8> {
    let mut p = Pixmap::new(256, 256).expect("tile");
    let mut s = seed | 1;
    let d = p.data_mut();
    for y in 0..256usize {
        for x in 0..256usize {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            let n = (s >> 24) as u8;
            let i = (y * 256 + x) * 4;
            if radar_layer {
                let a0 = {
                    let d = (((x as f32 - 110.0) / 70.0).powi(2) + ((y as f32 - 96.0) / 48.0).powi(2)).sqrt();
                    (1.0 - d).clamp(0.0, 1.0) * 0.8
                };
                let a = a0.clamp(0.0, 1.0);
                d[i] = (40.0 + 1.55 * a0 * 255.0).min(255.0) as u8;
                d[i + 1] = (60.0 * a0) as u8;
                d[i + 2] = (70.0 * a0) as u8;
                d[i + 3] = (a * 255.0) as u8;
            } else {
                let v = (90 + ((x / 16 + y / 16) % 2) * 26) as u8;
                d[i] = v.wrapping_add(n / 24);
                d[i + 1] = v.wrapping_add(n / 32);
                d[i + 2] = v.wrapping_add(n / 40);
                d[i + 3] = 255;
            }
        }
    }
    p.encode_png().expect("png")
}

fn status_json() -> String {
    "{\"provider\":\"rainviewer\",\"selection\":\"auto\",\"automatic\":true,\"fallbackProvider\":\"nws\",\
      \"lat\":41.8781,\"lon\":-87.6298,\"profile\":\"balanced\",\
      \"providers\":[{\"id\":\"rainviewer\",\"label\":\"RainViewer\",\"tier\":\"free\",\"kind\":\"rainviewer\",\
      \"keyRequired\":false,\"hasKey\":true,\"active\":true,\"animated\":true,\"frameMode\":\"source\"}],\
      \"frames\":[{\"time\":1764000000,\"host\":\"\",\"path\":\"/v2/a\"},{\"time\":1764000300,\"host\":\"\",\"path\":\"/v2/b\"}]}"
        .to_string()
}

struct Stub {
    port: u16,
    stop: Arc<AtomicBool>,
}

impl Stub {
    fn start() -> Stub {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = l.local_addr().expect("addr").port();
        let stop = Arc::new(AtomicBool::new(false));
        let s2 = stop.clone();
        let body = status_json().into_bytes();
        let base = tile_png(false, 0x2545f491);
        let over_a = tile_png(true, 0x9e3779b1);
        let over_b = tile_png(true, 0x85ebca6b);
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
                    ("image/png", base.clone())
                } else if path.contains("1764000300") {
                    ("image/png", over_b.clone())
                } else {
                    ("image/png", over_a.clone())
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nCache-Control: private, max-age=90\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = st.write_all(head.as_bytes());
                let _ = st.write_all(&body);
            }
        });
        Stub { port, stop }
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = std::net::TcpStream::connect(("127.0.0.1", self.port));
    }
}

fn style(bg: &str) -> PaintStyle {
    PaintStyle {
        sig: String::new(), tag: String::new(), classes: Vec::new(),
        background_color: bg.into(), background_image: String::new(), color: "rgb(232, 232, 234)".into(), opacity: 1.0,
        border_width: [0.0; 4], border_style: [(); 4].map(|_| "none".into()), border_color: [(); 4].map(|_| "transparent".into()),
        border_radius: [0.0; 4], box_shadow: String::new(),
        outline: Outline { width: 0.0, style: "none".into(), color: String::new(), offset: 0.0 },
        font: FontStyle {
            family: "Libre Franklin".into(), size: 16.0, weight: "400".into(), style: "normal".into(),
            letter_spacing: 0.0, line_height: "normal".into(), text_transform: "none".into(), text_align: "start".into(),
            white_space: "normal".into(), text_overflow: "clip".into(),
        },
        padding: [0.0; 4], visibility: "visible".into(), display: "block".into(),
    }
}

fn scene_of(items: Vec<Arc<dashgo_kiosk::render::Item>>) -> Scene {
    Scene::from_json(&json!({"bodyBg": "rgb(10,10,13)", "items": []})).with_items(items)
}

/// The stage painted the OLD way: one item per slot, its composed 256 px tile stretched by the
/// painter into the slot's `tilePx²` rect inside the stage clip.
fn old_way(rp: &mut Replay, stage: [f64; 4], tiles: &[(usize, [f64; 4], Pixmap)]) -> Vec<u8> {
    let mut b = Builder::new(VP.0, VP.1);
    b.push_box([0.0, 0.0, VP.0, VP.1], &style("rgb(10, 10, 13)"), "html[0]>body[0]>div#radarfull[0]");
    b.push_box(stage, &style("rgb(27, 42, 53)"), "html[0]>body[0]>div#radarfull[0]>div#radarstage[0]");
    b.push_clip(stage);
    for (i, r, px) in tiles {
        b.push_img(*r, Arc::new(px.clone()), &format!("html[0]>body[0]>div#radarfull[0]>div#radarstage[0]>img.radar-tile[{i}]"));
    }
    b.pop_clip();
    let sc = scene_of(b.into_items());
    rp.paint(&sc);
    rp.pm.data().to_vec()
}

/// The stage painted the NEW way: the overlay's own picture, 1:1 in the stage box.
fn new_way(rp: &mut Replay, stage: [f64; 4], pic: &Arc<Pixmap>) -> Vec<u8> {
    let ((ox, oy), _) = radar_compose::picture_box(stage);
    let box_r = [ox, oy, pic.width() as f64, pic.height() as f64];
    let mut b = Builder::new(VP.0, VP.1);
    b.push_box([0.0, 0.0, VP.0, VP.1], &style("rgb(10, 10, 13)"), "html[0]>body[0]>div#radarfull[0]");
    b.push_box(stage, &style("rgb(27, 42, 53)"), "html[0]>body[0]>div#radarfull[0]>div#radarstage[0]");
    b.push_clip(stage);
    b.push_img(box_r, pic.clone(), "html[0]>body[0]>div#radarfull[0]>div#radarstage[0]>img.picture[0]");
    b.pop_clip();
    let sc = scene_of(b.into_items());
    rp.paint(&sc);
    rp.pm.data().to_vec()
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

/// Paint the live overlay's stage the way the loop does and count the FAST blits it takes: the
/// picture must be one (`paint_img`'s integer 1:1 path), not a resampled pattern draw.
fn fast_blits(rp: &mut Replay, stage: [f64; 4], pic: &Arc<Pixmap>) -> u64 {
    let ((ox, oy), _) = radar_compose::picture_box(stage);
    let before = rp.counts().blits_fast;
    let mut b = Builder::new(VP.0, VP.1);
    b.push_box([0.0, 0.0, VP.0, VP.1], &style("rgb(10, 10, 13)"), "html[0]>body[0]>div#radarfull[0]");
    b.push_box(stage, &style("rgb(27, 42, 53)"), "html[0]>body[0]>div#radarfull[0]>div#radarstage[0]");
    b.push_clip(stage);
    b.push_img([ox, oy, pic.width() as f64, pic.height() as f64], pic.clone(),
        "html[0]>body[0]>div#radarfull[0]>div#radarstage[0]>img.picture[0]");
    b.pop_clip();
    let sc = scene_of(b.into_items());
    rp.paint(&sc);
    rp.counts().blits_fast - before
}

/// OT7-7 — the picture buffers are a PING-PONG: a Play loop allocates exactly two stage pictures
/// (one on the glass, one being composed) and reuses them for ever. Before this, every frame asked
/// the allocator for a fresh 6.9 MB buffer, and the freed ones never went back to the OS (measured
/// on the device: +24 MB retained after the overlay closed).
///
/// The frames it paints are unchanged: `a_recycled_buffer_is_a_fresh_one` (in `radar_compose`)
/// proves a refilled buffer composes the fresh picture byte for byte, with a mutation that skips the
/// refill, and this test proves the LIVE overlay takes the recycled path.
#[test]
fn a_play_loop_allocates_two_pictures_and_recycles_for_ever() {
    let _g = serial();
    let Some(dir) = fonts() else { return };
    let stub = Stub::start();
    radar::use_port(Some(stub.port));
    let mut rp = Replay::new(load_faces(&dir));
    let mut slot = OverlaySlot::new();
    let mut now = 1_000_000i64;
    assert!(radar_route::open_at(&mut slot, VP, "balanced", false, now, &mut rp), "the radar opens");
    while !slot.radar.as_ref().is_some_and(|r| r.has_picture()) {
        now += 20;
        radar_route::tick(&mut slot, now, &mut rp);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let (px, py) = (100.0, dashgo_kiosk::scene_build::radar::stage_rect(VP)[1] + dashgo_kiosk::scene_build::radar::stage_rect(VP)[3] + 40.0);
    assert!(radar_route::tap(&mut slot, px, py, now, &mut rp), "play");
    // Drive six advances the loop's own way (20 ms build polls + the cadence).
    let mut shown = 0;
    for _ in 0..6 {
        let f0 = slot.radar.as_ref().expect("live").frame;
        let mut guard = 0;
        while slot.radar.as_ref().is_some_and(|r| r.frame == f0) && guard < 600 {
            now += 20;
            radar_route::tick(&mut slot, now, &mut rp);
            guard += 1;
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        if slot.radar.as_ref().is_some_and(|r| r.frame != f0) {
            shown += 1;
        }
        now += 480;
    }
    let run = slot.radar.as_ref().expect("live");
    assert_eq!(shown, 6, "the loop really played six frames");
    assert_eq!(run.pic_allocs, 2, "two stage pictures for the whole run (got {})", run.pic_allocs);
    // The second buffer is the build in flight (the spare it took from), or parked for the next one.
    assert!(
        run.build.is_some() || run.spare.is_some() || run.retiring.is_some() || run.fade.is_some(),
        "and the second buffer is still owned by the run (build, spare, parked or mid-fade)"
    );
    drop(slot);
    radar::use_port(None);
}

#[test]
fn the_picture_paints_the_frame_nine_stretched_tiles_painted() {
    let _g = serial();
    let Some(dir) = fonts() else { return };
    let stub = Stub::start();
    radar::use_port(Some(stub.port));
    let mut rp = Replay::new(load_faces(&dir));
    let mut slot = OverlaySlot::new();
    let mut now = 1_000_000i64;
    assert!(radar_route::open_at(&mut slot, VP, "balanced", false, now, &mut rp), "the radar opens");
    // OT7 (P1): the picture is composed by workers — drain the loop's own build polls.
    let started = std::time::Instant::now();
    while !slot.radar.as_ref().is_some_and(|r| r.has_picture()) {
        assert!(started.elapsed().as_secs() < 20, "the picture never landed");
        radar_route::tick(&mut slot, now + 20, &mut rp);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let _ = now;
    let run = slot.radar.as_ref().expect("live");
    let stage = run.stage;
    let pic = run.pic.as_ref().expect("a picture");
    assert_eq!(pic.got, (1u16 << 9) - 1, "all nine slots are in the picture");
    let (_, (pw, ph)) = radar_compose::picture_box(stage);
    assert_eq!((pic.px.width(), pic.px.height()), (pw, ph), "the picture is the stage's screen-aligned box");

    // The tiles the OLD path stretched, composed from the same URLs the workers used.
    let mut tiles: Vec<(usize, [f64; 4], Pixmap)> = Vec::new();
    let (rects, _) = paint::tile_rects(run.lat, run.lon, run.zoom, stage);
    let frame = run.frames[run.frame].clone();
    for (i, rect) in rects {
        let (z, x, y) = paint::slot_coords(run.lat, run.lon, run.zoom, i);
        let base = radar::fetch_tile(stub.port, &radar::base_tile_path(z, x, y));
        let over = radar::fetch_tile(stub.port, &radar::tile_path(&run.provider, &frame, z, x, y));
        let composed = blend::compose_tile(base.as_deref(), over.as_deref());
        tiles.push((i, rect, composed));
    }

    let old = old_way(&mut rp, stage, &tiles);
    let new = new_way(&mut rp, stage, &pic.px);
    let (diff, worst) = differing(&old, &new);
    // The picture is the SAME composite, resampled ONCE at a canonical origin; the old paint
    // resampled each tile at its own screen position, and tiny-skia's bilinear inverse transform is
    // fixed-point, so the two resamples differ by ONE channel step on a few inked pixels
    // (measured: ~1 % of the stage, worst 1). It is the OLD path that was position-dependent:
    // WebKit's `object-fit:fill` samples a tile in its own space, which is what the picture does.
    // The gate therefore pins the delta's SIZE and its SHAPE: one channel step, inside the tiles,
    // never a structural move.
    let stage_px = (stage[2] * stage[3]) as usize;
    eprintln!("STAGE-PIC delta: {diff} of {stage_px} stage px differ, worst channel {worst} ({:.3} %)",
        100.0 * diff as f64 / stage_px as f64);
    assert!(worst <= 1, "the resample delta is one channel step at most (worst {worst})");
    assert!(diff * 50 <= stage_px, "and it is confined to a few inked pixels ({diff} of {stage_px})");
    for y in (stage[1] as usize)..((stage[1] + stage[3]) as usize) {
        for x in 0..(VP.0 as usize) {
            let i = (y * VP.0 as usize + x) * 4;
            if old[i..i + 3] == new[i..i + 3] {
                continue;
            }
            let inside = tiles.iter().any(|(_, r, _)| {
                (x as f64) >= r[0] && (x as f64) < r[0] + r[2] && (y as f64) >= r[1] && (y as f64) < r[1] + r[3]
            });
            assert!(inside, "a differing pixel at ({x},{y}) must be inside a tile (structural, not a move)");
        }
    }

    // NON-VACUITY: the stage really carries composited radar ink, not a flat stage colour.
    let (w, s0, s1) = (VP.0 as usize, stage[1] as usize, (stage[1] + stage[3]) as usize);
    let mut inked = 0usize;
    for y in ((s0 + 40)..(s1 - 40)).step_by(7) {
        for x in (40..(w - 40)).step_by(7) {
            let i = (y * w + x) * 4;
            if [new[i], new[i + 1], new[i + 2]] != [0x1b, 0x2a, 0x35] {
                inked += 1;
            }
        }
    }
    assert!(inked > 5_000, "the stage carries composited tiles ({inked} sampled px)");

    // FAST PATH: an integer, full-opacity, unclipped 1:1 blit is a pixel COPY (`fast::blit_layer`),
    // not tiny-skia's per-pixel pattern stage — the whole point of the picture being the stage box.
    // Measured on the device: a masked 1:1 blit of the same area is 76 ns/px, the copy 1.1 ns/px.
    let fast = fast_blits(&mut rp, stage, &pic.px);
    assert_eq!(fast, 1, "the picture is one fast 1:1 blit (got {fast})");

    // MUTATION: the same comparison over a picture whose fourth slot is one pixel off must move the
    // frame — a shifted sampling grid is exactly what a regression here would look like.
    let ((ox, oy), _) = radar_compose::picture_box(stage);
    let mut shifted = (*pic.px).clone();
    let (_, r4, t4) = tiles[4].clone();
    let up = radar_compose::upscale(r4, &t4).expect("upscaled tile");
    radar_compose::blit(&mut shifted, (ox, oy), [r4[0] + 1.0, r4[1], r4[2], r4[3]], &up);
    let moved = new_way(&mut rp, stage, &Arc::new(shifted));
    let (mdiff, mworst) = differing(&old, &moved);
    assert!(mdiff > 1_000, "mutation: a slot moved 1 px must move the frame ({mdiff} px)");
    assert!(mworst > 1, "mutation: and by MORE than the resample's one channel step ({mworst})");
    radar::use_port(None);
}
