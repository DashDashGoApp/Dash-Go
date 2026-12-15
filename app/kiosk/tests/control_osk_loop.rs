#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F22m LIVE-LOOP gate — the Settings page's keyboard must be VISIBLE on the device: the live
//! keyboard panel painted over the console and the focused field showing what was typed, not its
//! placeholder.
//!
//! `control_settings_live.rs` drives the OSK seam through `Session::tap` (the field's value and the
//! exact request), so it cannot see the two contracts this gate owns:
//! 1. the `#osk` panel is PAINTED (`build_osk_panel` appended after the console's items, the
//!    `#osk{position:fixed;bottom:0;z-index:10020}` order) and its caps are TAPPABLE through the
//!    frame loop — its panel reaches past the console panel's bottom edge, so the outside-panel
//!    dismiss must never eat a key press;
//! 2. the focused `input.oskfield` paints the live value + caret (F22j-b left the placeholder).
//!
//! It reads the frames the loop PRESENTED: the submit cap's accent fill (`#osk .oskkey.osksubmit`,
//! `messages-osk.css:169`) inside its own painted rect, and the bright text ink inside the field's
//! painted rect. 1.5.26 anchors: `showOSKFor` (`control-content-osk.js:97-98`), `oskSubmit` →
//! `Search` (`shared-osk.js:70-81,207`), `#ctrl .oskfield` (`control/consistency.css:50-68`).
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, RunOpts, StaticScene, run};
use tiny_skia::Pixmap;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

const VP_W: usize = 1920;
const VP_H: usize = 1080;

/// The console's accent hue (the submit cap's `--accent` border/fill), matched by hue: an
/// anti-aliased 1 px border is never the exact byte.
fn accentish(r: u8, g: u8, b: u8) -> bool {
    let (r, g, b) = (r as i32, g as i32, b as i32);
    g > 120 && g > r + 30 && g > b + 20
}

fn bright(r: u8, g: u8, b: u8) -> bool {
    r > 200 && g > 200 && b > 200
}

/// One presented frame, reduced to the two reads this gate owns.
#[derive(Clone, Debug)]
struct Snap {
    t: u64,
    /// Accent pixels inside the submit cap's painted rect (`None` while no cap is on screen).
    submit_accent: usize,
    /// Bright glyph pixels inside the focused field's painted rect.
    field_ink: usize,
}

/// A PINNED wall clock: midday (2026-06-08T17:33Z = 12:33 CDT), so night dim / burn-in shift and the
/// day rollover cannot change what this test paints. Without it the case is HOUR dependent: it passes
/// in the afternoon and fails after sunset, because night dim multiplies every pixel and the accent
/// scan that finds the tab underline no longer matches (found 2026-11-28 00:21, repo-wide).
const T0_EPOCH_MS: i64 = 1_781_050_400_000;

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    snaps: Vec<Snap>,
    field: Option<[f64; 4]>,
    submit: Option<[f64; 4]>,
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { T0_EPOCH_MS + self.t as i64 }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        match self.queue.first().map(|(t, _)| *t) {
            Some(at) if at <= limit => self.t = self.t.max(at),
            _ => {
                std::thread::sleep(std::time::Duration::from_micros(200));
                if limit != u64::MAX {
                    self.t = limit;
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
        let count = |r: [f64; 4], pred: fn(u8, u8, u8) -> bool| -> usize {
            let (x0, y0) = (r[0].max(0.0) as usize, r[1].max(0.0) as usize);
            let (x1, y1) = (((r[0] + r[2]) as usize).min(VP_W), ((r[1] + r[3]) as usize).min(VP_H));
            let mut n = 0;
            for y in y0..y1 {
                for x in x0..x1 {
                    let o = (y * VP_W + x) * 4;
                    if pred(d[o], d[o + 1], d[o + 2]) {
                        n += 1;
                    }
                }
            }
            n
        };
        let submit_accent = self.submit.map_or(0, |r| count(r, accentish));
        let field_ink = self.field.map_or(0, |r| count(r, bright));
        self.snaps.push(Snap { t: self.t, submit_accent, field_ink });
    }
}

fn ptr(up: bool, x: f64, y: f64, t: u64) -> InputEvent {
    if up {
        InputEvent::PointerUp { button: 1, x, y, t_ms: t }
    } else {
        InputEvent::PointerDown { button: 1, x, y, t_ms: t }
    }
}

fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, ptr(false, x, y, t)));
    q.push((t + 60, ptr(true, x, y, t + 60)));
}

