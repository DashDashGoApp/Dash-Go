#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX14 — the Control console's COLLAPSIBLE CARDS through the REAL frame loop.
//!
//! The owner's report ("most items in the settings menu still have issues expanding and collapsing
//! and the buttons within are misaligned slightly at times") is a LIVE-surface complaint, and the
//! seam-only console tests (`Session::tap`) cannot see any of these classes:
//!
//! 1. **Hit rects were not clipped to the page's scroll port.** At `scroll: 0` every header is
//!    inside `#ctrlmain .ctrlpage.show` (`layout.css:62-78`), so the default captures and every
//!    seam test agree. Once the page is scrolled, a card header sits at a NEGATIVE page y and its
//!    hit box (hit order = paint order, so it beats the tab rail painted earlier) still covers the
//!    rail: pressing a tab toggled a card instead and the console could not be left at all. 1.5.26
//!    cannot hit scrolled-out content (`overflow-y:auto` clips the paint AND the hit test).
//! 2. **Overview's `Device status` header had no tap arm at all** — the page's `data-default-open`
//!    card painted a `sec:status` hit box that no page router claimed, so a press on it rebuilt
//!    nothing (`Act::None`) and the card could never be collapsed or reopened.
//! 3. **A collapsing card left `scrollTop` past the new `scrollHeight`.** `collapse` shrinks the
//!    page; WebKit clamps the scroller's offset on the same layout pass, so the page never shows a
//!    blank tail. The port kept the old offset, painting the whole page shifted up out of the port.
//!
//! Every press here is a real `TouchBegin`/`TouchEnd` pair delivered to `kiosk::run` over the
//! captured dashboard (moon triple-tap opens the console), and every assertion reads the frames the
//! loop PRESENTED.
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, RunOpts, StaticScene, run};
use tiny_skia::Pixmap;

const VP_W: usize = 1920;

/// A PINNED wall clock (midday), so night dim / burn-in shift cannot move what these tests read.
const T0_EPOCH_MS: i64 = 1_781_050_400_000;

/// The console's accent (`scene_build/control.rs` `ACCENT`) as a loose predicate: the painted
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

#[derive(Clone, Debug)]
struct Snap {
    t: u64,
    /// x-span of the tab rail's accent underline (`None` = no console, or no `cbtn.on`).
    underline: Option<(i32, i32)>,
    /// Digest of the console's page body.
    body: u64,
}

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    snaps: Vec<Snap>,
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
        let mut underline: Option<(i32, i32)> = None;
        for y in 140..330usize {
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
        for y in (280..980).step_by(3) {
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
    if up { InputEvent::PointerUp { button: 1, x, y, t_ms: t } } else { InputEvent::PointerDown { button: 1, x, y, t_ms: t } }
}

/// A press at `(x, y)` as down+up 60 ms apart (1.5.26 commits the tap on RELEASE, `tap.js:251`).
fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, ptr(false, x, y, t)));
    q.push((t + 60, ptr(true, x, y, t + 60)));
}

/// One wheel notch (down) at `(x, y)`.
fn wheel(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, InputEvent::Wheel { x, y, up: false }));
}

/// The captured dashboard's moon tile (the console's own launcher gesture).
const MOON: (f64, f64) = (92.0, 1018.5);

fn scene_path() -> String {
    format!("{}/fixtures/visual/scenes/dash_1920x1080.json", env!("CARGO_MANIFEST_DIR"))
}

fn no_fonts() -> bool {
    std::env::var("DASHGO_KIOSK_FONTS").is_err()
}

/// A free-but-DEAD loopback port: bound once so the kernel hands out a unique number, then closed so
/// nothing answers. FX50: the console's request lane is keyed per PORT, and cargo runs a binary's
/// tests on parallel threads — two consoles sharing one dead port refuse each other's reads (the
/// lane's one-in-flight rule) and paint different layouts. A port per test keeps them independent;
/// the console still sees a control server that is simply not there, which is the point.
fn dead_port() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").expect("bind a throw-away port");
    let p = l.local_addr().unwrap().port();
    drop(l);
    p
}

/// Run the loop over the captured dashboard with `q` and return every presented frame.
fn drive(q: Vec<(u64, InputEvent)>, seconds: u64) -> Vec<Snap> { drive_on(dead_port(), q, seconds) }

/// Run the loop with the console's control server on `port`.
fn drive_on(port: u16, q: Vec<(u64, InputEvent)>, seconds: u64) -> Vec<Snap> {
    let mut h = FakeHost { t: 0, queue: q, snaps: Vec::new() };
    let mut src = StaticScene::load(&scene_path()).expect("captured dashboard scene");
    let opts = RunOpts { port: Some(port), seconds: Some(seconds), scene: None, png: None, messages: None };
    let _sum = run(&mut h, &opts, &mut src, None);
    h.snaps
}

