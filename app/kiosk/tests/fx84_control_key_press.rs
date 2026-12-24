#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX84-2 — the device walk's CONTROL-CONSOLE bug: on the Messages page, with the keyboard up, a
//! press on a painted key in the ACTION ROW (`?123`, `SHIFT`, space, `⌫`, hide, `Done` — painted at
//! y 1004..1068, i.e. BELOW the console panel's own bottom edge at y 1000) closed the console —
//! "once, not every time" — and the console also closed "spontaneously" after ~4 minutes of tapping
//! on that page.
//!
//! ## The rule 1.5.26 follows
//! `popup-overlays.js:36-41` arms the shared idle close from ONE capture-phase document listener:
//! `["pointerdown","mousedown","touchstart","wheel","keydown"].forEach(t=>document.addEventListener(t,noteOverlayInput,…))`.
//! ANY input anywhere re-arms it — including a press on `#osk`'s own background, a card's padding
//! or the page body. The console carries that timer itself (`Control::IDLE_MS`,
//! `armOverlayAutoClose`), and natively only a press that reached `Control::tap` re-armed it, so a
//! run of presses that missed every control (the keyboard's padding, gaps between caps, the page
//! background) let the 3-minute window expire: the NEXT press was then closed on its own frame, and
//! the press that "closed the console" was an ordinary key press after an idle stretch.
//!
//! ## What this gate drives
//! * [`the_action_row_belongs_to_the_keyboard`]: the REAL `kiosk::run` loop — moon triple → console
//!   → Messages tab → card → search field → keyboard, then a real touch tap on every action-row key,
//!   asserting on the frames the loop presented that the keyboard (and so the console) is still up;
//! * [`an_osk_background_press_re_arms_the_console_idle_timer`]: the loop's own press/release seam
//!   (`Seam::press`) with a keyboard-background press, then the console's 3-minute window read from
//!   the session — the deterministic form of the "spontaneous close".
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Mutex, MutexGuard};

use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, RunOpts, StaticScene, run};
use tiny_skia::Pixmap;

const VP_W: usize = 1920;
const VP_H: usize = 1080;
/// A pinned wall clock (midday, 2026-06-08T17:33Z) so night dim / burn-in shift cannot change what
/// the loop paints.
const T0_EPOCH_MS: i64 = 1_781_050_400_000;
/// The captured dashboard's `span.moon[0]>svg[0]` (`control_messages_osk.rs`).
const MOON: (f64, f64) = (92.0, 1018.5);
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> { SERIAL.lock().unwrap_or_else(|e| e.into_inner()) }

fn scene_path() -> String {
    format!("{}/fixtures/visual/scenes/dash_1920x1080.json", env!("CARGO_MANIFEST_DIR"))
}

fn state_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("dgfx84-{tag}-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()));
    std::fs::create_dir_all(&d).expect("tmp dir");
    unsafe { std::env::set_var("DASHGO_KIOSK_STATE_DIR", &d) }
    d
}

/// The Messages page's read-only stub (every card's first read; no write is used here).
fn stub() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("loopback stub");
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut c) = conn else { continue };
            let mut raw = Vec::new();
            let mut buf = [0u8; 8192];
            let head = loop {
                let Ok(n) = c.read(&mut buf) else { break String::new() };
                if n == 0 { break String::new() }
                raw.extend_from_slice(&buf[..n]);
                if let Some(p) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    break String::from_utf8_lossy(&raw[..p]).to_string();
                }
            };
            if head.is_empty() { continue }
            let path = head.lines().next().unwrap_or("").split(' ').nth(1).unwrap_or("").to_string();
            let answer = match path.split('?').next().unwrap_or("") {
                "/api/lock/status" => r#"{"enabled":false,"available":true,"timeout":"session","options":[]}"#,
                "/api/status" => r#"{"wifi":{},"profile":"balanced","profileLabel":"Balanced"}"#,
                "/api/compliments" => r#"{"messages":[{"id":1,"text":"Water the seedlings.","origin":"custom","weight":1}],"removedDefaults":[],"defaultsCleared":false}"#,
                "/api/message-sources" => r#"{"defs":[],"prefs":{"enabled":[]},"cache":{"items":[{"id":7,"text":"A pulled fact.","source":"quotes","weight":1}]}}"#,
                _ => "{\"items\":[]}",
            }.to_string();
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", answer.len(), answer);
            let _ = c.write_all(resp.as_bytes());
        }
    });
    port
}

