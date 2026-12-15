#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX59 gate — the Settings card's PRE-ANSWER body and the body-arrival focus jump, driven through
//! the REAL loop (`kiosk::run` + a FakeHost feeding pointer events) against a stub that HOLDS the
//! Lists read until the glass has shown the card open.
//!
//! 1.5.26 paints a body between the press and the answer: `renderCtrlTodo` opens with
//! `wrap.replaceChildren(ctrlStateCard("loading","Loading Lists","Checking local Lists state.
//! Microsoft To Do is optional."))` (`control-todo.js:128`) and every real row is created inside the
//! `.then`. FX57 moved that read onto the console's request lane, so the press now returns before the
//! body exists — and the native painted NOTHING in that window (the card frame stayed the 127 px
//! closed header). This gate reads the presented pixels:
//!
//! * while the stub holds the answer, the card's body must carry the loading card's ink (base: none);
//! * when the answer lands, `focusCtrlSection`'s rule (`control-navigation.js:105-125`, quoted below)
//!   must bring the card into the port — the reference's `scrollIntoView` runs from `ctrlAfterPaint`,
//!   i.e. AFTER the frame that paints the body (base: the card stayed at the fold with its body
//!   below it, and the household saw a press that looked like it had done nothing).
//!
//! The discriminator is the stub's own `answered` flag, never the clock (FX49's lesson: a FakeHost's
//! virtual time outruns the worker threads).
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, RunOpts, StaticScene, run};
use tiny_skia::Pixmap;

const VP_W: usize = 1920;
/// A PINNED wall clock (midday), so night dim / burn-in shift cannot move what these frames read.
const T0_EPOCH_MS: i64 = 1_781_050_400_000;
/// The captured dashboard's moon tile (the console's own launcher gesture).
const MOON: (f64, f64) = (92.0, 1018.5);
/// The console's page port at 1920x1080: `[263,258,1394,715]` (`control_messages_anchor`, gated by
/// `control_scroll_expand`), so the port's rows are `258..973`.
const ROW0: usize = 258;
const ROW1: usize = 973;
/// The summary's title run starts at `card.x + 29` and is left-aligned: its ink rows are the header's
/// own fingerprint (`control_messages_anchor`'s TITLE_X).
const TITLE_X: (usize, usize) = (292, 700);
/// `summary::after` is a 44x44 box at `card.x + card.w - 73`, so an 80 px strip holds it whole.
const CARET_X: (usize, usize) = (1560, 1640);
/// A `--ctrl-line-soft` border (`rgb(48,50,57)`, sum 155) against a card fill (~16,16,19, sum 51).
const BRIGHT: u32 = 110;
/// How many rows of a strip must be bright to count as a border/caret edge, not a glyph.
const EDGE: u16 = 30;
/// The Lists card's painted `[y, h]` at scroll 0 is read from the painter at run time (`drive`): the
/// card stack moved when the profile card retired (D52), and the CLOSED header is the base tier's
/// 89 px (the retired lite rule painted 127). A hard-coded fold row read the wrong band.
/// The stub refuses this long before it gives up (a frame always releases it first).
const HOLD_MS: u64 = 3_000;

// ---- the stub -----------------------------------------------------------------------------------

/// `GET /api/todo/status`'s answer — a local-only Lists document, so the body is the tall unlinked
/// one the household sees (its `ctrlStateCard("info", …)` + the action groups).
const LISTS: &str = r#"{"source":"local","state":"local","syncMode":"local","syncActive":false,"dashboardDock":false,"dashboardDockSlots":{"todo":true,"grocery":false},"lists":[{"id":"local-todo","displayName":"To Do","origin":"local"},{"id":"local-grocery","displayName":"Grocery","origin":"local"}],"map":{"todo":"local-todo","grocery":"local-grocery"},"archives":[]}"#;

/// A control server whose answer to `/api/todo/status` is withheld until `release`.
struct Stub {
    port: u16,
    /// The held request has reached the wire.
    got: Arc<AtomicBool>,
    /// The held path's answer has been WRITTEN — the request is no longer outstanding.
    answered: Arc<AtomicBool>,
    /// Let the held answer go.
    release: Arc<AtomicBool>,
}

impl Stub {
    fn start() -> Stub {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind the console's control port");
        let port = l.local_addr().unwrap().port();
        let got = Arc::new(AtomicBool::new(false));
        let answered = Arc::new(AtomicBool::new(false));
        let release = Arc::new(AtomicBool::new(false));
        {
            let (got, answered, release) = (got.clone(), answered.clone(), release.clone());
            thread::spawn(move || {
                for c in l.incoming() {
                    let Ok(mut c) = c else { continue };
                    let mut buf = [0u8; 8192];
                    let n = c.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        continue;
                    }
                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                    let mut it = text.lines().next().unwrap_or("").split(' ');
                    let _m = it.next().unwrap_or("");
                    let path = it.next().unwrap_or("").split('?').next().unwrap_or("").to_string();
                    if path == "/api/todo/status" {
                        got.store(true, Ordering::SeqCst);
                        let until = Instant::now() + Duration::from_millis(HOLD_MS);
                        while !release.load(Ordering::SeqCst) && Instant::now() < until {
                            thread::sleep(Duration::from_millis(1));
                        }
                        answered.store(true, Ordering::SeqCst);
                    }
                    let body = serve(&path);
                    let r = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
                    let _ = c.write_all(r.as_bytes());
                }
            });
        }
        Stub { port, got, answered, release }
    }
}