/// A minimal control server: `GET /api/lock/status` (no PIN) and `{}` for every lazy card read, so
/// a card's first open builds its real body instead of the dead-port error line.
fn stub() -> u16 {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let l = TcpListener::bind("127.0.0.1:0").expect("bind the console's control port");
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for c in l.incoming() {
            let Ok(mut c) = c else { continue };
            let mut buf = [0u8; 8192];
            let n = c.read(&mut buf).unwrap_or(0);
            if n == 0 { continue }
            let text = String::from_utf8_lossy(&buf[..n]).to_string();
            let mut it = text.lines().next().unwrap_or("").split(' ');
            let _m = it.next().unwrap_or("");
            let path = it.next().unwrap_or("").to_string();
            let body = match path.split('?').next().unwrap_or("") {
                "/api/lock/status" => r#"{"enabled":false,"available":true,"timeout":"session","options":[]}"#,
                "/api/status" => r#"{"wifi":{},"profile":"balanced","profileLabel":"Balanced"}"#,
                _ => "{}",
            };
            let r = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
            let _ = c.write_all(r.as_bytes());
        }
    });
    port
}

fn last_in(snaps: &[Snap], from: u64, to: u64) -> &Snap {
    snaps.iter().rev().find(|s| s.t >= from && s.t < to).unwrap_or_else(|| {
        panic!("no frame presented in [{from},{to}); presented t: {:?}", snaps.iter().map(|s| s.t).collect::<Vec<_>>())
    })
}

/// A console hit box at 1920x1080, read from the SAME painter/port the loop paints with.
fn hit_box_at(port: u16, tag: &str) -> [f64; 4] {
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::app_route::Session;
    use dashgo_kiosk::render::{load_faces, Replay};
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let s = Session::open_control_at("dashboard-control", Some(port), (1920.0, 1080.0), "full", Fresh::default(), 1_797_000_000_000, &mut rp)
        .expect("the console mounts");
    s.control_build.expect("painted").hits.into_iter()
        .find(|h| h.tag == tag).unwrap_or_else(|| panic!("the console paints no `{tag}` hit box")).rect
}

/// A console hit box with the dead control port (`#ctrlmsg` carries an error line, which moves the
/// rail down: a test must take its boxes from the SAME server state its loop runs against).
fn hit_box(tag: &str) -> [f64; 4] { hit_box_at(dead_port(), tag) }

/// The tab rail's button box at 1920x1080.
fn tab_box(slug: &str) -> [f64; 4] { hit_box(&format!("tab:{slug}")) }

/// A hit box on `tab`'s page, read after switching to it through the painter's own rail hit.
fn hit_box_on(port: u16, tab: &str, tag: &str) -> [f64; 4] {
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::app_route::Session;
    use dashgo_kiosk::render::{load_faces, Replay};
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let mut s = Session::open_control_at("dashboard-control", Some(port), (1920.0, 1080.0), "full", Fresh::default(), 1_797_000_000_000, &mut rp)
        .expect("the console mounts");
    let t = s.control_build.as_ref().expect("painted").hits.iter()
        .find(|h| h.tag == format!("tab:{tab}")).expect("the rail paints every tab").rect;
    let (x, y) = centre(t);
    s.tap_control(x, y, 1_797_000_000_100, &mut rp);
    s.control_build.as_ref().expect("painted").hits.iter()
        .find(|h| h.tag == tag).unwrap_or_else(|| panic!("`{tab}` paints no `{tag}` hit box")).rect
}

fn centre(r: [f64; 4]) -> (f64, f64) { (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0) }

/// The page's own `scrollHeight - clientHeight` once `tag`'s card is OPEN — what a wheel notch can
/// actually move (OT6: the Settings page lost the Performance-profile card, so its max shrank).
fn page_max(port: u16, tab: &str, tag: &str) -> f64 {
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::app_route::Session;
    use dashgo_kiosk::render::{load_faces, Replay};
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let mut s = Session::open_control_at("dashboard-control", Some(port), (1920.0, 1080.0), "full", Fresh::default(), 1_797_000_000_000, &mut rp)
        .expect("the console mounts");
    let t = s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag == format!("tab:{tab}")).expect("tab").rect;
    let (x, y) = centre(t);
    s.tap_control(x, y, 1_797_000_000_100, &mut rp);
    let r = s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag == tag).expect("card").rect;
    let (cx, cy) = centre(r);
    s.tap_control(cx, cy, 1_797_000_000_200, &mut rp);
    s.settle_ctl(2_000, &mut rp);
    s.control_build.as_ref().expect("painted").max_scroll()
}


