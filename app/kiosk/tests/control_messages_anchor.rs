#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX26c — the Messages page ANCHOR through the REAL frame loop (`kiosk::run` + `FakeHost`).
//!
//! 1.5.26 pins the summary the household pressed: `#ctrlpage-content` is `data-accordion`, so
//! opening a card collapses the page's other card (`control-navigation.js:274-276`) and every card
//! below it slides up the page — including the one under the finger, which could leave the scroll
//! port entirely. `keepMessagesAnchor` (`:136-142`, called at `:278` and again at `:280`) answers
//! with `page.scrollTop += anchor.getBoundingClientRect().top - beforeTop` (`:139`) plus
//! `clampMessagesScroll` (`:126-134`), which is the (top AFTER - top BEFORE) delta — a card pushed
//! up by `D` px scrolls the page up by `D` px and keeps its screen y. `beforeTop` is recorded only
//! for an OPEN (`:264`), so a close never anchors: it only clamps.
//!
//! These gates therefore assert IDENTITY of the pressed summary's painted y (within 1 px) between
//! the frames the loop PRESENTED, read out of the pixmaps themselves: the caret box (`summary::after`,
//! 44x44, `lite-performance.css:16-30`) locates the pressed summary, and the band of pixel rows
//! that carries its TITLE must be byte-identical across the toggle. "Something moved" would pass a
//! digest test; identity per card is what the bug breaks (a sign-flipped delta moves it by 2·D).
mod common;

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::{Host, RunOpts, StaticScene, run};
use dashgo_kiosk::render::{load_faces, Replay};
use tiny_skia::Pixmap;

const VP_W: usize = 1920;
/// A PINNED wall clock (midday), so night dim / burn-in shift cannot move what these tests read.
const T0_EPOCH_MS: i64 = 1_781_050_400_000;
/// The captured dashboard's moon tile (the console's own launcher gesture).
const MOON: (f64, f64) = (92.0, 1018.5);

// The console at 1920x1080: page port `[263,254,1394,719]` (measured here, and gated by
// `control_scroll_expand`). FX96 item 13 took the tab rail from 52 to 48 px, so every page item —
// and the port itself — sits 4 px higher than the 1.5.26 capture's `[…,258,…,715]` and the port is
// 4 px taller; the bottom edge is unchanged. The two strips pulled out of every frame:
// * the caret column — `summary::after` sits at `card.x + card.w - 73` and is 44 px wide, so an
//   80 px strip covers it whether or not the page took the 10 px scrollbar (1394 vs 1384 wide);
// * the title column — the summary title run starts at `card.x + 29` and is left-aligned, so its
//   ink rows are the pressed card's own fingerprint.
const CARET_X: (usize, usize) = (1560, 1640);
const TITLE_X: (usize, usize) = (292, 700);
const ROW0: usize = 250;
const ROW1: usize = 980;
/// A `--ctrl-line-soft` border (`rgb(48,50,57)`, sum 155) against the card fill (~16,16,19, sum 51).
const BRIGHT: u32 = 110;

/// One presented frame, reduced to the two strips the gates read (rows relative to `ROW0`).
#[derive(Clone, Debug)]
struct Snap {
    t: u64,
    /// Bright-pixel count per row of the caret strip: 44 on a caret border row, 80 on a card border.
    caret: Vec<u16>,
    /// Row hashes of the caret / title strips (equality = the same pixels on that row).
    caret_h: Vec<u64>,
    title: Vec<u16>,
    title_h: Vec<u64>,
}

fn row_hash(d: &[u8], y: usize, x0: usize, x1: usize) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for x in x0..x1 {
        let o = (y * VP_W + x) * 4;
        for c in 0..3 {
            h ^= d[o + c] as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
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
        let mut s = Snap { t: self.t, caret: Vec::new(), caret_h: Vec::new(), title: Vec::new(), title_h: Vec::new() };
        for y in ROW0..ROW1 {
            s.caret.push(row_bright(d, y, CARET_X.0, CARET_X.1));
            s.caret_h.push(row_hash(d, y, CARET_X.0, CARET_X.1));
            s.title.push(row_bright(d, y, TITLE_X.0, TITLE_X.1));
            s.title_h.push(row_hash(d, y, TITLE_X.0, TITLE_X.1));
        }
        self.snaps.push(s);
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

fn wheel(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, InputEvent::Wheel { x, y, up: false }));
}

fn scene_path() -> String {
    format!("{}/fixtures/visual/scenes/dash_1920x1080.json", env!("CARGO_MANIFEST_DIR"))
}

fn no_fonts() -> bool {
    std::env::var("DASHGO_KIOSK_FONTS").is_err()
}

