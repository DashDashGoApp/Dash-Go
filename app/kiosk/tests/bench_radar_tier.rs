//! OT4-2 — the RADAR tier bench: what the BASE (Balanced) radar costs, next to Lite.
//!
//! Both arms drive the REAL overlay (`kiosk::radar_route::{open_at, tap, tick, stage_rect}`) against
//! a loopback stub that serves `/api/radar/status` plus PNG tiles, and paint through the loop's own
//! per-frame call sequence (`kiosk::surfpaint::step_paint`) with the present swizzle
//! (`x11::swizzle_rect`, the CPU half of `shm_put_image`). Nothing touches the internet, the
//! device's server, or an X display.
//!
//! Built as a release TEST BINARY, skipped unless `DASHGO_BENCH=1`:
//!   DASHGO_BENCH=1 DASHGO_KIOSK_FONTS=<fonts> cargo test --release --test bench_radar_tier -- --ignored --nocapture
//!
//! Env: DASHGO_BENCH=1 (required), DASHGO_KIOSK_FONTS (required), DASHGO_RADAR_BENCH_VP (default
//! `1920x1080`), DASHGO_RADAR_BENCH_ROUNDS (default 3), DASHGO_RADAR_BENCH_TICKS (default 6),
//! DASHGO_RADAR_BENCH_FRAMES (default 13: the device's `radarHistoryMode=extended` timeline),
//! DASHGO_RADAR_BENCH_ARM (`balanced`|`lite`, default: both interleaved).
//!
//! Timed units: `open` (open_at returns), `first` (a picture is on screen), `tick` (the overlay's
//! own per-frame work: tile decode + composite for base, adoption for lite), `compose`
//! (`compose_over`), `raster` (`step_paint`), `present` (swizzle of every damaged row), and `frame`
//! = tick+compose+raster+present (one animated frame, end to end).
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use dashgo_kiosk::data::{radar, radar_tiles};
use dashgo_kiosk::kiosk::layers::Layers;
use dashgo_kiosk::kiosk::overlay::{compose_over, OverlaySlot};
use dashgo_kiosk::kiosk::radar_route;
use dashgo_kiosk::kiosk::surfpaint;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use serde_json::json;
use tiny_skia::Pixmap;

// ---- the stub server -------------------------------------------------------------------------
/// `/api/radar/status` with `frames` RainViewer-derived source frames (`radar_frames.go` shape).
fn status_json(frames: usize) -> String {
    let mut f = Vec::new();
    for i in 0..frames {
        // 5-minute cadence, newest last, exactly what the server emits.
        f.push(format!("{{\"time\":{},\"host\":\"\",\"path\":\"/v2/x\"}}", 1_764_000_000 + 300 * i as i64));
    }
    format!(
        "{{\"provider\":\"rainviewer\",\"selection\":\"auto\",\"automatic\":true,\"fallbackProvider\":\"nws\",\
          \"lat\":41.8781,\"lon\":-87.6298,\"profile\":\"balanced\",\
          \"providers\":[{{\"id\":\"rainviewer\",\"label\":\"RainViewer\",\"tier\":\"free · no key · global · observed history\",\
          \"kind\":\"rainviewer\",\"keyRequired\":false,\"hasKey\":true,\"active\":true,\"animated\":true,\"frameMode\":\"source\"}}],\
          \"frames\":[{}]}}",
        f.join(",")
    )
}

/// A 256 px PNG with the entropy of real imagery: an opaque map-ish base and a soft radar blob
/// (alpha outside the blobs, like RainViewer's tiles).
fn tile_png(radar_layer: bool) -> Vec<u8> {
    let mut p = Pixmap::new(256, 256).unwrap();
    let mut s: u32 = if radar_layer { 0x9e3779b1 } else { 0x2545f491 };
    let d = p.data_mut();
    for y in 0..256usize {
        for x in 0..256usize {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            let n = (s >> 24) as u8;
            let i = (y * 256 + x) * 4;
            if radar_layer {
                // Two soft blobs, transparent elsewhere (a real radar frame).
                let a0 = {
                    let (cx, cy) = (110.0f32, 96.0f32);
                    let d = (((x as f32 - cx) / 70.0).powi(2) + ((y as f32 - cy) / 48.0).powi(2)).sqrt();
                    (1.0 - d).clamp(0.0, 1.0) * 0.8
                };
                let a1 = {
                    let (cx, cy) = (170.0f32, 170.0f32);
                    let d = (((x as f32 - cx) / 42.0).powi(2) + ((y as f32 - cy) / 60.0).powi(2)).sqrt();
                    (1.0 - d).clamp(0.0, 1.0) * 0.55
                };
                let a = (a0 + a1).clamp(0.0, 1.0);
                let (r, g, b) = ((40.0 + 1.55 * a0 * 255.0).min(255.0), (200.0 * a1).clamp(0.0, 255.0), (70.0 * a0).clamp(0.0, 255.0));
                d[i] = r as u8;
                d[i + 1] = g as u8;
                d[i + 2] = b as u8;
                d[i + 3] = (a * 255.0) as u8;
            } else {
                let v = (90 + ((x / 16 + y / 16) % 2) * 26) as u8;
                d[i] = v.wrapping_add(n / 24);
                d[i + 1] = v.wrapping_add(n / 32);
                d[i + 2] = v.wrapping_add(n / 20);
                d[i + 3] = 255;
            }
        }
    }
    p.encode_png().unwrap()
}

