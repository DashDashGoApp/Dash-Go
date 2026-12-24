#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX57 — the System page off the frame thread, proven THROUGH `kiosk::run`: a HELD control-server
//! answer must not stop the loop, and the card it answers must repaint with NO further press.
//!
//! 1.5.26 never blocks its frame: `ctrlSetLoading(root,…)` paints the card's frame, `await
//! api(…)` resolves later, and the rows appear on that promise (`control-lazy-loader.js:10-22`,
//! `control-updates.js:284-302`). This port's contract is the same, one thread later. The gate:
//! * the stub HOLDS `GET /api/update/status` for [`HOLD_MS`] of REAL time;
//! * the loop is driven with a virtual clock, so a frame thread that waited on the socket presents
//!   NOTHING in the virtual window of the hold (`wait_input` is not reached) — that is the base's
//!   failure, quoted by the first assertion;
//! * the card's body region is probed: it must change across the hold with no press after it, which
//!   is the lane's adoption repainting rather than a press re-reading.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::{Host, RunOpts, StaticScene, run};
use dashgo_kiosk::render::{load_faces, Replay};
use tiny_skia::Pixmap;

const VP: (f64, f64) = (1920.0, 1080.0);
const T0_EPOCH_MS: i64 = 1_781_050_400_000;
/// The stub's hold: long enough that a blocked frame thread misses dozens of 16 ms frames.
const HOLD_MS: u64 = 500;
/// Virtual ms per empty wake: ~60 virtual ms per real ms, so a 500 ms hold is ~30 virtual seconds.
const STEP_MS: u64 = 16;
/// The moon disc's centre in the captured dashboard (same probe `control_live_loop` uses).
const MOON: (f64, f64) = (92.0, 1018.5);

// ---- the stub ----------------------------------------------------------------------------------

/// Every answer the console asks for; `held` answers only after [`HOLD_MS`].
fn serve(port: u16, seen: Arc<AtomicUsize>, helds: Arc<AtomicUsize>, held: &'static str) {
    serve_on(port, seen, helds, "GET", held)
}

/// The same stub, holding `method` + `held` (a POST this time) instead of a read.
fn serve_on(port: u16, seen: Arc<AtomicUsize>, helds: Arc<AtomicUsize>, method: &'static str, held: &'static str) {
    let l = TcpListener::bind(("127.0.0.1", port)).expect("bind the loop's control port");
    std::thread::spawn(move || {
        for conn in l.incoming() {
            let Ok(mut c) = conn else { return };
            let mut buf = Vec::new();
            let mut tmp = [0u8; 2048];
            loop {
                let n = c.read(&mut tmp).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            let head = String::from_utf8_lossy(&buf).to_string();
            let mut parts = head.lines().next().unwrap_or("").split(' ');
            let method = parts.next().unwrap_or("").to_string();
            let path = parts.next().unwrap_or("").to_string();
            seen.fetch_add(1, Ordering::Relaxed);
            let body = match (method.as_str(), path.as_str()) {
                ("GET", "/api/lock/status") => r#"{"enabled":false,"available":true}"#.to_string(),
                ("GET", "/api/status") => r#"{"app":{"version":"2.0.0"}}"#.to_string(),
                (m, p) if m == method && p.starts_with(held) => {
                    helds.fetch_add(1, Ordering::Relaxed);
                    std::thread::sleep(Duration::from_millis(HOLD_MS));
                    r#"{"app":{"current":"2.0.0"},"available":{"updateAvailable":false,"status":"current","ok":true},"preflight":{"canStart":true},"progress":{"state":"","active":false}}"#.to_string()
                }
                ("GET", p) if p.starts_with("/api/update/status") => r#"{"app":{"current":"2.0.0"},"available":{"updateAvailable":false,"status":"current","ok":true},"preflight":{"canStart":true},"progress":{"state":"","active":false}}"#.to_string(),
                ("POST", "/api/update/track/toggle") => r#"{"ok":true}"#.to_string(),
                _ => r#"{"ok":true}"#.to_string(),
            };
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = c.write_all(head.as_bytes());
            let _ = c.write_all(body.as_bytes());
            let _ = c.flush();
        }
    });
}

// ---- the host ----------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Snap {
    t: u64,
    /// Digest of the System page's card body region (the Update card's own area).
    probe: u64,
}

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    snaps: Vec<Snap>,
    /// Every `wait_input` the loop made: the frame thread's own heartbeat. A thread parked on a
    /// socket makes none, which is what the held-read gate measures.
    wakes: Vec<(u64, std::time::Instant)>,
    rect: [i32; 4],
}

