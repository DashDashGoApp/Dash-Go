#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! T5-wire2 — the alert bar/tab and the Lists dock wired into the LIVE frame loop.
//!
//! What only the loop can show (the painter/seam tests stop at `AlertBar`): the banner is part of
//! the scene the loop PAINTS, its two taps are routed BEFORE the open-surface seam, a HIDE/tab flip
//! re-mounts, and a CHANGED `/api/todo/dock` summary repaints while an unchanged one paints nothing.
//!
//! Mutations this file is designed to catch: dropping `mount_in` after the refresh rebuild (the bar
//! vanishes after a data arrival), dropping the dock change check (an unchanged dock repaints), and
//! moving the bar's tap call after `surfaces::tap` (a press on an open popup never reaches the bar).
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use dashgo_kiosk::data::alerts::Alert;
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::alertbar::AlertBar;
use dashgo_kiosk::kiosk::alertpop;
use dashgo_kiosk::kiosk::host::fonts_dir;
use dashgo_kiosk::kiosk::{run, run_with_alerts, Host, LiveScene, OverlaySlot, RunOpts, SceneSource, StaticScene};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::time::tz::Zone;
use tiny_skia::Pixmap;

// ------------------------------------------------------------------ fake host

/// A present is a FULL repaint when it is the one whole-frame rect.
fn is_full(pm: &Pixmap, rects: &[[i32; 4]]) -> bool {
    rects.len() == 1 && rects[0] == [0, 0, pm.width() as i32, pm.height() as i32]
}