struct Stub {
    port: u16,
    hits: Arc<AtomicUsize>,
    bytes: usize,
    stop: Arc<AtomicBool>,
}

impl Stub {
    fn start(frames: usize) -> Stub {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let hits = Arc::new(AtomicUsize::new(0));
        let body = status_json(frames).into_bytes();
        let base = tile_png(false);
        let over = tile_png(true);
        let (b2, o2) = (base.clone(), over.clone());
        let (s2, h2) = (stop.clone(), hits.clone());
        std::thread::spawn(move || {
            for stream in l.incoming() {
                if s2.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(mut st) = stream else { continue };
                let mut buf = [0u8; 8192];
                let n = st.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                h2.fetch_add(1, Ordering::Relaxed);
                let (ctype, body): (&str, &[u8]) = if path.starts_with("/api/radar/status") {
                    ("application/json", &body)
                } else if path.starts_with("/api/map/tile") {
                    ("image/png", &b2)
                } else {
                    ("image/png", &o2)
                };
                // `Cache-Control: private, max-age=90` — the server's tile header (`radar_tile.go:212`).
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nCache-Control: private, max-age=90\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = st.write_all(head.as_bytes());
                let _ = st.write_all(body);
            }
        });
        Stub { port, hits, bytes: over.len(), stop }
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = std::net::TcpStream::connect(("127.0.0.1", self.port));
    }
}

// ---- process counters ------------------------------------------------------------------------
fn proc_kb(key: &str) -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    for line in s.lines() {
        if let Some(rest) = line.strip_prefix(key) {
            return rest.split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0);
        }
    }
    0
}

/// `utime + stime` of this process in ms (tick 100 Hz on both hosts).
fn cpu_ms() -> f64 {
    let s = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let Some(tail) = s.rsplit_once(')').map(|(_, t)| t) else { return 0.0 };
    let f: Vec<&str> = tail.split_whitespace().collect();
    let ut: f64 = f.get(11).and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let st: f64 = f.get(12).and_then(|v| v.parse().ok()).unwrap_or(0.0);
    (ut + st) * 10.0
}

fn epoch_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn pct(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() { return f64::NAN }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[(((v.len() as f64 - 1.0) * p).round() as usize).min(v.len() - 1)]
}

// ---- one round of one arm --------------------------------------------------------------------
#[derive(Default, Clone)]
struct Round {
    open_ms: f64,
    first_ms: f64,
    reqs_open: usize,
    frames_resident: usize,
    resident_kb: u64,
    cache_before_kb: usize,
    cache_after_kb: usize,
    lite_frames: usize,
    lite_kb: u64,
    tick: Vec<f64>,
    compose: Vec<f64>,
    raster: Vec<f64>,
    present: Vec<f64>,
    frame: Vec<f64>,
    cpu_ms: f64,
    wall_ms: f64,
    rss_delta_kb: i64,
    hwm_kb: u64,
    ticks_advanced: usize,
    http_hits: usize,
    /// Open → the FIRST strip on the glass (the progressive first picture, OT7-6).
    first_strip_ms: f64,
    /// Cadence tick → the new picture on the glass (the workers' prep + the fade's first step).
    advance: Vec<f64>,
    /// The pictures the radar holds (one on the glass + one being assembled).
    pic_kb: u64,
    interval_ms: f64,
    start: u64,
}

