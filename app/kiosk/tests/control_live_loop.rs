#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F22a LIVE-LOOP gate — the Dashboard Control console must answer presses *through the frame
//! loop*, not only through `Session::tap`.
//!
//! `control_live.rs` calls `Session::tap` directly, so it cannot see the loop's own contracts:
//! 1. the clock it hands the session (`frame_step::Step::now_ms` is MONOTONIC ms since start),
//!    while `open_control` pins the console's idle window to the WALL clock
//!    (`control_route.rs:24` → `now_ms()`; `POPUP_IDLE_MS`, `popup-overlays.js:2,33-40`);
//! 2. what the loop does when the console says "close" (`tick_control`'s `true` = close the
//!    surface, `control-lifecycle.js:70`).
//!
//! On the device both were wrong: a single tap on the Display tab did nothing at all (the console
//! was already `closed` — its `tick` compared the wall-clock `last_input_ms` with the monotonic
//! now, so the very first frame after opening looked ~56 years idle — and `tick_open` re-opened
//! the painted, dead surface instead of closing it).
//!
//! This test drives `kiosk::run` end to end over the CAPTURED dashboard (`dash_1920x1080.json`,
//! real owner keys): moon triple-tap → console, Display tab press, close control, re-open, Escape.
//! It reads the frames the loop PRESENTED (not a function's return value): the tab rail's accent
//! underline says which page is active, and a body-region digest says which page is painted.
use dashgo_kiosk::input::keys::KeyEvent;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, RunOpts, StaticScene, run};
use tiny_skia::Pixmap;

const VP_W: usize = 1920;

/// The console's accent (`scene_build/control.rs:70` `ACCENT`) as a loose predicate: the painted
/// underline is anti-aliased, so match the hue, not the byte.
fn accentish(d: &[u8], o: usize) -> bool {
    // FX96 item 13: the rail marks the active tab with the `--ctrl-accent-bg` FILL only (the 2 px
    // `::after` accent underline is gone), so the predicate follows the FILL: accent #8fc4a6 mixed
    // 16 % into the panel is ~rgb(36,45,43) and its border ~rgb(98,140,120) — both green-leaning,
    // both inside the selected button. The rail's own fill (16,16,19) is neutral, so `g >= r + 6`
    // separates them without matching the grey close control or the head.
    let (r, g, b) = (d[o] as i32, d[o + 1] as i32, d[o + 2] as i32);
    g >= r + 6 && g >= b + 1 && g > 24
}

/// One presented frame, reduced to what the gates read.
#[derive(Clone, Debug)]
struct Snap {
    /// `host.now_ms()` when the frame was presented.
    t: u64,
    /// x-span of the tab rail's accent underline (`None` = no console, or no `cbtn.on`).
    underline: Option<(i32, i32)>,
    /// Digest of the console's PAGE BODY (fully inside the panel at 1920x1080).
    body: u64,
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
    presented: usize,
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
        self.presented += 1;
        let d = pm.data();
        // The rail's selected button carries the accent FILL, and its y follows the measured head
        // line box (`control.rs:251-275`): the rail is rows 239..287 (48 px buttons from 239) under
        // the head, so scan 140..288. OT6: the band used to run to 330, which now reaches the page's
        // own top — the BALANCED tier lays the Overview status card's green `ok` chips out there, and
        // they are accentish enough to swallow the scan.
        let mut underline: Option<(i32, i32)> = None;
        for y in 140..288usize {
            for x in 0..VP_W {
                let o = (y * VP_W + x) * 4;
                if accentish(d, o) {
                    underline = Some(match underline {
                        Some((a, b)) => (a.min(x as i32), b.max(x as i32)),
                        None => (x as i32, x as i32),
                    });
                }
            }
        }
        let mut body: u64 = 0xcbf2_9ce4_8422_2325;
        for y in (300..900).step_by(3) {
            for x in (300..1600).step_by(3) {
                let o = (y * VP_W + x) * 4;
                for c in 0..3 {
                    body ^= d[o + c] as u64;
                    body = body.wrapping_mul(0x0000_0100_0000_01b3);
                }
            }
        }
        self.snaps.push(Snap { t: self.t, underline, body });
    }
}