/// `tag`'s hit box after switching to `tab` and tapping `tag` once — i.e. where the header settles
/// once its own open has scrolled the page (`focusCtrlSection`), so a second press lands on it.
fn box_after_open(port: u16, tab: &str, tag: &str) -> [f64; 4] {
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::app_route::Session;
    use dashgo_kiosk::render::{load_faces, Replay};
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let mut s = Session::open_control_at("dashboard-control", Some(port), (1920.0, 1080.0), "full", Fresh::default(), 1_797_000_000_000, &mut rp)
        .expect("the console mounts");
    let t = s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag == format!("tab:{tab}")).expect("tab").rect;
    let (x, y) = centre(t);
    s.tap_control(x, y, 1_797_000_000_100, &mut rp);
    let r = s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag == tag).expect("card").rect;
    let (x, y) = centre(r);
    s.tap_control(x, y, 1_797_000_000_200, &mut rp);
    // FX59: the card's body arrives on the request lane (FX57) — settle so "where the header
    // settles" is read off the body it really opens with (`control_set_pending` paints the
    // pre-answer card, and the adopt's rebuild re-runs `focusCtrlSection`).
    s.settle_ctl(2_000, &mut rp);
    s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag == tag).expect("the opened card's header").rect
}

/// Open the console on `tab` and scroll the page two notches: the frames this test reads.
fn open_scroll_and_press(tab: &str, target: &str) -> Vec<Snap> {
    let start = tab_box(tab);
    let want = tab_box(target);
    let (sx, sy) = centre(start);
    let (wx, wy) = (500.0, 600.0);
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 {
        press(&mut q, 100 + i * 180, MOON.0, MOON.1);
    }
    press(&mut q, 700, sx, sy);
    wheel(&mut q, 1100, wx, wy);
    wheel(&mut q, 1200, wx, wy);
    let (tx, ty) = centre(want);
    press(&mut q, 1500, tx, ty);
    q.sort_by_key(|(t, _)| *t);
    drive(q, 2400)
}

/// Overview's `Device status` is the page's `data-default-open` card (`index.html:93`). Its header
/// painted a `sec:status` hit box that NO page router claimed, so a press rebuilt nothing and the
/// card could never be collapsed or re-opened: the page was stuck in its boot state.
#[test]
fn the_overview_device_status_card_toggles_through_the_loop() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let (sx, sy) = centre(hit_box("sec:status"));
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 {
        press(&mut q, 100 + i * 180, MOON.0, MOON.1);
    }
    press(&mut q, 700, sx, sy);
    press(&mut q, 1500, sx, sy);
    q.sort_by_key(|(t, _)| *t);
    let snaps = drive(q, 2400);
    let open = last_in(&snaps, 500, 700);
    let closed = last_in(&snaps, 700, 1500);
    assert_ne!(open.body, closed.body, "tapping the Device status header must collapse its body");
    // The collapsed card is shorter, so the cards below it move up: the digest of the page body
    // differs, and the tab rail (painted above the page) is untouched.
    let reopened = last_in(&snaps, 1500, 2400);
    assert_eq!(reopened.body, open.body, "a second tap re-opens the card and restores the page");
}

/// `focusCtrlSection` (`control-navigation.js:105-125`): a card whose body does not fit the page
/// port is scrolled into view when it opens, so the body the user just asked for is visible. On the
/// base commit the page kept its offset, so the People card's body opened entirely below the port
/// and the tap looked like it had done nothing.
#[test]
fn opening_a_card_below_the_fold_brings_its_body_into_the_port() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::app_route::Session;
    use dashgo_kiosk::render::{load_faces, Replay};
    let port = stub();
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let mut s = Session::open_control_at("dashboard-control", Some(port), (1920.0, 1080.0), "full", Fresh::default(), 1_797_000_000_000, &mut rp)
        .expect("the console mounts");
    let t = s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag == "tab:control").unwrap().rect;
    let (tx, ty) = centre(t);
    s.tap_control(tx, ty, 1_797_000_000_100, &mut rp);
    // The Lists card: its unlinked-state body (1015 px) is far taller than the 715 px port.
    let card = s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag == "sec:3").unwrap().rect;
    let (cx, cy) = centre(card);
    s.tap_control(cx, cy, 1_797_000_000_200, &mut rp);
    // FX59: the Lists card's rows are built by its ANSWER (`renderCtrlTodo` renders every group
    // inside the `.then`), and FX57 put that read on the request lane — so the opening frame carries
    // its pre-answer loading state card (`control_set_pending`) and the body lands on the lane.
    s.settle_ctl(2_000, &mut rp);
    let cb = s.control_build.as_ref().expect("painted");
    let frame = cb.cards.iter().find(|(t, _)| t == "sec:3").expect("the Lists card frame").1;
    assert!(frame[3] > 200.0, "the card's body opened (frame {frame:?})");
    // `block:"nearest"`: a card taller than the port aligns its TOP with the port's top band.
    assert!(frame[1] >= cb.page[1] - 0.5 && frame[1] <= cb.page[1] + 6.5,
        "the opened card's top is brought to the port's top band, frame {frame:?} port {:?}", cb.page);
    assert!(s.control.as_ref().unwrap().scroll > 0.0, "the page scrolled to reveal it");
}

