//! F22a — the DASHBOARD CONTROL console wired into the live loop: the PIN gate, the nav, the
//! Overview page's reads, the quick actions' exact write bodies, the idle relock and Escape.
//!
//! The stub is a LOOPBACK control server (same shape as `tests/chorewheel_live.rs`): every request
//! is recorded with its method, path, BODY and headers, so the gate asserts the bytes on the wire —
//! including `X-Dashboard-Token` (`control-api.js:62`) — not a function's return value.
//!
//! 1.5.26 anchors: `openCtrl`'s gate (`control-lifecycle.js:51-57`), `showPinLock`'s `submit()`
//! (`control-location-lock.js:296-330`), `switchCtrlPage` (`control-navigation.js:190`),
//! `renderCtrlStatus` (`control-status-health.js:24`), `renderCtrlQuickActions`
//! (`control-system-actions.js:96-124`), `armOverlayAutoClose`/`POPUP_IDLE_MS`
//! (`popup-overlays.js:2,33-40`).
//!
//! Mutations that must bite: a wrong unlock body, a missing token header, a wrong POST body, and an
//! idle timer that never fires.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::app_route::{self, Session};
use dashgo_kiosk::render::{load_faces, Replay};
use serde_json::{json, Value};

const VP: (f64, f64) = (1920.0, 1080.0);
const NOW: i64 = 1_797_000_000_000; // 2026-12-22T…Z, a pinned wall clock

fn replay() -> Replay {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as the other gates)");
    };
    Replay::new(load_faces(&dir))
}

/// `/api/status` — the shape `renderCtrlStatus` reads (`control-status-health.js:24-58`), with
/// synthetic values only.
fn status_payload() -> Value {
    json!({
        "wifi": {"ssid": "SampleNet", "signal": 71, "ip": "10.0.0.9"},
        "profile": "balanced",
        "profileLabel": "Balanced",
        "temp_c": 48.4,
        "mem_avail_mb": 1830,
        "disk_free_mb": 4096,
        "hostname": "sample-kiosk",
        "freq_mhz": 1500,
        "load": 0.42,
        "swap_used_mb": 12,
        "throttled": "0x0",
        "uptime": "3 days",
        "fontsPresent": true,
        "map": {"provider": {"primary": "osm", "primaryLabel": "OpenStreetMap"}, "imageCount": 12, "imageLocationCount": 4,
                "prewarm": {"running": false, "lastEnd": 1_796_999_000}}
    })
}

fn doctor_payload() -> Value {
    json!({"exists": true, "label": "Healthy", "checkedAt": 1_796_999_000, "fixCount": 1, "failCount": 0, "warnCount": 2,
           "issues": [{"section": "Disk", "message": "Low space on /tmp", "level": "warn"}]})
}

fn lock_payload() -> Value {
    json!({"enabled": true, "available": true, "timeout": "session", "timeoutLabel": "Until idle",
           "lockoutRemaining": 0, "options": [{"value": "session", "label": "Until idle", "seconds": 900}]})
}

// ---- the stub control server ----------------------------------------------------------------

#[derive(Debug, Clone)]
struct Req {
    method: String,
    path: String,
    body: String,
    token: String,
}

struct Stub {
    port: u16,
    reqs: Arc<Mutex<Vec<Req>>>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    fn start() -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let reqs = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        {
            let (reqs, stop) = (reqs.clone(), stop.clone());
            thread::spawn(move || {
                for conn in listener.incoming() {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    if let Ok(c) = conn {
                        handle(c, &reqs);
                    }
                }
            });
        }
        Stub { port, reqs, stop }
    }

    fn reqs(&self) -> Vec<Req> {
        self.reqs.lock().unwrap().clone()
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn read_request(c: &mut TcpStream) -> Option<Req> {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = c.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        raw.extend_from_slice(&buf[..n]);
        if let Some(p) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&raw[..p]).to_string();
            let len: usize = head
                .lines()
                .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0)))
                .unwrap_or(0);
            while raw.len() < p + 4 + len {
                let n = c.read(&mut buf).ok()?;
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
            }
            let body = String::from_utf8_lossy(&raw[p + 4..]).to_string();
            let mut line = head.lines().next().unwrap_or("").split(' ');
            let method = line.next().unwrap_or("").to_string();
            let path = line.next().unwrap_or("").to_string();
            let token = head
                .lines()
                .find_map(|l| l.strip_prefix("X-Dashboard-Token:").map(|v| v.trim().to_string()))
                .unwrap_or_default();
            return Some(Req { method, path, body, token });
        }
    }
}