fn ptr(up: bool, x: f64, y: f64, t: u64) -> InputEvent {
    if up {
        InputEvent::PointerUp { button: 1, x, y, t_ms: t }
    } else {
        InputEvent::PointerDown { button: 1, x, y, t_ms: t }
    }
}

/// A press at `(x, y)` delivered as down+up 60 ms apart.
fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, ptr(false, x, y, t)));
    q.push((t + 60, ptr(true, x, y, t + 60)));
}

/// The captured dashboard's `span.moon[0]>svg[0]` box is `[50, 976.5, 84, 84]` → (92, 1018.5),
/// the same point the device's triple-tap uses.
const MOON: (f64, f64) = (92.0, 1018.5);

/// The console's own painted hit boxes for `tag`, read from the SAME painter at the SAME viewport
/// (never a hard-coded pixel: the rail's y follows the measured 24 px head line box, which differs
/// between the rig's fonts and the device's, and the tab's x follows the panel's 1480 px media tier).
fn console_hits() -> Vec<(String, [f64; 4])> {
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::app_route::Session;
    use dashgo_kiosk::render::{load_faces, Replay};
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let s = Session::open_control_at("dashboard-control", Some(1), (1920.0, 1080.0), "full",
        Fresh::default(), 1_797_000_000_000, &mut rp).expect("the console mounts without a server");
    s.control_build.expect("the console painted").hits.into_iter().map(|h| (h.tag, h.rect)).collect()
}

/// Centre of the painted hit box tagged `tag`.
fn centre_of(tag: &str) -> (f64, f64, [f64; 4]) {
    let (t, r) = console_hits().into_iter().find(|(t, _)| t == tag)
        .unwrap_or_else(|| panic!("the console paints no `{tag}` hit box"));
    let _ = t;
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, r)
}

fn scene_path() -> String {
    format!("{}/fixtures/visual/scenes/dash_1920x1080.json", env!("CARGO_MANIFEST_DIR"))
}

/// Drive the real loop: moon triple-tap (t=100..460) → Display tab (1500) → close (2500) →
/// moon triple-tap again (3000..3460) → Escape (3600). Returns every presented frame.
fn drive() -> Vec<Snap> {
    let (dx, dy, _) = centre_of("tab:display");
    let (cx, cy, _) = centre_of("close");
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 {
        press(&mut q, 100 + i * 180, MOON.0, MOON.1);
    }
    press(&mut q, 1500, dx, dy);
    press(&mut q, 2500, cx, cy);
    for i in 0..3u64 {
        press(&mut q, 3000 + i * 230, MOON.0, MOON.1);
    }
    q.push((3600, InputEvent::Key { key: KeyEvent::synthetic("Escape"), down: true }));
    q.sort_by_key(|(t, _)| *t);
    let mut h = FakeHost { t: 0, queue: q, snaps: Vec::new(), presented: 0 };
    let mut src = StaticScene::load(&scene_path()).expect("captured dashboard scene");
    let opts = RunOpts { port: Some(1), seconds: Some(4200), scene: None, png: None, messages: None };
    let _sum = run(&mut h, &opts, &mut src, None);
    h.snaps
}

/// The last frame presented in `[from, to)`.
fn last_in(snaps: &[Snap], from: u64, to: u64) -> &Snap {
    snaps.iter().rev().find(|s| s.t >= from && s.t < to).unwrap_or_else(|| {
        panic!("no frame presented in [{from},{to}); presented t: {:?}", snaps.iter().map(|s| s.t).collect::<Vec<_>>())
    })
}