fn drive_on(port: u16, q: Vec<(u64, InputEvent)>, seconds: u64) -> Vec<Snap> {
    let mut h = FakeHost { t: 0, queue: q, snaps: Vec::new() };
    let mut src = StaticScene::load(&scene_path()).expect("captured dashboard scene");
    let opts = RunOpts { port: Some(port), seconds: Some(seconds), scene: None, png: None, messages: None };
    let _sum = run(&mut h, &opts, &mut src, None);
    h.snaps
}

/// The last frame presented inside `[from, to)`.
fn last_in(snaps: &[Snap], from: u64, to: u64) -> &Snap {
    snaps.iter().rev().find(|s| s.t >= from && s.t < to).unwrap_or_else(|| {
        panic!("no frame presented in [{from},{to}); presented t: {:?}", snaps.iter().map(|s| s.t).collect::<Vec<_>>())
    })
}

// ---------------------------------------------------------------- pixel probes

/// Every `(top, bottom)` caret-border pair in `s`. Measured off the frame: the `summary::after`
/// box is 44 px tall with `border-radius:10px`, so its top/bottom border rows carry ~31 bright px
/// of the 80 px strip while a CARD border carries all 80 — the two are never confusable, and the
/// box's rows are exactly 43 apart.
fn caret_pairs(s: &Snap) -> Vec<(usize, usize)> {
    let rows: Vec<usize> = (0..s.caret.len()).filter(|i| (25..=40).contains(&s.caret[*i])).map(|i| i + ROW0).collect();
    let mut out = Vec::new();
    for r in rows.iter() {
        if rows.contains(&(r + 43)) {
            out.push((*r, r + 43));
        }
    }
    out
}

/// The caret box of the card the press landed on (`ty`), i.e. ITS summary: `summary_top = caret_top
/// - 16` (`control_overview.rs`: `summary::after` is drawn at `sum[1] + 16`).
fn pressed_summary_top(s: &Snap, ty: f64) -> usize {
    let ty = ty as usize;
    let hits: Vec<(usize, usize)> = caret_pairs(s).into_iter().filter(|(r, b)| *r <= ty && ty <= *b).collect();
    assert_eq!(hits.len(), 1, "one caret box under the finger at y={ty}, got {hits:?} (pairs {:?})", caret_pairs(s));
    hits[0].0 - 16
}

/// The pressed summary did not move: its caret box is at the same rows and every title-strip row of
/// its summary band carries the same pixels. Returns `summary_top`.
fn assert_pinned(pre: &Snap, post: &Snap, ty: f64) -> usize {
    let top = pressed_summary_top(pre, ty);
    let caret = (top + 16, top + 59);
    assert!(caret_pairs(post).contains(&caret), "the pressed card's caret moved: was {caret:?}, now {:?}", caret_pairs(post));
    let (a, b) = (top + 1 - ROW0, top + 75 - ROW0);
    let ink: u32 = pre.title[a..=b].iter().map(|v| *v as u32).sum();
    assert!(ink > 200, "the summary band carries its title ink (witness: {ink} bright px)");
    for i in a..=b {
        assert_eq!(pre.title_h[i], post.title_h[i],
            "the pressed summary's row {} moved: its title pixels changed (band top {top})", i + ROW0);
    }
    top
}

/// The pressed summary's band lies inside the page port (`#ctrlmain .ctrlpage.show`). Item 13's
/// 48 px rail puts it at `[254, 973]` (the 1.5.26 capture's `[258, 973]` less the rail's 4 px).
const PORT_TOP: usize = 254;
const PORT_BOTTOM: usize = 973;

fn assert_inside_port(s: &Snap, ty: f64) {
    let top = pressed_summary_top(s, ty);
    assert!(top >= PORT_TOP && top + 76 <= PORT_BOTTOM,
        "the pressed summary (top {top}) is inside the port [{PORT_TOP},{PORT_BOTTOM}]");
}

// ---------------------------------------------------------------- seam helpers

const NOW: i64 = 1_797_000_000_000;

fn rp() -> Replay {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("kiosk fonts");
    Replay::new(load_faces(&dir))
}

fn mount(port: u16, rp: &mut Replay) -> Session {
    Session::open_control_at("dashboard-control", Some(port), (1920.0, 1080.0), "full", Fresh::default(), NOW, rp)
        .expect("the console mounts")
}

fn rect_of(s: &Session, tag: &str) -> [f64; 4] {
    let cb = s.control_build.as_ref().expect("painted");
    cb.hits.iter().find(|h| h.tag == tag).unwrap_or_else(|| panic!("no `{tag}` hit box")).rect
}

