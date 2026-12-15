#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX63 gate — the Display page's PRE-ANSWER cards and the `inputEpoch` scroll guard.
//!
//! 1.5.26's six `details.ctrlsec[data-lazy]` cards split three ways between the press that opens one
//! and the answer to its read (quoted in `scene_build/control_disp_pending.rs`):
//!
//! * Theme — `renderCtrlTheme` awaits FIRST and clears inside the callback (`control-theme.js:1-5`,
//!   `row.innerHTML=""` at `:9`), so the host is EMPTY until the catalogue answers. The port painted
//!   an intro built from an empty catalogue, which the reference never shows;
//! * Visual style / Dashboard display / Screen controls — the renderers never await: the whole card
//!   comes from `SETTINGS`/`CONFIG` the console already holds;
//! * Weather & alerts / Event maps & cache — `ctrlSetLoading(wrap,…)` paints a `ctrlStateCard`
//!   (`control-display-weather.js:37`, `control-cache.js:86`) before the `await`.
//!
//! The first three tests read the PRESENTED pixels through the real loop (`kiosk::run` + a FakeHost)
//! against a stub that HOLDS the read until the glass has shown the card open. The last three drive
//! the same press router (`Session::tap_control` → `Act::Rebuild` → `focusCtrlSection`'s deferred
//! re-run on the adopt) and assert the exact painted geometry, because on a page that is a stack of
//! equal-height cards a pixel band cannot tell the opened card's header from the one beneath it.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::{Host, RunOpts, StaticScene, run};
use dashgo_kiosk::render::{load_faces, Replay};
use tiny_skia::Pixmap;

const VP_W: usize = 1920;
/// A PINNED wall clock (midday), so night dim / burn-in shift cannot move what these frames read.
const T0_EPOCH_MS: i64 = 1_781_050_400_000;
/// The captured dashboard's moon tile (the console's own launcher gesture).
const MOON: (f64, f64) = (92.0, 1018.5);
/// The console's page port at 1920x1080 (`control_messages_anchor`): rows `258..973`.
const ROW0: usize = 258;
const ROW1: usize = 973;
/// The page body's LEFT column: card bodies are left-aligned at `bx + 15` (~290), while a card
/// summary's title is CENTRED in the card (`control_overview::section`), i.e. around x 900 — so this
/// strip sees body ink and never a header title. A card's own full-width border rows still land in
/// it, which is why the bands below start below the next card's top edge.
const BODY_X: (usize, usize) = (292, 700);
/// A `--ctrl-line-soft` border (`rgb(48,50,57)`, sum 155) against a card fill (~16,16,19, sum 51).
const BRIGHT: u32 = 110;
/// The Display cards' bands, measured from a card's OWN frame top: an open card's body content
/// starts ~100 px down (`SEC_BODY_TOP` 98 + the body's own padding), and the open frame is
/// 102 + body + 29 = 127 tall, so a band at +106..+124 lies inside the body and clear of the
/// frame's bottom border. The card tops themselves are READ FROM THE BUILD (`card_tops`) rather
/// than pinned: FX96 item 13 took the tab rail from 52 to 48 px, moving every card up 4 px
/// (card 0 is at 266, not the 1.5.26 capture's 270).
const BODY_INSET: usize = 102;
/// The stub refuses this long before it gives up (a frame always releases it first).
const HOLD_MS: u64 = 3_000;

// ---- the stub -----------------------------------------------------------------------------------

/// A control server that withholds `hold`'s answer until `release`.
struct Stub {
    port: u16,
    /// The held request has reached the wire.
    got: Arc<AtomicBool>,
    /// The held path's answer has been WRITTEN — the request is no longer outstanding.
    answered: Arc<AtomicBool>,
    release: Arc<AtomicBool>,
}