#[test]
fn a_display_tab_press_through_the_frame_loop_switches_the_console_page() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let (_, _, ov_box) = centre_of("tab:overview");
    let (_, _, dp_box) = centre_of("tab:display");
    let snaps = drive();
    // The plain dashboard, before the moon triple-tap: the fold witness every close is measured to.
    let base = last_in(&snaps, 0, 460).body;

    // The moon triple-tap opened the console THROUGH THE LOOP (fired at the third release, t=460),
    // and it painted Overview. The Display press is the frame at t=1500, so the last Overview frame
    // before it is the t=1000 clock tick.
    let overview = last_in(&snaps, 500, 1500);
    let (a0, b0) = overview.underline.unwrap_or_else(|| panic!("the console's tab underline is painted: {overview:?}"));
    // FX96 item 13: the marker is the selected button's accent FILL, so its span is the button's own
    // (anti-aliased at both edges) — one pixel of slack either side, where the underline used to be
    // inset by 22 %.
    assert!(f64::from(a0) >= ov_box[0] - 1.0 && f64::from(b0) <= ov_box[0] + ov_box[2] + 1.0,
        "Overview carries the underline, got x {a0}..{b0} in {:?}", ov_box);
    assert_ne!(overview.body, base, "the console paints over the dashboard");

    // THE BUG: the Display tab press must switch the page. The underline moves to the second tab
    // and the painted body changes.
    let display = last_in(&snaps, 1500, 2500);
    let (a1, b1) = display.underline.unwrap_or_else(|| panic!("the console is still painted: {display:?}"));
    assert!(f64::from(a1) >= dp_box[0] - 1.0 && f64::from(b1) <= dp_box[0] + dp_box[2] + 1.0,
        "the Display tab must carry the underline after the press, got x {a1}..{b1} in {:?}", dp_box);
    assert_ne!(display.body, overview.body, "the Display page paints a different body than Overview");

    // The close control closes the console: the panel is gone and the dashboard is back, byte for
    // byte in the panel's own body region.
    // The close control's own DOWN event is the frame at t=2500: the console is gone there.
    let closed = last_in(&snaps, 2500, 3000);
    assert_eq!(closed.body, base, "the close control dismissed the console, got {closed:?}");
}

#[test]
fn the_consoles_idle_close_ends_the_surface_instead_of_freezing_it() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let snaps = drive();
    let base = last_in(&snaps, 0, 460).body;
    // Re-opened at t=3460 (the third moon press): the console is back...
    let again = last_in(&snaps, 3460, 3600);
    assert_ne!(again.body, base, "the second moon triple-tap re-opens the console: {again:?}");
    // ...and Escape closes the SURFACE (`closeCtrl`, `control-lifecycle.js:70`): 1.5.26 binds no
    // Escape to `#ctrl`, so the native slot's own rule is the one that runs.
    let after = last_in(&snaps, 3600, 4200);
    assert_eq!(after.body, base, "Escape must close the console, not leave it painted dead: {after:?}");
}

#[test]
fn an_expired_idle_window_closes_the_slot_and_drops_the_session() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::app_route::{self, Session};
    use dashgo_kiosk::kiosk::overlay::OverlaySlot;
    use dashgo_kiosk::render::{load_faces, Replay};
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    // Opened at wall-clock 0, so its last input is ~56 years in the past: `POPUP_IDLE_MS` expired.
    let s = Session::open_control_at("dashboard-control", Some(1), (1920.0, 1080.0), "full",
        Fresh::default(), 0, &mut rp).expect("the console mounts without a server (port closed)");
    let mut ov = OverlaySlot::new();
    ov.open(s.overlay());
    let mut app = Some(s);
    // The loop's per-frame app step. `true` = repaint; a CLOSED console must also end the surface.
    assert!(app_route::tick_open(&mut ov, &mut app, 16, &mut rp), "the expired console reports a change");
    assert!(!ov.is_open(), "the idle close must close the SLOT (`closeCtrl`), not repaint a dead console");
    assert!(app.is_none(), "no session outlives its surface (frame.rs: no surface, no live app)");
}