/// The captured dashboard's `span.moon[0]>svg[0]` box → (92, 1018.5) (`control_live_loop.rs`).
const MOON: (f64, f64) = (92.0, 1018.5);

fn scene_path() -> String {
    format!("{}/fixtures/visual/scenes/dash_1920x1080.json", env!("CARGO_MANIFEST_DIR"))
}

/// The smallest control server the Settings page needs: the shell's lock/status, the Location
/// card's lazy read, the geocode the keyboard's submit fires — every request recorded.
fn stub() -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("loopback stub");
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut c) = conn else { continue };
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            let head = loop {
                let Ok(n) = c.read(&mut buf) else { break String::new() };
                if n == 0 {
                    break String::new();
                }
                raw.extend_from_slice(&buf[..n]);
                if let Some(p) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    break String::from_utf8_lossy(&raw[..p]).to_string();
                }
            };
            if head.is_empty() {
                continue;
            }
            let mut it = head.lines().next().unwrap_or("").split(' ');
            let method = it.next().unwrap_or("").to_string();
            let path = it.next().unwrap_or("").to_string();
            log.lock().unwrap().push(format!("{method} {path}"));
            let body = match path.split('?').next().unwrap_or("") {
                "/api/lock/status" => r#"{"enabled":false,"available":true,"timeout":"session","options":[]}"#,
                "/api/status" => r#"{"wifi":{},"profile":"balanced","profileLabel":"Balanced"}"#,
                "/api/location" => r#"{"lat":0.5,"lon":0.5,"locationName":"Sample Town","city":"Sample Town"}"#,
                "/api/geocode" => r#"{"results":[]}"#,
                _ => "{}",
            }
            .to_string();
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
            let _ = c.write_all(resp.as_bytes());
        }
    });
    (port, seen)
}

/// The console's painted hit boxes after `presses` (tag → rect), from the SAME painter the loop uses.
fn hits_after(port: u16, presses: &[&str]) -> Vec<(String, [f64; 4])> {
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::app_route::Session;
    use dashgo_kiosk::render::{load_faces, Replay};
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let mut s = Session::open_control_at("dashboard-control", Some(port), (VP_W as f64, VP_H as f64), "full", Fresh::default(), 1_797_000_000_000, &mut rp)
        .expect("the console mounts");
    // Each press rebuilds the page (the editor replaces the saved card, the keyboard overlays
    // both), so a tag's box is read after the press that paints it; the map keeps the LAST box.
    let mut all: Vec<(String, [f64; 4])> = Vec::new();
    for tag in presses {
        let r = s.control_build.as_ref().expect("painted").hits.iter().find(|h| &h.tag == tag).unwrap_or_else(|| panic!("no `{tag}` hit")).rect;
        s.tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, 1_797_000_000_000, &mut rp);
        for h in s.control_build.as_ref().expect("painted").hits.iter() {
            match all.iter_mut().find(|(t, _)| *t == h.tag) {
                Some(slot) => slot.1 = h.rect,
                None => all.push((h.tag.clone(), h.rect)),
            }
        }
    }
    all
}