impl Stub {
    fn start(hold: &'static str) -> Stub {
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
                    if path == hold {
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

    /// Let the held answer go (the FX63-2 tests do this AFTER the household's input).
    fn open(&self) {
        self.release.store(true, Ordering::SeqCst);
    }
}

/// The console's own answers; every other route is `{}`.
fn serve(path: &str) -> String {
    match path {
        "/api/lock/status" => r#"{"enabled":false,"available":true,"timeout":"session","options":[]}"#.to_string(),
        "/api/status" => r#"{"wifi":{},"profile":"balanced","profileLabel":"Balanced"}"#.to_string(),
        "/api/themes" => r#"{"themes":["basic","highcontrast"],"current":"basic","base":"basic","seasonal":false}"#.to_string(),
        "/api/weather" => r#"{"sourceHealth":[{"id":"primary","label":"Forecast","ok":true,"freshness":"fresh","tier":"primary","daysReturned":7}]}"#.to_string(),
        _ => "{}".to_string(),
    }
}

// ---- the fake host ------------------------------------------------------------------------------

/// One presented frame, reduced to the strip the gates read (rows relative to `ROW0`).
struct Snap {
    t: u64,
    /// The held answer had been written when this frame was presented.
    answered: bool,
    /// Bright-pixel count per row of the body strip.
    ink: Vec<u16>,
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
    press_t: u64,
    seen_after_press: usize,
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
        let mut s = Snap { t: self.t, answered: self.answered.load(Ordering::SeqCst), ink: Vec::new() };
        for y in ROW0..ROW1 {
            s.ink.push(row_bright(d, y, BODY_X.0, BODY_X.1));
        }
        self.snaps.push(s);
        if self.t >= self.press_t {
            self.seen_after_press += 1;
        }
    }
}

impl FakeHost {
    /// Hold the answer until the glass has painted the card open ONCE — so the frame the gate reads
    /// is guaranteed to have been presented while the request was still on the wire.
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

fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, ptr(false, x, y, t)));
    q.push((t + 60, ptr(true, x, y, t + 60)));
}

fn no_fonts() -> bool { std::env::var("DASHGO_KIOSK_FONTS").is_err() }

fn open_console(port: u16) -> (Replay, Session) {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let s = Session::open_control_at("dashboard-control", Some(port), (1920.0, 1080.0), "full", Fresh::default(), 1_797_000_000_000, &mut rp)
        .expect("the console mounts");
    (rp, s)
}

fn hit(s: &Session, tag: &str) -> [f64; 4] {
    s.control_build.as_ref().expect("painted").hits.iter().find(|h| h.tag == tag).unwrap_or_else(|| panic!("{tag} hit")).rect
}

/// The Display page's `tag` card box, read off the SAME painter the loop paints with.
fn boxes(port: u16, tag: &str) -> ([f64; 4], [f64; 4]) {
    let (mut rp, mut s) = open_console(port);
    let tab = hit(&s, "tab:display");
    s.tap_control(tab[0] + tab[2] / 2.0, tab[1] + tab[3] / 2.0, 1_797_000_000_100, &mut rp);
    let card = hit(&s, tag);
    (tab, card)
}

/// The Display page's card frame tops, in PAGE coordinates, read off the SAME build the press
/// router paints (`ControlBuild::cards`, `sec:display:{i}`). FX96 item 13's 48 px rail puts card 0
/// at 266 — 4 px above the 1.5.26 capture's 270 — so the bands derive from here, never from 270.
fn card_tops(port: u16) -> Vec<usize> {
    let (mut rp, mut s) = open_console(port);
    let tab = hit(&s, "tab:display");
    s.tap_control(tab[0] + tab[2] / 2.0, tab[1] + tab[3] / 2.0, 1_797_000_000_100, &mut rp);
    let cb = s.control_build.as_ref().expect("the console painted");
    let mut v: Vec<(String, usize)> = cb
        .cards
        .iter()
        .filter(|(tag, _)| tag.starts_with("sec:display:"))
        .map(|(tag, r)| (tag.clone(), r[1].round() as usize))
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(v.len(), 6, "the Display page paints six cards: {v:?}");
    v.into_iter().map(|(_, y)| y).collect()
}