/// F22i — the Messages page through the REAL loop: moon triple-tap → Messages tab → open the
/// Temporary-messages card (its lazy body and read), then the card's `Add temporary message`
/// through the same `Session::tap_control` the loop calls; the POST is read off a loopback stub.
#[test]
fn a_messages_card_write_fires_through_the_frame_loop() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    let l = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
    let port = l.local_addr().unwrap().port();
    let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in l.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut buf = vec![0u8; 65536];
            let Ok(n) = s.read(&mut buf) else { continue };
            let text = String::from_utf8_lossy(&buf[..n]).to_string();
            log.lock().unwrap().push(text.lines().next().unwrap_or("").to_string());
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}");
        }
    });
    // The boxes the loop will hit: the tab rail, the card's summary, and — after the card opens —
    // its `Restore all`. Read from the SAME painter at the SAME viewport.
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::app_route::Session;
    use dashgo_kiosk::render::{load_faces, Replay};
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let mut s = Session::open_control_at("dashboard-control", Some(port), (1920.0, 1080.0), "full", Fresh::default(), 1_797_000_000_000, &mut rp).expect("console");
    let find = |s: &Session, tag: &str| -> [f64; 4] {
        s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag == tag).unwrap_or_else(|| panic!("no `{tag}` hit")).rect
    };
    let tab = find(&s, "tab:content");
    // Only the ACTIVE page is painted, so the card's summary exists after the tab switch.
    s.tap_control(tab[0] + tab[2] / 2.0, tab[1] + tab[3] / 2.0, 1_797_000_000_050, &mut rp);
    // Card 2 (Temporary messages): its form and `Add temporary message` sit at the TOP of the page,
    // so the write's hit box is inside the panel (card 6's `Restore all` is below the fold).
    let sum = find(&s, "sec:content:1");
    s.tap_control(sum[0] + sum[2] / 2.0, sum[1] + sum[3] / 2.0, 1_797_000_000_100, &mut rp);
    // The card's body is taller than the panel (`#ctrlpanel` ends at y=1000), so the action row is
    // below the fold: one wheel notch (120 px, `wheel_control`) brings it into reach — a press
    // outside the panel would be the slot's dismiss, not the card's button.
    assert!(s.wheel_control(false, &mut rp), "the Messages page scrolls by one notch");
    let restore = find(&s, "msg:temp-add");
    assert!(restore[1] + restore[3] <= 1000.0, "the action row is inside the panel after one notch");
    let cx = restore[0] + restore[2] / 2.0;
    let cy = restore[1] + 6.0;
    // The WRITE, through the session's own press router (`Session::tap_control` — the exact call
    // the loop makes for a press inside the panel).
    s.tap_control(cx, cy, 1_797_000_000_200, &mut rp);
    assert!(
        seen.lock().unwrap().iter().any(|p| p == "POST /api/temporary-messages/add HTTP/1.1"),
        "the card's button must issue its write: {:?}",
        seen.lock().unwrap()
    );
    drop(s);
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 {
        press(&mut q, 100 + i * 180, MOON.0, MOON.1);
    }
    press(&mut q, 1500, tab[0] + tab[2] / 2.0, tab[1] + tab[3] / 2.0);
    press(&mut q, 2200, sum[0] + sum[2] / 2.0, sum[1] + sum[3] / 2.0);
    // The loop paints from `scroll: 0`, so the action row is below the fold there and its press
    // would be the slot's dismiss; the WRITE itself is driven through the session above.
    q.sort_by_key(|(t, _)| *t);
    let mut h = FakeHost { t: 0, queue: q, snaps: Vec::new(), presented: 0 };
    let mut src = StaticScene::load(&scene_path()).expect("captured dashboard scene");
    let opts = RunOpts { port: Some(port), seconds: Some(4200), scene: None, png: None, messages: None };
    let _ = run(&mut h, &opts, &mut src, None);
    // Through the LOOP: the moon triple-tap opened the console, the Messages tab press switched the
    // page and the card press built its lazy body (its own read is the proof — the loop has no
    // `DashboardData` to hand the console, so the write itself is driven through the session above).
    let posts = seen.lock().unwrap().clone();
    assert!(
        posts.iter().filter(|p| p.starts_with("GET /api/temporary-messages")).count() >= 2,
        "the card's body must be built through the loop; saw {posts:?}"
    );
}

