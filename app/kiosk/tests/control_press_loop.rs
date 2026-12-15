#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX26a — the Control console's PRESSED paint through the REAL frame loop.
//!
//! The owner's complaint is a *live-surface* one ("taps feel dead, so it reads as slow"): a press
//! must be acknowledged on the frame after the finger lands, not after the tap's own console build
//! (~110 ms on the device, FX25). 1.5.26 does that with `:active` / `.tapdown`
//! (`css/control/consistency.css:20-30` -> `var(--ctrl-accent-bg-strong)`, set on `touchstart`,
//! cleared 120 ms after `touchend` by `control-navigation.js:245-249`).
//!
//! Every press below is a real `TouchBegin`/`TouchEnd` pair delivered to `kiosk::run` over the
//! captured dashboard (the moon triple tap opens the console), and every assertion reads the frames
//! the loop PRESENTED — pixel probes at the control's own box, plus the damage rects it presented.
use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::apps::control::Tab;
use dashgo_kiosk::kiosk::{Host, RunOpts, StaticScene, run};
use dashgo_kiosk::render::{Replay, Scene, load_faces};
use tiny_skia::Pixmap;

const VP_W: usize = 1920;

/// A PINNED wall clock (midday), so night dim / burn-in shift cannot move what these tests read.
const T0_EPOCH_MS: i64 = 1_781_050_400_000;

/// 1.5.26's `setTimeout(markCtrlTabPressed(b,false), 120)` (`control-navigation.js:245`).
const CLEAR_MS: u64 = 120;

/// The captured dashboard's moon tile (the console's own launcher gesture).
const MOON: (f64, f64) = (92.0, 1018.5);

#[derive(Clone, Debug)]
struct Frame {
    t: u64,
    /// The probed pixel (`r, g, b, a`).
    px: [u8; 4],
    /// The damage rects this frame presented.
    rects: Vec<[i32; 4]>,
    /// FX26f: content hash of the console PANEL's pixels — the region a pressed paint can touch.
    panel: u64,
    /// FX26f: this THREAD's console build count when this frame was presented (per thread since
    /// FX26p, so a sibling test's build cannot land in this gate's delta).
    builds: u64,
}

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    probe: (usize, usize),
    /// The console panel `[x, y, w, h]` — the region the FX26f press/clear hash covers.
    panel: [f64; 4],
    frames: Vec<Frame>,
}

/// FNV-1a over the bytes of `r` inside the presented pixmap.
fn hash_region(pm: &Pixmap, r: [f64; 4]) -> u64 {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let (x0, y0) = ((r[0] as i32).max(0), (r[1] as i32).max(0));
    let (x1, y1) = (((r[0] + r[2]) as i32).min(w), ((r[1] + r[3]) as i32).min(h));
    let d = pm.data();
    let mut hsh: u64 = 0xcbf2_9ce4_8422_2325;
    for y in y0..y1.max(y0) {
        for x in x0..x1.max(x0) {
            let o = (y as usize * w as usize + x as usize) * 4;
            for b in &d[o..o + 4] {
                hsh ^= *b as u64;
                hsh = hsh.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    hsh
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
                // The clock ADVANCES to the deadline: a timer that is only looked at when the loop
                // happens to wake for something else would fire late, and this test would see it.
                self.t = limit;
                return Vec::new();
            }
        }
        let mut out = Vec::new();
        while self.queue.first().is_some_and(|(t, _)| *t <= self.t) {
            out.push(self.queue.remove(0).1);
        }
        out
    }

    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        let (x, y) = self.probe;
        let d = pm.data();
        let o = (y * VP_W + x) * 4;
        self.frames.push(Frame {
            t: self.t,
            px: [d[o], d[o + 1], d[o + 2], d[o + 3]],
            rects: rects.to_vec(),
            panel: hash_region(pm, self.panel),
            builds: dashgo_kiosk::kiosk::control_route::builds(),
        });
    }
}

