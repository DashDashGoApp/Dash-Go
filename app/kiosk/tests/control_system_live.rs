//! F22f — the System page wired into the live loop: the six cards' lazy reads, the exact write
//! bodies (including `POST /api/system-update` with NO body), the `X-Dashboard-Token` on every
//! request and the 5 s confirm arming.
//!
//! The stub is a LOOPBACK control server (same shape as `tests/control_live.rs`): every request is
//! recorded with its method, path, BODY and headers, so the gate asserts the bytes on the wire.
//!
//! 1.5.26 anchors: `data-lazy` opens (`control-lazy-loader.js`), `renderCtrlUpdateRestore`
//! (`control-updates.js:287`), `ctrlRunBackupMutation` (`control-backups.js:108-111`),
//! `startSystemUpdateFromControl` (`control-system-actions.js:21`, no body), `openDashboardTerminal`
//! (`control-terminal-profile.js:64`), `runFullHealthCheck` (`control-status-health.js:118`),
//! `Export diagnostics` (`control-calendars-logs.js:151`) and `dashConfirmTap`'s 5000 ms window
//! (`tap.js:224`, `control-terminal-profile.js:15`).
//!
//! Mutations that must bite: the arm window (one press must NOT write), the no-body POST (a `{}`
//! body would be a different route contract), and the lazy read (a card that was never opened must
//! not GET).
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
const NOW: i64 = 1_797_000_000_000;

fn replay() -> Replay {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as the other gates)");
    };
    Replay::new(load_faces(&dir))
}

// ---- the synthetic control server -------------------------------------------------------------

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