/// The Calendars page's own hit boxes: the SAME painter, built with the capture's payload and the
/// page open on its `data-default-open` card (so `cal:*` tags exist exactly as the device paints
/// them — never a hard-coded pixel).
fn cal_hits(msg: &str) -> Vec<(String, [f64; 4])> {
    use dashgo_kiosk::data::control_api::{Fresh, StatusModel};
    use dashgo_kiosk::kiosk::apps::control::Tab;
    use dashgo_kiosk::render::{load_faces, Replay};
    use dashgo_kiosk::scene_build::control::{self, ControlSpec};
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let v: serde_json::Value = serde_json::from_slice(
        &std::fs::read(format!("{}/fixtures/visual/payload/controlcals.json", env!("CARGO_MANIFEST_DIR"))).expect("payload"),
    )
    .expect("json");
    let m = dashgo_kiosk::data::calendars_api::Manage::from_value(&v["routes"]["/api/calendars/manage"]);
    let st = StatusModel::from_value(&v["status"], &Fresh::default(), 1_797_000_000_000);
    let spec = ControlSpec {
        // The console this loop drives paints the `basic` theme.
        theme: "basic",
        tab: Tab::Calendars,
        locked: false,
        status: Some(&st),
        doctor: None,
        // `#ctrlmsg`'s box shifts the whole page down: a live server leaves it EMPTY, the dead-port
        // helper (`console_hits`) carries an error line. The caller says which state it wants.
        msg,
        pin_notice: "",
        pad_display: "",
        status_open: true,
        more_open: false,
        mapcache_details_open: false,
        health_open: false,
        qa_open: false,
        doctor_stamp: "",
        profile: "full",
        display_open: None,
        display: None,
        content_open: None,
        content: None,
        cal_open: Some(0),
        cal: Some(&m),
        cal_moon: None,
        cal_cache: None,
        cal_sched: None,
        cal_health: None,
        calvis: None,
        system_open: None,
        system: None,
        settings_page: None,
        hsc_edit: None,
        scroll: 0.0,
        now_ms: 1_797_000_000_000,
        vp: (1920.0, 1080.0),
        weather: None,
        maps: None,
        settings: None,
        muted_label: "",
        time_edit: None,
        time_value: "",
    };
    control::build(&spec, (1920.0, 1080.0), "full", &mut rp).hits.into_iter().map(|h| (h.tag, h.rect)).collect()
}

/// A minimal loopback control server: answers the console's three reads from the capture's payload
/// and records every request line it saw, so the frame loop's write is observable on the SERVER.
fn serve(port: u16, seen: std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind(("127.0.0.1", port)).expect("bind the loop's control port");
    let payload: serde_json::Value = serde_json::from_slice(
        &std::fs::read(format!("{}/fixtures/visual/payload/controlcals.json", env!("CARGO_MANIFEST_DIR"))).expect("payload"),
    )
    .expect("json");
    let manage = payload["routes"]["/api/calendars/manage"].clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { return };
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            if n == 0 {
                continue;
            }
            let text = String::from_utf8_lossy(&buf[..n]).to_string();
            let mut first = text.lines().next().unwrap_or("").split(' ');
            let method = first.next().unwrap_or("").to_string();
            let path = first.next().unwrap_or("").to_string();
            seen.lock().unwrap().push(format!("{method} {path}"));
            let body = match path.split('?').next().unwrap_or("") {
                "/api/lock/status" => r#"{"enabled":false}"#.to_string(),
                "/api/status" => r#"{"wifi":{}}"#.to_string(),
                "/api/calendars/manage" => manage.to_string(),
                _ => r#"{"after":2,"ok":true}"#.to_string(),
            };
            let _ = s.write_all(
                format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).as_bytes(),
            );
            let _ = s.flush();
        }
    });
}