// ---- the frame recorder ------------------------------------------------------------------------

/// One presented frame, reduced to the two reads this gate owns: the keyboard's `Done` cap (the
/// console's accent hue, only painted while `#osk` is up) and the console page body.
#[derive(Clone, Debug)]
struct Snap { t: u64, submit_accent: usize, body: u64 }

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    snaps: Vec<Snap>,
    submit: [i32; 4],
    body: [i32; 4],
}

fn accentish(r: u8, g: u8, b: u8) -> bool {
    let (r, g, b) = (r as i32, g as i32, b as i32);
    g > 120 && g > r + 30 && g > b + 20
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
                if limit != u64::MAX { self.t = limit; }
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
        let w = pm.width() as usize;
        let count = |r: [i32; 4], pred: fn(u8, u8, u8) -> bool| -> usize {
            let (x0, y0) = (r[0].max(0) as usize, r[1].max(0) as usize);
            let (x1, y1) = ((r[2].max(0) as usize).min(w), (r[3].max(0) as usize).min(VP_H));
            let mut n = 0;
            for y in y0..y1 {
                for x in x0..x1 {
                    let o = (y * w + x) * 4;
                    if pred(d[o], d[o + 1], d[o + 2]) { n += 1; }
                }
            }
            n
        };
        let mut body: u64 = 0xcbf2_9ce4_8422_2325;
        for y in (self.body[1].max(0) as usize..(self.body[3].max(0) as usize).min(VP_H)).step_by(3) {
            for x in (self.body[0].max(0) as usize..(self.body[2].max(0) as usize).min(VP_W)).step_by(3) {
                let o = (y * VP_W + x) * 4;
                for c in 0..3 {
                    body ^= d[o + c] as u64;
                    body = body.wrapping_mul(0x0000_0100_0000_01b3);
                }
            }
        }
        self.snaps.push(Snap { t: self.t, submit_accent: count(self.submit, accentish), body });
    }
}

fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, InputEvent::PointerDown { button: 1, x, y, t_ms: t }));
    q.push((t + 60, InputEvent::PointerUp { button: 1, x, y, t_ms: t + 60 }));
}

/// One walk of the console's OWN hit table: the rect each step lands on and the final table, so the
/// loop can be replayed at the same painted points (`control_messages_osk.rs`'s harness).
struct Walk { boxes: Vec<[f64; 4]>, hits: Vec<(String, [f64; 4])> }

fn walk(port: u16, steps: &[String]) -> Walk {
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::app_route::Session;
    use dashgo_kiosk::render::{load_faces, Replay};
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let mut s = Session::open_control_at("dashboard-control", Some(port), (VP_W as f64, VP_H as f64), "lite", Fresh::default(), T0_EPOCH_MS, &mut rp)
        .expect("the console mounts");
    let mut boxes = Vec::new();
    for (i, tag) in steps.iter().enumerate() {
        let r = s.control_build.as_ref().expect("painted").hits.iter().find(|h| &h.tag == tag)
            .unwrap_or_else(|| panic!("no `{tag}` hit at step {i}")).rect;
        boxes.push(r);
        s.tap_control(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, T0_EPOCH_MS, &mut rp);
    }
    let hits = s.control_build.as_ref().expect("painted").hits.iter().map(|h| (h.tag.clone(), h.rect)).collect();
    Walk { boxes, hits }
}

fn centre(r: [f64; 4]) -> (f64, f64) { (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0) }

/// Moon triple-tap → Messages tab → first card → search field → the keyboard is up. Returns the
/// steps' rects and the console's painted hit table at that state.
fn opened_messages_keyboard(port: u16) -> Walk {
    let steps: Vec<String> = ["tab:content", "nav:content/msgs", "msg:search", "osk:key:w", "osk:key:a"].iter().map(|s| s.to_string()).collect();
    walk(port, &steps)
}

const ACTION_ROW: [&str; 6] = ["?123", "SHIFT", "space", "⌫", "hide", "submit"];

