//! F22m — the System page's UPDATE PROGRESS POLL over a SIMULATED window: 1.5.26 polls
//! `GET /api/update/progress` every 1.5 s while an update job is active (`control-updates.js:6,
//! 168-194`), and stops when the job reaches a terminal state, when the Update card closes or
//! when the console leaves the System tab (`ctrlUpdatePollCanRun`, `:20-30`).
//!
//! The clock is INJECTED: `Session::tick_control` hands the console the loop's MONOTONIC ms, so
//! this gate walks a 20 s window in 100 ms steps — no sleeps — and counts the requests that left
//! the loopback control server: exactly one per poll, none after the stop.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::app_route::{self, Session};
use dashgo_kiosk::render::{load_faces, Replay};
use serde_json::json;

const VP: (f64, f64) = (1920.0, 1080.0);
const NOW: i64 = 1_797_000_000_000;

fn replay() -> Replay {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as the other gates)");
    };
    Replay::new(load_faces(&dir))
}

// ---- the synthetic control server -------------------------------------------------------------

struct Stub {
    port: u16,
    reqs: Arc<Mutex<Vec<String>>>,
    progress: Arc<AtomicUsize>,
    /// `true` = the progress route always answers an ACTIVE job; `false` = the 4th answer is
    /// TERMINAL (`success`), then the job is done.
    always_active: Arc<AtomicBool>,
    /// `true` = the progress route answers `{}` (no state ⇒ the poll error + the 2.2 s retry).
    blank: Arc<AtomicBool>,
    /// FX40: how long the progress route takes to answer (a restarting update service).
    delay_ms: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    fn start() -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (reqs, progress) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicUsize::new(0)));
        let (always_active, blank, stop) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let delay_ms = Arc::new(AtomicUsize::new(0));
        {
            let (reqs, progress, always_active, blank, stop) = (reqs.clone(), progress.clone(), always_active.clone(), blank.clone(), stop.clone());
            let delay = delay_ms.clone();
            thread::spawn(move || {
                for conn in listener.incoming() {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    if let Ok(c) = conn {
                        handle(c, &reqs, &progress, &always_active, &blank, &delay);
                    }
                }
            });
        }
        Stub { port, reqs, progress, always_active, blank, delay_ms, stop }
    }

    fn reqs(&self) -> Vec<String> {
        self.reqs.lock().unwrap().clone()
    }

    fn progress_reads(&self) -> usize {
        self.reqs().iter().filter(|r| *r == "GET /api/update/progress").count()
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn handle(mut c: TcpStream, reqs: &Arc<Mutex<Vec<String>>>, progress: &Arc<AtomicUsize>, always_active: &Arc<AtomicBool>, blank: &Arc<AtomicBool>, delay: &Arc<AtomicUsize>) {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let Ok(n) = c.read(&mut buf) else { return };
        if n == 0 {
            return;
        }
        raw.extend_from_slice(&buf[..n]);
        if let Some(p) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&raw[..p]).to_string();
            let mut line = head.lines().next().unwrap_or("").split(' ');
            let (method, path) = (line.next().unwrap_or("").to_string(), line.next().unwrap_or("").to_string());
            let p0 = path.split('?').next().unwrap_or("").to_string();
            reqs.lock().unwrap().push(format!("{method} {path}"));
            let body = match p0.as_str() {
                "/api/lock/status" => json!({"enabled": false, "available": true, "timeout": "session", "options": []}).to_string(),
                "/api/status" => json!({"wifi": {}, "profile": "balanced", "profileLabel": "Balanced"}).to_string(),
                // `ctrlUpdateProgressState(status)` reads the STATUS document itself
                // (`control-updates.js:95-109`): the job fields sit at the top level.
                "/api/update/status" => json!({
                    "installedVersion": "1.5.26",
                    "availability": {"ok": true, "updateAvailable": true, "availableVersion": "1.5.27"},
                    "preflight": {"canStart": true, "label": "Ready"},
                    "backupKeep": 1,
                    "state": "running",
                    "label": "Running"
                }).to_string(),
                "/api/update/progress" => {
                    let ms = delay.load(Ordering::SeqCst);
                    if ms > 0 {
                        thread::sleep(std::time::Duration::from_millis(ms as u64));
                    }
                    let n = progress.fetch_add(1, Ordering::SeqCst);
                    if blank.load(Ordering::SeqCst) {
                        "{}".to_string()
                    } else if always_active.load(Ordering::SeqCst) || n < 3 {
                        json!({"state": "running", "label": "Running", "detail": "installing"}).to_string()
                    } else {
                        json!({"state": "success", "label": "Updated", "terminal": true}).to_string()
                    }
                }
                _ => "{}".to_string(),
            };
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
            let _ = c.write_all(resp.as_bytes());
            return;
        }
    }
}