/// Collapsing a card while the page is scrolled must land the page exactly where collapsing it at
/// the top would: WebKit clamps `scrollTop` to the new `scrollHeight` in the same layout pass, so
/// the page can never show a blank tail. On the base commit the port kept the old offset and the
/// whole page painted shifted up out of the viewport.
#[test]
fn collapsing_a_card_while_scrolled_clamps_the_page_offset() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let port = stub();
    let tab = hit_box_at(port, "tab:control");
    let (tx, ty) = centre(tab);
    // The People card: its body overflows the page (so the page scrolls after the open) but the
    // CARD still fits the port, so its own open applies no focus scroll.
    let (ox, oy) = centre(hit_box_on(port, "control", "sec:2"));
    // Where the header then sits once its body is open (the collapse press must land there).
    let (_, cy) = centre(box_after_open(port, "control", "sec:2"));
    // A: open the People card, collapse it with the page at the top.
    let mut qa: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 { press(&mut qa, 100 + i * 180, MOON.0, MOON.1); }
    press(&mut qa, 700, tx, ty);
    press(&mut qa, 1100, ox, oy);
    press(&mut qa, 1800, ox, cy);
    qa.sort_by_key(|(t, _)| *t);
    let a = drive_on(port, qa, 2600);
    let top = last_in(&a, 1800, 2600).body;
    // FX59: the People body is answer-built and rides the request lane, so the open press paints the
    // pre-answer card (`control_set_pending`) and the roster lands on the lane between the open and
    // the collapse — the loop must PRESENT it, or the two runs below would compare one pending card
    // against another (and the notch in B would have nowhere to scroll).
    assert_ne!(last_in(&a, 1160, 1800).body, last_in(&a, 700, 1160).body,
        "the People answer repainted the page before the collapse press");
    // B: the same, but one wheel notch first, then collapse the same card.
    let mut qb: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 { press(&mut qb, 100 + i * 180, MOON.0, MOON.1); }
    press(&mut qb, 700, tx, ty);
    press(&mut qb, 1100, ox, oy);
    // One notch (120 px), clamped to what the page can actually scroll: the header must be pressed
    // where it NOW sits, or the collapse lands on the card above it.
    let step = page_max(port, "control", "sec:2").min(120.0);
    assert!(step > 1.0, "the People card overflows the port (max {step})");
    wheel(&mut qb, 1300, 500.0, 600.0);
    press(&mut qb, 1800, ox, cy - step);
    qb.sort_by_key(|(t, _)| *t);
    let b = drive_on(port, qb, 2600);
    let scrolled_then_collapsed = last_in(&b, 1800, 2600).body;
    assert_eq!(scrolled_then_collapsed, top,
        "a collapse at the page bottom must clamp to the same frame as a collapse at the top");
}

/// The tab rail must stay live while a page is scrolled. On the base commit the scrolled page's
/// card headers kept unclipped hit boxes over the rail (hit order = paint order), so this press
/// toggled `sec:content:1` and the underline never left Messages.
#[test]
fn a_scrolled_page_never_swallows_a_tab_press() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let content = tab_box("content");
    let overview = tab_box("overview");
    let snaps = open_scroll_and_press("content", "overview");
    // The scrolled Messages page is painted with its own underline (the scroll itself repaints).
    let scrolled = last_in(&snaps, 1200, 1500);
    let (a, b) = scrolled.underline.unwrap_or_else(|| panic!("the rail keeps its underline while scrolled: {scrolled:?}"));
    assert!(f64::from(a) >= content[0] && f64::from(b) <= content[0] + content[2],
        "Messages still carries the underline after the wheel, got x {a}..{b} in {content:?}");
    // The tab press must switch the page even though the page below it is scrolled.
    let after = last_in(&snaps, 1500, 2400);
    let (a1, b1) = after.underline.unwrap_or_else(|| panic!("the console is still painted: {after:?}"));
    assert!(f64::from(a1) >= overview[0] && f64::from(b1) <= overview[0] + overview[2],
        "the Overview tab must take the press while Messages is scrolled, got x {a1}..{b1} in {overview:?}");
}