fn handle(mut c: TcpStream, reqs: &Arc<Mutex<Vec<Req>>>) {
    let Some(req) = read_request(&mut c) else { return };
    let (status, body) = route(&req);
    reqs.lock().unwrap().push(req);
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    let _ = c.write_all(head.as_bytes()).and_then(|()| c.write_all(body.as_bytes()));
}

/// The Go routes the console talks to at tag v1.5.26: `/api/lock/status` (GET), `/api/lock/unlock`
/// (public POST, `http_routes_public_post.go:85`), `/api/status` and `/api/doctor/status` (token
/// GETs), `/api/calendars/sync`, `/api/browser/restart`, `/api/doctor` and `/api/display/off`.
fn route(req: &Req) -> (u16, String) {
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/api/lock/status") => (200, lock_payload().to_string()),
        ("POST", "/api/lock/unlock") => {
            let v: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
            if v.get("pin").and_then(Value::as_str) == Some("2468") {
                (200, json!({"ok": true, "token": "tok-sample", "timeout": "session", "timeoutLabel": "Until idle", "ttl": 900}).to_string())
            } else {
                (401, json!({"error": "wrong passcode"}).to_string())
            }
        }
        ("GET", "/api/status") => (200, status_payload().to_string()),
        ("GET", "/api/doctor/status") => (200, doctor_payload().to_string()),
        ("POST", "/api/doctor") => (200, json!({"ok": true, "summary": {"label": "Healthy"}, "output": "all good"}).to_string()),
        ("POST", "/api/calendars/sync") => (200, json!({"ok": true, "ran": ["sample"]}).to_string()),
        ("POST", "/api/browser/restart") => (200, json!({"ok": true}).to_string()),
        ("POST", "/api/display/off") => (200, json!({"ok": true}).to_string()),
        ("POST", "/api/lock/revoke") => (200, json!({"ok": true}).to_string()),
        _ => (404, json!({"error": "unknown control endpoint"}).to_string()),
    }
}

// ---- helpers ---------------------------------------------------------------------------------

fn centre(items: &[Arc<dashgo_kiosk::render::Item>], suffix: &str) -> (f64, f64) {
    let want = format!(">{suffix}");
    let it = items
        .iter()
        // A CLOSED card paints its body (1.5.26 lays it out) but clips it away, so those items carry a
        // collapsed bbox: skip them — they are not tappable either.
        .find(|i| i.owner.as_deref().is_some_and(|o| o.ends_with(&want)) && i.bbox[2] > i.bbox[0] && i.bbox[3] > i.bbox[1])
        .unwrap_or_else(|| panic!("no painted item ending with {want}; painted: {:?}", items.iter().filter_map(|i| i.owner.clone()).collect::<Vec<_>>()));
    let [x0, y0, x1, y1] = it.bbox;
    ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0)
}

fn has(items: &[Arc<dashgo_kiosk::render::Item>], needle: &str) -> bool {
    items.iter().any(|i| i.owner.as_deref().is_some_and(|o| o.contains(needle)))
}

fn tap(s: &mut Session, rp: &mut Replay, suffix: &str) -> (f64, f64) {
    let (x, y) = centre(&s.items, suffix);
    s.tap(x, y, NOW, rp);
    (x, y)
}

fn open(stub: &Stub, rp: &mut Replay) -> Session {
    let fresh = Fresh { cal_ok_ms: Some(NOW - 120_000), wx_ok_ms: Some(NOW - 240_000), events: 7, boot_ms: Some(NOW - 3_600_000) };
    app_route::Session::open_control_at("dashboard-control", Some(stub.port), VP, "balanced", fresh, NOW, rp).expect("the console mounts")
}

/// Unlock through the painted pad, so the digits travel the pad's own submit path.
fn unlock(s: &mut Session, rp: &mut Replay) {
    for digit in ["2", "4", "6", "8"] {
        let idx = ["1", "2", "3", "4", "5", "6", "7", "8", "9"].iter().position(|d| *d == digit).unwrap();
        tap(s, rp, &format!("button.cbtn.pinbtn[{idx}]"));
    }
    tap(s, rp, "button.cbtn.pinbtn.small.on[11]"); // OK (`cbtn("OK","pinbtn small on")`, `:328`)
    // FX50: the unlock answers on the console's request lane (1.5.26 paints nothing meanwhile).
    s.settle_ctl(2_000, rp);
}