fn ptr(up: bool, x: f64, y: f64, t: u64) -> InputEvent {
    if up { InputEvent::PointerUp { button: 1, x, y, t_ms: t } } else { InputEvent::PointerDown { button: 1, x, y, t_ms: t } }
}

fn touch(end: bool, x: f64, y: f64, t: u64) -> InputEvent {
    if end { InputEvent::TouchEnd { id: 0, x, y, t_ms: t } } else { InputEvent::TouchBegin { id: 0, x, y, t_ms: t } }
}

/// A press at `(x, y)` as down+up 60 ms apart (the launcher's triple tap).
fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, ptr(false, x, y, t)));
    q.push((t + 60, ptr(true, x, y, t + 60)));
}

fn scene_path() -> String {
    format!("{}/fixtures/visual/scenes/dash_1920x1080.json", env!("CARGO_MANIFEST_DIR"))
}

fn no_fonts() -> bool {
    std::env::var("DASHGO_KIOSK_FONTS").is_err()
}

/// A minimal control server: `GET /api/lock/status` (no PIN) and `{}` for every lazy read, so the
/// console mounts with its real card bodies instead of the dead-port error line.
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

/// Run the loop over the captured dashboard with `q`, probing `probe` on every presented frame.
fn drive_panel(port: u16, q: Vec<(u64, InputEvent)>, seconds: u64, probe: (usize, usize), panel: [f64; 4]) -> Vec<Frame> {
    let mut h = FakeHost { t: 0, queue: q, probe, panel, frames: Vec::new() };
    let mut src = StaticScene::load(&scene_path()).expect("captured dashboard scene");
    let opts = RunOpts { port: Some(port), seconds: Some(seconds), scene: None, png: None, messages: None };
    let _sum = run(&mut h, &opts, &mut src, None);
    h.frames
}

fn drive(port: u16, q: Vec<(u64, InputEvent)>, seconds: u64, probe: (usize, usize)) -> Vec<Frame> {
    drive_panel(port, q, seconds, probe, [0.0, 0.0, 0.0, 0.0])
}

/// The last frame presented BEFORE `t` (the loop presents nothing while the picture is still).
fn last_before(f: &[Frame], t: u64) -> &Frame {
    f.iter().rev().find(|s| s.t < t).unwrap_or_else(|| {
        panic!("no frame presented before {t}; presented t: {:?}", f.iter().map(|s| s.t).collect::<Vec<_>>())
    })
}

fn last_in(f: &[Frame], from: u64, to: u64) -> &Frame {
    f.iter().rev().find(|s| s.t >= from && s.t < to).unwrap_or_else(|| {
        panic!("no frame presented in [{from},{to}); presented t: {:?}", f.iter().map(|s| s.t).collect::<Vec<_>>())
    })
}

fn console_session(port: u16) -> (Session, Replay) {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let s = Session::open_control_at("dashboard-control", Some(port), (1920.0, 1080.0), "full", Fresh::default(), 1_797_000_000_000, &mut rp)
        .expect("the console mounts");
    (s, rp)
}

/// A console hit box at 1920x1080, read from the SAME painter/port the loop paints with.
fn hit_box(port: u16, tag: &str) -> [f64; 4] {
    let (s, _rp) = console_session(port);
    s.control_build.expect("painted").hits.into_iter()
        .find(|h| h.tag == tag).unwrap_or_else(|| panic!("the console paints no `{tag}` hit box")).rect
}

fn centre(r: [f64; 4]) -> (f64, f64) { (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0) }

/// The probe point inside a control's box: 8 px in from the top-left corner, clear of the label
/// glyph and inside the 10 px border radius.
fn probe_of(r: [f64; 4]) -> (f64, f64) { (r[0] + 8.0, r[1] + 8.0) }

fn px_at(p: (f64, f64)) -> (usize, usize) { (p.0 as usize, p.1 as usize) }