/// Drive the loop: moon triple tap → Display → open `tag`, with its read HELD.
fn drive(stub: &Stub, tag: &'static str) -> FakeHost {
    let (tab, card) = boxes(stub.port, tag);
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

/// The rows in `[from, to)` that carry any ink at all.
fn ink_rows(s: &Snap, from: usize, to: usize) -> usize {
    (from..to.min(ROW1)).filter(|y| s.ink[y - ROW0] >= 4).count()
}

/// The last frame presented while the held read was still on the wire.
fn held(h: &FakeHost, from: u64) -> &Snap {
    let v: Vec<&Snap> = h.snaps.iter().filter(|s| s.t >= from && !s.answered).collect();
    assert!(!v.is_empty(), "a frame reached the glass after the press while the read was on the wire");
    v[v.len() - 1]
}

// ---- FX63-1: the pre-answer body ----------------------------------------------------------------

/// Weather & alerts: `ctrlSetLoading(wrap,"Loading weather & alerts…","Reading configured source
/// health only after this card opens.")` (`control-display-weather.js:37`) is in the DOM before the
/// `await api("/api/weather")` at `:38` — so the opening frame carries that state card.
#[test]
fn the_weather_card_paints_its_loading_card_before_the_read_answers() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let stub = Stub::start("/api/weather");
    let h = drive(&stub, "sec:display:3");
    let p = held(&h, 1_160);
    // The state card's title (16 px/800 at +12) and detail (14 px at +36) sit at the top of the
    // body: rows WX_BODY+2 .. WX_BODY+66, measured from card 3's own frame top.
    let wx_body = card_tops(stub.port)[3] + BODY_INSET;
    let body = ink_rows(p, wx_body + 2, wx_body + 66);
    assert!(body >= 8, "the card paints its pre-answer body (the loading state card) in the opening \
        frame; rows {}..{} of the page carried {} inked rows", wx_body + 2, wx_body + 66, body);
}

/// Theme: `renderCtrlTheme` (`control-theme.js:1-5`) awaits first and `renderCtrlThemeData` clears
/// the host INSIDE the callback (`:9`), so before the answer the card's body is EMPTY — the card
/// below it is exactly where an open-but-empty card puts it.
#[test]
fn the_theme_card_paints_nothing_until_its_catalogue_answers() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let stub = Stub::start("/api/themes");
    let h = drive(&stub, "sec:display:0");
    let p = held(&h, 1_160);
    // Card 0's open frame runs from its own top to +127 (98 body top + 0 body + 29 tail), so the
    // band +106..+124 sits inside the empty body and clears the frame's bottom border by 2 px.
    // The top is read from the build (item 13: 266), not the capture's 270: with the capture's
    // constant the band ran 4 px low and clipped that border's row instead of the body.
    let top = card_tops(stub.port)[0];
    let from = top + BODY_INSET + 4;
    let to = top + BODY_INSET + 22;
    let body = ink_rows(p, from, to);
    assert_eq!(body, 0, "the Theme card's body is empty while its catalogue is owed \
        (control-theme.js:1-5 clears nothing before the await): rows {from}..{to} carried {body} inked rows");
}

/// Visual style: `renderCtrlVisualStyle` (`control-visual-style.js:10-14`) never awaits — the info
/// card and both action groups come from `SETTINGS`/`CONFIG` the console holds at boot. The mask
/// must NOT take this card's body away.
#[test]
fn the_visual_style_card_paints_its_full_body_before_the_settings_read_answers() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let stub = Stub::start("/config/settings.json");
    let h = drive(&stub, "sec:display:1");
    let p = held(&h, 1_160);
    let from = card_tops(stub.port)[1] + BODY_INSET + 4;
    let body = ink_rows(p, from, from + 130);
    assert!(body >= 20, "the Visual style card renders synchronously from CONFIG/SETTINGS, so its \
        whole body is in the opening frame; rows {from}..{} carried {body} inked rows", from + 130);
}

// ---- FX63-1/2: the deferred focus -------------------------------------