#[test]
fn the_action_row_belongs_to_the_keyboard() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let _dir = state_dir("actrow");
    let port = stub();
    let w = opened_messages_keyboard(port);
    // The keyboard's own panel and every action-row cap: the row sits BELOW the console panel's
    // bottom edge — the outside-dismiss hazard the walk hit.
    let panel = w.hits.iter().find(|(t, _)| t == "osk:panel").map(|(_, r)| *r).expect("the keyboard panel is painted");
    let console = dashgo_kiosk::kiosk::app_route::Session::open_control_at(
        "dashboard-control", Some(port), (VP_W as f64, VP_H as f64), "lite",
        dashgo_kiosk::data::control_api::Fresh::default(), T0_EPOCH_MS, &mut dashgo_kiosk::render::Replay::new(
            dashgo_kiosk::render::load_faces(&std::env::var("DASHGO_KIOSK_FONTS").unwrap())))
        .expect("the console mounts");
    let cpanel = console.control_build.as_ref().expect("painted").panel;
    let submit = w.hits.iter().find(|(t, _)| t == "osk:key:submit").map(|(_, r)| *r).expect("the Done cap");
    assert!(panel[1] + panel[3] > cpanel[1] + cpanel[3],
        "the keyboard reaches past the console panel ({panel:?} vs {cpanel:?})");
    for key in ACTION_ROW {
        let (_, r) = w.hits.iter().find(|(t, _)| *t == format!("osk:key:{key}"))
            .unwrap_or_else(|| panic!("the action row paints `{key}`"));
        assert!(r[1] > cpanel[1] + cpanel[3] - 2.0, "`{key}` is in the row below the panel edge ({r:?})");
    }
    // The script: moon triple, then every step, then the action-row caps at their painted centres.
    // `?123`/`SHIFT`/space/`⌫` must leave the keyboard UP; `hide`/`Done` close the KEYBOARD only —
    // the console surface itself must survive every one of them (the walk's console CLOSED).
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 { press(&mut q, 100 + i * 180, MOON.0, MOON.1); }
    let mut t = 1_200;
    for b in w.boxes.iter() {
        press(&mut q, t, centre(*b).0, centre(*b).1);
        t += 300;
    }
    let mut keep: Vec<(u64, u64)> = Vec::new(); // (press, release) of the keyboard-stays-up keys
    for key in ["?123", "SHIFT", "space", "⌫"] {
        let (_, r) = w.hits.iter().find(|(tt, _)| *tt == format!("osk:key:{key}")).unwrap();
        press(&mut q, t, centre(*r).0, centre(*r).1);
        keep.push((t, t + 60));
        t += 300;
    }
    let kept_until = t;
    // `Done` submits and closes the KEYBOARD (the console stays); `hide` is pressed once the field is
    // focused again, so every press lands on a cap that is painted at that moment (a press at a stale
    // cap position is a press outside the panel, which the slot closes on — correct, not this gate).
    let (_, done) = w.hits.iter().find(|(tt, _)| *tt == "osk:key:submit").unwrap();
    press(&mut q, t, centre(*done).0, centre(*done).1);
    let closing_at = t + 60;
    t += 300;
    let (_, search) = w.hits.iter().find(|(tt, _)| *tt == "msg:search").unwrap();
    press(&mut q, t, centre(*search).0, centre(*search).1);
    t += 300;
    let (_, hide) = w.hits.iter().find(|(tt, _)| *tt == "osk:key:hide").unwrap();
    press(&mut q, t, centre(*hide).0, centre(*hide).1);
    t += 300;
    let end = t + 1_400;
    let mut h = FakeHost {
        t: 0, queue: q, snaps: Vec::new(),
        submit: [submit[0] as i32, submit[1] as i32, (submit[0] + submit[2]) as i32, (submit[1] + submit[3]) as i32],
        body: [cpanel[0] as i32, cpanel[1] as i32, (cpanel[0] + cpanel[2]) as i32, (cpanel[1] + cpanel[3]) as i32],
    };
    let mut src = StaticScene::load(&scene_path()).expect("captured dashboard scene");
    let opts = RunOpts { port: Some(port), seconds: Some(end), scene: None, png: None, messages: None };
    let _ = run(&mut h, &opts, &mut src, None);
    assert!(h.t >= end - 1_400, "the run carried the whole script (t={})", h.t);
    let boot_body = h.snaps.first().expect("a boot frame").body;
    // (1) the keyboard is still painted after each of the four keys that only TYPE.
    let typed = h.snaps.iter().filter(|s| s.t >= keep[0].0 && s.t < kept_until).collect::<Vec<_>>();
    assert!(!typed.is_empty(), "the loop presented the typing window (frames {:?})", h.snaps.iter().map(|s| s.t).collect::<Vec<_>>());
    let blank = typed.iter().filter(|s| s.submit_accent <= 40).map(|s| (s.t, s.submit_accent)).collect::<Vec<_>>();
    assert!(blank.is_empty(), "every action-row press is the keyboard's: the keyboard stays painted ({blank:?})");
    // (2) `hide`/`Done` close the keyboard, never the console: the page below is still the console's.
    let after = h.snaps.iter().filter(|s| s.t >= closing_at).collect::<Vec<_>>();
    assert!(!after.is_empty(), "the loop presented the closing window");
    let closed = after.iter().filter(|s| s.body == boot_body).map(|s| s.t).collect::<Vec<_>>();
    assert!(closed.is_empty(), "the console survives `Done` and `hide` (frames that fell back to the dashboard: {closed:?})");
}