/// Open the console's Overview `Quick actions` card and return the header's press point plus the
/// `act:sync` action button's box as the console paints it AFTER the open (the page may scroll).
fn open_quick_actions(port: u16) -> ((f64, f64), [f64; 4]) {
    let (mut s, mut rp) = console_session(port);
    let head = s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag == "sec:qa").expect("Quick actions header").rect;
    let (hx, hy) = centre(head);
    s.tap_control(hx, hy, 1_797_000_000_100, &mut rp);
    let btn = s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag == "act:sync").expect("the Quick actions card paints its action buttons").rect;
    ((hx, hy), btn)
}

/// The pressed fill is STRONGER than any resting fill (`--ctrl-accent-bg` 18 % vs `-strong` 30 %,
/// `consistency.css:16,27`): the green channel of the box carries the accent, so it is the witness.
fn green(px: [u8; 4]) -> i32 { px[1] as i32 }

/// A press on a Control TAB paints `--ctrl-accent-bg-strong` on the very next frame, keeps it across
/// the tap's own rebuild, and drops back to the resting fill 120 ms after the release.
#[test]
fn a_tab_press_paints_pressed_then_clears_120ms_after_the_release() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let port = stub();
    let tab = hit_box(port, "tab:content");
    let probe = probe_of(tab);
    let (px, py) = probe;
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 { press(&mut q, 100 + i * 180, MOON.0, MOON.1); } // openCtrl
    q.push((800, touch(false, px, py, 800))); // touchstart: `.tapdown` goes on
    q.push((1_100, touch(true, px, py, 1_100))); // touchend, move-free (exact same point)
    q.sort_by_key(|(t, _)| *t);
    let f = drive(port, q, 2_000, px_at(probe));
    let resting = last_before(&f, 800).px;
    let held = last_in(&f, 800, 1_100);
    let after_tap = last_in(&f, 1_100, 1_100 + CLEAR_MS).px; // the tap rebuilt the page, still pressed
    let cleared = last_in(&f, 1_100 + CLEAR_MS, 2_000).px;
    assert!(green(held.px) > green(resting) + 10,
        "the pressed fill must be on the glass between the press and the release: pressed {:?} vs resting {:?}", held.px, resting);
    assert_eq!(after_tap, held.px,
        "the tap's own rebuild must not drop the pressed paint before its 120 ms are up");
    assert!(green(cleared) < green(held.px) - 10,
        "the clear restores the resting fill 120 ms after the release: cleared {cleared:?} vs pressed {:?}", held.px);
    assert_eq!(cleared, f.last().expect("frames").px, "the resting fill stays put after the clear");
    // THE DAMAGE IS THE BAND: only the pressed box (+ its 1 px border) may be repainted on the press.
    let (x0, y0) = (tab[0] as i32 - 3, tab[1] as i32 - 3);
    let (x1, y1) = ((tab[0] + tab[2]) as i32 + 3, (tab[1] + tab[3]) as i32 + 3);
    assert!(!held.rects.is_empty(), "the press frame must present damage");
    for r in &held.rects {
        assert!(r[0] >= x0 && r[1] >= y0 && r[2] <= x1 && r[3] <= y1,
            "press damage must stay inside the pressed box {tab:?} (band-only), got {r:?} in {:?}", held.rects);
    }
}