/// The body arriving re-runs `focusCtrlSection` on the adopt's rebuild (`control-navigation.js:110-125`
/// from `ctrlAfterPaint`): a card taller than the port is brought to its top band.
#[test]
fn the_arriving_body_brings_the_opened_card_to_the_port_top() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let stub = Stub::start("/api/weather");
    let (mut rp, mut s) = open_console(stub.port);
    let tab = hit(&s, "tab:display");
    s.tap_control(tab[0] + tab[2] / 2.0, tab[1] + tab[3] / 2.0, 1_797_000_000_100, &mut rp);
    let card = hit(&s, "sec:display:3");
    s.tap_control(card[0] + card[2] / 2.0, card[1] + card[3] / 2.0, 1_797_000_000_200, &mut rp);
    // The press-time frame: the card is open with the loading card and has NOT been scrolled.
    let cb = s.control_build.as_ref().expect("painted");
    let frame = cb.cards.iter().find(|(t, _)| t == "sec:display:3").map(|(_, r)| *r).expect("the card frame");
    assert!(frame[3] > 127.0, "the loading card is painted while the read is out (frame {frame:?})");
    // ...then the answer lands and the deferred focus runs.
    stub.open();
    assert!(s.settle_ctl(2_000, &mut rp), "the weather answer was adopted");
    let cb = s.control_build.as_ref().expect("painted");
    let frame = cb.cards.iter().find(|(t, _)| t == "sec:display:3").map(|(_, r)| *r).expect("the card frame");
    let ptop = cb.page[1];
    assert!((frame[1] - (ptop + 6.0)).abs() < 1.5,
        "`focusCtrlSection` brings the opened card's top to the port's top band ({}, got {})", ptop + 6.0, frame[1]);
    assert!(frame[3] > 400.0, "the real body is what the focus measured (frame {frame:?})");
}

/// FX63-2: 1.5.26's `focusCtrlSection` snapshots `scrollRootState(page).inputEpoch` at the toggle and
/// skips the deferred scroll when it moved (`control-navigation.js:115,118` — "user began scrolling;
/// never fight it"). A notch after the card opened must leave the page where the household put it.
#[test]
fn a_notch_after_the_press_keeps_the_page_where_the_household_put_it() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let stub = Stub::start("/api/weather");
    let (mut rp, mut s) = open_console(stub.port);
    let tab = hit(&s, "tab:display");
    s.tap_control(tab[0] + tab[2] / 2.0, tab[1] + tab[3] / 2.0, 1_797_000_000_100, &mut rp);
    let card = hit(&s, "sec:display:3");
    s.tap_control(card[0] + card[2] / 2.0, card[1] + card[3] / 2.0, 1_797_000_000_200, &mut rp);
    // The household scrolls DOWN (the page is only 6 px longer than the port while the card is
    // owed) and back UP — one notch each way, i.e. the offset ends where it started but the epoch
    // has moved, which is exactly what 1.5.26 compares.
    assert!(s.wheel(1000.0, 500.0, false, &mut rp), "a wheel notch over the console page");
    assert!(s.wheel(1000.0, 500.0, true, &mut rp), "and back");
    let before = s.control.as_ref().expect("console").scroll;
    stub.open();
    assert!(s.settle_ctl(2_000, &mut rp), "the weather answer was adopted");
    let after = s.control.as_ref().expect("console").scroll;
    assert!((after - before).abs() < 0.5,
        "a scroll after the press cancels the deferred focus scroll (1.5.26 `:118`): {before} -> {after}");
}

/// ...and with NO input in between the same answer still scrolls the card into the port.
#[test]
fn without_input_the_arriving_body_still_jumps() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let stub = Stub::start("/api/weather");
    let (mut rp, mut s) = open_console(stub.port);
    let tab = hit(&s, "tab:display");
    s.tap_control(tab[0] + tab[2] / 2.0, tab[1] + tab[3] / 2.0, 1_797_000_000_100, &mut rp);
    let card = hit(&s, "sec:display:3");
    s.tap_control(card[0] + card[2] / 2.0, card[1] + card[3] / 2.0, 1_797_000_000_200, &mut rp);
    stub.open();
    assert!(s.settle_ctl(2_000, &mut rp), "the weather answer was adopted");
    let scroll = s.control.as_ref().expect("console").scroll;
    assert!(scroll > 100.0, "the open card is scrolled into the port on the adopt ({scroll})");
    let cb = s.control_build.as_ref().expect("painted");
    let frame = cb.cards.iter().find(|(t, _)| t == "sec:display:3").map(|(_, r)| *r).expect("the card frame");
    assert!((frame[1] - (cb.page[1] + 6.0)).abs() < 1.5, "the card's top is the port's top band ({frame:?})");
}