// ---- helpers -----------------------------------------------------------------------------------

fn centre(items: &[Arc<dashgo_kiosk::render::Item>], suffix: &str) -> (f64, f64) {
    let want = format!(">{suffix}");
    let it = items.iter().find(|i| i.owner.as_deref().is_some_and(|o| o.ends_with(&want)) && i.bbox[2] > i.bbox[0]).unwrap_or_else(|| panic!("no painted item ending with {want}"));
    let [x0, y0, x1, y1] = it.bbox;
    ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0)
}

fn headless(port: u16, rp: &mut Replay) -> Session {
    let fresh = Fresh { cal_ok_ms: Some(NOW), wx_ok_ms: Some(NOW), events: 0, boot_ms: Some(NOW) };
    let mut s = app_route::Session::open_control_at("dashboard-control", Some(port), VP, "balanced", fresh, NOW, rp).expect("the console mounts");
    let (x, y) = centre(&s.items, "button.cbtn[5]");
    s.tap(x, y, NOW, rp);
    let (x, y) = centre(&s.items, "details.ctrlsec.ctrlsec-maintenance[0]>summary[0]");
    s.tap(x, y, NOW, rp);
    s
}

/// Walk the simulated window in 100 ms steps, letting the loop's own tick do the polling.
///
/// FX40: the GET runs on the update poll's request lane, so each step is submit → let the answer land
/// (`settle_poll` is the test door onto that lane) → adopt it at the same virtual instant. That is
/// what the live loop does across two frames, and it keeps the 1.5 s cadence exact.
fn walk(s: &mut Session, from: i64, to: i64, rp: &mut Replay) {
    let mut t = from;
    while t <= to {
        s.tick_control(t, rp);
        // Let the lane's answer land, then adopt it at the SAME instant (the live loop needs two
        // frames; a deterministic window steps the clock zero times here).
        for _ in 0..100 {
            if !s.poll_inflight() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
            s.tick_control(t, rp);
        }
        t += 100;
    }
}

// ---- the gates ---------------------------------------------------------------------------------

/// A running job is polled every 1.5 s; the TERMINAL answer stops the loop for good.
#[test]
fn the_update_progress_poll_runs_at_1500ms_and_stops_on_a_terminal_state() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = headless(stub.port, &mut rp);
    let opened = stub.reqs();
    assert!(opened.iter().any(|r| r == "GET /api/update/status"), "the card's lazy read: {opened:?}");
    assert_eq!(stub.progress_reads(), 0, "opening the card does not poll yet");
    // 20 s window: polls at +1500, +3000, +4500, then the 4th answer is terminal.
    walk(&mut s, NOW, NOW + 20_000, &mut rp);
    let reqs = stub.reqs();
    let polls: Vec<&String> = reqs.iter().filter(|r| *r == "GET /api/update/progress").collect();
    assert_eq!(polls.len(), 4, "one poll per 1.5 s until the terminal state, then none: {reqs:?}");
    // …and the card paints the terminal job.
    assert!(s.items.iter().any(|i| i.owner.as_deref().is_some_and(|o| o.contains("stat.ok"))), "the Job tile follows the poll: {reqs:?}");
}