/// The same for a `.cbtn` ACTION BUTTON (`consistency.css:21` `#ctrl .ctrlpage .cbtn:active`): the
/// pressed fill appears on the press and is gone 120 ms after the release.
#[test]
fn an_action_button_press_paints_pressed_then_clears_120ms_after_the_release() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let port = stub();
    let ((hx, hy), btn) = open_quick_actions(port);
    let probe = probe_of(btn);
    let (px, py) = probe;
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 { press(&mut q, 100 + i * 180, MOON.0, MOON.1); }
    press(&mut q, 700, hx, hy); // open the Quick actions card
    q.push((1_500, touch(false, px, py, 1_500))); // press the action button, no movement
    q.push((1_800, touch(true, px, py, 1_800))); // release at the same point: a real tap
    q.sort_by_key(|(t, _)| *t);
    let f = drive(port, q, 2_600, px_at(probe));
    let resting = last_before(&f, 1_500).px;
    let held = last_in(&f, 1_500, 1_800);
    let cleared = last_in(&f, 1_500 + 300 + CLEAR_MS, 2_600).px;
    assert!(green(held.px) > green(resting) + 10,
        "the action button must paint its pressed fill: pressed {:?} vs resting {:?}", held.px, resting);
    assert_eq!(cleared, resting,
        "120 ms after the release the action button is back to its resting fill");
    let (x0, y0) = (btn[0] as i32 - 3, btn[1] as i32 - 3);
    let (x1, y1) = ((btn[0] + btn[2]) as i32 + 3, (btn[1] + btn[3]) as i32 + 3);
    for r in &held.rects {
        assert!(r[0] >= x0 && r[1] >= y0 && r[2] <= x1 && r[3] <= y1,
            "press damage must stay inside the button box {btn:?} (band-only), got {r:?} in {:?}", held.rects);
    }
}

/// The 120 ms clear is a WAKE DEADLINE, not a timer the loop notices whenever it happens to wake:
/// `Session::wake_step_ms_at(t)` answers `due - t` (`frame_step::deadline` adds it as `now + step`).
#[test]
fn the_pressed_clear_registers_its_deadline_in_the_wake() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let port = stub();
    let (s, mut rp) = console_session(port);
    let mut app = Some(s);
    assert_eq!(app.as_ref().unwrap().wake_step_ms_at(1_000), None, "nothing armed yet: no wake request");
    let tab = app.as_ref().unwrap().control_build.as_ref().unwrap().hits.iter()
        .find(|h| h.tag == "tab:content").expect("the rail").rect;
    let (px, py) = probe_of(tab);
    let band = dashgo_kiosk::kiosk::control_press::press(&mut app, px, py).expect("the tab takes the pressed paint");
    assert!((band[2] - band[0]) < 400 && (band[3] - band[1]) < 120,
        "the press damages that box + its 1 px border, never the page: {band:?}");
    assert_eq!(app.as_ref().unwrap().wake_step_ms_at(5_000), None, "held: the clear is not armed yet");
    dashgo_kiosk::kiosk::control_press::release(&mut app, 5_000);
    assert_eq!(app.as_ref().unwrap().wake_step_ms_at(5_000), Some(CLEAR_MS), "wake at the clear: due - now");
    assert_eq!(app.as_ref().unwrap().wake_step_ms_at(5_000 + 100), Some(CLEAR_MS - 100), "the rest of the window");
    assert_eq!(app.as_ref().unwrap().wake_step_ms_at(9_999), Some(0), "an overdue clear wakes at once, never underflows");
    let _ = &mut rp;
}