/// The deterministic form of the "spontaneous close": a press on the keyboard's OWN background (not
/// a cap) must re-arm the console's 3-minute window, exactly like `noteOverlayInput`'s
/// document-level listener. Driven through the loop's press/release seam.
#[test]
fn an_osk_background_press_re_arms_the_console_idle_timer() {
    let _g = serial();
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::app_route::Session;
    use dashgo_kiosk::kiosk::input_route::Seam;
    use dashgo_kiosk::kiosk::overlay::OverlaySlot;
    use dashgo_kiosk::kiosk::{SceneSource, control_route};
    use dashgo_kiosk::render::{load_faces, Replay};

    let _dir = state_dir("oskrearm");
    let port = stub();
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let mut s = Session::open_control_at("dashboard-control", Some(port), (VP_W as f64, VP_H as f64), "lite", Fresh::default(), T0_EPOCH_MS, &mut rp)
        .expect("the console mounts");
    for tag in ["tab:content", "nav:content/msgs", "msg:search"] {
        let r = s.control_build.as_ref().expect("painted").hits.iter().find(|h| &h.tag == tag).unwrap().rect;
        s.tap_control(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, T0_EPOCH_MS, &mut rp);
    }
    // `#osk`'s own background: 6 px inside the panel's top-left corner, clear of every cap.
    let panel = s.control_build.as_ref().expect("painted").hits.iter().find(|h| h.tag == "osk:panel").unwrap().rect;
    let bg = (panel[0] + 6.0, panel[1] + 6.0);
    assert!(s.control_build.as_ref().unwrap().hits.iter().rev().find(|h| h.within(bg.0, bg.1)).is_some_and(|h| h.tag == "osk:panel"),
        "the press point is the keyboard's background, not a cap");

    let mut src = StaticScene::load(&scene_path()).expect("captured dashboard scene");
    let mut d = dashgo_kiosk::data::DashboardData::default();
    d.settings.profile = "lite".into();
    let (scene, _) = src.build(&d, T0_EPOCH_MS);
    let zone = dashgo_kiosk::time::tz::Zone::load_default();
    let mut ov = OverlaySlot::new();
    ov.open(s.overlay());
    let mut app: Option<Session> = Some(s);
    // The press exactly as the loop delivers it (`input_route::Seam::route`).
    let ev = InputEvent::PointerDown { button: 1, x: bg.0, y: bg.1, t_ms: 1_000 };
    let mut damage = Vec::new();
    {
        let mut seam = Seam { ov: &mut ov, app: &mut app, d: &mut d, scene: &scene, zone: &zone, table: None, vp: (VP_W as f64, VP_H as f64), rp: &mut rp, port: Some(port) };
        seam.press(&ev, bg.0, bg.1, 1_000, &mut damage);
    }
    let pressed_at = control_route::now_ms();
    let c = app.as_mut().and_then(|s| s.control.as_mut()).expect("the console survived the press");
    assert!(!c.tick(pressed_at + 179_000), "a press on the keyboard re-arms the 3-minute window");
    assert!(c.tick(pressed_at + 181_000), "and the window still closes the console afterwards");
}