fn centre(r: [f64; 4]) -> (f64, f64) { (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0) }

fn frame_of(s: &Session, tag: &str) -> Option<[f64; 4]> {
    s.control_build.as_ref()?.cards.iter().find(|(t, _)| t == tag).map(|(_, r)| *r)
}

/// A press on `tag` through the console's own press router (the seam form of the loop's tap).
fn tap(s: &mut Session, tag: &str, rp: &mut Replay) {
    let (x, y) = centre(rect_of(s, tag));
    s.tap_control(x, y, NOW, rp);
}

/// Scroll the page to its bottom through the wheel notch the loop uses.
fn to_bottom(s: &mut Session, rp: &mut Replay) {
    while s.wheel_control(false, rp) {}
}

/// Every coordinate the loop presses, read off the SAME painter/state the loop will reach.
struct Coords {
    tab_msg: (f64, f64),
    tab_ctl: (f64, f64),
    card0: (f64, f64),
    card1: (f64, f64),
    card2: (f64, f64),
    card7_bottom: (f64, f64),
    cards_after: (f64, f64),
    sec4: (f64, f64),
}

fn coords(port: u16) -> Coords {
    let mut r = rp();
    let mut s = mount(port, &mut r);
    let tab_msg = centre(rect_of(&s, "tab:content"));
    let tab_ctl = centre(rect_of(&s, "tab:control"));
    tap(&mut s, "tab:content", &mut r);
    let card0 = centre(rect_of(&s, "sec:content:0"));
    let card1 = centre(rect_of(&s, "sec:content:1"));
    // card 2 with card 0's body above it (all closed otherwise)
    tap(&mut s, "sec:content:0", &mut r);
    let card2 = centre(rect_of(&s, "sec:content:2"));
    // card 7 once card 1 is open and the page sits at its bottom
    let mut s2 = mount(port, &mut r);
    tap(&mut s2, "tab:content", &mut r);
    tap(&mut s2, "sec:content:1", &mut r);
    to_bottom(&mut s2, &mut r);
    let card7_bottom = centre(rect_of(&s2, "sec:content:7"));
    tap(&mut s2, "sec:content:7", &mut r);
    let cards_after = centre(rect_of(&s2, "sec:content:7"));
    // the Settings page's Lists card
    let mut s3 = mount(port, &mut r);
    tap(&mut s3, "tab:control", &mut r);
    let sec4 = centre(rect_of(&s3, "sec:3"));
    Coords { tab_msg, tab_ctl, card0, card1, card2, card7_bottom, cards_after, sec4 }
}

// ---------------------------------------------------------------- gates

/// (a) OPEN — a tall card above is open and the page is at its bottom edge; the card pressed under
/// the finger keeps its painted y to the pixel, and the anchor costs NO extra build.
#[test]
fn opening_a_messages_card_keeps_the_pressed_summary_pinned() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let stub = common::device_stub();
    let port = stub.port;
    let c = coords(port);

    // ---- the loop: real TouchBegin/Up, frames read off the pixmaps.
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 { press(&mut q, 100 + i * 180, MOON.0, MOON.1); }
    press(&mut q, 700, c.tab_msg.0, c.tab_msg.1);
    press(&mut q, 1100, c.card1.0, c.card1.1);
    for i in 0..10u64 { wheel(&mut q, 1500 + i * 60, 600.0, 600.0); } // → the page's bottom
    let ty = c.card7_bottom.1;
    press(&mut q, 2200, c.card7_bottom.0, ty);
    q.sort_by_key(|(t, _)| *t);
    let snaps = drive_on(port, q, 3200);
    let pre = last_in(&snaps, 1900, 2200);
    let post = last_in(&snaps, 2260, 3200);
    let top = assert_pinned(pre, post, ty);
    assert_eq!(pressed_summary_top(post, ty), top);
    assert_inside_port(post, ty); // (c) at the port's bottom edge the summary stays inside
    // …and it is still the LAST card, at the page's bottom: the anchor moved the page, not the card.
    assert!((800.0..=960.0).contains(&(top as f64)), "the pressed summary is the bottom card, top {top}");

    // ---- the seam: the same toggle, one build, clamp inside [0, max], exact offset arithmetic.
    let mut r = rp();
    let mut s = mount(port, &mut r);
    tap(&mut s, "tab:content", &mut r);
    tap(&mut s, "sec:content:1", &mut r);
    let tall = frame_of(&s, "sec:content:1").expect("card 1 frame");
    assert!(tall[3] > 400.0, "card 1 carries a tall body: {tall:?}");
    to_bottom(&mut s, &mut r);
    let scroll = s.control.as_ref().unwrap().scroll;
    let content = s.control_build.as_ref().unwrap().content_h;
    assert!(scroll > 900.0, "the page is at its bottom ({scroll})");
    let before = frame_of(&s, "sec:content:7").expect("card 7 frame");
    let shrink = frame_of(&s, "sec:content:1").expect("open card 1")[3] - 102.0;
    let builds = s.builds;
    tap(&mut s, "sec:content:7", &mut r);
    assert_eq!(s.builds - builds, 1, "the anchor rides in the ONE rebuild the toggle triggers (FX25)");
    let after = frame_of(&s, "sec:content:7").expect("card 7 frame");
    assert!((after[1] - before[1]).abs() < 1.0, "the pressed card's frame top is unchanged: {} -> {}", before[1], after[1]);
    let (s2, max2) = (s.control.as_ref().unwrap().scroll, s.control_build.as_ref().unwrap().max_scroll());
    assert!((s2 - (scroll - shrink)).abs() < 0.01, "scrollTop += top_after - top_before = -{shrink}: {scroll} -> {s2}");
    assert!(s2 >= 0.0 && s2 <= max2 + 0.01, "the anchor is clamped into [0, {max2}], got {s2}");
    assert!(s.control_build.as_ref().unwrap().content_h < content, "card 1's body collapsed");
}