/// FX26f — the 120 ms clear costs NO console build, and the panel returns byte-exact.
///
/// The clear used to rebuild the whole console (~11 ms, FX26a's REMAINING #5) to un-do a two-field
/// recolour. Now `rebuild_control_once` keeps `control_build.items` RESTING and the pressed paint
/// lives on `session.items` only, so the clear restores those items in place. The press here is the
/// ALREADY-SELECTED tab (`switchCtrlPage` returns early, `control-navigation.js:190-194`) so nothing
/// but the pressed fill may change: any build, or any pixel left pressed, is this gate's failure.
#[test]
fn a_press_and_its_120ms_clear_cost_no_console_build() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let port = stub();
    let panel = { let (s, _rp) = console_session(port); s.control_build.expect("painted").panel };
    let tab = hit_box(port, "tab:overview"); // the page the console OPENS on
    let probe = probe_of(tab);
    let (px, py) = probe;
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 { press(&mut q, 100 + i * 180, MOON.0, MOON.1); }
    q.push((800, touch(false, px, py, 800)));
    q.push((1_100, touch(true, px, py, 1_100)));
    q.sort_by_key(|(t, _)| *t);
    let f = drive_panel(port, q, 2_000, px_at(probe), panel);
    if std::env::var("FX26F_DEBUG").is_ok() {
        for s in &f { eprintln!("frame t={} builds={} panel={:x} rects={:?}", s.t, s.builds, s.panel, s.rects.len()); }
    }
    let resting = last_before(&f, 800);
    let held = last_in(&f, 800, 1_100);
    let cleared = last_in(&f, 1_100 + CLEAR_MS, 2_000);
    // 0 builds: the last frame before the clear's deadline and the clear's own frame carry the same
    // count (a clear that rebuilt would read +1 — the counter's own control at the end of this test
    // proves one build IS one count). Compared against the frame IMMEDIATELY before, not the resting
    // one: the console's feed can land a data build in the 300 ms of the press, which is not the
    // clear's cost.
    //
    // FX26p: this arm used to read a PROCESS-WIDE counter, so a sibling test in this binary (cargo
    // runs a file's tests in parallel threads, and `hit_box`/`open_quick_actions` each open a console
    // that builds) could land its own build between these two frames — measured 2 failures in 10
    // runs under load, "19 -> 20 builds" on a thread that built nothing. `builds()` is per THREAD
    // now, so the delta can only be THIS loop's, and the assertion is deterministic. The witness
    // that a neighbouring thread cannot reach it is `a_sibling_threads_build_does_not_move_this_gate`.
    let before_clear = f.iter().rev().find(|s| s.t < 1_100 + CLEAR_MS).expect("a frame before the clear");
    assert_eq!(cleared.builds, before_clear.builds,
        "the 120 ms clear must not build the console ({} -> {} builds)", before_clear.builds, cleared.builds);
    assert!(cleared.builds <= resting.builds + 1,
        "press+release+clear cost at most one (data) build, got {} -> {}", resting.builds, cleared.builds);
    let _ = held;
    // ...and the pixels come back byte-exact: the whole panel, not just the probed pixel.
    assert_ne!(held.panel, resting.panel, "the press must reach the glass inside the panel");
    assert_eq!(cleared.panel, resting.panel,
        "the clear must restore the panel's resting pixels byte-exact");
    assert_eq!(cleared.px, resting.px, "the probed pixel is the resting fill again");
    // The clear still fires on its own wake (touchend + 120 ms), never on the next clock second.
    assert!(cleared.t >= 1_100 + CLEAR_MS && cleared.t < 1_100 + CLEAR_MS + 60,
        "the clear fires at touchend+120 ms, got t={} (frames: {:?})", cleared.t, f.iter().map(|s| s.t).collect::<Vec<_>>());
    // The damage is still the pressed band: nothing else was repainted to get there.
    let (x0, y0) = (tab[0] as i32 - 3, tab[1] as i32 - 3);
    let (x1, y1) = ((tab[0] + tab[2]) as i32 + 3, (tab[1] + tab[3]) as i32 + 3);
    for r in &cleared.rects {
        assert!(r[0] >= x0 && r[1] >= y0 && r[2] <= x1 && r[3] <= y1,
            "the clear's damage stays inside the pressed box {tab:?}, got {r:?} in {:?}", cleared.rects);
    }
    // The counter BITES: one real console build moves it by one. Without this, "no build across the
    // clear" could pass on a counter that never moves at all (mutation: re-add `rebuild_control` to
    // `control_press::tick` and the arm above reads resting.builds + 1). FX26n: the trigger is a TAB
    // SWITCH (a real console build) — a notch no longer builds the console, so it cannot be the
    // control here (`a_notch_scrolls_without_a_console_build` pins that).
    let (mut probe, mut prp) = console_session(port);
    let before = probe.builds;
    tap_tag(&mut probe, "tab:content", &mut prp);
    let after = probe.builds;
    assert!(after > before, "a real console build must move the counter: {before} -> {after}");
    eprintln!("FX26f counter control: one rebuild = {} count(s)", after - before);
}