struct FakeHost {
    t: u64,
    /// (deliver-at ms, event); must stay sorted by time
    queue: Vec<(u64, InputEvent)>,
    /// sampled pixels, read off the frame pixmap after every present
    probes: Vec<(i32, i32)>,
    /// (virtual ms, probe colours) — one row per present
    trace: Vec<(u64, Vec<[u8; 4]>)>,
    fulls: usize,
    /// The loop's wall clock, CONSTANT for the run (the idle_type.rs rule): pixel shift / night dim
    /// repaint the whole frame when the wall-clock minute rolls, which made the repaint count flaky
    /// (4 instead of 3) whenever a run straddled :00. Captured once, 5 s past a minute boundary, so
    /// alerts built from the real `now` stay consistent with it.
    epoch: i64,
    /// (docks served, goal): while the goal is unmet an empty wait advances virtual time in 10 ms
    /// steps, so a real-time SSE stub can catch up without making the test clock-dependent
    gate: Option<(Arc<AtomicUsize>, usize)>,
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { self.epoch }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        match self.queue.first().map(|(t, _)| *t) {
            Some(at) if at <= limit => self.t = self.t.max(at),
            _ => {
                thread::sleep(Duration::from_millis(1));
                let waiting = self.gate.as_ref().is_some_and(|(c, n)| c.load(Ordering::SeqCst) < *n);
                if waiting {
                    self.t += 10; // let the stub's real-time SSE burst land
                } else if limit != u64::MAX {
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

    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        if is_full(pm, rects) { self.fulls += 1; }
        let d = pm.data();
        let row = pm.width() as usize * 4;
        let px: Vec<[u8; 4]> = self.probes.iter().map(|(x, y)| {
            let i = *y as usize * row + *x as usize * 4;
            [d[i], d[i + 1], d[i + 2], d[i + 3]]
        }).collect();
        self.trace.push((self.t, px));
    }
}

fn host(queue: Vec<(u64, InputEvent)>, probes: Vec<(i32, i32)>, gate: Option<(Arc<AtomicUsize>, usize)>) -> FakeHost {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    FakeHost { t: 0, queue, probes, trace: Vec::new(), fulls: 0, gate, epoch: now / 60_000 * 60_000 + 5_000 }
}

fn ptr(kind: &str, x: f64, y: f64, t: u64) -> InputEvent {
    match kind {
        "down" => InputEvent::PointerDown { button: 1, x, y, t_ms: t },
        _ => InputEvent::PointerUp { button: 1, x, y, t_ms: t },
    }
}

/// Both presses of one tap, 30 ms apart.
fn tap(x: f64, y: f64, t: u64) -> [(u64, InputEvent); 2] {
    [(t, ptr("down", x, y, t)), (t + 30, ptr("up", x, y, t + 30))]
}

/// The probes' colours in `[t0, t1)` — the frame state the loop was showing through that window.
fn shown(h: &FakeHost, t0: u64, t1: u64) -> Option<Vec<[u8; 4]>> {
    h.trace.iter().find(|(t, _)| *t >= t0 && *t < t1).map(|(_, px)| px.clone())
}

fn live() -> Option<LiveScene> {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return None;
    }
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual");
    Some(LiveScene::load((1920, 1080), &fixtures).expect("live scene source"))
}

fn opts(seconds: u64, port: Option<u16>) -> RunOpts {
    RunOpts { port, seconds: Some(seconds), scene: None, png: None, messages: None }
}

fn severe(now: i64) -> Alert {
    Alert {
        event: "Severe Thunderstorm Warning".into(),
        severity: "severe".into(),
        area: "Sample County".into(),
        headline: "Damaging wind gusts expected.".into(),
        desc: "Move indoors.".into(),
        instruction: String::new(),
        ends_ms: Some(now + 3_600_000),
    }
}

// ------------------------------------------------------------------ no alerts

#[test]
fn no_alerts_mounts_nothing_and_the_loop_paints_what_it_always_did() {
    let Some(mut src) = live() else { return };
    let z = Zone::load_default();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let mut r = Replay::new(load_faces(&fonts_dir()));
    let (base, _) = src.build(&DashboardData::default(), now);
    // (a) the mount is a NO-OP on the built list: every item is the same Arc, in the same order.
    let mut scene: Scene = base.clone();
    let mut bar = AlertBar::default();
    dashgo_kiosk::kiosk::alertbar::mount_in(&mut bar, &mut scene, src.styles(), now, &z, &mut r);
    assert_eq!(scene.items.len(), base.items.len(), "an empty alert list appends nothing");
    assert!(scene.items.iter().zip(base.items.iter()).all(|(a, b)| Arc::ptr_eq(a, b)), "the list is untouched");
    // (a2) the single data inlet: `set` is what the refresh path will call, and `live` gates it.
    bar.set(vec![severe(now)]);
    assert!(bar.live(now), "a loaded list paints");
    bar.set(Vec::new());
    assert!(!bar.live(now), "and an empty one does not");

    // (b) the loop: `run` (the pre-wire entry) and `run_with_alerts` with an empty list present the
    // same frames — the same window, the same pixels at every probe.
    let probes = vec![(960, 4), (1914, 6)];
    let mut a = host(vec![], probes.clone(), None);
    let Some(mut sa) = live() else { return };
    run(&mut a, &opts(1500, None), &mut sa, None);
    let mut b = host(vec![], probes, None);
    let Some(mut sb) = live() else { return };
    run_with_alerts(&mut b, &opts(1500, None), &mut sb, None, Vec::new());
    assert_eq!(a.fulls, 1, "the startup frame is the only full repaint");
    assert_eq!(a.trace.len(), b.trace.len(), "the same frames were presented");
    assert_eq!(a.trace, b.trace, "no alert => byte-identical frames");
}

// ------------------------------------------------------------------ bar / tab taps

#[test]
fn the_bar_paints_in_the_frame_and_its_taps_open_the_popup_dock_and_undock() {
    let Some(mut src) = live() else { return };
    let z = Zone::load_default();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let alert = severe(now);
    let mut r = Replay::new(load_faces(&fonts_dir()));

    // The painter's own boxes for the SAME layout: bar text, HIDE, and the docked tab.
    let (base, _) = src.build(&DashboardData::default(), now);
    let table = src.styles().expect("live style table");
    let mut probe = AlertBar::with_alerts(vec![alert.clone()]);
    probe.mounted(&base, now, &z, table, &mut r).expect("bar mounts");
    let text = probe.text_box().expect(".abtxt box");
    let dock = probe.dock_box().expect(".abdock (HIDE) box");
    probe.display.docked = true;
    probe.display.docked_rank = 3;
    probe.mounted(&base, now, &z, table, &mut r).expect("tab mounts");
    let tab = probe.tab_box().expect("#alerttab box");
    // The popup panel, for the probe point that proves the surface opened.
    let mut slot = OverlaySlot::new();
    assert!(alertpop::open(&mut slot, &alert, now, &z, Some(table), &base, &mut r), "the alert popup builds");
    let panel = slot.active().expect("popup open").rect();
    let (px, py) = ((panel[0] + panel[2] / 2.0) as i32, (panel[1] + panel[3] / 2.0) as i32);
    // 0 = the bar's own top band, 1 = the tab's corner, 2 = the SCRIM outside the panel.
    // FX8f made the popup panel OPAQUE (1.5.26: `linear-gradient(var(--panel),var(--panel)),var(--bg)`,
    // `popups-alerts-maps.css:11-13`), so the panel's interior is the page colour and no longer a
    // telling probe — the popup's own visual signature now sits on the dashboard AROUND it, which
    // `#scrim{background:rgba(0,0,0,0.7)}` (`popups-alerts-maps.css:3-7`) darkens.
    let _ = (px, py);
    let probes = vec![(960, 4), (1914, 6), (200, 900)];

    // A no-alert reference for what the dashboard itself paints at those points.
    let Some(mut refs) = live() else { return };
    let mut reff = host(vec![], probes.clone(), None);
    run(&mut reff, &opts(300, None), &mut refs, None);
    let dash = reff.trace.first().expect("startup frame").1.clone();

    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    q.extend(tap(text[0] + 4.0, text[1] + 4.0, 300)); // .abtxt -> the alert popup (`:118`)
    q.extend(tap(6.0, 1074.0, 600)); // outside the panel -> the popup closes
    q.extend(tap(dock[0] + 2.0, dock[1] + 2.0, 900)); // HIDE -> docked (`:120-126`)
    q.extend(tap(tab[0] + 2.0, tab[1] + 2.0, 1200)); // the tab -> back to the bar (`:106`)
    let mut h = host(q, probes, None);
    run_with_alerts(&mut h, &opts(1800, None), &mut src, None, vec![alert.clone()]);

    let bar_up = h.trace.first().expect("startup frame").1.clone();
    assert_ne!(bar_up[0], dash[0], "the banner paints over the dashboard at the top of the frame");
    let popup = shown(&h, 300, 600).expect("a frame after the .abtxt tap");
    assert_ne!(popup[2], dash[2], "a tap on the banner text opened the alert popup");
    let closed = shown(&h, 600, 900).expect("a frame after the dismiss");
    assert_eq!(closed[2], dash[2], "the outside press dismissed the popup");
    assert_eq!(closed[0], bar_up[0], "and the bar is still up");
    let docked = shown(&h, 900, 1200).expect("a frame after the HIDE tap");
    assert_eq!(docked[0], dash[0], "HIDE re-docked: the full-width banner is gone");
    assert_ne!(docked[1], dash[1], "the corner tab is painted instead");
    let undocked = shown(&h, 1200, 1800).expect("a frame after the tab tap");
    assert_eq!(undocked[0], bar_up[0], "the tab un-docks back to the banner");
}

// ------------------------------------------------------------------ Lists dock

fn chunk(s: &mut TcpStream, b: &[u8]) {
    let _ = write!(s, "{:x}\r\n", b.len());
    let _ = s.write_all(b);
    let _ = s.write_all(b"\r\n");
    let _ = s.flush();
}

/// `GET /api/todo/stream` + `GET /api/todo/dock`, the shape `listsync` dials: greet, then two more
/// `todo` bursts — the first refetch returns the SAME summary, the second a CHANGED one.
fn serve(mut s: TcpStream, docks: Arc<AtomicUsize>) {
    let mut v: Vec<u8> = Vec::new();
    let mut buf = [0u8; 1024];
    while !v.windows(4).any(|w| w == b"\r\n\r\n") && v.len() < 8192 {
        match s.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => v.extend_from_slice(&buf[..n]),
        }
    }
    let head = String::from_utf8_lossy(&v).into_owned();
    if head.starts_with("GET /api/todo/stream") {
        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nTransfer-Encoding: chunked\r\n\r\n");
        let _ = s.flush();
        chunk(&mut s, b"event: sync.state\ndata: {}\n\n");
        chunk(&mut s, b"event: todo\ndata: {}\n\n");
        thread::sleep(Duration::from_millis(400));
        chunk(&mut s, b"event: todo\ndata: {}\n\n");
        thread::sleep(Duration::from_millis(400));
        chunk(&mut s, b"event: todo\ndata: {}\n\n");
        thread::sleep(Duration::from_millis(1200));
        return;
    }
    let body: &[u8] = if head.starts_with("GET /api/todo/dock") {
        let n = docks.fetch_add(1, Ordering::SeqCst);
        if n < 2 { br#"{"count":1,"items":[]}"# } else { br#"{"count":2,"items":[]}"# }
    } else {
        b"{}" // display-sleep POSTs and anything else the loop asks for
    };
    let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    let _ = s.write_all(body);
    let _ = s.flush();
}

#[test]
fn a_changed_dock_summary_repaints_once_and_an_unchanged_one_does_not() {
    let l = TcpListener::bind("127.0.0.1:0").expect("loopback stub");
    let port = l.local_addr().unwrap().port();
    let docks = Arc::new(AtomicUsize::new(0));
    {
        let d = Arc::clone(&docks);
        thread::spawn(move || {
            for conn in l.incoming() {
                let Ok(s) = conn else { break };
                let d = Arc::clone(&d);
                thread::spawn(move || serve(s, d));
            }
        });
    }
    // A capture has no sectioned refresh, so a repaint here is a FULL one — countable.
    let mut src = StaticScene::load(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/visual/scenes/dash_1920x1080.json"))
        .expect("capture");
    let mut h = host(vec![], vec![], Some((Arc::clone(&docks), 3)));
    run(&mut h, &opts(60_000, Some(port)), &mut src, None);

    assert!(docks.load(Ordering::SeqCst) >= 3, "the stub served three dock reads: {}", docks.load(Ordering::SeqCst));
    // startup + the first summary + the CHANGED one. The unchanged refetch must add nothing.
    assert_eq!(h.fulls, 3, "exactly one full repaint per changed summary (got {})", h.fulls);
}
