//! F20 — the radar overlay's GEOMETRY + capture gate at 1920x1080 and 1024x600.
//!
//! Bars (from `touch-radar.css`, the citations in `scene_build/radar.rs`):
//! * every landmark BOX within 1 px of the CSS-derived rect (`#radarbar`, `#radarstage`,
//!   `#radarcontrols`, `#radarclose` at 48 px with a 14 px right margin, `#radarplay` 74,
//!   `#radarnow` 58, every control button 48 px tall);
//! * a text run's FIRST GLYPH within 1.5 px of its CSS origin (title 14 px in at the 1920 size);
//! * tile placement compared against `layout::radar::paint_grid`'s own strings — the replay-gated
//!   port of `radarPaintGrid` — with a 1 px bar on every slot corner.
//!
//! Non-vacuity: the counts are printed and three mutations must BITE (a close moved 3 px, a tile
//! moved 2 px, a button narrowed 6 px) — the gate functions are applied to the BUILT boxes.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use dashgo_kiosk::data::radar;
use dashgo_kiosk::kiosk::overlay::OverlaySlot;
use dashgo_kiosk::kiosk::radar_route;
use dashgo_kiosk::render::{load_faces, Item, Replay, Scene};
use serde_json::json;
use tiny_skia::Pixmap;

struct Stub {
    port: u16,
    stop: Arc<AtomicBool>,
}

fn status_json() -> String {
    "{\"provider\":\"rainviewer\",\"selection\":\"auto\",\"automatic\":true,\"fallbackProvider\":\"nws\",\"lat\":41.8781,\"lon\":-87.6298,\"profile\":\"balanced\",\"providers\":[{\"id\":\"rainviewer\",\"label\":\"RainViewer\",\"tier\":\"free · no key · global · observed history\",\"kind\":\"rainviewer\",\"keyRequired\":false,\"hasKey\":true,\"active\":true,\"animated\":true,\"frameMode\":\"source\"}],\"frames\":[{\"time\":1764000000,\"host\":\"\",\"path\":\"/v2/a\"},{\"time\":1764000300,\"host\":\"\",\"path\":\"/v2/b\"}]}".to_string()
}