/// The System page's routes at tag v1.5.26 (plus the shell's `/api/lock/*` and `/api/status`).
fn route(req: &Req) -> (u16, String) {
    let p = req.path.split('?').next().unwrap_or("");
    match (req.method.as_str(), p) {
        ("GET", "/api/lock/status") => (200, json!({"enabled": true, "available": true, "timeout": "session", "timeoutLabel": "Until idle", "lockoutRemaining": 0, "options": []}).to_string()),
        ("POST", "/api/lock/unlock") => {
            let v: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
            if v.get("pin").and_then(Value::as_str) == Some("2468") {
                (200, json!({"ok": true, "token": "tok-system", "timeout": "session", "timeoutLabel": "Until idle", "ttl": 900}).to_string())
            } else {
                (401, json!({"error": "wrong passcode"}).to_string())
            }
        }
        ("GET", "/api/status") => (200, json!({"wifi": {"ssid": "SampleNet", "signal": 71, "ip": "10.0.0.9"}, "profile": "balanced", "profileLabel": "Balanced"}).to_string()),
        ("GET", "/api/update/status") => (
            200,
            json!({
                "installedVersion": "1.5.26",
                "availability": {"ok": true, "status": "update-available", "updateAvailable": true, "availableVersion": "1.5.27", "track": "stable", "fetchedAt": 1_796_999_000},
                "preflight": {"canStart": true, "label": "Ready"},
                "backupKeep": 1,
                "backups": [{"name": "pre-update-a.zip", "reason": "Before update", "kind": "pre-update", "version": "1.5.26", "createdAt": 1_796_998_800, "size": 154321},
                            {"name": "manual-sample.zip", "reason": "Manual snapshot", "kind": "manual", "version": "1.5.26", "createdAt": 1_796_995_200, "size": 151209}]
            })
            .to_string(),
        ),
        ("GET", "/api/update/log") => (200, json!({"log": "preflight ok\nstaged 1.5.27\n"}).to_string()),
        // F22k: the Track tile's six-tap gesture posts an EMPTY object here.
        ("POST", "/api/update/track/toggle") => (200, json!({"ok": true, "track": "stable"}).to_string()),
        ("POST", "/api/update") => (200, json!({"state": "queued", "label": "Queued"}).to_string()),
        ("POST", "/api/backup") => (200, json!({"name": "manual-sample.zip", "files": 42}).to_string()),
        ("POST", "/api/backup/prune") => (200, json!({"removedCount": 2, "keep": 1}).to_string()),
        ("POST", "/api/backup/restore") => (200, json!({"name": "pre-update-a.zip", "preBackup": "pre-restore-b.zip"}).to_string()),
        ("POST", "/api/backup/delete") => (200, json!({"deleted": "pre-update-a.zip"}).to_string()),
        ("GET", "/api/system-update/status") => (
            200,
            json!({"running": false, "state": "success", "label": "Up to date", "ready": true, "scriptPresent": true, "sudoPresent": true, "aptGetPresent": true, "rebootRecommended": false, "logExists": true, "logSize": 18432, "completedAt": 1_796_997_000})
                .to_string(),
        ),
        ("POST", "/api/system-update") => (200, json!({"ok": true, "status": {"state": "running", "label": "Running"}}).to_string()),
        ("GET", "/api/logs") => (200, json!({"log": "0 upgraded, 0 newly installed\n"}).to_string()),
        ("GET", "/api/terminal/status") => (
            200,
            json!({"enabled": true, "ready": true, "shortcutReady": true, "xterm": true, "xbindkeys": true, "displayAvailable": true, "browserRunning": true, "pinEnabled": true, "state": "healthy"})
                .to_string(),
        ),
        ("POST", "/api/terminal/open") => (200, json!({"opened": true}).to_string()),
        ("GET", "/api/action-history") => (
            200,
            json!({"entries": [{"label": "Backup created", "kind": "backup", "detail": "manual-sample.zip · 42 files", "state": "success", "at": 1_796_999_400}]}).to_string(),
        ),
        ("GET", "/api/doctor/status") => (
            200,
            json!({"exists": true, "state": "healthy", "label": "Healthy", "checkedAt": 1_796_999_300, "fixCount": 1, "failCount": 1, "warnCount": 5, "issues": [
        {"section": "Disk", "message": "Low space on /tmp", "level": "warn"},
        {"section": "Cache", "message": "Event cache is stale", "level": "warn"},
        {"section": "Calendar", "message": "One source is unreachable", "level": "warn"},
        {"section": "Fonts", "message": "A display font is missing", "level": "warn"},
        {"section": "Lock", "message": "Token rotated recently", "level": "warn"},
        {"section": "Updater", "message": "Catalog unreachable", "level": "fail"}
    ]})
                .to_string(),
        ),
        ("POST", "/api/doctor") => (200, json!({"ok": true, "summary": {"label": "Healthy"}, "output": "all good"}).to_string()),
        ("GET", "/api/memory/status") => (200, json!({"capturedAt": 1_796_999_500, "free": "total used free", "swap": "", "swapio": "", "vmstat": "", "top": "", "tree": "", "cache": ""}).to_string()),
        ("POST", "/api/diagnostics") => (200, json!({"file": "sample-diagnostics.zip", "size": 2048, "location": "~/.dashboard-diagnostics/sample-diagnostics.zip"}).to_string()),
        ("POST", "/api/reboot") => (200, json!({"ok": true}).to_string()),
        ("POST", "/api/poweroff") => (200, json!({"ok": true}).to_string()),
        _ => (404, json!({"error": "unknown control endpoint"}).to_string()),
    }
}

// ---- helpers -----------------------------------------------------------------------------------

fn centre(items: &[Arc<dashgo_kiosk::render::Item>], suffix: &str) -> (f64, f64) {
    let want = format!(">{suffix}");
    let it = items
        .iter()
        .find(|i| i.owner.as_deref().is_some_and(|o| o.ends_with(&want)) && i.bbox[2] > i.bbox[0] && i.bbox[3] > i.bbox[1])
        .unwrap_or_else(|| panic!("no painted item ending with {want}"));
    let [x0, y0, x1, y1] = it.bbox;
    ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0)
}

/// The NEWEST recorded request for one route (a write is followed by the card's own re-read, so the
/// last request on the wire is not necessarily the write).
fn last_of<'a>(reqs: &'a [Req], method: &str, path: &str) -> &'a Req {
    reqs.iter().rev().find(|r| r.method == method && r.path == path).unwrap_or_else(|| panic!("no {method} {path} in {reqs:?}"))
}