/// The poll stops when the gate closes: closing the Update card, or leaving the System tab.
#[test]
fn the_poll_stops_when_the_card_closes_or_the_tab_changes() {
    let stub = Stub::start();
    stub.always_active.store(true, Ordering::SeqCst);
    let mut rp = replay();
    let mut s = headless(stub.port, &mut rp);
    walk(&mut s, NOW, NOW + 5_000, &mut rp);
    let after_window = stub.progress_reads();
    assert!(after_window >= 3, "the running job is polled: {after_window}");
    // Close the card (its summary row again): `ctrlUpdatePollCanRun`'s `section.open===false`.
    let (x, y) = centre(&s.items, "details.ctrlsec.ctrlsec-maintenance[0]>summary[0]");
    s.tap(x, y, NOW + 5_100, &mut rp);
    walk(&mut s, NOW + 5_200, NOW + 15_000, &mut rp);
    assert_eq!(stub.progress_reads(), after_window, "a closed card stops the poll");
    // Re-open it (the lazy body is kept, so no status read) — the poll is re-armed only by a read;
    // then leave the System tab, which is the page gate.
    let (x, y) = centre(&s.items, "details.ctrlsec.ctrlsec-maintenance[0]>summary[0]");
    s.tap(x, y, NOW + 15_100, &mut rp);
    let (x, y) = centre(&s.items, "button.cbtn[0]");
    s.tap(x, y, NOW + 15_200, &mut rp);
    let before = stub.progress_reads();
    walk(&mut s, NOW + 15_300, NOW + 25_000, &mut rp);
    assert_eq!(stub.progress_reads(), before, "the Overview tab stops the poll");
}

/// FX40: the poll's GET runs on the request lane, so a SLOW update service costs the frame step
/// nothing — the old code made this exact call inside `frame_step::step`.
#[test]
fn a_slow_progress_answer_never_blocks_the_tick() {
    let stub = Stub::start();
    stub.always_active.store(true, Ordering::SeqCst);
    stub.delay_ms.store(400, Ordering::SeqCst);
    let mut rp = replay();
    let mut s = headless(stub.port, &mut rp);
    // Walk to the first due tick (+1500) and take it with the clock stopped.
    walk(&mut s, NOW, NOW + 1_400, &mut rp);
    let t0 = std::time::Instant::now();
    s.tick_control(NOW + 1_500, &mut rp);
    let took = t0.elapsed().as_millis();
    assert!(took < 150, "the poll must not block the frame step (took {took} ms)");
    assert!(s.poll_inflight(), "the read is out on the lane");
    // …and its answer is adopted later, without the tick ever having waited for it.
    for _ in 0..200 {
        if !s.poll_inflight() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
        s.tick_control(NOW + 1_510, &mut rp);
    }
    assert!(!s.poll_inflight(), "the answer landed and was adopted");
    assert!(s.control.as_ref().is_some_and(|c| c.system.as_ref().and_then(|st| st.update.as_ref()).is_some_and(|m| m.progress.active)),
        "the card follows the poll");
}

/// An answer with NO state is the poll error (`ctrlUpdateShowPollError`) and the next attempt is
/// 2.2 s later (`CTRL_UPDATE_POLL_RETRY_DELAY`), not 1.5 s.
#[test]
fn an_unreadable_progress_answer_retries_at_2200ms() {
    let stub = Stub::start();
    stub.blank.store(true, Ordering::SeqCst);
    let mut rp = replay();
    let mut s = headless(stub.port, &mut rp);
    walk(&mut s, NOW, NOW + 9_000, &mut rp);
    // +1500, +3700, +5900, +8100 → four attempts inside 9 s (a 1.5 s cadence would give six).
    assert_eq!(stub.progress_reads(), 4, "the blank answer retries every 2.2 s: {:?}", stub.reqs());
    assert!(s.control.as_ref().is_some_and(|c| c.msg.contains("Waiting for update service")), "the poll error is the card's message");
}