/// (b) CLOSE — the same card, pressed again at the same y: its summary does not move either
/// (`:264` records no `beforeTop` on a close, so only the port clamp can move the page).
#[test]
fn closing_the_same_messages_card_keeps_the_pressed_summary_pinned() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let stub = common::device_stub();
    let port = stub.port;
    let c = coords(port);

    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 { press(&mut q, 100 + i * 180, MOON.0, MOON.1); }
    press(&mut q, 700, c.tab_msg.0, c.tab_msg.1);
    press(&mut q, 1100, c.card1.0, c.card1.1); // open card 1 (tall, above)
    for i in 0..10u64 { wheel(&mut q, 1500 + i * 60, 600.0, 600.0); }
    press(&mut q, 2200, c.card7_bottom.0, c.card7_bottom.1); // open card 7 (anchored)
    press(&mut q, 2800, c.cards_after.0, c.cards_after.1); // close it again, same finger position
    q.sort_by_key(|(t, _)| *t);
    let snaps = drive_on(port, q, 3800);
    let ty = c.cards_after.1;
    let pre = last_in(&snaps, 2260, 2800);
    let post = last_in(&snaps, 2860, 3800);
    assert_pinned(pre, post, ty);
    assert_inside_port(post, ty);

    // ---- the seam: a close never anchors, and the collapse of the LAST card cannot leave the page
    // short of the offset it already had (the clamp at `:270`, `clampMessagesScroll`).
    let mut r = rp();
    let mut s = mount(port, &mut r);
    tap(&mut s, "tab:content", &mut r);
    tap(&mut s, "sec:content:1", &mut r);
    to_bottom(&mut s, &mut r);
    tap(&mut s, "sec:content:7", &mut r);
    let before = frame_of(&s, "sec:content:7").expect("card 7 frame");
    let scroll = s.control.as_ref().unwrap().scroll;
    let builds = s.builds;
    tap(&mut s, "sec:content:7", &mut r);
    assert_eq!(s.builds - builds, 1, "a close is one rebuild");
    let after = frame_of(&s, "sec:content:7").expect("card 7 frame");
    assert!((after[1] - before[1]).abs() < 1.0, "the closing card's summary is unchanged: {} -> {}", before[1], after[1]);
    let (s2, max2) = (s.control.as_ref().unwrap().scroll, s.control_build.as_ref().unwrap().max_scroll());
    assert!((s2 - scroll).abs() < 0.01, "the close recorded no anchor (`:264`), scroll {scroll} -> {s2}");
    assert!(s2 <= max2 + 0.01, "…and it is inside the new range [0, {max2}]");
    assert_eq!(s.control.as_ref().unwrap().content_open, None);
}