fn has(items: &[Arc<dashgo_kiosk::render::Item>], needle: &str) -> bool {
    items.iter().any(|i| i.owner.as_deref().is_some_and(|o| o.contains(needle)))
}

fn tap(s: &mut Session, rp: &mut Replay, suffix: &str) -> (f64, f64) {
    let (x, y) = centre(&s.items, suffix);
    s.tap(x, y, NOW, rp);
    (x, y)
}

/// Press the confirm-armed button `cls`[`idx`] under `parent` at `now`.
///
/// The button's key is not stable across an arm: `dashConfirmTap` adds `.armed`
/// (`tap.js:239`, `renderArmed` at `control-terminal-profile.js:14-18`), so the press has to find
/// the button by its PARENT path and its class list — exactly what a finger on the same box does.
fn tap_armed_btn(s: &mut Session, rp: &mut Replay, parent: &str, cls: &[&str], idx: usize, now: i64) {
    let it = s
        .items
        .iter()
        .find(|i| {
            let Some(o) = i.owner.as_deref() else { return false };
            if !o.contains(&format!("{parent}>button.cbtn")) || !o.ends_with(&format!("[{idx}]")) {
                return false;
            }
            let seg = o.rsplit('>').next().unwrap_or("");
            let words: Vec<&str> = seg.split('[').next().unwrap_or("").split('.').collect();
            seg.starts_with("button.cbtn") && cls.iter().all(|c| words.contains(c)) && i.bbox[2] > i.bbox[0] && i.bbox[3] > i.bbox[1]
        })
        .unwrap_or_else(|| panic!("{cls:?}[{idx}] under {parent} is painted"));
    let (x, y) = ((it.bbox[0] + it.bbox[2]) as f64 / 2.0, (it.bbox[1] + it.bbox[3]) as f64 / 2.0);
    s.tap(x, y, now, rp);
}

/// The PKG card's own "Run system update" (`control-system-actions.js:74`).
fn tap_run(s: &mut Session, rp: &mut Replay, now: i64) {
    tap_armed_btn(s, rp, "div#ctrlsystemupdate[0]>div.ctrlrow.actiongrid.systemupdateactions[3]", &["danger", "actionbtn", "primary"], 0, now);
}

/// The Power card's three `confirmAction`s (`control-system-actions.js:127-133`).
const POWER_GRID: &str = "div.actiongroup-grid.ctrl-balanced-grid.ctrl-grid-count-3[0]";

/// Open/close a card by its SUMMARY row (the details' own box spans the whole open body, so its
/// centre would land on a body control).
fn tap_card(s: &mut Session, rp: &mut Replay, card: &str) {
    tap(s, rp, &format!("{card}>summary[0]"));
    // FX57-1 moved the card reads onto the console's request lane: settle it, or a fast assertion
    // reads the stub before the worker thread's GET arrived (a load-only flake in the full suite).
    s.settle_ctl(2_000, rp);
}

/// Wheel the page down until `suffix` is painted (the page scroller clips the cards below it).
fn scroll_until(s: &mut Session, rp: &mut Replay, suffix: &str) {
    let want = format!(">{suffix}");
    // A card scrolled past the page's clip keeps its owner but a COLLAPSED bbox (the painter clips
    // it), so visibility is the same test `centre` applies.
    for _ in 0..12 {
        let visible = s.items.iter().any(|i| i.owner.as_deref().is_some_and(|o| o.ends_with(&want)) && i.bbox[2] > i.bbox[0] && i.bbox[3] > i.bbox[1]);
        if visible {
            return;
        }
        if !s.wheel_control(false, rp) {
            return;
        }
    }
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
    tap(s, rp, "button.cbtn.pinbtn.small.on[11]");
    // FX50: the unlock answers on the console's request lane (1.5.26 paints nothing meanwhile).
    s.settle_ctl(2_000, rp);
}