/// The console's own answers; every other route is `{}` (a card that reads one paints its empty body).
fn serve(path: &str) -> String {
    match path {
        "/api/lock/status" => r#"{"enabled":false,"available":true,"timeout":"session","options":[]}"#.to_string(),
        "/api/status" => r#"{"wifi":{},"profile":"balanced","profileLabel":"Balanced"}"#.to_string(),
        "/api/todo/status" => LISTS.to_string(),
        _ => "{}".to_string(),
    }
}

// ---- the fake host ------------------------------------------------------------------------------

/// One presented frame, reduced to the two strips the gate reads (rows relative to `ROW0`).
struct Snap {
    t: u64,
    /// The held answer had been written when this frame was presented.
    answered: bool,
    /// Bright-pixel count per row of the title / caret strips.
    title: Vec<u16>,
    caret: Vec<u16>,
}

fn row_bright(d: &[u8], y: usize, x0: usize, x1: usize) -> u16 {
    (x0..x1)
        .filter(|x| {
            let o = (y * VP_W + x) * 4;
            d[o] as u32 + d[o + 1] as u32 + d[o + 2] as u32 > BRIGHT
        })
        .count() as u16
}

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    snaps: Vec<Snap>,
    /// The virtual instant the card's press was delivered.
    press_t: u64,
    /// Frames presented at/after the press, answered or not.
    seen_after_press: usize,
    /// The Lists card's painted closed header at scroll 0: `[top, bottom)`, from the same painter the
    /// loop uses.
    card_top: usize,
    header_bottom: usize,
    released: bool,
    got: Arc<AtomicBool>,
    answered: Arc<AtomicBool>,
    release: Arc<AtomicBool>,
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { T0_EPOCH_MS + self.t as i64 }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let deadline = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        let next = self.queue.first().map_or(u64::MAX, |(t, _)| *t);
        if next > deadline {
            thread::sleep(Duration::from_micros(200));
            if timeout_ms.is_some() {
                self.t = deadline.max(self.t + 1);
            }
            self.maybe_release();
            return Vec::new();
        }
        self.t = self.t.max(next);
        self.maybe_release();
        let mut out = Vec::new();
        while self.queue.first().is_some_and(|(t, _)| *t <= self.t) {
            out.push(self.queue.remove(0).1);
        }
        out
    }

    fn present(&mut self, pm: &Pixmap, _rects: &[[i32; 4]]) {
        let d = pm.data();
        let mut s = Snap { t: self.t, answered: self.answered.load(Ordering::SeqCst), title: Vec::new(), caret: Vec::new() };
        for y in ROW0..ROW1 {
            s.title.push(row_bright(d, y, TITLE_X.0, TITLE_X.1));
            s.caret.push(row_bright(d, y, CARET_X.0, CARET_X.1));
        }
        self.snaps.push(s);
        if self.t >= self.press_t {
            self.seen_after_press += 1;
        }
    }
}

impl FakeHost {
    /// Hold the answer until the glass has painted the card open ONCE: `present` records the frame,
    /// so the pending-body frame this gate reads is guaranteed to have been presented while the
    /// request was still on the wire (the loop only presents when something changed, so a second
    /// frame is not guaranteed — the press ink is not painted on a card summary).
    fn maybe_release(&mut self) {
        if !self.released && self.seen_after_press >= 1 && self.got.load(Ordering::SeqCst) {
            self.released = true;
            self.release.store(true, Ordering::SeqCst);
        }
    }
}

// ---- helpers ------------------------------------------------------------------------------------

fn ptr(up: bool, x: f64, y: f64, t: u64) -> InputEvent {
    if up { InputEvent::PointerUp { button: 1, x, y, t_ms: t } } else { InputEvent::PointerDown { button: 1, x, y, t_ms: t } }
}

/// A press at `(x, y)` as down+up 60 ms apart (1.5.26 commits the tap on RELEASE, `tap.js:251`).
fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, ptr(false, x, y, t)));
    q.push((t + 60, ptr(true, x, y, t + 60)));
}

fn no_fonts() -> bool { std::env::var("DASHGO_KIOSK_FONTS").is_err() }

/// The Settings tab and the Lists card header, read from the SAME painter the loop paints with.
fn boxes(port: u16) -> ([f64; 4], [f64; 4]) {
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::app_route::Session;
    use dashgo_kiosk::render::{load_faces, Replay};
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let mut s = Session::open_control_at("dashboard-control", Some(port), (1920.0, 1080.0), "full", Fresh::default(), 1_797_000_000_000, &mut rp)
        .expect("the console mounts");
    let tab = s.control_build.as_ref().expect("painted").hits.iter().find(|h| h.tag == "tab:control").expect("the Settings tab").rect;
    s.tap_control(tab[0] + tab[2] / 2.0, tab[1] + tab[3] / 2.0, 1_797_000_000_100, &mut rp);
    // Four Settings cards after the profile card retired (D52): Security 0, Location 1, People 2, Lists 3.
    let card = s.control_build.as_ref().expect("painted").hits.iter().find(|h| h.tag == "sec:3").expect("the Lists card header").rect;
    (tab, card)
}