// ---- the gates -------------------------------------------------------------------------------

#[test]
fn the_console_opens_locked_and_the_pin_unlocks_it_with_exact_requests() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = open(&stub, &mut rp);
    // The gate read the lock status and painted the pad INSTEAD of the console.
    assert!(has(&s.items, "div.pintitle"), "the PIN pad is painted");
    assert!(!has(&s.items, "div.ctrlhead"), "`.pinlocked` hides the head");
    let reqs = stub.reqs();
    assert_eq!(reqs.len(), 1, "one GET on open: {reqs:?}");
    assert_eq!((reqs[0].method.as_str(), reqs[0].path.as_str()), ("GET", "/api/lock/status"));
    assert!(reqs[0].token.is_empty(), "no token is sent before the unlock");

    unlock(&mut s, &mut rp);
    let reqs = stub.reqs();
    let unlock_req = reqs.iter().find(|r| r.path == "/api/lock/unlock").expect("the pad posted the PIN");
    assert_eq!(unlock_req.method, "POST");
    assert_eq!(unlock_req.body, r#"{"pin":"2468"}"#, "the exact unlock body");
    // Then the Overview's own read, WITH the token the unlock returned.
    let status = reqs.iter().find(|r| r.path == "/api/status").expect("the Overview read /api/status");
    assert_eq!(status.method, "GET");
    assert_eq!(status.token, "tok-sample", "`X-Dashboard-Token` rides every Control read");
    // The console is painted now: head, tabs, the Device-status card and its tiles.
    assert!(has(&s.items, "div.ctrlhead"), "the head is back");
    assert!(has(&s.items, "div.ctrltabs"), "the tab rail is painted");
    assert!(has(&s.items, "div.stat.unknown"), "the Device-status tiles are painted");
    assert!(has(&s.items, "ctrlstatus-group-title"), "the status groups are painted");
}

#[test]
fn a_wrong_pin_shows_the_pads_own_notice_and_stays_locked() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = open(&stub, &mut rp);
    for digit in ["1", "1", "1", "1"] {
        tap(&mut s, &mut rp, "button.cbtn.pinbtn[0]");
        let _ = digit;
    }
    tap(&mut s, &mut rp, "button.cbtn.pinbtn.small.on[11]");
    s.settle_ctl(2_000, &mut rp); // FX50: the unlock answers on the console's request lane
    let reqs = stub.reqs();
    assert_eq!(reqs.iter().filter(|r| r.path == "/api/lock/unlock").count(), 1);
    assert!(!has(&s.items, "div.ctrlhead"), "still `.pinlocked`");
    // The pad's own resting state (`control-location-lock.js:325-328`).
    let notice = s
        .items
        .iter()
        .find_map(|i| i.owner.as_deref().filter(|o| o.contains("div.pinstatus")).map(|_| i))
        .expect("the notice row is painted");
    let _ = notice;
}

#[test]
fn a_tab_press_switches_the_one_visible_page_and_shows_the_placeholder() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = open(&stub, &mut rp);
    unlock(&mut s, &mut rp);
    assert!(has(&s.items, "ctrlpage-overview"), "Overview is the open page");
    tap(&mut s, &mut rp, "button.cbtn[5]"); // System
    assert!(has(&s.items, "ctrlpage-system"), "the System page painted");
    assert!(!has(&s.items, "ctrlpage-overview"), "only ONE page is visible");
    // F22f: the System page is a real page now — its six cards paint (the placeholder is gone).
    assert!(has(&s.items, "details.ctrlsec.ctrlsec-maintenance[0]"), "the Update / Restore / Backup card is painted");
    assert!(has(&s.items, "details.ctrlsec.ctrlsec-power[5]"), "the Power & updates card is painted");
    assert!(!has(&s.items, "ctrlstate-title"), "the System page no longer paints a placeholder");
}