/// The Calendars tab press -> the default-open card's read -> `Repair calendar index`, all through
/// the frame loop, with the write observed ON THE SERVER (`POST /api/calendars/manage/repair`).
#[test]
fn a_calendars_card_write_through_the_frame_loop_reaches_the_server() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").expect("probe port");
        l.local_addr().unwrap().port()
    };
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    serve(port, seen.clone());
    // A LIVE server answers every read, so `#ctrlmsg` is empty and the page sits one message box
    // higher than the dead-port tables: both presses are read off a build with `msg: ""`.
    let hits = cal_hits("");
    let centre = |tag: &str| {
        let (_, r) = hits.iter().find(|(t, _)| t == tag).unwrap_or_else(|| panic!("the page paints `{tag}`"));
        (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
    };
    let (dx, dy) = centre("tab:calendars");
    let (rx, ry) = centre("cal:repair");
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 {
        press(&mut q, 100 + i * 180, MOON.0, MOON.1);
    }
    press(&mut q, 1500, dx, dy);
    press(&mut q, 2600, rx, ry);
    q.sort_by_key(|(t, _)| *t);
    let mut h = FakeHost { t: 0, queue: q, snaps: Vec::new(), presented: 0 };
    let mut src = StaticScene::load(&scene_path()).expect("captured dashboard scene");
    // A REAL loader against the stub: the write's `reload_calendars` must re-run it, which is how
    // the live dashboard re-reads /api/calendars (`discoverCalendars();loadCalendars()`).
    let loads = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (n2, p2) = (loads.clone(), port);
    let loader: dashgo_kiosk::kiosk::host::Loader = std::sync::Arc::new(move || {
        n2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        dashgo_kiosk::data::load::load_dashboard(p2)
    });
    let opts = RunOpts { port: Some(port), seconds: Some(3400), scene: None, png: None, messages: None };
    let _sum = run(&mut h, &opts, &mut src, Some(loader));
    let snaps = h.snaps;
    let cal = last_in(&snaps, 1500, 2600);
    // The rail keeps a selected-tab underline (the Display case gates its exact x-span); this page
    // paints its own accent-coloured buttons, so the loose `accentish` scan can only say "present".
    assert!(cal.underline.is_some(), "the console's rail is painted: {cal:?}");
    // The WRITE, seen by the server: the card's `Repair calendar index` posted its exact route.
    let reqs = seen.lock().unwrap().clone();
    assert!(reqs.iter().any(|r| r == "GET /api/calendars/manage"), "the default-open card read: {reqs:?}");
    assert!(reqs.iter().any(|r| r == "POST /api/calendars/manage/repair"), "the card's write fired through the loop: {reqs:?}");
    // ...and its answer repainted the console (`ctrlMsg("Calendar index repaired: 2 active sources.")`).
    let after = last_in(&snaps, 2600, 3400);
    assert_ne!(after.body, cal.body, "the repaired-count message repaints the page");
    // The write also invalidated the dashboard's own data: the loader ran AGAIN inside the loop
    // (`Control::reload_calendars` -> `refresh::Pickup` forces the next fetch), which is the only
    // way a hidden calendar can leave the live picture.
    let n = loads.load(std::sync::atomic::Ordering::SeqCst);
    assert!(n >= 2, "the calendar write must force a dashboard re-read, loader ran {n} time(s)");
}

// ---- F22f: the System page through the frame loop ---------------------------------------------

use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::thread;
use std::sync::{Arc, Mutex};

/// The smallest control server the loop needs: `GET /api/lock/status` (no PIN), `/api/status`, the
/// System page's lazy GETs and the write under test. Every request's `METHOD path` is recorded, so
/// the gate asserts a WRITE really left the device loop, not that a handler was called.
fn system_stub() -> (u16, Arc<Mutex<Vec<String>>>) {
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
                "/api/lock/status" => r#"{"enabled":false,"available":true,"timeout":"session","options":[]}"#.to_string(),
                "/api/status" => r#"{"wifi":{},"profile":"balanced","profileLabel":"Balanced"}"#.to_string(),
                "/api/update/status" => r#"{"installedVersion":"1.5.26","availability":{"ok":true,"updateAvailable":true,"availableVersion":"1.5.27"},"preflight":{"canStart":true,"label":"Ready"},"backupKeep":50,"backups":[]}"#.to_string(),
                "/api/action-history" => r#"{"entries":[]}"#.to_string(),
                // F22j-b: the Settings page's Location card (`renderCtrlLocation`'s CONFIG values).
                "/api/location" => r#"{"lat":0.5,"lon":0.5,"locationName":"Sample Town","city":"Sample Town"}"#.to_string(),
                _ => "{}".to_string(),
            };
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
            let _ = c.write_all(resp.as_bytes());
        }
    });
    (port, seen)
}

/// The console's hit boxes after `presses` (tag, delivered in order) — the same painter, the same
/// viewport, a REAL loopback server so the cards' lazy reads land.
fn hits_after(port: u16, presses: &[&str]) -> Vec<(String, [f64; 4])> {
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::app_route::Session;
    use dashgo_kiosk::render::{load_faces, Replay};
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let mut s = Session::open_control_at("dashboard-control", Some(port), (1920.0, 1080.0), "full", Fresh::default(), 1_797_000_000_000, &mut rp)
        .expect("the console mounts");
    for tag in presses {
        let r = s.control_build.as_ref().expect("painted").hits.iter().find(|h| &h.tag == tag).unwrap_or_else(|| panic!("no `{tag}` hit")).rect;
        s.tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, 1_797_000_000_000, &mut rp);
        // FX57: a card's `data-lazy` read (and every write's re-read) answers on the console's
        // request lane, so the next press is read off a SETTLED build.
        s.settle_ctl(2_000, &mut rp);
    }
    s.control_build.unwrap().hits.into_iter().map(|h| (h.tag, h.rect)).collect()
}