/// The console on the System tab, unlocked, with `card` (a `details.ctrlsec` suffix) OPENED.
fn system_page(stub: &Stub, rp: &mut Replay, card: &str) -> Session {
    let mut s = open(stub, rp);
    unlock(&mut s, rp);
    tap(&mut s, rp, "button.cbtn[5]"); // the System tab
    tap(&mut s, rp, card);
    // FX50: the card's `data-lazy` read answers on the lane — settle so its body is painted here.
    s.settle_ctl(2_000, rp);
    s
}

const UPDATE_CARD: &str = "details.ctrlsec.ctrlsec-maintenance[0]";
const PKG_CARD: &str = "details.ctrlsec.ctrlsec-systemupdate[1]";
const TERM_CARD: &str = "details.ctrlsec.ctrlsec-terminal[2]";
const HIST_CARD: &str = "details.ctrlsec.ctrlsec-history[3]";
const DIAG_CARD: &str = "details.ctrlsec.ctrlsec-diagnostics[4]";

// ---- the gates ---------------------------------------------------------------------------------

/// The lazy contract: a card's GET happens on its FIRST open, once, and never again (1.5.26 keeps
/// the built body — `control-lazy-loader.js` never evicts).
#[test]
fn a_system_card_reads_only_on_its_first_open() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = open(&stub, &mut rp);
    unlock(&mut s, &mut rp);
    tap(&mut s, &mut rp, "button.cbtn[5]");
    assert_eq!(stub.reqs().iter().filter(|r| r.path == "/api/update/status").count(), 0, "the System tab alone reads nothing");
    tap_card(&mut s, &mut rp, UPDATE_CARD);
    let first = stub.reqs();
    assert_eq!(first.iter().filter(|r| r.path.starts_with("/api/update/status")).count(), 1, "the first open reads the status: {first:?}");
    let st = first.iter().find(|r| r.path.starts_with("/api/update/status")).unwrap();
    assert_eq!(st.method, "GET");
    assert_eq!(st.token, "tok-system", "`X-Dashboard-Token` rides the lazy GET");
    // Close it and open it again: the body is kept, so no second read.
    tap_card(&mut s, &mut rp, UPDATE_CARD);
    tap_card(&mut s, &mut rp, UPDATE_CARD);
    let paths: Vec<String> = stub.reqs().iter().map(|r| r.path.clone()).collect();
    assert_eq!(paths.iter().filter(|p| p.starts_with("/api/update/status")).count(), 1, "a re-open does not re-read: {paths:?}");
    // A different card reads ITS route, not the update status. Closing the open card is also what
    // brings the next one on screen (the page scroller clips the cards below it).
    tap_card(&mut s, &mut rp, UPDATE_CARD);
    tap_card(&mut s, &mut rp, TERM_CARD);
    let reqs = stub.reqs();
    assert_eq!(reqs.iter().filter(|r| r.path == "/api/terminal/status").count(), 1);
    assert_eq!(reqs.iter().filter(|r| r.path.starts_with("/api/update/status")).count(), 1, "opening Terminal does not re-read the updater");
}

/// The rendered round trip: the GET's payload reaches the painted card.
#[test]
fn the_system_cards_paint_the_payload_they_read() {
    let stub = Stub::start();
    let mut rp = replay();
    // Each card is opened from the tab's own resting state, so every card under test is on screen
    // (the page scroller clips what is below it, and a clipped card cannot be tapped).
    let mut s = system_page(&stub, &mut rp, UPDATE_CARD);
    assert!(has(&s.items, "div.ctrlgrid.updategrid"), "the update grid is painted");
    assert!(has(&s.items, "details.ctrlbackupcard"), "the backup disclosure is painted");
    let mut s = system_page(&stub, &mut rp, TERM_CARD);
    assert!(has(&s.items, "div.terminaltop.ok"), "the terminal card is painted with its state class");
    assert!(has(&s.items, "div.ctrlgrid.terminalgrid[1]>div.stat.ok[0]"), "the terminal tiles are painted");
    let mut s = system_page(&stub, &mut rp, HIST_CARD);
    assert!(has(&s.items, "div.actionitem.ok"), "the history row is painted with its status badge");
    let mut s = system_page(&stub, &mut rp, DIAG_CARD);
    assert!(has(&s.items, "div.doctorcard"), "the doctor summary is painted");
    assert!(has(&s.items, "div.doctorissue.warn"), "the doctor issue row is painted");
    let _ = &mut s;
}