impl Stub {
    fn start() -> Stub {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let s2 = stop.clone();
        std::thread::spawn(move || {
            for stream in l.incoming() {
                if s2.load(Ordering::Relaxed) { break; }
                let Ok(mut st) = stream else { continue };
                let mut buf = [0u8; 4096];
                let n = st.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                let body: Vec<u8> = if path.starts_with("/api/radar/status") {
                    status_json().into_bytes()
                } else if path.starts_with("/api/map/tile") {
                    let mut p = Pixmap::new(256, 256).unwrap();
                    p.fill(tiny_skia::Color::from_rgba8(30, 40, 50, 255));
                    p.encode_png().unwrap()
                } else {
                    // A quad pattern: distinct at every corner, so a stretch/offset is visible.
                    let mut p = Pixmap::new(256, 256).unwrap();
                    p.fill(tiny_skia::Color::from_rgba8(10, 10, 10, 255));
                    for (x0, y0, c) in [(0u32, 0u32, [200u8, 40, 40]), (128, 0, [40, 200, 40]), (0, 128, [40, 40, 200]), (128, 128, [200, 200, 40])] {
                        for y in y0..y0 + 128 {
                            for x in x0..x0 + 128 {
                                let i = ((y * 256 + x) * 4) as usize;
                                p.data_mut()[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                            }
                        }
                    }
                    p.encode_png().unwrap()
                };
                let ctype = if path.starts_with("/api/radar/status") { "application/json" } else { "image/png" };
                let head = format!("HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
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

static PORT_LOCK: Mutex<()> = Mutex::new(());

fn replay() -> Replay {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font dir");
    Replay::new(load_faces(&dir))
}

fn scene_of(items: &[Arc<Item>]) -> Scene {
    Scene::from_json(&json!({"bodyBg": "rgb(10,10,13)", "items": []})).with_items(items.to_vec())
}

fn box_of(sc: &Scene, suffix: &str) -> Option<[f64; 4]> {
    dashgo_kiosk::scene_build::inspect::box_items(sc)
        .into_iter()
        .find(|(o, _)| o.ends_with(&format!(">{suffix}")))
        .map(|(_, r)| [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])
}

fn run_at(sc: &Scene, suffix: &str) -> Option<(String, f64, f64)> {
    dashgo_kiosk::scene_build::inspect::text_runs(sc)
        .into_iter()
        .find(|(o, _, _, _)| o.ends_with(&format!(">{suffix}~t0")))
        .map(|(_, t, x, y)| (t, x as f64, y as f64))
}

fn near(a: f64, b: f64, bar: f64) -> bool { (a - b).abs() <= bar }

#[test]
fn radar_geometry_1920_and_1024() {
    let _g = PORT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let stub = Stub::start();
    radar::use_port(Some(stub.port));
    let mut checked = 0usize;
    for vp in [(1920.0f64, 1080.0f64), (1024.0, 600.0)] {
        let mut rp = replay();
        let mut slot = OverlaySlot::new();
        assert!(radar_route::open_at(&mut slot, vp, "balanced", true, 1_000_000, &mut rp));
        // OT7 (P1): the frame's picture is composed by the workers, so the open returns before it —
        // drive the loop until the stage has one (the stub is on loopback).
        let mut now = 1_000_000;
        let started = std::time::Instant::now();
        while !slot.radar.as_ref().is_some_and(|r| r.has_picture()) {
            assert!(started.elapsed().as_secs() < 20, "{vp:?}: the picture never landed");
            now += 20;
            radar_route::tick(&mut slot, now, &mut rp);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let items = slot.active().unwrap().items().to_vec();
        let sc = scene_of(&items);
        let vw = vp.0;

        // --- bars ----------------------------------------------------------
        let bar = box_of(&sc, "div#radarbar[0]").expect("bar painted");
        let stage = box_of(&sc, "div#radarstage[0]").expect("stage painted");
        let controls = box_of(&sc, "div#radarcontrols[0]").expect("controls painted");
        let css_stage = dashgo_kiosk::scene_build::radar::stage_rect(vp);
        assert!(near(bar[0], 0.0, 1.0) && near(bar[1], 0.0, 1.0) && near(bar[2], vw, 1.0), "{vp:?} bar {bar:?}");
        assert!(near(stage[1], css_stage[1], 1.0) && near(stage[3], css_stage[3], 1.0), "{vp:?} stage {stage:?} vs {css_stage:?}");
        assert!(near(controls[1] + controls[3], vp.1, 1.0), "{vp:?} controls bottom {controls:?}");
        assert!(stage[1] + stage[3] <= controls[1] + 1.0, "stage ends where the controls begin");
        checked += 4;

        // --- controls: 48 px targets, CSS min-widths ----------------------
        let close = box_of(&sc, "button.cbtn#radarclose[0]").expect("close");
        assert!(near(close[0] + close[2], vw - 14.0, 1.0), "{vp:?} close right margin: {close:?}");
        assert!(near(close[3], 48.0, 1.0), "{vp:?} close height: {close:?}");
        let play = box_of(&sc, "button.cbtn#radarplay[0]").expect("play");
        let now = box_of(&sc, "button.cbtn#radarnow[0]").expect("now");
        assert!(near(play[2], 74.0, 1.0) && near(play[3], 48.0, 1.0), "{vp:?} play {play:?}");
        assert!(near(now[2], 58.0, 1.0), "{vp:?} now {now:?}");
        for id in ["radarprev", "radarnext"] {
            let r = box_of(&sc, &format!("button.cbtn#{id}[0]")).expect(id);
            assert!(r[2] >= 47.0 && near(r[3], 48.0, 1.0), "{vp:?} {id} {r:?}");
        }
        checked += 6;
        // MUTATION: the same gate applied to a close moved 3 px must BITE.
        assert!(!near(close[0] + close[2] + 3.0, vw - 14.0, 1.0), "mutation: close +3 px must fail the gate");

        // --- title text ---------------------------------------------------
        let (ttitle, tx, ty) = run_at(&sc, "div#radartitle[0]").expect("title run");
        assert_eq!(ttitle, "Weather radar");
        assert!(near(tx, 14.0, 1.5), "{vp:?} title pen x: {tx}");
        // Vertical placement is `push_text`'s shared WebKit-baseline port (gated by the whole
        // dashboard suite); the radar gate joins the HORIZONTAL pen and the bar containment.
        assert!(ty > 0.0 && ty < bar[3], "{vp:?} title inside the bar: {ty}");
        checked += 2;

        // --- the composition PLAN vs radarPaintGrid (OT7/P1) ----------------
        // The 3×3 placement the picture workers compose at, against the replay-gated port of
        // `radarPaintGrid` (`radar-overlay.js:125`) — the geometry did not move, only WHEN it is
        // rastered.
        let grid = dashgo_kiosk::layout::radar::paint_grid(
            &json!(41.8781), &json!(-87.6298), 6, css_stage[2] as i64, css_stage[3] as i64,
        );
        let slots = grid["slots"].as_array().expect("grid slots");
        let px = |s: &str| s.trim_end_matches("px").parse::<f64>().unwrap();
        let (plan, tile_px) = dashgo_kiosk::scene_build::radar::tile_rects(41.8781, -87.6298, 6, css_stage);
        assert_eq!(plan.len(), 9, "{vp:?}: the 3×3 window");
        for (slot, r) in &plan {
            let want = &slots[*slot];
            let (wl, wt) = (px(want["left"].as_str().unwrap()) + css_stage[0], px(want["top"].as_str().unwrap()) + css_stage[1]);
            assert!(near(r[0], wl, 1.0) && near(r[1], wt, 1.0), "{vp:?} slot {slot} at {r:?}, want ({wl},{wt})");
            assert!(near(r[2], tile_px, 0.001) && near(r[3], tile_px, 0.001), "{vp:?}: every tile is `tilePx` square");
        }
        // MUTATION: a slot moved 2 px breaks the 1 px bar.
        assert!(!near(plan[0].1[0] + 2.0, px(slots[0]["left"].as_str().unwrap()) + css_stage[0], 1.0), "mutation: slot +2 px must fail");
        checked += 9;

        // --- the stage PICTURE: ONE 1:1 item covering the stage ---------------
        let imgs: Vec<(String, [f32; 4])> = dashgo_kiosk::scene_build::inspect::img_items(&sc)
            .into_iter()
            .filter(|(o, _)| o.contains("img.radar-tile.radar-overlay[0]"))
            .collect();
        assert_eq!(imgs.len(), 1, "{vp:?}: a frame is one picture, not nine stretched tiles: {imgs:?}");
        let (owner, r) = &imgs[0];
        assert!(owner.contains("radar-frame-layer"), "{vp:?}: the picture sits in a frame layer: {owner}");
        // The picture's own coordinates are the SCREEN's (`radar_compose::picture_box`): its box
        // starts at 0,0 and reaches the stage's bottom row, and the stage clip keeps the bar's rows
        // out of it. Drawn 1:1 — `r[2]`/`r[3]` are the bitmap's own size.
        let ((ox, oy), (pw, ph)) = dashgo_kiosk::render::radar_compose::picture_box(css_stage);
        assert!(
            near(r[0] as f64, ox, 0.5) && near(r[1] as f64, oy, 0.5)
                && near(r[2] as f64, pw as f64, 0.5) && near(r[3] as f64, ph as f64, 0.5),
            "{vp:?}: the picture is the stage box on whole pixels ({r:?} vs {ox},{oy} {pw}x{ph})"
        );
        checked += 1;
        // MUTATION: the same gate applied to a picture 2 px off must BITE.
        assert!(!near(r[0] as f64 + 2.0, ox, 0.5), "mutation: picture +2 px must fail");

        // --- capture: paint the frame and prove the stage carries ink -----
        let mut r = replay();
        r.paint(&sc);
        let w = r.pm.width();
        let h = r.pm.height();
        let dir = std::env::var("DASHGO_RADAR_CAPTURES").unwrap_or_else(|_| "/tmp/dg-radar-captures".to_string());
        let _ = std::fs::create_dir_all(&dir);
        let p = format!("{dir}/radar_ready_{}x{}.png", vp.0 as u32, vp.1 as u32);
        let ok = r.pm.save_png(&p).is_ok();
        assert!(ok, "capture written");
        let mut inked = 0;
        let data = r.pm.data();
        let (sx, sy) = (stage[0] as usize + 40, stage[1] as usize + 60);
        for y in sy..(sy + 80).min(h as usize) {
            for x in sx..(sx + 80).min(w as usize) {
                let i = (y * w as usize + x) * 4;
                let c = [data[i], data[i + 1], data[i + 2]];
                if c != [0x1b, 0x2a, 0x35] && c != [10, 10, 13] { inked += 1; }
            }
        }
        assert!(inked > 100, "{vp:?}: the stage paints composited tiles ({inked} px) into {p}");
    }
    eprintln!("radar geometry: {checked} landmarks within bar (2 viewports, 9 tiles each)");
    radar::use_port(None);
}

#[test]
fn radar_loading_and_error_pills() {
    // The BUSY frame and the ERROR frame are painter states: no network, no tiles, both sizes.
    for vp in [(1920.0f64, 1080.0f64), (1024.0, 600.0)] {
        let mut rp = replay();
        let mut slot = OverlaySlot::new();
        let base = dashgo_kiosk::scene_build::radar::RadarPaint {
            vp, title: "Weather radar", provider: "RainViewer \u{00b7} free", attribution: "Base map \u{00a9} OpenStreetMap contributors \u{00b7} RainViewer",
            stamp: "Latest available", busy: true, error: "", lite: false, pics: Vec::new(),
            frames: 1, frame: 0, playing: false, can_animate: false, zoom_label: None,
        };
        let b = dashgo_kiosk::scene_build::radar::build(&base, &mut rp);
        let sc = scene_of(&b.items);
        assert!(box_of(&sc, "div#radarbusy[0]").is_some(), "{vp:?}: the busy pill paints");
        assert!(box_of(&sc, "div#radarerror[0]").is_none(), "{vp:?}: no error pill while loading");
        // The busy pill is centred in the stage and inside it.
        let pill = box_of(&sc, "div#radarbusy[0]").unwrap();
        assert!(near(pill[0] + pill[2] / 2.0, vp.0 / 2.0, 1.0), "{vp:?}: busy centred: {pill:?}");
        assert!(pill[1] >= b.stage[1] && pill[1] + pill[3] <= b.stage[1] + b.stage[3], "{vp:?}: busy inside the stage");

        let err = dashgo_kiosk::scene_build::radar::RadarPaint {
            busy: false, error: "Radar unavailable \u{2014} Radar status unavailable", ..base
        };
        let b2 = dashgo_kiosk::scene_build::radar::build(&err, &mut rp);
        let sc2 = scene_of(&b2.items);
        let e = box_of(&sc2, "div#radarerror[0]").expect("error pill");
        assert!(near(e[1] + e[3], b2.stage[1] + b2.stage[3] - 18.0, 1.0), "{vp:?}: error sits 18 px above the stage bottom: {e:?}");
        assert!(box_of(&sc2, "div#radarbusy[0]").is_none(), "{vp:?}: no busy pill on error");
        // The attribution pill is painted in every state (bottom-left of the stage).
        let att = box_of(&sc2, "div#radarattribution[0]").expect("attribution");
        assert!(near(att[0], b2.stage[0] + 8.0, 1.0), "{vp:?}: attribution left 8: {att:?}");
        let _ = &mut slot;
    }
}