/// (c) The CLAMP: the anchor can only scroll up to the page's top. With the page at `scrollTop 0`
/// and a taller card collapsing above, `:126-134` clamps at 0 instead of going negative, and the
/// pressed summary stays inside the port.
#[test]
fn the_anchor_is_clamped_to_the_page_port() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let stub = common::device_stub();
    let port = stub.port;
    let c = coords(port);

    let mut r = rp();
    let mut s = mount(port, &mut r);
    tap(&mut s, "tab:content", &mut r);
    tap(&mut s, "sec:content:0", &mut r); // a body taller than a closed card, above card 2
    assert_eq!(s.control.as_ref().unwrap().scroll, 0.0, "the page is at its top");
    let before = frame_of(&s, "sec:content:2").expect("card 2 frame");
    let shrink = frame_of(&s, "sec:content:0").expect("open card 0")[3] - 102.0;
    assert!(shrink > 100.0, "card 0's body outgrows a closed card: {shrink}");
    let builds = s.builds;
    tap(&mut s, "sec:content:2", &mut r);
    assert_eq!(s.builds - builds, 1, "one rebuild");
    let after = frame_of(&s, "sec:content:2").expect("card 2 frame");
    assert_eq!(s.control.as_ref().unwrap().scroll, 0.0, "`clampMessagesScroll`: the offset never goes negative");
    // At scrollTop 0 the page cannot hold the summary's y — it is already at its top — but the clamp
    // keeps the summary inside the port: it lands exactly on the closed-stack position.
    assert!((after[1] - (before[1] - shrink)).abs() < 1.0, "card 2 sits where the collapsed top puts it: {} -> {}", before[1], after[1]);
    let page = s.control_build.as_ref().unwrap().page;
    assert!(after[1] >= page[1] && after[1] + 76.0 <= page[1] + page[3], "the summary stays inside the port: {after:?}");

    // The loop agrees, read off the presented pixels: the page still shows its FIRST card at the
    // content top (offset 0, never negative) and every summary stays inside the port band.
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 { press(&mut q, 100 + i * 180, MOON.0, MOON.1); }
    press(&mut q, 700, c.tab_msg.0, c.tab_msg.1);
    press(&mut q, 1100, c.card0.0, c.card0.1);
    press(&mut q, 1700, c.card2.0, c.card2.1);
    q.sort_by_key(|(t, _)| *t);
    let snaps = drive_on(port, q, 2400);
    let pre = last_in(&snaps, 1160, 1700);
    let post = last_in(&snaps, 1760, 2400);
    assert_ne!(pre.title_h, post.title_h, "the toggle landed in the presented frame");
    let pairs = caret_pairs(post);
    // Item 13's 48 px rail puts the page's content top at 266 (270 - 4), so the first card starts at
    // 266 + 13 = 279 — 4 px above the 1.5.26 capture's 283, the rail's own shortening.
    assert_eq!(pairs[0].0 - 16, 279, "the first card still starts at the page's content top (266 + 13): {pairs:?}");
    for (r, _) in pairs.iter() {
        let top = r - 16;
        assert!(top >= PORT_TOP && top + 76 <= PORT_BOTTOM,
            "every summary stays inside the port [{PORT_TOP},{PORT_BOTTOM}], got top {top}");
    }
}

/// (d) NOT Messages: `focusCtrlSection` still JUMPS a card that does not fit the port into view.
/// The anchor must not have taken that behaviour away from the other five pages (FX14's gate).
#[test]
fn other_control_pages_keep_the_focus_jump() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let stub = common::device_stub();
    let port = stub.port;
    let c = coords(port);
    let mut r = rp();
    let mut s = mount(port, &mut r);
    tap(&mut s, "tab:control", &mut r); // Settings
    let before = frame_of(&s, "sec:3").expect("the Lists card frame");
    tap(&mut s, "sec:3", &mut r);
    // FX59: the Lists body is answer-built (`control_render` inside the `.then`) and rides the
    // request lane, so the opening frame carries the loading card; settle for the body it asserts.
    s.settle_ctl(2_000, &mut r);
    let after = frame_of(&s, "sec:3").expect("the Lists card frame");
    let cb = s.control_build.as_ref().expect("painted");
    assert!(after[3] > 400.0, "the card opened a tall body: {after:?}");
    assert!(after[1] >= cb.page[1] - 0.5 && after[1] <= cb.page[1] + 6.5,
        "`scrollIntoView(block:nearest)` still brings the card's top to the port's top band: {:?} vs port {:?}", after, cb.page);
    assert!(s.control.as_ref().unwrap().scroll > 0.0, "the page scrolled to reveal it (it was at {}, now {})", before[1], after[1]);
    // …the same press through the loop changes the presented page.
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 { press(&mut q, 100 + i * 180, MOON.0, MOON.1); }
    press(&mut q, 700, c.tab_ctl.0, c.tab_ctl.1);
    press(&mut q, 1400, c.sec4.0, c.sec4.1);
    q.sort_by_key(|(t, _)| *t);
    let snaps = drive_on(port, q, 2000);
    let pre = last_in(&snaps, 0, 1400);
    let post = last_in(&snaps, 1460, 2000);
    assert_ne!(pre.title_h, post.title_h, "the Settings page repainted after the jump");
}