#[test]
fn the_overview_reads_and_quick_action_writes_carry_the_exact_bodies_and_token() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = open(&stub, &mut rp);
    unlock(&mut s, &mut rp);
    // Collapse the `data-default-open` Device status card first: `#ctrlpage-overview` is
    // `data-accordion` and its `details.ctrlsec[data-lazy]` siblings are what it closes
    // (`control-navigation.js:274-276`), so Quick actions (no `data-lazy`) stays openable but sits
    // below the status body until that card is shut — a press there would be below the fold.
    tap(&mut s, &mut rp, "details.ctrlsec[0]>summary[0]");
    // Open the Quick actions disclosure (closed by default in 1.5.26's markup).
    tap(&mut s, &mut rp, "details.ctrlsec.ctrlsec-actions[2]");
    let before = stub.reqs().len();
    tap(&mut s, &mut rp, "button.cbtn.actionbtn[0]"); // Sync calendars
    let reqs = stub.reqs();
    assert_eq!(reqs.len(), before + 1, "one write: {reqs:?}");
    let w = reqs.last().unwrap();
    assert_eq!((w.method.as_str(), w.path.as_str(), w.body.as_str()), ("POST", "/api/calendars/sync", "{}"));
    assert_eq!(w.token, "tok-sample");

    tap(&mut s, &mut rp, "button.cbtn.actionbtn[3]"); // Restart browser
    let reqs = stub.reqs();
    let w = reqs.last().unwrap();
    assert_eq!((w.method.as_str(), w.path.as_str(), w.body.as_str()), ("POST", "/api/browser/restart", "{}"));
    assert_eq!(w.token, "tok-sample");
}

#[test]
fn the_health_card_reads_doctor_status_and_runs_the_check_with_the_exact_body() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = open(&stub, &mut rp);
    unlock(&mut s, &mut rp);
    tap(&mut s, &mut rp, "details.ctrlsec[1]"); // Health check disclosure
    let reqs = stub.reqs();
    assert!(reqs.iter().any(|r| r.path == "/api/doctor/status" && r.method == "GET" && r.token == "tok-sample"));
    // The opened card is taller than the page, so 1.5.26's own scroller moves first
    // (`#ctrlmain .ctrlpage.show`, layout.css:62-78) and the button is inside the port.
    for _ in 0..6 {
        if !s.wheel(1200.0, 600.0, false, &mut rp) {
            break;
        }
    }
    tap(&mut s, &mut rp, "button.cbtn.actionbtn[0]"); // Run health check
    // FX61: the check now leaves on the console's request lane (`Control::run_doctor`), so the
    // POST and the summary re-read land on a settle, not inside the press.
    s.settle_ctl(2_000, &mut rp);
    let reqs = stub.reqs();
    // `runFullHealthCheck` POSTs the check, then re-reads the saved summary — so the POST is not
    // the LAST request.
    let w = reqs.iter().filter(|r| r.path == "/api/doctor").next_back().expect("the check was posted");
    assert_eq!(w.method, "POST");
    assert_eq!(w.body, r#"{"fix":false,"plan":false}"#, "`runFullHealthCheck(false …)` sends both flags");
    assert_eq!(w.token, "tok-sample");
}

#[test]
fn three_minutes_without_input_relocks_and_escape_closes_the_surface() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = open(&stub, &mut rp);
    unlock(&mut s, &mut rp);
    assert!(!s.tick(NOW + 179_999, &mut rp), "inside the window nothing happens");
    assert!(s.tick(NOW + 180_000, &mut rp), "`POPUP_IDLE_MS` = 3 minutes closes the console");
    // A fresh console: Escape is the native slot's own affordance (1.5.26 binds none).
    let mut s2 = open(&stub, &mut rp);
    assert!(s2.escape(&mut rp), "Escape consumes the close");
}

#[test]
fn screen_off_posts_the_public_display_route_and_closes() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = open(&stub, &mut rp);
    unlock(&mut s, &mut rp);
    tap(&mut s, &mut rp, "details.ctrlsec[0]>summary[0]"); // shut Device status (accordion sibling)
    tap(&mut s, &mut rp, "details.ctrlsec.ctrlsec-actions[2]");
    let (x, y) = centre(&s.items, "button.cbtn.actionbtn[4]");
    let out = s.tap(x, y, NOW, &mut rp);
    assert_eq!(out, dashgo_kiosk::kiosk::osk_host::TapOut::Outside, "`requestDisplaySleep(); closeCtrl();`");
    // FX57: the POST is submitted BEFORE the close, so it is on the console's lane while the
    // surface is already gone — wait for the WORKER (bounded), never for the frame thread.
    let t0 = std::time::Instant::now();
    let reqs = loop {
        let r = stub.reqs();
        if r.iter().any(|x| x.path == "/api/display/off") || t0.elapsed() > std::time::Duration::from_secs(3) {
            break r;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    };
    let w = reqs.iter().find(|r| r.path == "/api/display/off").expect("the display was asked to sleep");
    assert_eq!(w.body, "{}");
    assert!(w.token.is_empty(), "/api/display/off is a PUBLIC route (`http_routes_post.go:192`)");
}