/// Moon triple-tap → Settings tab → open Location → Change location → tap the search FIELD → type
/// `maps` one cap at a time → the keyboard's OWN `Search` cap: the presented frames must show the
/// keyboard (its submit cap's accent fill) and the typed term inside the field, and the submit must
/// put `GET /api/geocode?q=maps` on the wire.
#[test]
fn the_settings_keyboard_paints_and_its_caps_type_through_the_frame_loop() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let (port, seen) = stub();
    // The field's box BEFORE the keyboard opens (the focus press lands on the unscrolled page;
    // `showOSKFor`'s `scrollIntoView` then moves it to the page's centre).
    let pre = hits_after(port, &["tab:control", "sec:1", "set:loc:edit"]);
    let field0 = pre.iter().find(|(t, _)| t == "osk:loc:search").expect("the opened editor paints its field").1;
    let step = ["tab:control", "sec:1", "set:loc:edit", "osk:loc:search"];
    let hits = hits_after(port, &step);
    let centre = |r: [f64; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    let find = |tag: &str| hits.iter().find(|(t, _)| t == tag).unwrap_or_else(|| panic!("no `{tag}` hit")).1;
    // The keyboard really is in the SAME build the loop paints: its panel plus its caps.
    let panel = find("osk:panel");
    assert!(panel[2] > 200.0 && panel[3] > 100.0, "the painted keyboard panel has area: {panel:?}");
    let field = find("osk:loc:search");
    let submit = find("osk:key:submit");
    let caps: Vec<(f64, f64)> = ["m", "a", "p", "s"].iter().map(|c| centre(find(&format!("osk:key:{c}")))).collect();
    // The panel reaches BELOW the console panel's own bottom edge (the outside-dismiss hazard).
    let console = {
        use dashgo_kiosk::data::control_api::Fresh;
        use dashgo_kiosk::kiosk::app_route::Session;
        use dashgo_kiosk::render::{load_faces, Replay};
        let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
        let mut rp = Replay::new(load_faces(&dir));
        let s = Session::open_control_at("dashboard-control", Some(port), (VP_W as f64, VP_H as f64), "full", Fresh::default(), 1_797_000_000_000, &mut rp).expect("mounts");
        s.control_build.expect("painted").panel
    };
    assert!(panel[1] + panel[3] > console[1] + console[3], "the keyboard extends past the console panel: {panel:?} vs {console:?}");

    eprintln!("DBG panel={panel:?} field={field:?} submit={submit:?} caps={caps:?}");
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 {
        press(&mut q, 100 + i * 180, MOON.0, MOON.1);
    }
    // The page's own controls come from the UNSCROLLED map (`pre`): once the editor replaces the
    // saved card and the keyboard scrolls the page, their boxes have moved.
    let pre_of = |tag: &str| pre.iter().find(|(t, _)| t == tag).unwrap_or_else(|| panic!("no `{tag}` hit in the page map")).1;
    let (tx, ty) = centre(pre_of("tab:control"));
    let (sx, sy) = centre(pre_of("sec:1"));
    let (ex, ey) = centre(pre_of("set:loc:edit"));
    let (fx, fy) = centre(field0);
    press(&mut q, 700, tx, ty); // Settings tab
    press(&mut q, 1100, sx, sy); // open Location
    press(&mut q, 1500, ex, ey); // Change location
    press(&mut q, 1900, fx, fy); // focus the search field → the keyboard opens
    let first_cap = 2200;
    for (i, (cx, cy)) in caps.iter().enumerate() {
        press(&mut q, first_cap + i as u64 * 200, *cx, *cy); // one cap per press: M, a, p, s
    }
    let typed_at = first_cap + caps.len() as u64 * 200;
    let (ux, uy) = centre(submit);
    press(&mut q, typed_at + 200, ux, uy); // the keyboard's own Search cap
    q.sort_by_key(|(t, _)| *t);
    let mut h = FakeHost { t: 0, queue: q, snaps: Vec::new(), field: Some(field), submit: Some(submit) };
    let mut src = StaticScene::load(&scene_path()).expect("captured dashboard scene");
    let opts = RunOpts { port: Some(port), seconds: Some(3400), scene: None, png: None, messages: None };
    let _sum = run(&mut h, &opts, &mut src, None);

    let seen = seen.lock().unwrap().clone();
    assert!(seen.iter().any(|r| r == "GET /api/location"), "the card's lazy read left the loop: {seen:?}");
    // `showOSKFor` latches the one-shot shift (`shared-osk.js:192-200`): the first cap is capitalised.
    assert!(seen.iter().any(|r| r == "GET /api/geocode?q=Maps"), "the keyboard's Search cap submitted the typed term: {seen:?}");
    assert!(!h.snaps.is_empty(), "the loop presented frames");
    // The keyboard is painted: the submit cap's accent fill appears only once the field was focused.
    let before = h.snaps.iter().filter(|s| s.t < 1900).map(|s| s.submit_accent).max().unwrap_or(0);
    let after = h.snaps.iter().filter(|s| s.t >= 1900).map(|s| s.submit_accent).max().unwrap_or(0);
    assert_eq!(before, 0, "no keyboard is painted before the field is tapped");
    assert!(after > 200, "the presented frame carries the keyboard panel (submit cap accent px: {after})");
    // The typed term is on the page: bright glyph ink inside the focused field's own rect (the
    // placeholder is `--dimmer`, so an EMPTY field paints no bright ink at all).
    let empty = h.snaps.iter().filter(|s| (1900..first_cap).contains(&s.t)).map(|s| s.field_ink).max().unwrap_or(0);
    let typed = h.snaps.iter().filter(|s| (first_cap..typed_at + 200).contains(&s.t)).map(|s| s.field_ink).max().unwrap_or(0);
    // An EMPTY focused field paints only its caret bar (2 x 20 = 40 bright px): the placeholder is
    // `--dimmer`, never bright. A typed term adds its glyphs on top.
    assert!(empty <= 60, "an empty focused field paints no bright text (the placeholder is dimmer): {empty}");
    assert!(typed > empty + 60, "the presented frame carries the typed text run in the field: {typed} vs {empty}");
}