/// Drive the loop: moon triple tap → Settings → open the Lists card, with its read HELD.
fn drive(stub: &Stub) -> FakeHost {
    let (tab, card) = boxes(stub.port);
    let (card_top, header_bottom) = (card[1].round() as usize, (card[1] + card[3]).round() as usize);
    assert!(header_bottom - card_top > 60, "the Lists card paints a header band: {card:?}");
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 {
        press(&mut q, 100 + i * 180, MOON.0, MOON.1);
    }
    press(&mut q, 700, tab[0] + tab[2] / 2.0, tab[1] + tab[3] / 2.0);
    press(&mut q, 1100, card[0] + card[2] / 2.0, card[1] + card[3] / 2.0);
    let mut h = FakeHost {
        t: 0,
        queue: q,
        snaps: Vec::new(),
        press_t: 1160,
        seen_after_press: 0,
        card_top,
        header_bottom,
        released: false,
        got: stub.got.clone(),
        answered: stub.answered.clone(),
        release: stub.release.clone(),
    };
    let mut src = StaticScene::load(&format!("{}/fixtures/visual/scenes/dash_1920x1080.json", env!("CARGO_MANIFEST_DIR")))
        .expect("captured dashboard scene");
    let opts = RunOpts { port: Some(stub.port), seconds: Some(2_600), scene: None, png: None, messages: None };
    let _sum = run(&mut h, &opts, &mut src, None);
    h
}

/// The rows that carry a horizontal edge (a card border, a caret's border box) in `strip`.
fn edges(v: &[u16]) -> Vec<usize> {
    (0..v.len()).filter(|i| v[*i] >= EDGE).map(|i| i + ROW0).collect()
}

/// The rows in `[from, to)` that carry any ink at all.
fn ink_rows(s: &Snap, from: usize, to: usize) -> usize {
    (from..to.min(ROW1)).filter(|y| s.title[y - ROW0] >= 4).count()
}

#[test]
fn a_card_owed_its_body_paints_the_pre_answer_card_in_the_opening_frame() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let stub = Stub::start();
    let h = drive(&stub);
    let held: Vec<&Snap> = h.snaps.iter().filter(|s| s.t >= 1_160 && !s.answered).collect();
    assert!(!held.is_empty(), "a frame reached the glass after the press while the read was on the wire");
    // The LAST held frame is the settled pending paint (the press-ink clear has run).
    let pending = held[held.len() - 1];
    // `renderCtrlTodo` paints `ctrlStateCard("loading","Loading Lists",…)` before it awaits: the card's
    // body carries that card's title + detail + border under a header that is still at the fold.
    let body = ink_rows(pending, h.header_bottom + 2, ROW1 - 2);
    assert!(body > 0, "the card paints its pre-answer body (the loading state card) in the opening frame; \
        rows {}..{ROW1} of the page carried no ink at t={}", h.header_bottom, pending.t);
    // The loading card starts directly under the header (`ctrlStateCard` is the body's FIRST child),
    // so its title/detail ink is in the 44 rows below the header — not stray ink lower in the port.
    let head_of_body = ink_rows(pending, h.header_bottom + 2, h.header_bottom + 44);
    assert!(head_of_body > 0, "the loading card's title/detail paints under the header at t={} ({body} rows of ink in the whole body band)", pending.t);
    // …and the header has NOT been scrolled: the card is still the fold's 127 px header, so its top
    // band is untouched (the focus jump is the answer's job, below).
    let e = edges(&pending.caret);
    assert!(
        e.iter().any(|y| *y >= h.card_top && *y < h.header_bottom),
        "the card header is still at the fold ({}..{}) while its body is owed: {e:?}",
        h.card_top,
        h.header_bottom
    );
}

#[test]
fn the_body_arriving_brings_the_card_into_the_port() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let stub = Stub::start();
    let h = drive(&stub);
    assert!(h.snaps.iter().any(|s| s.answered), "the held answer was released and adopted");
    let last = h.snaps.last().expect("the loop presented at least one frame");
    assert!(last.answered, "the frame under test is the one after the body landed");
    // `focusCtrlSection` (`control-navigation.js:110-125`): the card does not fit the port, so
    // `block:"nearest"` brings its TOP to the port's top band — every card header above it is scrolled
    // out, and the Lists card is the LAST card, so no header is left in the port's lower half.
    let e = edges(&last.caret);
    let below = e.iter().filter(|y| **y > 400).count();
    assert_eq!(below, 0, "the opened card's body is brought into the port: no card header is left below \
        y 400 after the body landed, got edges {e:?}");
    let top = e.first().copied().unwrap_or(0);
    assert!(top >= ROW0 && top <= ROW0 + 40, "the card's top is brought to the port's top band ({ROW0}..{}): {e:?}", ROW0 + 40);
}