/// A press on the console at a tag's own box (`tap_control` reads the hit back off the paint).
fn tap_tag(s: &mut Session, tag: &str, rp: &mut Replay) {
    let r = s.control_build.as_ref().expect("painted").hits.iter()
        .find(|h| h.tag == tag).unwrap_or_else(|| panic!("no `{tag}` hit")).rect;
    s.tap_control(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, 1_797_000_000_100, rp);
}

/// The differing bytes between two paints of the same 1920x1080 canvas, and where they are.
fn diff_bytes(a: &[u8], b: &[u8]) -> (usize, [i32; 4]) {
    assert_eq!(a.len(), b.len(), "same canvas");
    let (w, h) = (VP_W, a.len() / 4 / VP_W);
    let mut n = 0;
    let mut box_ = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
    for y in 0..h {
        for x in 0..w {
            let o = (y * w + x) * 4;
            if a[o..o + 4] != b[o..o + 4] {
                n += 1;
                box_ = [box_[0].min(x as i32), box_[1].min(y as i32), box_[2].max(x as i32), box_[3].max(y as i32)];
            }
        }
    }
    (n, box_)
}

/// FX26n (FX26f task 5) — a WHEEL NOTCH is a coordinate shift, not a rebuild: zero console builds,
/// the hit bank and the card frames come out EXACTLY as a real build's, and the pixels come out
/// within a measured sliver of one.
///
/// The reference is free: a tab switch rebuilds the page at the carried `scrollTop` (`Control::scroll`
/// survives `switchCtrlPage`, `control-navigation.js:190-194`), so switching away and back costs the
/// two builds a shift is supposed to save — and lands the SAME page at the SAME offset.
///
/// WHAT IS NOT EXACT, and why: `Builder::push_text` re-anchors a run's rect height on WebKit's
/// baseline by picking among `rs`, `rs±1`, `rs±2` — a choice that depends on the ABSOLUTE line-box
/// top. A translated run keeps the height it was built with, so on Overview 20 of 104 items carry a
/// glyph box 1 px taller/shorter than a rebuild's and 803 of the 2,073,600 canvas pixels (0.04 %,
/// glyph antialiasing only) differ. Every RECT is exact: the hit bank, the card frames and all item
/// bboxes agree to <= 1 px, and nothing outside the page port moves. FX26f measured 0 differing
/// bytes on Calendars (1487 px scrollable) and Messages (209 px), where no run hit that boundary.
#[test]
fn a_notch_scrolls_without_a_console_build_or_a_repaint_difference() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let port = stub();
    let (mut s, mut rp) = console_session(port);
    let base: serde_json::Value = serde_json::from_slice(
        &std::fs::read(scene_path()).expect("the captured dashboard")).expect("scene json");
    let canvas = || Scene::from_json(&base);
    rp.paint(&canvas().with_items(s.items.clone()));
    let origin_px = rp.pm.data().to_vec();
    let b0 = s.builds;
    let mut notches = 0;
    for _ in 0..3 {
        if !s.wheel_control(false, &mut rp) { break; }
        notches += 1;
    }
    assert!(notches >= 1, "the Overview page scrolls at 1920x1080");
    assert_eq!(s.builds, b0, "a notch must not build the console (FX26f task 5)");
    let shifted_items = s.items.clone();
    let shifted_hits: Vec<(String, [f64; 4])> = s.control_build.as_ref().unwrap().hits.iter().map(|h| (h.tag.clone(), h.rect)).collect();
    let shifted_cards: Vec<(String, [f64; 4])> = s.control_build.as_ref().unwrap().cards.clone();
    let page = s.control_build.as_ref().unwrap().page;
    // THE LOSSLESS ARM first: back up is byte-identical to the frame the console BUILT — a shift
    // moves geometry, it does not degrade it (no rebuild happens on this path).
    for _ in 0..notches { assert!(s.wheel_control(true, &mut rp), "back up"); }
    rp.paint(&canvas().with_items(s.items.clone()));
    let (back, where_) = diff_bytes(&origin_px, rp.pm.data());
    assert_eq!(back, 0, "a notch down and up must return the built frame byte-exact, differs at {where_:?}");
    // The REFERENCE: the same offset reached by real builds (away, then back).
    for _ in 0..notches { s.wheel_control(false, &mut rp); }
    tap_tag(&mut s, "tab:content", &mut rp);
    tap_tag(&mut s, "tab:overview", &mut rp);
    assert_eq!(s.control.as_ref().unwrap().tab, Tab::Overview, "back on the page under test");
    assert!(s.builds > b0, "the reference really rebuilt");
    let rebuilt_hits: Vec<(String, [f64; 4])> = s.control_build.as_ref().unwrap().hits.iter().map(|h| (h.tag.clone(), h.rect)).collect();
    assert_eq!(shifted_hits, rebuilt_hits, "the shifted hit bank must be the rebuilt one, rect for rect");
    assert_eq!(shifted_cards, s.control_build.as_ref().unwrap().cards, "the shifted card frames must be the rebuilt ones");
    // Every item, index for index: same owner, same paint order. The slack is the text line-box
    // re-anchor and nothing else: `push_text` picks a run height from `r3, rs, rs±1, rs±2` and a
    // translated run keeps the one it was built with, so a run's bbox BOTTOM can differ by up to 3 px
    // (its top, x and width never move). FX26n re-checked every rect on the wire: the hit bank and
    // the card frames above are exact.
    assert_eq!(shifted_items.len(), s.items.len(), "same item count");
    let mut worst = 0.0f64;
    for (i, (a, b)) in shifted_items.iter().zip(s.items.iter()).enumerate() {
        assert_eq!(a.owner, b.owner, "item {i}: paint order");
        for k in 0..4 {
            let d = (a.bbox[k] as f64 - b.bbox[k] as f64).abs();
            assert!(d <= 3.01, "item {i} ({:?}) bbox[{k}] moved {d} px: {:?} vs {:?}", a.owner, a.bbox, b.bbox);
            worst = worst.max(d);
        }
    }
    // The pixels: the shifted display list against the rebuilt one, same canvas, same Replay.
    rp.paint(&canvas().with_items(shifted_items.clone()));
    let shifted_px = rp.pm.data().to_vec();
    rp.paint(&canvas().with_items(s.items.clone()));
    let (differ, at) = diff_bytes(&shifted_px, rp.pm.data());
    eprintln!("notch: {notches} notches, 0 builds; {differ} of {} px differ (worst bbox {worst} px) at {at:?}", shifted_px.len() / 4);
    assert!(at[0] >= page[0] as i32 && at[2] <= (page[0] + page[2]) as i32
        && at[1] >= page[1] as i32 && at[3] <= (page[1] + page[3]) as i32,
        "a notch may only change pixels inside the page port {page:?}, got {at:?}");
    assert!(differ * 500 <= shifted_px.len() / 4, "the shift must not repaint the page differently: {differ} px differ at {at:?}");
}