/// Moon triple-tap → System tab → open the Update card → Create backup: the WRITE reaches the
/// control server through the live frame loop (a real loopback POST, not a handler call).
#[test]
fn a_system_tab_card_open_and_write_through_the_frame_loop() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let (port, seen) = system_stub();
    // The tab press and the card's own summary come from the SAME painter the loop paints with.
    let hits = hits_after(port, &["tab:system"]);
    let tab = hits.iter().find(|(t, _)| t == "tab:system").expect("the System tab hit").1;
    let sec0 = hits.iter().find(|(t, _)| t == "sec:0").expect("the Update card's summary hit").1;
    let deeper = hits_after(port, &["tab:system", "sec:0"]);
    let backup = deeper.iter().find(|(t, _)| t == "sys:backup-create").expect("the Create-backup hit").1;
    let centre = |r: [f64; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    let (tx, ty) = centre(tab);
    let (cx, cy) = centre(sec0);

    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 {
        press(&mut q, 100 + i * 180, MOON.0, MOON.1);
    }
    press(&mut q, 700, tx, ty); // System tab
    press(&mut q, 1100, cx, cy); // open Update / Restore / Backup
    let (bx, by) = centre(backup);
    press(&mut q, 1500, bx, by); // Create backup
    q.sort_by_key(|(t, _)| *t);
    let mut h = FakeHost { t: 0, queue: q, snaps: Vec::new(), presented: 0 };
    let mut src = StaticScene::load(&scene_path()).expect("captured dashboard scene");
    let opts = RunOpts { port: Some(port), seconds: Some(2300), scene: None, png: None, messages: None };
    let _sum = run(&mut h, &opts, &mut src, None);

    let seen = seen.lock().unwrap().clone();
    assert!(seen.iter().any(|r| r == "GET /api/update/status"), "the card's lazy read left the loop: {seen:?}");
    assert!(seen.iter().any(|r| r == "POST /api/backup"), "Create backup's POST left the loop: {seen:?}");
    assert!(!h.snaps.is_empty(), "the loop presented frames");
}

/// F22j-b: moon triple-tap → Settings tab → open the Location card → the card's `GET /api/location`
/// leaves the loop against the real loopback stub and the PAINTED frame carries the card body (the
/// `set:loc:edit` action the body builds is in the frame's own hit list).
#[test]
fn a_settings_location_card_open_through_the_frame_loop_reads_the_server() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let (port, seen) = system_stub();
    let hits = hits_after(port, &["tab:control"]);
    let tab = hits.iter().find(|(t, _)| t == "tab:control").expect("the Settings tab hit").1;
    // OT6: the Settings page's cards are Security 0, Location 1, People 2, Lists 3.
    let sec2 = hits.iter().find(|(t, _)| t == "sec:1").expect("the Location card's summary hit").1;
    let deeper = hits_after(port, &["tab:control", "sec:1"]);
    assert!(deeper.iter().any(|(t, _)| t == "set:loc:edit"), "the opened card paints its Change-location action");
    let centre = |r: [f64; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    let (tx, ty) = centre(tab);
    let (cx, cy) = centre(sec2);

    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 {
        press(&mut q, 100 + i * 180, MOON.0, MOON.1);
    }
    press(&mut q, 700, tx, ty); // Settings tab
    press(&mut q, 1100, cx, cy); // open Location
    q.sort_by_key(|(t, _)| *t);
    let mut h = FakeHost { t: 0, queue: q, snaps: Vec::new(), presented: 0 };
    let mut src = StaticScene::load(&scene_path()).expect("captured dashboard scene");
    let opts = RunOpts { port: Some(port), seconds: Some(2300), scene: None, png: None, messages: None };
    let _sum = run(&mut h, &opts, &mut src, None);

    let seen = seen.lock().unwrap().clone();
    assert!(seen.iter().any(|r| r == "GET /api/location"), "the card's lazy read left the loop: {seen:?}");
    assert!(!h.snaps.is_empty(), "the loop presented frames");
}