/// Per-stage numbers for the BASE arm, from the same public pieces `radar_route::paint` calls:
/// one frame's tile decode (`data::radar::fetch_tile`), the screen-blend composite
/// (`render::blend::compose_tile`), the overlay's scene build (`scene_build::radar::build`) and one
/// 256 px tile's own PNG decode alone (no HTTP), which is the part a cache budget can remove.
fn stages_base(vp: (f64, f64), rp: &mut Replay, lon_lat: (f64, f64), zoom: i64, frames: usize) {
    use dashgo_kiosk::scene_build::radar as paint;
    let (lat, lon) = lon_lat;
    let stage = paint::stage_rect(vp);
    let port = radar::port().unwrap();
    let frame = radar::Frame { time: 1_764_003_600, host: String::new(), path: "/v2/x".into() };
    // decode-only: one fetched body, re-decoded with no request in the way.
    let png = radar::fetch_tile(port, &radar::tile_path("rainviewer", &frame, 6, 11, 23))
        .map(|p| p.encode_png().unwrap())
        .unwrap_or_default();
    let mut d = Vec::new();
    for _ in 0..9 {
        let t = Instant::now();
        let _ = Pixmap::decode_png(&png);
        d.push(t.elapsed().as_secs_f64() * 1e3);
    }
    let rects = paint::tile_rects(lat, lon, zoom, stage).0;
    let mut f = Vec::new();
    let mut tiles: Vec<([f64; 4], Arc<Pixmap>)> = Vec::new();
    for i in 0..9 {
        let (z, x, y) = paint::slot_coords(lat, lon, zoom, i);
        let t = Instant::now();
        let over = radar::fetch_tile(port, &radar::tile_path("rainviewer", &frame, z, x, y));
        f.push(t.elapsed().as_secs_f64() * 1e3);
        if let Some(o) = over { tiles.push((rects[i].1, o)); }
    }
    let base = radar::fetch_tile(port, &radar::base_tile_path(zoom, 11, 23));
    let mut c = Vec::new();
    let mut composed = Vec::new();
    for (r, o) in &tiles {
        let t = Instant::now();
        let px = dashgo_kiosk::render::blend::compose_tile(base.as_deref(), Some(o));
        c.push(t.elapsed().as_secs_f64() * 1e3);
        composed.push((*r, Arc::new(px)));
    }
    // OT7 (P1): the stage picture — nine tiles upscaled into their own bitmaps and blitted into one
    // stage-sized composite, exactly as the workers do it.
    let ((ox, oy), (pw, ph)) = dashgo_kiosk::render::radar_compose::picture_box(stage);
    let mut picture = dashgo_kiosk::render::radar_compose::blank(pw, ph).expect("picture");
    let t = Instant::now();
    for (r, img) in &composed {
        if let Some(up) = dashgo_kiosk::render::radar_compose::upscale(*r, img) {
            dashgo_kiosk::render::radar_compose::blit(&mut picture, (ox, oy), *r, &up);
        }
    }
    let compose_picture_ms = t.elapsed().as_secs_f64() * 1e3;
    // Where the picture's own cost sits: a full-tile upscale vs the VISIBLE strip of the same slot
    // (OT7-5 renders only what the stage shows), and the 1:1 blit into the picture.
    let mut full: Vec<f64> = Vec::new();
    let mut strip: Vec<f64> = Vec::new();
    let mut blits: Vec<f64> = Vec::new();
    let (_, (pw, ph)) = dashgo_kiosk::render::radar_compose::picture_box(stage);
    let mut scratch = dashgo_kiosk::render::radar_compose::blank(pw, ph).expect("picture");
    let (plan, tile_px) = paint::tile_rects(41.8781, -87.6298, 6, stage);
    let step = dashgo_kiosk::render::radar_compose::tile_step(tile_px);
    let mut strips = 0usize;
    for (i, rect) in &plan {
        let Some((_, img)) = composed.iter().find(|(r, _)| r == rect) else { continue };
        let t = Instant::now();
        let up = dashgo_kiosk::render::radar_compose::upscale(*rect, img).expect("tile");
        full.push(t.elapsed().as_secs_f64() * 1e3);
        if let Some(vis) = dashgo_kiosk::render::radar_compose::visible_tile(*rect, stage, step) {
            strips += 1;
            let t = Instant::now();
            let local = (vis[0] - rect[0], vis[1] - rect[1]);
            let part = dashgo_kiosk::render::radar_compose::upscale_part(local, (vis[2] as u32, vis[3] as u32), *rect, img).expect("strip");
            strip.push(t.elapsed().as_secs_f64() * 1e3);
            let t = Instant::now();
            dashgo_kiosk::render::radar_compose::blit(&mut scratch, (ox, oy), vis, &part);
            blits.push(t.elapsed().as_secs_f64() * 1e3);
        }
        let _ = i;
        drop(up);
    }
    println!(
        "RADAR-STAGE ot7 picture_compose_ms={compose_picture_ms:.2} full_upscale_p50={:.2} strip_upscale_p50={:.2} blit_p50={:.2} strips={strips}/9",
        pct(&mut full, 0.5), pct(&mut strip, 0.5), pct(&mut blits, 0.5)
    );
    let p = paint::RadarPaint {
        vp, title: "Weather radar", provider: "RainViewer · free", attribution: "Base map © OpenStreetMap contributors · RainViewer",
        stamp: "12:00 · 3 min ago", busy: false, error: "", lite: false, pics: vec![(Arc::new(picture), [ox, oy, pw as f64, ph as f64], 1.0)],
        frames, frame: frames - 1, playing: true, can_animate: true, zoom_label: None,
    };
    let mut b = Vec::new();
    for _ in 0..9 {
        let t = Instant::now();
        let out = paint::build(&p, rp);
        b.push(t.elapsed().as_secs_f64() * 1e3);
        assert!(!out.items.is_empty());
    }
    println!(
        "RADAR-STAGE base decode_png_only_p50={:.2} fetch_decode_p50={:.2} compose_p50={:.2} scene_build_p50={:.2} (stage {}x{} tile_px={:.0})",
        pct(&mut d, 0.5), pct(&mut f, 0.5), pct(&mut c, 0.5), pct(&mut b, 0.5),
        stage[2], stage[3], paint::tile_rects(lat, lon, zoom, stage).1
    );
    raster_split(vp, rp, &p, &composed, stage);
}