/// FX26n — THE MUTATION WITNESS for the port clip: a card header scrolled up UNDER the tab rail must
/// not swallow the tab press.
///
/// `Painter::hit` cuts every page box at the scroll port, and `hit_at` takes the LAST match (hit order
/// = paint order: the page paints after the rail). So a header whose rect was scrolled out of the port
/// can only win a press on the rail if the bank is re-clipped INVERTED — accepting rects outside the
/// port (the FX26-era bug: `hit order = paint order` and a card header under the rail ate the tab).
/// A 1024x600 console is used because its page port scrolls far enough for a header to reach the
/// rail; at 1920x1080 the Overview page scrolls 120 px and never gets there.
#[test]
fn a_scrolled_up_card_header_does_not_swallow_the_tab_press() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let port = stub();
    let mut rp = Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").unwrap()));
    let mut s = Session::open_control_at("dashboard-control", Some(port), (1024.0, 600.0), "full", Fresh::default(), 1_797_000_000_000, &mut rp)
        .expect("the console mounts");
    // The first `sec:` box (a card HEADER) as the page paints it, before any scroll.
    let (htag, hrect) = s.control_build.as_ref().unwrap().hits.iter()
        .find(|h| h.tag.starts_with("sec:")).map(|h| (h.tag.clone(), h.rect))
        .expect("the page paints cards");
    let mut overlap: Option<[f64; 4]> = None;
    for k in 1..=6 {
        if !s.wheel_control(false, &mut rp) { break; }
        let up = [hrect[0], hrect[1] - 120.0 * k as f64, hrect[2], hrect[3]];
        let tab = s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag == "tab:content").map(|h| h.rect);
        let Some(tab) = tab else { continue };
        let x0 = up[0].max(tab[0]);
        let x1 = (up[0] + up[2]).min(tab[0] + tab[2]);
        let y0 = up[1].max(tab[1]);
        let y1 = (up[1] + up[3]).min(tab[1] + tab[3]);
        if x1 - x0 > 6.0 && y1 - y0 > 6.0 {
            overlap = Some([x0, y0, x1 - x0, y1 - y0]);
            break;
        }
    }
    let o = overlap.unwrap_or_else(|| panic!("`{htag}` never overlapped the rail after a notch"));
    s.tap_control(o[0] + o[2] / 2.0, o[1] + o[3] / 2.0, 1_797_000_000_100, &mut rp);
    assert_eq!(s.control.as_ref().unwrap().tab, Tab::Content,
        "a press inside the tab rail is the TAB's, even where a card header has scrolled underneath it");
}