fn fold(d: &[u8], w: usize, r: [i32; 4]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let x0 = r[0].max(0) as usize;
    let y0 = r[1].max(0) as usize;
    let x1 = (r[2].max(0) as usize).min(w);
    let y1 = r[3].max(0) as usize;
    for y in y0..y1 {
        for x in x0..x1 {
            let o = (y * w + x) * 4;
            for c in 0..3 {
                h ^= d[o + c] as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    h
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { T0_EPOCH_MS + self.t as i64 }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        self.wakes.push((self.t, std::time::Instant::now()));
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        match self.queue.first().map(|(t, _)| *t) {
            Some(at) if at <= limit => self.t = self.t.max(at),
            _ => {
                // Never jump the whole deadline: the loop must get many wakes per REAL millisecond
                // so an answer that lands on a worker thread is seen (FX49's lesson, inverted).
                std::thread::sleep(Duration::from_micros(100));
                self.t = (self.t + STEP_MS).min(limit);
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
        let probe = fold(pm.data(), pm.width() as usize, self.rect);
        self.snaps.push(Snap { t: self.t, probe });
    }
}

// ---- the console's own painted geometry, never a literal ----------------------------------------

/// Drive one console on `port` through `presses` (tags, in order) and return its hit boxes
/// (`tag`, `[x, y, w, h]`) — the SAME painter the loop paints with, so a touch lands on the element
/// the device would.
fn hits_at(port: u16, presses: &[&str]) -> Vec<(String, [f64; 4])> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let mut rp = Replay::new(load_faces(&dir));
    let now = 1_797_000_000_000;
    let mut s = Session::open_control_at("dashboard-control", Some(port), VP, "full", Fresh::default(), now, &mut rp)
        .expect("the console mounts");
    let boxes = |s: &Session| -> Vec<(String, [f64; 4])> {
        s.control_build.as_ref().map(|b| b.hits.iter().map(|h| (h.tag.clone(), h.rect)).collect()).unwrap_or_default()
    };
    s.settle_ctl(2_000, &mut rp);
    for (i, tag) in presses.iter().enumerate() {
        let (x, y) = centre(&boxes(&s), tag);
        s.tap(x, y, now + 100 + i as i64 * 100, &mut rp);
        s.settle_ctl(2_000, &mut rp);
    }
    boxes(&s)
}

/// One finger press: down, then the release 60 ms later (the frame loop's own seam, exactly like
/// `control_live_loop`'s `press`).
fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, p: (f64, f64)) {
    q.push((t, InputEvent::PointerDown { button: 1, x: p.0, y: p.1, t_ms: t }));
    q.push((t + 60, InputEvent::PointerUp { button: 1, x: p.0, y: p.1, t_ms: t + 60 }));
}

fn centre(tags: &[(String, [f64; 4])], tag: &str) -> (f64, f64) {
    let (_, r) = tags.iter().find(|(t, _)| t == tag).unwrap_or_else(|| panic!("the console paints no `{tag}` hit box"));
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

fn last_in(snaps: &[Snap], from: u64, to: u64) -> &Snap {
    snaps.iter().rev().find(|s| s.t >= from && s.t < to).unwrap_or_else(|| {
        panic!("no frame presented in [{from},{to}); presented t: {:?}", snaps.iter().map(|s| s.t).collect::<Vec<_>>())
    })
}

/// The console, opened on the System tab with the Update card's frame open, whose `data-lazy` read
/// the stub holds. Every press is one the console PAINTS (`hits`), so the loop's own hit test is
/// what routes them — no seam call.
#[test]
fn a_held_card_read_never_stalls_the_loop_and_paints_without_another_press() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    // The geometry: a throwaway console on its OWN stub (this one answers everything).
    let probe = TcpListener::bind("127.0.0.1:0").expect("probe bind");
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let seen = Arc::new(AtomicUsize::new(0));
    let helds = Arc::new(AtomicUsize::new(0));
    serve(port, seen.clone(), helds.clone(), "/api/update/status");
    let tags = hits_at(port, &["tab:system", "nav:system/update"]);
    let (sx, sy) = centre(&tags, "nav:system/update");
    let (tx, ty) = centre(&tags, "tab:system");
    let card = tags.iter().find(|(t, _)| t == "nav:system/update").expect("the Update card is painted").1;
    let rect = [card[0] as i32, card[1] as i32, (card[0] + card[2]) as i32, (card[1] + card[3]) as i32];

    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 {
        press(&mut q, 100 + i * 180, MOON);
    }
    press(&mut q, 1_300, (tx, ty));
    press(&mut q, 1_900, (sx, sy));
    q.sort_by_key(|(t, _)| *t);
    let mut h = FakeHost { t: 0, queue: q, snaps: Vec::new(), wakes: Vec::new(), rect };
    let mut src = StaticScene::load(&format!("{}/fixtures/visual/scenes/dash_1920x1080.json", env!("CARGO_MANIFEST_DIR"))).expect("captured dashboard");
    let opts = RunOpts { port: Some(port), seconds: Some(90_000), scene: None, png: None, messages: None };
    let _ = run(&mut h, &opts, &mut src, None);

    // The press landed at t=1 900; the read it started answers ~900 ms of REAL time later. The loop
    // must keep presenting its 16 ms frames through that hold — a frame thread waiting on the
    // socket presents NOTHING here (base: no frame in the window at all).
    // The press landed at t≈1 940 and the read it started answers ~900 ms of REAL time later. A
    // frame thread waiting on that socket shows an ~900 ms WALL gap between presents; the lane
    // presents straight through it.
    let mut worst = 0.0f64;
    for w in h.wakes.windows(2) {
        if w[0].0 >= 1_900 {
            worst = worst.max(w[1].1.duration_since(w[0].1).as_secs_f64() * 1000.0);
        }
    }
    assert!(worst < 250.0, "the longest wall gap between frames was {worst:.0} ms: a frame thread parked on the held read");
    // …and the answer repaints the card by ITSELF: no press is queued after 1 940, yet the card's
    // area differs between the frame painted while the read was out and the one after it landed.
    let before = last_in(&h.snaps, 1_000, 25_000).probe;
    let after = last_in(&h.snaps, 25_000, 90_000).probe;
    assert_ne!(before, after, "the held read's answer repainted the card with no press after it");
    assert!(seen.load(Ordering::Relaxed) > 0, "the console talked to the stub");
    assert!(helds.load(Ordering::Relaxed) >= 1, "the held read really was dialled (the gate measured a live hold)");
}

/// The same gate for the DISPLAY page's settings write: `applySettings` paints the choice at once
/// (`control-navigation.js:31`) and `POST /api/settings` follows on the lane. The stub holds that
/// POST, so a frame thread that waited on it shows the same wall gap.
#[test]
fn a_held_settings_write_never_stalls_the_loop() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let probe = TcpListener::bind("127.0.0.1:0").expect("probe bind");
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let seen = Arc::new(AtomicUsize::new(0));
    let helds = Arc::new(AtomicUsize::new(0));
    serve(port, seen.clone(), helds.clone(), "/api/settings");
    // The Visual style card (`sec:display:1`): one `weatherIconStyle` choice is a `postSettings()`
    // patch (`control-visual-style.js:13`, via 1.5.26's `applySettings` then `postSettings`).
    let tags = hits_at(port, &["tab:display", "nav:display/visual"]);
    let (tx, ty) = centre(&tags, "tab:display");
    let (sx, sy) = centre(&tags, "nav:display/visual");
    let (wx, wy) = centre(&tags, "vis:icon:bold");
    let card = tags.iter().find(|(t, _)| t == "nav:display/visual").expect("the card's hit box").1;
    let rect = [card[0] as i32, card[1] as i32, (card[0] + card[2]) as i32, (card[1] + card[3]) as i32];

    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 {
        press(&mut q, 100 + i * 180, MOON);
    }
    press(&mut q, 1_300, (tx, ty));
    press(&mut q, 1_900, (sx, sy));
    press(&mut q, 2_600, (wx, wy));
    q.sort_by_key(|(t, _)| *t);
    let mut h = FakeHost { t: 0, queue: q, snaps: Vec::new(), wakes: Vec::new(), rect };
    let mut src = StaticScene::load(&format!("{}/fixtures/visual/scenes/dash_1920x1080.json", env!("CARGO_MANIFEST_DIR"))).expect("captured dashboard");
    let opts = RunOpts { port: Some(port), seconds: Some(90_000), scene: None, png: None, messages: None };
    let _ = run(&mut h, &opts, &mut src, None);

    let mut worst = 0.0f64;
    for w in h.wakes.windows(2) {
        if w[0].0 >= 2_600 {
            worst = worst.max(w[1].1.duration_since(w[0].1).as_secs_f64() * 1000.0);
        }
    }
    assert!(helds.load(Ordering::Relaxed) >= 1, "the held save really was dialled");
    assert!(worst < 250.0, "the longest wall gap between wakes was {worst:.0} ms: a frame thread parked on the held save");
}