/// A flat opaque box style, constructed here so the proxy scene needs nothing from the builder.
fn flat_style() -> dashgo_kiosk::visual::styles::PaintStyle {
    use dashgo_kiosk::visual::styles::{FontStyle, Outline, PaintStyle};
    PaintStyle {
        sig: String::new(), tag: String::new(), classes: Vec::new(),
        background_color: "rgb(27, 42, 53)".into(), background_image: String::new(),
        color: "rgb(232, 232, 234)".into(), opacity: 1.0,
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

/// Where the raster goes: the whole overlay, the same overlay WITHOUT its nine tile images, and a
/// proxy for a clip-aware draw (each tile pushed at its VISIBLE intersection instead of at its full
/// `tile_px²` box). The proxy's pixels are not identical — it is the cost ceiling of that idea,
/// and the pixel delta is printed next to it so the look cost is not a guess.
fn raster_split(vp: (f64, f64), rp: &mut Replay, p: &dashgo_kiosk::scene_build::radar::RadarPaint<'_>, tiles: &[([f64; 4], Arc<Pixmap>)], stage: [f64; 4]) {
    use dashgo_kiosk::scene_build::{Builder, radar as paint};
    let dmg = [[stage[0] as i32, stage[1] as i32, (stage[0] + stage[2]) as i32, (stage[1] + stage[3]) as i32]];
    let scene_of = |items: Vec<Arc<dashgo_kiosk::render::Item>>| {
        Scene::from_json(&json!({"bodyBg": "rgb(10,10,13)", "items": []})).with_items(items)
    };
    let all = scene_of(paint::build(p, rp).items);
    let chrome = scene_of(paint::build(p, rp).items.iter().filter(|it| !it.owner.as_deref().unwrap_or("").contains("img.radar-tile")).cloned().collect());
    // The clipped proxy: the same stage box + clip, each tile at its visible intersection.
    let mut b2 = Builder::new(vp.0, vp.1);
    b2.push_box([stage[0], stage[1], stage[2], stage[3]], &flat_style(), "html[0]>body[0]>div#radarstage[0]");
    b2.push_clip([stage[0], stage[1], stage[2], stage[3]]);
    let mut clipped = 0.0f64;
    for (r, img) in tiles {
        let (x0, y0) = (r[0].max(stage[0]), r[1].max(stage[1]));
        let (x1, y1) = ((r[0] + r[2]).min(stage[0] + stage[2]), (r[1] + r[3]).min(stage[1] + stage[3]));
        if x1 <= x0 || y1 <= y0 { continue }
        clipped += (x1 - x0) * (y1 - y0);
        b2.push_img([x0, y0, x1 - x0, y1 - y0], img.clone(), "html[0]>body[0]>div#radarstage[0]>img.radar-tile.clipped[0]");
    }
    b2.pop_clip();
    let clip = scene_of(b2.into_items());

    let mut t_all = Vec::new();
    let mut t_chrome = Vec::new();
    let mut t_clip = Vec::new();
    for _ in 0..5 {
        let t = Instant::now();
        rp.repaint(&all, &dmg);
        t_all.push(t.elapsed().as_secs_f64() * 1e3);
        let t = Instant::now();
        rp.repaint(&chrome, &dmg);
        t_chrome.push(t.elapsed().as_secs_f64() * 1e3);
        let t = Instant::now();
        rp.repaint(&clip, &dmg);
        t_clip.push(t.elapsed().as_secs_f64() * 1e3);
    }
    // The look cost of the clipped draw, inside the stage: differing pixels and the worst channel.
    rp.paint(&all);
    let a = rp.pm.data().to_vec();
    rp.paint(&clip);
    let b = rp.pm.data();
    let (w, stride) = (rp.pm.width() as usize, rp.pm.width() as usize * 4);
    let (mut diff, mut worst, mut total) = (0usize, 0i32, 0usize);
    let (y0, y1) = (stage[1] as usize, ((stage[1] + stage[3]) as usize).min(rp.pm.height() as usize));
    for y in y0..y1 {
        for x in 0..w {
            let i = y * stride + x * 4;
            total += 1;
            let d = (0..3).map(|c| (a[i + c] as i32 - b[i + c] as i32).abs()).max().unwrap_or(0);
            if d > 0 { diff += 1; worst = worst.max(d); }
        }
    }
    drop(a);
    println!(
        "RADAR-STAGE raster_all_p50={:.2} raster_no_images_p50={:.2} raster_clipped_proxy_p50={:.2} clipped_px={:.2}Mp (of {:.2}Mp drawn) clip_diff_px_pct={:.3} clip_max_channel_delta={}",
        pct(&mut t_all, 0.5), pct(&mut t_chrome, 0.5), pct(&mut t_clip, 0.5),
        clipped / 1e6, (tiles.len() as f64) * (paint::tile_rects(41.8781, -87.6298, 6, stage).1).powi(2) / 1e6,
        100.0 * diff as f64 / total.max(1) as f64, worst
    );
}

fn env_num<T: std::str::FromStr>(k: &str, d: T) -> T {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

fn vp_of(s: &str) -> (f64, f64) {
    let (w, h) = s.split_once('x').unwrap_or(("1920", "1080"));
    (w.parse().unwrap_or(1920.0), h.parse().unwrap_or(1080.0))
}

fn base_scene() -> Scene {
    Scene::from_json(&json!({"bodyBg": "rgb(10,10,13)", "items": []}))
}

fn damage_of(slot: &OverlaySlot, vp: (f64, f64)) -> Vec<[i32; 4]> {
    match radar_route::stage_rect(slot) {
        Some(r) => {
            let d = [
                r[0].max(0.0) as i32,
                r[1].max(0.0) as i32,
                ((r[0] + r[2]) as i32).min(vp.0 as i32),
                ((r[1] + r[3]) as i32).min(vp.1 as i32),
            ];
            (d[2] > d[0] && d[3] > d[1]).then_some(d).into_iter().collect()
        }
        None => Vec::new(),
    }
}

/// The Play control's centre (`#radarplay`, 74 px wide, third column of `#radarbuttons`): prev is
/// 48 + 8 gap from `padding-left:12/14`, so Play spans [68, 142] at either bar padding.
fn play_centre(vp: (f64, f64)) -> (f64, f64) {
    let stage = dashgo_kiosk::scene_build::radar::stage_rect(vp);
    let controls_y = stage[1] + stage[3];
    let x = if vp.0 <= 640.0 { vp.0 / 2.0 - 20.0 } else { 100.0 };
    (x, controls_y + 40.0)
}

struct Ctx<'a> {
    rp: &'a mut Replay,
    base: &'a Scene,
    canvas: Vec<u8>,
}

/// One loop wake, exactly as `frame_step` + `surfpaint::step_paint` do it. False = nothing moved
/// (a build poll that has not landed yet), in which case no paint is timed — the loop's own path
/// only pays for the frames it shows.
fn one_frame(slot: &mut OverlaySlot, ctx: &mut Ctx<'_>, vp: (f64, f64), now: i64, r: &mut Round) -> bool {
    let t = Instant::now();
    let moved = radar_route::tick(slot, now, ctx.rp);
    r.tick.push(t.elapsed().as_secs_f64() * 1e3);
    if !moved {
        r.tick.pop();
        return false;
    }
    let t = Instant::now();
    let cur = compose_over(ctx.base, slot);
    r.compose.push(t.elapsed().as_secs_f64() * 1e3);
    let dmg = damage_of(slot, vp);
    let mut lyr = Layers { v: Vec::new() };
    let mut painted: Vec<f64> = Vec::new();
    let t = Instant::now();
    let out = surfpaint::step_paint(ctx.rp, &cur, slot, &mut lyr, &[], &mut painted, dmg, &[]);
    r.raster.push(t.elapsed().as_secs_f64() * 1e3);
    let t = Instant::now();
    let stride = ctx.rp.pm.width() as usize * 4;
    if ctx.canvas.len() < stride * ctx.rp.pm.height() as usize {
        ctx.canvas = vec![0u8; stride * ctx.rp.pm.height() as usize];
    }
    for d in &out {
        let (x0, y0) = (d[0].max(0) as usize, d[1].max(0) as usize);
        let (x1, y1) = ((d[2] as usize).min(ctx.rp.pm.width() as usize), (d[3] as usize).min(ctx.rp.pm.height() as usize));
        if x1 > x0 && y1 > y0 {
            dashgo_kiosk::x11::swizzle_rect(&ctx.rp.pm, &mut ctx.canvas, stride, x0, y0, x1, y1);
        }
    }
    r.present.push(t.elapsed().as_secs_f64() * 1e3);
    r.frame.push(r.tick.last().unwrap() + r.compose.last().unwrap() + r.raster.last().unwrap() + r.present.last().unwrap());
    true
}

/// The picture's bytes: what the radar RETAINS (the old path kept 36 decoded tiles instead).
fn picture_kb(slot: &OverlaySlot) -> u64 {
    let run = match slot.radar.as_ref() {
        Some(r) => r,
        None => return 0,
    };
    let mut kb = 0u64;
    if let Some(p) = run.pic.as_ref() {
        kb += p.px.width() as u64 * p.px.height() as u64 * 4 / 1024;
    }
    if let Some(b) = run.build.as_ref() {
        kb += b.px.width() as u64 * b.px.height() as u64 * 4 / 1024;
    }
    kb
}

fn round(vp: (f64, f64), ctx: &mut Ctx<'_>, ticks: usize, interval: i64) -> Round {
    let mut r = Round { start: epoch_ms(), interval_ms: interval as f64, ..Round::default() };
    let rss0 = proc_kb("VmRSS:") as i64;
    let cpu0 = cpu_ms();
    let wall0 = Instant::now();
    let mut slot = OverlaySlot::new();
    let mut now: i64 = 1_000_000;
    // Every round starts cold: the tile cache is the server's job to keep, not the measurement's.
    radar_tiles::clear();
    radar_tiles::reset_budget();
    let t = Instant::now();
    let ok = radar_route::open_at(&mut slot, vp, "balanced", true, now, ctx.rp);
    r.open_ms = t.elapsed().as_secs_f64() * 1e3;
    assert!(ok, "the overlay opened");
    // FIRST PICTURE: the open returns before the workers have composed it (OT7/P1), so this is the
    // loop's own drain — the same 20 ms build polls the device runs.
    let cap = Instant::now() + Duration::from_secs(120);
    let mut stripped = false;
    while slot.radar.as_ref().is_some_and(|x| !x.has_picture()) && Instant::now() < cap {
        now += 20;
        let painted = one_frame(&mut slot, ctx, vp, now, &mut r);
        if painted && !stripped && slot.radar.as_ref().is_some_and(|x| x.pic.is_none() && x.build.is_some()) {
            stripped = true;
            r.first_strip_ms = t.elapsed().as_secs_f64() * 1e3;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    r.first_ms = t.elapsed().as_secs_f64() * 1e3;
    if !stripped {
        r.first_strip_ms = r.first_ms;
    }
    r.tick.clear();
    r.compose.clear();
    r.raster.clear();
    r.present.clear();
    r.frame.clear();
    // The animated numbers start from a settled view.
    r.ticks_advanced = 0;
    {
        let run = slot.radar.as_ref().unwrap();
        r.reqs_open = run.requests.len();
        r.cache_before_kb = radar_tiles::stats().1 / 1024;
        r.pic_kb = picture_kb(&slot);
        r.frames_resident = run.pic.as_ref().map_or(0, |p| p.got.count_ones() as usize);
    }
    let (px, py) = play_centre(vp);
    radar_route::tap(&mut slot, px, py, now, ctx.rp);
    let hits_before = 0;
    let _ = hits_before;
    let mut at = now;
    for _ in 0..ticks {
        let f0 = slot.radar.as_ref().unwrap().frame;
        let t0 = Instant::now();
        let mut guard = 0;
        while slot.radar.as_ref().is_some_and(|x| x.frame == f0) && guard < 2_000 {
            one_frame(&mut slot, ctx, vp, at, &mut r);
            guard += 1;
            at += 20;
            std::thread::sleep(Duration::from_millis(1));
        }
        if slot.radar.as_ref().is_some_and(|x| x.frame != f0) {
            r.advance.push(t0.elapsed().as_secs_f64() * 1e3);
            r.ticks_advanced += 1;
        }
        // The presentation clock: the next frame is due one interval after this one.
        at += interval - 20;
    }
    r.cpu_ms = cpu_ms() - cpu0;
    r.wall_ms = wall0.elapsed().as_secs_f64() * 1e3;
    r.cache_after_kb = radar_tiles::stats().1 / 1024;
    r.rss_delta_kb = proc_kb("VmRSS:") as i64 - rss0;
    r.hwm_kb = proc_kb("VmHWM:");
    drop(slot);
    r
}

fn main_bench() {
    if std::env::var("DASHGO_BENCH").is_err() {
        println!("bench skipped (set DASHGO_BENCH=1; this is the timing binary)");
        return;
    }
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    let vp = vp_of(&std::env::var("DASHGO_RADAR_BENCH_VP").unwrap_or_else(|_| "1920x1080".into()));
    let rounds = env_num("DASHGO_RADAR_BENCH_ROUNDS", 3usize);
    let ticks = env_num("DASHGO_RADAR_BENCH_TICKS", 6usize);
    let smoke = std::env::var("DASHGO_RADAR_BENCH_SMOKE").is_ok();
    let (rounds, ticks) = if smoke { (1, 2) } else { (rounds, ticks) };
    let frames = env_num("DASHGO_RADAR_BENCH_FRAMES", 13usize);
    // OT7: the cadence is the one the radar ships with (`radar_provider::policy`), so the bench
    // measures the interval the device really runs.
    let interval = dashgo_kiosk::layout::radar_provider::policy("balanced")["interval"].as_i64().unwrap_or(500);
    let stub = Stub::start(frames);
    radar::use_port(Some(stub.port));
    // The bench measures the LOOP's cost, not the server's 90/min radar window: the tile layer's
    // pacing is a shipped constant (FX85c) and would otherwise sleep a minute between rounds.
    radar_tiles::use_window(1_000_000, 60_000);
    let base = base_scene();
    println!(
        "RADAR-BENCH vp={}x{} rounds={rounds} ticks={ticks} frames={frames} interval={interval} workers={} tile_png={}B stub_port={} hwm0={}kB",
        vp.0, vp.1,
        dashgo_kiosk::kiosk::radar_route::radar_frames::WORKERS,
        stub.bytes, stub.port, proc_kb("VmHWM:")
    );

    let mut got: Vec<Round> = Vec::new();
    for i in 0..rounds {
        let mut rp = Replay::new(load_faces(&fonts));
        let mut ctx = Ctx { rp: &mut rp, base: &base, canvas: Vec::new() };
        let hits0 = stub.hits.load(Ordering::Relaxed);
        let mut r = round(vp, &mut ctx, ticks, interval);
        let hits = stub.hits.load(Ordering::Relaxed) - hits0;
        r.http_hits = hits;
        println!(
            "RADAR-BENCH round={} open_ms={:.2} first_strip_ms={:.2} first_ms={:.2} reqs_open={} http_hits_round={hits} slots={} pic_kb={} cache_kb={}->{} advanced={}/{}",
            i + 1, r.open_ms, r.first_strip_ms, r.first_ms, r.reqs_open, r.frames_resident, r.pic_kb,
            r.cache_before_kb, r.cache_after_kb, r.ticks_advanced, ticks
        );
        println!(
            "RADAR-BENCH round={} tick_p50={:.2} compose_p50={:.2} raster_p50={:.2} present_p50={:.2} frame_p50={:.2} frame_p95={:.2} frame_max={:.2} advance_p50={:.2} cpu_ms={:.1} wall_ms={:.1} rss_delta_kb={} hwm_kb={}",
            i + 1,
            pct(&mut r.tick.clone(), 0.5), pct(&mut r.compose.clone(), 0.5), pct(&mut r.raster.clone(), 0.5),
            pct(&mut r.present.clone(), 0.5), pct(&mut r.frame.clone(), 0.5), pct(&mut r.frame.clone(), 0.95),
            pct(&mut r.frame.clone(), 1.0), pct(&mut r.advance.clone(), 0.5),
            r.cpu_ms, r.wall_ms, r.rss_delta_kb, r.hwm_kb
        );
        got.push(r);
    }
    // NON-VACUITY: a bench that never advanced a frame, or that measured a radar with no picture,
    // would report numbers about nothing.
    for r in &got {
        assert!(r.ticks_advanced >= ticks, "{}/{ticks} frames advanced — the bench is measuring a still", r.ticks_advanced);
        assert!(r.http_hits > 0, "the stub served nothing");
        assert_eq!(r.frames_resident, 9, "the shown picture carries all nine slots");
        assert!(r.pic_kb > 0, "the radar holds a picture");
    }

    // ---- the stage breakdown (one extra pass, rig-only detail) ----
    {
        let mut rp = Replay::new(load_faces(&fonts));
        stages_base(vp, &mut rp, (41.8781, -87.6298), 6, frames);
    }

    // ---- medians across rounds ----
    let mut open: Vec<f64> = got.iter().map(|r| r.open_ms).collect();
    let mut first: Vec<f64> = got.iter().map(|r| r.first_ms).collect();
    let mut frame: Vec<f64> = got.iter().flat_map(|r| r.frame.clone()).collect();
    let mut tick: Vec<f64> = got.iter().flat_map(|r| r.tick.clone()).collect();
    let mut raster: Vec<f64> = got.iter().flat_map(|r| r.raster.clone()).collect();
    let mut advance: Vec<f64> = got.iter().flat_map(|r| r.advance.clone()).collect();
    let cpu: f64 = got.iter().map(|r| r.cpu_ms).sum::<f64>() / got.len() as f64;
    let wall: f64 = got.iter().map(|r| r.wall_ms).sum::<f64>() / got.len() as f64;
    let interval = got[0].interval_ms;
    println!(
        "RADAR-MEDIAN n_rounds={} open_p50={:.2} first_p50={:.2} tick_p50={:.2} raster_p50={:.2} frame_p50={:.2} frame_p95={:.2} advance_p50={:.2} slots={} pic_kb={} cache_kb={} cpu_ms_round={:.1} wall_ms_round={:.1} duty_pct={:.1} cores={:.2}",
        got.len(), pct(&mut open, 0.5), pct(&mut first, 0.5), pct(&mut tick, 0.5), pct(&mut raster, 0.5),
        pct(&mut frame, 0.5), pct(&mut frame, 0.95), pct(&mut advance, 0.5),
        got[0].frames_resident, got[0].pic_kb, got[0].cache_after_kb, cpu, wall,
        100.0 * pct(&mut frame, 0.5) / interval, cpu / wall.max(1.0)
    );
    let mut strip: Vec<f64> = got.iter().map(|r| r.first_strip_ms).collect();
    println!(
        "RADAR-FIRST first_strip_p50={:.2} first_picture_p50={:.2} (open {:.2} ms; the operator sees the first strip)",
        pct(&mut strip, 0.5), pct(&mut first, 0.5), pct(&mut open, 0.5)
    );

    // ---- steady state: repeated opens on ONE Replay, as the kiosk really runs ----
    // The per-round RSS delta above includes a fresh 1920x1080 Replay and font caches; the radar's
    // own growth is what a close→open cycle adds to the SAME process.
    {
        let mut rp = Replay::new(load_faces(&fonts));
        let mut ctx = Ctx { rp: &mut rp, base: &base, canvas: Vec::new() };
        let mut slot = OverlaySlot::new();
        let mut now = 1_000_000i64;
        let mut r = Round { start: epoch_ms(), ..Round::default() };
        let r0 = proc_kb("VmRSS:");
        for k in 0..3 {
            let _ = radar_route::open_at(&mut slot, vp, "balanced", true, now, ctx.rp);
            let after_open = proc_kb("VmRSS:");
            let mut guard = 0;
            let mut strip_kb = 0;
            while slot.radar.as_ref().is_some_and(|x| !x.has_picture()) && guard < 4_000 {
                now += 20;
                let _ = one_frame(&mut slot, &mut ctx, vp, now, &mut r);
                if strip_kb == 0 && slot.radar.as_ref().is_some_and(|x| x.pic.is_none() && x.build.is_some()) {
                    strip_kb = proc_kb("VmRSS:");
                }
                guard += 1;
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            let after_first = proc_kb("VmRSS:");
            let (px, py) = play_centre(vp);
            radar_route::tap(&mut slot, px, py, now, ctx.rp);
            for _ in 0..4 {
                let f0 = slot.radar.as_ref().unwrap().frame;
                let mut g = 0;
                while slot.radar.as_ref().is_some_and(|x| x.frame == f0) && g < 500 {
                    now += 20;
                    one_frame(&mut slot, &mut ctx, vp, now, &mut r);
                    g += 1;
                }
                now += 480;
            }
            let play_kb = proc_kb("VmRSS:");
            let allocs = slot.radar.as_ref().map_or(0, |x| x.pic_allocs);
            let live = picture_kb(&slot);
            slot.close();
            let _ = radar_route::tick(&mut slot, now + 10, ctx.rp);
            let closed_kb = proc_kb("VmRSS:");
            println!(
                "RADAR-STEADY cycle={k} start={r0}kB open=+{} strip=+{} first=+{} play=+{} close=+{} pic_allocs={allocs} live_pic_kb={live}",
                after_open as i64 - r0 as i64,
                strip_kb.max(after_open) as i64 - r0 as i64,
                after_first as i64 - r0 as i64,
                play_kb as i64 - r0 as i64,
                closed_kb as i64 - r0 as i64
            );
            now += 1_000;
        }
        // What of the radar is still RESIDENT after three closes? Its only process-global store is
        // the compressed tile cache; clear it and the delta is what the radar really keeps.
        let before_clear = proc_kb("VmRSS:");
        let cache_kb = radar_tiles::stats().1 / 1024;
        radar_tiles::clear();
        println!(
            "RADAR-STEADY retained_before_clear=+{}kB tile_cache_kb={cache_kb} after_clear=+{}kB rss_now={}kB",
            before_clear as i64 - r0 as i64,
            proc_kb("VmRSS:") as i64 - r0 as i64,
            proc_kb("VmRSS:")
        );
    }
    println!("RADAR-WINDOW rounds={} first_started_epoch_ms={} last_finished_epoch_ms={}", got.len(), got[0].start, epoch_ms());
    println!("RADAR-BENCH done hwm_kb={} rss_kb={}", proc_kb("VmHWM:"), proc_kb("VmRSS:"));
}

#[test]
#[ignore]
fn radar_tier_bench() {
    // ONE test drives everything: the radar's loopback port, the tile cache and the budget gate are
    // process-global statics, so a second test beside this one would re-point them (`radar::use_port`).
    main_bench();
}