/// FX26p — the console build counter a gate reads is THIS thread's: a build on a neighbouring thread
/// cannot reach it, and a build on this one still counts one.
///
/// This is the deterministic witness for the `control_press_loop` flake, which was a MEASUREMENT bug,
/// not a race in the kiosk: `a_press_and_its_120ms_clear_cost_no_console_build` read the console
/// build counter across two of its own frames while `cargo test` ran the rest of this file in
/// parallel threads — `hit_box`/`open_quick_actions` each open a console, so a sibling's build landed
/// inside the window and the delta read +1 (measured 2 failures in 10 runs under `taskset -c 0-3`
/// load, "19 -> 20 builds" on a thread that had built nothing). The counter is per THREAD now
/// (`control_scroll::builds`), which is what this test pins.
///
/// Mutation that must bite: make `control_scroll::builds`/`note_build` a process-wide atomic again
/// and the last assert reads one build too many.
#[test]
fn a_sibling_threads_build_does_not_move_this_gates_counter() {
    use dashgo_kiosk::kiosk::control_route::builds;
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let mine0 = builds();
    let h = std::thread::spawn(move || {
        let port = stub();
        let (s, _rp) = console_session(port);
        (s.builds, builds())
    });
    let (session_builds, thread_builds) = h.join().expect("the sibling thread");
    assert!(session_builds >= 1 && thread_builds >= 1,
        "the sibling thread really opened a console: session {session_builds}, thread {thread_builds}");
    assert_eq!(builds(), mine0, "another thread's console build must not reach this thread's count");
    // ...and on THIS thread one console build is still one count (the counter is not dead).
    let port = stub();
    let (mut s, mut rp) = console_session(port);
    let b0 = builds();
    tap_tag(&mut s, "tab:content", &mut rp);
    assert_eq!(builds(), b0 + 1, "one console build on this thread moves the count by one");
}