/// Every write's exact method, path, BODY and token.
#[test]
fn the_system_writes_carry_their_exact_routes_bodies_and_token() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = system_page(&stub, &mut rp, UPDATE_CARD);

    // Check for updates → the fresh catalog read (`control-updates.js:287`).
    tap(&mut s, &mut rp, "div#ctrlupdate[0]>div.ctrlrow.actiongrid[2]>button.cbtn.actionbtn[0]");
    // FX57: the read leaves on the console's request lane — settle so the wire is quiet here.
    s.settle_ctl(2_000, &mut rp);
    let reqs = stub.reqs();
    let w = reqs.iter().rev().find(|r| r.path.starts_with("/api/update/status?fresh=1&_=")).expect("the fresh variant is requested");
    assert_eq!(w.method, "GET");
    assert_eq!(w.token, "tok-system");

    // Update dashboard (armed) → POST /api/update {}.
    let acts = "div#ctrlupdate[0]>div.ctrlrow.actiongrid[2]";
    tap_armed_btn(&mut s, &mut rp, acts, &["danger", "actionbtn"], 1, NOW);
    tap_armed_btn(&mut s, &mut rp, acts, &["danger", "actionbtn"], 1, NOW);
    s.settle_ctl(2_000, &mut rp);
    let reqs = stub.reqs();
    let w = last_of(&reqs, "POST", "/api/update");
    assert_eq!(w.body, "{}");
    assert_eq!(w.token, "tok-system");

    // View update log → GET /api/update/log, and the console panel is painted.
    tap(&mut s, &mut rp, "div#ctrlupdate[0]>div.ctrlrow.actiongrid[2]>button.cbtn.actionbtn[2]");
    s.settle_ctl(2_000, &mut rp);
    last_of(&stub.reqs(), "GET", "/api/update/log");
    assert!(has(&s.items, "div.ctrloutputconsole"), "the console panel is painted");

    // Create backup → POST /api/backup {}; Clean old backups (armed) → the keep count.
    tap(&mut s, &mut rp, "div.ctrlrow.actiongrid.backuprestoreactions[2]>button.cbtn.actionbtn.backupcreatebtn[0]");
    s.settle_ctl(2_000, &mut rp);
    assert_eq!(last_of(&stub.reqs(), "POST", "/api/backup").body, "{}");
    let prune_parent = "div.ctrlrow.actiongrid.backuprestoreactions[2]";
    tap_armed_btn(&mut s, &mut rp, prune_parent, &["danger", "actionbtn", "backupprunebtn"], 1, NOW);
    tap_armed_btn(&mut s, &mut rp, prune_parent, &["danger", "actionbtn", "backupprunebtn"], 1, NOW);
    s.settle_ctl(2_000, &mut rp);
    let reqs = stub.reqs();
    let w = last_of(&reqs, "POST", "/api/backup/prune");
    assert_eq!(w.body, r#"{"keep":1}"#);
    assert_eq!(w.token, "tok-system");

    // System update: Run (armed) → POST /api/system-update with NO body; then the log read.
    tap_card(&mut s, &mut rp, UPDATE_CARD); // close it: the next card must be on screen
    tap_card(&mut s, &mut rp, PKG_CARD);
    // FX57: the card's `data-lazy` read answers on the lane, so its body paints on the settle.
    s.settle_ctl(2_000, &mut rp);
    tap_run(&mut s, &mut rp, NOW);
    assert_eq!(stub.reqs().iter().filter(|r| r.path == "/api/system-update").count(), 0, "one press only arms");
    tap_run(&mut s, &mut rp, NOW);
    s.settle_ctl(2_000, &mut rp);
    let reqs = stub.reqs();
    let w = last_of(&reqs, "POST", "/api/system-update");
    assert_eq!(w.body, "", "`api(\"/api/system-update\",\"POST\")` sends NO body (`control-system-actions.js:21`)");
    assert_eq!(w.token, "tok-system");
    tap(&mut s, &mut rp, "div#ctrlsystemupdate[0]>div.ctrlrow.actiongrid.systemupdateactions[3]>button.cbtn.actionbtn[1]");
    s.settle_ctl(2_000, &mut rp);
    last_of(&stub.reqs(), "GET", "/api/logs?name=system-update");

    // Terminal access: Open terminal → POST /api/terminal/open {}.
    tap_card(&mut s, &mut rp, PKG_CARD); // close it: the next card must be on screen
    tap_card(&mut s, &mut rp, TERM_CARD);
    s.settle_ctl(2_000, &mut rp);
    tap(&mut s, &mut rp, "div#ctrlterminal[0]>div.ctrlrow.actiongrid.terminalactions[3]>button.cbtn.actionbtn.primary[0]");
    s.settle_ctl(2_000, &mut rp);
    assert_eq!(last_of(&stub.reqs(), "POST", "/api/terminal/open").body, "{}");

    // Recent actions: Refresh history → GET /api/action-history.
    tap_card(&mut s, &mut rp, TERM_CARD); // close it: the next card must be on screen
    tap_card(&mut s, &mut rp, HIST_CARD);
    s.settle_ctl(2_000, &mut rp);
    tap(&mut s, &mut rp, "div.ctrlrow.compact.historyactions[1]>button.cbtn[0]");
    s.settle_ctl(2_000, &mut rp);
    last_of(&stub.reqs(), "GET", "/api/action-history");

    // Diagnostics: the three doctor bodies, the memory read and the export bundle.
    tap_card(&mut s, &mut rp, HIST_CARD); // close it: the next card must be on screen
    tap_card(&mut s, &mut rp, DIAG_CARD);
    s.settle_ctl(2_000, &mut rp);
    let check = "div.actiongroup.doctor-actiongroup.doctor-actiongroup-repair[0]>div.actiongroup-grid[1]>button.cbtn.actionbtn[0]";
    scroll_until(&mut s, &mut rp, check);
    tap(&mut s, &mut rp, check);
    s.settle_ctl(2_000, &mut rp);
    assert_eq!(last_of(&stub.reqs(), "POST", "/api/doctor").body, r#"{"fix":false,"plan":false}"#);
    tap(&mut s, &mut rp, "div.actiongroup.doctor-actiongroup.doctor-actiongroup-repair[0]>div.actiongroup-grid[1]>button.cbtn.actionbtn[1]");
    s.settle_ctl(2_000, &mut rp);
    assert_eq!(last_of(&stub.reqs(), "POST", "/api/doctor").body, r#"{"fix":false,"plan":true}"#);
    let repair_parent = "div.actiongroup.doctor-actiongroup.doctor-actiongroup-repair[0]>div.actiongroup-grid[1]";
    scroll_until(&mut s, &mut rp, &format!("{repair_parent}>button.cbtn.actionbtn.doctor-safe-repair[2]"));
    tap_armed_btn(&mut s, &mut rp, repair_parent, &["actionbtn", "doctor-safe-repair"], 2, NOW);
    assert_eq!(stub.reqs().iter().filter(|r| r.path == "/api/doctor" && r.body.contains("\"fix\":true")).count(), 0, "safe repairs arm first");
    tap_armed_btn(&mut s, &mut rp, repair_parent, &["actionbtn", "doctor-safe-repair"], 2, NOW);
    s.settle_ctl(2_000, &mut rp);
    assert_eq!(last_of(&stub.reqs(), "POST", "/api/doctor").body, r#"{"fix":true,"plan":false}"#);
    scroll_until(&mut s, &mut rp, "div.actiongroup.doctor-actiongroup.doctor-actiongroup-support[1]>div.actiongroup-grid[1]>button.cbtn.actionbtn[0]");
    tap(&mut s, &mut rp, "div.actiongroup.doctor-actiongroup.doctor-actiongroup-support[1]>div.actiongroup-grid[1]>button.cbtn.actionbtn[0]");
    s.settle_ctl(2_000, &mut rp);
    last_of(&stub.reqs(), "GET", "/api/memory/status");
    scroll_until(&mut s, &mut rp, "div.actiongroup.doctor-actiongroup.doctor-actiongroup-support[1]>div.actiongroup-grid[1]>button.cbtn.actionbtn[1]");
    tap(&mut s, &mut rp, "div.actiongroup.doctor-actiongroup.doctor-actiongroup-support[1]>div.actiongroup-grid[1]>button.cbtn.actionbtn[1]");
    s.settle_ctl(2_000, &mut rp);
    assert_eq!(last_of(&stub.reqs(), "POST", "/api/diagnostics").body, "{}");

    // Power & updates: a CLOSED card paints its body clipped and INERT (1.5.26 lays a closed
    // `details` out but the card's `overflow:hidden` keeps it out of reach), so open it first.
    tap_card(&mut s, &mut rp, DIAG_CARD);
    tap_card(&mut s, &mut rp, "details.ctrlsec.ctrlsec-power[5]");
    let pwr = ["danger", "actionbtn", "requiresconfirm"];
    let off = &format!("{POWER_GRID}>button.cbtn.danger.actionbtn.requiresconfirm[2]");
    scroll_until(&mut s, &mut rp, off);
    tap_armed_btn(&mut s, &mut rp, POWER_GRID, &pwr, 2, NOW);
    assert_eq!(stub.reqs().iter().filter(|r| r.path == "/api/poweroff").count(), 0, "Shut down arms first");
    tap_armed_btn(&mut s, &mut rp, POWER_GRID, &pwr, 2, NOW);
    s.settle_ctl(2_000, &mut rp); // the write leaves on the console lane (FX57-1)
    assert_eq!(last_of(&stub.reqs(), "POST", "/api/poweroff").body, "{}");
    scroll_until(&mut s, &mut rp, &format!("{POWER_GRID}>button.cbtn.danger.actionbtn.requiresconfirm[1]"));
    tap_armed_btn(&mut s, &mut rp, POWER_GRID, &pwr, 1, NOW);
    tap_armed_btn(&mut s, &mut rp, POWER_GRID, &pwr, 1, NOW);
    s.settle_ctl(2_000, &mut rp);
    let reqs = stub.reqs();
    let w = last_of(&reqs, "POST", "/api/reboot");
    assert_eq!(w.body, "{}");
    assert_eq!(w.token, "tok-system");
}

/// `dashConfirmTap`: one press arms (paints the armed label, NO request), a second press inside the
/// 5 s window fires, and a press after the window only re-arms.
#[test]
fn a_confirm_arms_then_fires_and_re_arms_after_five_seconds() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = system_page(&stub, &mut rp, PKG_CARD);
    tap_run(&mut s, &mut rp, NOW);
    assert_eq!(stub.reqs().iter().filter(|r| r.path == "/api/system-update").count(), 0, "the first press only arms");
    // A press STILL inside the window fires exactly once.
    tap_run(&mut s, &mut rp, NOW);
    // FX57: the POST is on the console's lane; settle before counting the wire.
    s.settle_ctl(2_000, &mut rp);
    assert_eq!(stub.reqs().iter().filter(|r| r.path == "/api/system-update").count(), 1);
    // Now let the window lapse: the next press re-arms instead of firing.
    let later = NOW + 6_000;
    tap_run(&mut s, &mut rp, later);
    assert_eq!(stub.reqs().iter().filter(|r| r.path == "/api/system-update").count(), 1, "an expired arm re-arms, it does not fire");
    tap_run(&mut s, &mut rp, later + 100);
    s.settle_ctl(2_000, &mut rp);
    assert_eq!(stub.reqs().iter().filter(|r| r.path == "/api/system-update").count(), 2, "the re-armed press fires");
}

// ---- F22k: the update-track gesture and the doctor issue cap ------------------------------------

/// `ctrlUpdateBindTrackToggle(tile,wrap)` (`control-updates.js:57-60`):
/// `attachTaps(tile,{maxTaps:6,gap:650,onTaps:…})`. ONE gesture = at most 650 ms between helper
/// taps (`tap.js:104-107`); the SIXTH tap posts `POST /api/update/track/toggle {}` once and the
/// update status is re-read. Five taps, or a gap wider than the window, fire nothing.
#[test]
fn the_track_tile_fires_only_on_six_taps_inside_the_js_window() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = system_page(&stub, &mut rp, UPDATE_CARD);
    let toggles = |stub: &Stub| stub.reqs().iter().filter(|r| r.path == "/api/update/track/toggle").count();
    let reads = |stub: &Stub| stub.reqs().iter().filter(|r| r.path.starts_with("/api/update/status")).count();
    let before_reads = reads(&stub);
    {
    let c = s.control.as_mut().expect("console");
    // Five taps inside the window: the gesture is NOT complete.
    for i in 0..5 {
        c.tap("sys:track", NOW + i * 600);
    }
    assert_eq!(toggles(&stub), 0, "five taps fire nothing");
    // A gap wider than 650 ms restarts the count: five more taps still do not fire.
    for i in 0..5 {
        // 1 600 ms after the previous group's last tap: well outside the 650 ms window.
        c.tap("sys:track", NOW + 4_000 + i * 600);
    }
    assert_eq!(toggles(&stub), 0, "the window resets after a gap");
    // The sixth tap inside the window fires exactly one `{}` POST and re-reads the status.
    for i in 0..5 {
        let _ = c.tap("sys:track", NOW + 6_000 + i * 600);
    }
    c.tap("sys:track", NOW + 6_000 + 5 * 600);
    // FX57: the toggle and its fresh re-read ride the console's lane; settle before counting.
    c.settle(2_000);
    assert_eq!(toggles(&stub), 1, "exactly one toggle POST");
    let req = stub.reqs();
    let t = req.iter().filter(|r| r.path == "/api/update/track/toggle").last().expect("toggle");
    assert_eq!((t.method.as_str(), t.body.as_str()), ("POST", "{}"), "the JS posts an EMPTY object");
    }
    assert!(reads(&stub) > before_reads, "the update status is re-read after the toggle");
    // And the tile's own hit target exists in the painted card (the gesture is on the TILE).
    let cb = s.control_build.as_ref().expect("built");
    assert!(cb.hits.iter().any(|h| h.tag == "sys:track"), "the Track TILE carries the gesture's hit");
}

/// The shared `DoctorModel` keeps up to 8 issues (`ISSUE_KEEP`) and each card slices its own:
/// Overview 4 (`control-status-health.js:148`), System Diagnostics 5 (`:103`). The payload has 6.
#[test]
fn the_doctor_issue_cap_is_per_consumer_not_in_the_shared_model() {
    let stub = Stub::start();
    let mut rp = replay();
    let s = system_page(&stub, &mut rp, DIAG_CARD);
    let rows = |items: &[Arc<dashgo_kiosk::render::Item>], section: &str| {
        // One `.doctorissue` row paints a box AND a text run under the same owner chain: count the
        // DISTINCT row owners, not the items.
        let mut seen: Vec<String> = Vec::new();
        for i in items.iter() {
            let Some(o) = i.owner.as_deref() else { continue };
            if !(o.contains(section) && o.contains("div.doctorissue.")) { continue; }
            let row = o.split(">div.doctorissue.").nth(1).map(|r| r.split('~').next().unwrap_or("").to_string()).unwrap_or_default();
            if !seen.contains(&row) { seen.push(row); }
        }
        seen.len()
    };
    // The Diagnostics card paints FIVE of the six issues.
    let diag = rows(&s.items, "#ctrldiag");
    assert_eq!(diag, 5, "the Diagnostics card slices 5 (`control-status-health.js:103`)");
    let doc = dashgo_kiosk::data::control_api::DoctorModel::from_value(&json!({
        "exists": true, "issues": [
            {"section": "A", "message": "a", "level": "warn"}, {"section": "B", "message": "b", "level": "warn"},
            {"section": "C", "message": "c", "level": "warn"}, {"section": "D", "message": "d", "level": "warn"},
            {"section": "E", "message": "e", "level": "warn"}, {"section": "F", "message": "f", "level": "warn"}
        ]}));
    assert_eq!(doc.issues.len(), 6, "the shared model no longer truncates at 4");
}
