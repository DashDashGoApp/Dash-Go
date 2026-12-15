//! Control > System's "System update" button must actually start the package update.
//!
//! The owner pressed it on the device and nothing happened: the Go server never saw a
//! `POST /api/system-update` (its action history has no `system-update` row at all, and the handler
//! records `running` or `failed` for EVERY request that reaches `http_routes_post_operations.go:98`).
//! So the press never left the kiosk. Two independent ways it dies, both reproduced here against the
//! real painted boxes:
//!
//! * the POWER & updates card is NOT `data-lazy` (`control-system-actions.js:122-136`): 1.5.26 builds
//!   its three confirm-armed buttons with the tab, so they work on a freshly-opened System page —
//!   before ANY card has run its lazy read. The native router refused every `sys:*` tag until some
//!   card had populated `Control::system`, so those three buttons were dead;
//! * `dashConfirmTap` adds `.armed` and `confirmBtn`'s `renderArmed` re-labels the button
//!   (`tap.js:239`, `control-terminal-profile.js:14-19`). The native page armed its state but painted
//!   nothing, so the press looked inert — and the 5 s window (`tap.js:224`) lapsed before the second
//!   press the JS asks for, which is exactly "nothing updated".
//!
//! The stub is a LOOPBACK control server that answers with the real server's own codes: `421` for a
//! foreign `Host` (`http_server.go:190-193`), `400` for a body that is not a JSON object
//! (`http_server.go:158-184`), `401 {"error":"locked"}` when `X-Dashboard-Token` is missing or wrong
//! (`http_routes_post.go:31-33`), and only then the route's `200`. A write that the device would have
//! drowned in a 401 therefore cannot pass this gate by accident.
//!
//! Owner keys are the captured ones (`fixtures/visual/scenes/controlsyspower_1920x1080.json`,
//! `controlsyspkg_1920x1080.json`).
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
const TOKEN: &str = "tok-system";

/// The System tab's tab rail button (`button.cbtn[5]`, `control-navigation.js:190`).
const SYSTEM_TAB: &str = "button.cbtn[5]";
/// `details.ctrlsec.ctrlsec-maintenance[0]` — the `data-lazy="update"` card.
const UPDATE_CARD: &str = "details.ctrlsec.ctrlsec-maintenance[0]";
/// `details.ctrlsec.ctrlsec-systemupdate[1]` — the `data-lazy="systemupdate"` card.
const PKG_CARD: &str = "details.ctrlsec.ctrlsec-systemupdate[1]";
/// The POWER & updates card (`details.ctrlsec.ctrlsec-power[5]`, no `data-lazy`).
const POWER_CARD: &str = "details.ctrlsec.ctrlsec-power[5]";
/// `details.ctrlsec.ctrlsec-diagnostics[4]` — the `data-lazy="diagnostics"` card.
const DIAG_CARD: &str = "details.ctrlsec.ctrlsec-diagnostics[4]";
/// The Power grid's three `confirmAction`s (`control-system-actions.js:127-133`).
const POWER_GRID: &str = "div.actiongroup-grid.ctrl-balanced-grid.ctrl-grid-count-3[0]";
const POWER_UPDATE: usize = 0;
const POWER_REBOOT: usize = 1;
const POWER_OFF: usize = 2;

// ---- the loopback control server ----------------------------------------------------------------

#[derive(Debug, Clone)]
struct Req {
    method: String,
    path: String,
    body: String,
    token: String,
    host: String,
    status: u16,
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
                        handle(c, port, &reqs);
                    }
                }
            });
        }
        Stub { port, reqs, stop }
    }

    fn reqs(&self) -> Vec<Req> {
        self.reqs.lock().unwrap().clone()
    }

    /// The writes the server ACCEPTED (`2xx`) for one route — a 401/400/421 attempt is not one.
    fn accepted(&self, method: &str, path: &str) -> usize {
        self.reqs().iter().filter(|r| r.method == method && r.path == path && (200..300).contains(&r.status)).count()
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn read_request(c: &mut TcpStream) -> Option<(String, String, String, String, String)> {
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
            let header = |name: &str| {
                head.lines()
                    .find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.trim().eq_ignore_ascii_case(name).then(|| v.trim().to_string())
                    })
                    .unwrap_or_default()
            };
            // `fetch`'s header is `X-Dashboard-Token` (`control-api.js:62`); Go canonicalises it.
            let token = header("x-dashboard-token");
            let host = header("host");
            return Some((method, path, body, token, host));
        }
    }
}

fn handle(mut c: TcpStream, port: u16, reqs: &Arc<Mutex<Vec<Req>>>) {
    let Some((method, path, body, token, host)) = read_request(&mut c) else { return };
    let (status, payload) = route(port, &method, &path, &body, &token, &host);
    reqs.lock().unwrap().push(Req { method, path, body, token, host, status });
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", payload.len());
    let _ = c.write_all(head.as_bytes()).and_then(|()| c.write_all(payload.as_bytes()));
}

/// The real server's gates, in its own order: Host (`http_server.go:190`), body
/// (`http_server.go:158-184`), token (`http_routes_post.go:31-33`), then the route.
fn route(port: u16, method: &str, path: &str, body: &str, token: &str, host: &str) -> (u16, String) {
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        return (421, "misdirected request".into());
    }
    let p = path.split('?').next().unwrap_or("");
    if method == "POST" {
        if !body.trim().is_empty() {
            // `readBody` accepts ONLY a JSON object; anything else is `400 bad json`.
            match serde_json::from_str::<Value>(body) {
                Ok(Value::Object(_)) => {}
                _ => return (400, json!({"error": "bad json"}).to_string()),
            }
        }
        // `!tokenOK(X-Dashboard-Token)` → 401 locked, before ANY route runs.
        let public = p == "/api/lock/unlock";
        if !public && token != TOKEN {
            return (401, json!({"error": "locked"}).to_string());
        }
    }
    match (method, p) {
        ("GET", "/api/lock/status") => (
            200,
            json!({"enabled": true, "available": true, "timeout": "session", "timeoutLabel": "Until idle", "lockoutRemaining": 0, "options": []}).to_string(),
        ),
        ("POST", "/api/lock/unlock") => {
            let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
            if v.get("pin").and_then(Value::as_str) == Some("2468") {
                (200, json!({"ok": true, "token": TOKEN, "timeout": "session", "timeoutLabel": "Until idle", "ttl": 900}).to_string())
            } else {
                (401, json!({"error": "wrong passcode"}).to_string())
            }
        }
        ("GET", "/api/status") => (200, json!({"wifi": {"ssid": "SampleNet", "signal": 71}, "profile": "balanced", "profileLabel": "Balanced"}).to_string()),
        // The maintenance card's lazy read (`renderCtrlUpdateRestore`, `control-updates.js:287`): two
        // backups against a keep limit of 1, so `Clean old backups` is available.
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
        ("POST", "/api/update") => (200, json!({"state": "queued", "label": "Queued"}).to_string()),
        ("POST", "/api/backup/prune") => (200, json!({"removedCount": 1, "keep": 1}).to_string()),
        // The Diagnostics card's lazy read (`runFullHealthCheck`'s saved summary, `:130`).
        ("GET", "/api/doctor/status") => (
            200,
            json!({"exists": true, "state": "healthy", "label": "Healthy", "checkedAt": 1_796_999_300, "fixCount": 1, "failCount": 0, "warnCount": 1,
                   "issues": [{"section": "Cache", "message": "Event cache is stale", "level": "warn"}]})
            .to_string(),
        ),
        ("GET", "/api/system-update/status") => (
            200,
            json!({"running": false, "state": "success", "label": "Up to date", "ready": true, "scriptPresent": true,
                   "sudoPresent": true, "aptGetPresent": true, "rebootRecommended": false, "logExists": true,
                   "logSize": 18432, "completedAt": 1_796_997_000})
            .to_string(),
        ),
        // `http_routes_post_operations.go:98-111`: the body is ignored, the action is recorded, and
        // the answer carries the fresh status.
        ("POST", "/api/system-update") => (200, json!({"ok": true, "status": {"state": "running", "label": "Running"}}).to_string()),
        ("POST", "/api/reboot") => (200, json!({"ok": true}).to_string()),
        ("POST", "/api/poweroff") => (200, json!({"ok": true}).to_string()),
        // The handler ends in `a.startSystemUpdate()`'s own re-read of the status card.
        ("GET", "/api/logs") => (200, json!({"log": "0 upgraded, 0 newly installed\n"}).to_string()),
        _ => (404, json!({"error": "unknown control endpoint"}).to_string()),
    }
}

// ---- helpers ------------------------------------------------------------------------------------

fn replay() -> Replay {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as the other gates)");
    };
    Replay::new(load_faces(&dir))
}

fn visible(items: &[Arc<dashgo_kiosk::render::Item>], suffix: &str) -> bool {
    let want = format!(">{suffix}");
    items.iter().any(|i| i.owner.as_deref().is_some_and(|o| o.ends_with(&want)) && i.bbox[2] > i.bbox[0] && i.bbox[3] > i.bbox[1])
}

fn centre(items: &[Arc<dashgo_kiosk::render::Item>], suffix: &str) -> (f64, f64) {
    let want = format!(">{suffix}");
    let it = items
        .iter()
        .find(|i| i.owner.as_deref().is_some_and(|o| o.ends_with(&want)) && i.bbox[2] > i.bbox[0] && i.bbox[3] > i.bbox[1])
        .unwrap_or_else(|| {
            let near: Vec<&str> = items
                .iter()
                .filter_map(|i| i.owner.as_deref())
                .filter(|o| o.contains("ctrlpoweractions") || o.contains("systemupdateactions"))
                .map(|o| o.rsplit('>').next().unwrap_or(o))
                .collect();
            panic!("no painted item ending with {want}; painted controls nearby: {near:?}")
        });
    let [x0, y0, x1, y1] = it.bbox;
    ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0)
}

fn tap(s: &mut Session, rp: &mut Replay, suffix: &str) {
    let (x, y) = centre(&s.items, suffix);
    s.tap(x, y, NOW, rp);
}

fn scroll_until(s: &mut Session, rp: &mut Replay, suffix: &str) {
    for _ in 0..14 {
        if visible(&s.items, suffix) {
            return;
        }
        if !s.wheel_control(false, rp) {
            return;
        }
    }
}

/// The painted box of ONE confirm button, matched on the owner's LAST segment and on its classes —
/// so the same physical button is found before AND after `dashConfirmTap` adds `.armed`
/// (`tap.js:239`). Matching the raw key instead would lose the button the moment it arms, which is
/// precisely the press the JS asks for next.
fn confirm_box(items: &[Arc<dashgo_kiosk::render::Item>], parent: &str, cls: &[&str], idx: usize) -> Option<[f32; 4]> {
    items
        .iter()
        .find(|i| {
            let Some(o) = i.owner.as_deref() else { return false };
            if !o.contains(&format!("{parent}>button.cbtn")) || !o.ends_with(&format!("[{idx}]")) {
                return false;
            }
            let seg = o.rsplit('>').next().unwrap_or("");
            if !seg.starts_with("button.cbtn") {
                return false;
            }
            let words: Vec<&str> = seg.split('[').next().unwrap_or("").split('.').collect();
            cls.iter().all(|c| words.contains(c)) && i.bbox[2] > i.bbox[0] && i.bbox[3] > i.bbox[1]
        })
        .map(|i| i.bbox)
}

fn tap_confirm_at(s: &mut Session, rp: &mut Replay, parent: &str, cls: &[&str], idx: usize, now_ms: i64) -> (f64, f64) {
    let r = confirm_box(&s.items, parent, cls, idx).unwrap_or_else(|| panic!("no painted {cls:?}[{idx}] under {parent}"));
    let (x, y) = ((r[0] + r[2]) as f64 / 2.0, (r[1] + r[3]) as f64 / 2.0);
    s.tap(x, y, now_ms, rp);
    (x, y)
}

fn tap_confirm(s: &mut Session, rp: &mut Replay, parent: &str, cls: &[&str], idx: usize) -> (f64, f64) {
    tap_confirm_at(s, rp, parent, cls, idx, NOW)
}

fn visible_confirm(items: &[Arc<dashgo_kiosk::render::Item>], parent: &str, cls: &[&str], idx: usize) -> bool {
    confirm_box(items, parent, cls, idx).is_some()
}

fn scroll_until_confirm(s: &mut Session, rp: &mut Replay, parent: &str, cls: &[&str], idx: usize) {
    for _ in 0..14 {
        if visible_confirm(&s.items, parent, cls, idx) {
            return;
        }
        if !s.wheel_control(false, rp) {
            return;
        }
    }
}

/// TRUE while that button paints `.armed` — `dashConfirmTap`'s `button.classList.add("armed")`
/// (`tap.js:239`), the state `renderArmed` hangs the "Tap again …" label off.
fn armed_painted(items: &[Arc<dashgo_kiosk::render::Item>], parent: &str, idx: usize) -> bool {
    items.iter().any(|i| {
        i.owner.as_deref().is_some_and(|o| {
            if !o.contains(&format!("{parent}>button.cbtn")) || !o.ends_with(&format!("[{idx}]")) {
                return false;
            }
            let seg = o.rsplit('>').next().unwrap_or("");
            seg.starts_with("button.cbtn") && seg.split('[').next().unwrap_or("").split('.').any(|c| c == "armed")
        })
    })
}

fn open(stub: &Stub, rp: &mut Replay) -> Session {
    let fresh = Fresh { cal_ok_ms: Some(NOW - 120_000), wx_ok_ms: Some(NOW - 240_000), events: 7, boot_ms: Some(NOW - 3_600_000) };
    app_route::Session::open_control_at("dashboard-control", Some(stub.port), VP, "balanced", fresh, NOW, rp).expect("the console mounts")
}

/// Unlock through the painted pad, then land on the System tab — and read NOTHING: no card has been
/// opened, which is the state the device is in when the owner presses the Power card's button.
fn system_tab(stub: &Stub, rp: &mut Replay) -> Session {
    let mut s = open(stub, rp);
    for digit in ["2", "4", "6", "8"] {
        let idx = ["1", "2", "3", "4", "5", "6", "7", "8", "9"].iter().position(|d| *d == digit).unwrap();
        tap(&mut s, rp, &format!("button.cbtn.pinbtn[{idx}]"));
    }
    tap(&mut s, rp, "button.cbtn.pinbtn.small.on[11]");
    s.settle_ctl(2_000, rp); // FX50: the unlock answers on the console's request lane
    tap(&mut s, rp, SYSTEM_TAB);
    s
}

/// The POWER & updates card, opened from the fresh page (it is the one card that needs no read).
/// The press goes to the card's SUMMARY row: the closed `details` box still spans its clipped body,
/// so a centre press would land on a control inside it.
fn power_card(stub: &Stub, rp: &mut Replay) -> Session {
    let mut s = system_tab(stub, rp);
    let summary = format!("{POWER_CARD}>summary[0]");
    scroll_until(&mut s, rp, &summary);
    tap(&mut s, rp, &summary);
    s
}

// ---- the gates ----------------------------------------------------------------------------------

/// The reported defect: on a freshly-opened System page the Power card's "System update" arms and
/// then starts the update — one accepted `POST /api/system-update`, no body, token attached.
#[test]
fn the_power_cards_system_update_starts_the_update_on_a_fresh_page() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = power_card(&stub, &mut rp);
    let cls = ["danger", "actionbtn", "requiresconfirm"];
    scroll_until_confirm(&mut s, &mut rp, POWER_GRID, &cls, POWER_UPDATE);
    tap_confirm(&mut s, &mut rp, POWER_GRID, &cls, POWER_UPDATE);
    assert_eq!(stub.reqs().iter().filter(|r| r.path == "/api/system-update").count(), 0, "the first press only arms (`dashConfirmTap`)");
    assert!(armed_painted(&s.items, POWER_GRID, POWER_UPDATE), "the first press must show the armed prompt, or the press looks inert");
    tap_confirm(&mut s, &mut rp, POWER_GRID, &cls, POWER_UPDATE);
    // FX57: the start rides the console's lane; settle before reading the wire.
    s.settle_ctl(2_000, &mut rp);
    let reqs = stub.reqs();
    let w = reqs.iter().find(|r| r.method == "POST" && r.path == "/api/system-update").unwrap_or_else(|| panic!("no POST /api/system-update in {reqs:?}"));
    assert_eq!(w.status, 200, "the Go server must ACCEPT the write: {w:?}");
    assert_eq!(w.body, "", "`api(\"/api/system-update\",\"POST\")` sends NO body (`control-system-actions.js:21`)");
    assert_eq!(w.token, TOKEN, "`X-Dashboard-Token` rides the write (`control-api.js:62`)");
    assert_eq!(w.host, format!("127.0.0.1:{}", stub.port), "the `Host` the Go server's gate requires (`http_server.go:190-193`)");
    assert_eq!(stub.accepted("POST", "/api/system-update"), 1, "exactly one start, never a retry storm");
}

/// `dashConfirmTap` + `confirmBtn`'s `renderArmed`: the first press on the card's own Run button
/// re-labels it and paints `.armed` (`tap.js:239`, `control-terminal-profile.js:14-19`) — the prompt
/// the owner needs to know a second press will start `apt-get update && apt-get upgrade`.
#[test]
fn the_first_press_on_run_system_update_paints_the_armed_prompt() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = system_tab(&stub, &mut rp);
    let summary = format!("{PKG_CARD}>summary[0]");
    scroll_until(&mut s, &mut rp, &summary);
    tap(&mut s, &mut rp, &summary);
    // FX57: the card's `data-lazy` read answers on the lane, so its body paints on the settle.
    s.settle_ctl(2_000, &mut rp);
    // The captured Run button: `button.cbtn.danger.actionbtn.primary[0]` (`controlsyspkg`).
    let parent = "div.ctrlrow.actiongrid.systemupdateactions[3]";
    let cls = ["danger", "actionbtn", "primary"];
    scroll_until_confirm(&mut s, &mut rp, parent, &cls, 0);
    tap_confirm(&mut s, &mut rp, parent, &cls, 0);
    assert_eq!(stub.reqs().iter().filter(|r| r.path == "/api/system-update").count(), 0, "one press only arms");
    assert!(
        armed_painted(&s.items, parent, 0),
        "the armed button must paint `armed` (`tap.js:239`) — nothing else tells the owner to tap again"
    );
    // …and the second press on the SAME box fires: the arm must not be a dead end.
    tap_confirm(&mut s, &mut rp, parent, &cls, 0);
    assert_eq!(stub.accepted("POST", "/api/system-update"), 1, "the armed press starts the update");
}

/// The same defect class on the rest of the Power card: Reboot and Shut down were equally dead
/// before any card had read, and each must reach its own route once.
#[test]
fn the_power_cards_reboot_and_shutdown_reach_their_routes_on_a_fresh_page() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = power_card(&stub, &mut rp);
    let cls = ["danger", "actionbtn", "requiresconfirm"];
    scroll_until_confirm(&mut s, &mut rp, POWER_GRID, &cls, POWER_OFF);
    tap_confirm(&mut s, &mut rp, POWER_GRID, &cls, POWER_OFF);
    assert_eq!(stub.reqs().iter().filter(|r| r.path == "/api/poweroff").count(), 0, "Shut down arms first");
    assert!(armed_painted(&s.items, POWER_GRID, POWER_OFF), "Shut down paints its armed prompt too");
    tap_confirm(&mut s, &mut rp, POWER_GRID, &cls, POWER_OFF);
    assert_eq!(stub.accepted("POST", "/api/poweroff"), 1, "the second press shuts down: {:?}", stub.reqs());
    scroll_until_confirm(&mut s, &mut rp, POWER_GRID, &cls, POWER_REBOOT);
    tap_confirm(&mut s, &mut rp, POWER_GRID, &cls, POWER_REBOOT);
    assert!(armed_painted(&s.items, POWER_GRID, POWER_REBOOT), "Reboot paints its armed prompt");
    tap_confirm(&mut s, &mut rp, POWER_GRID, &cls, POWER_REBOOT);
    assert_eq!(stub.accepted("POST", "/api/reboot"), 1, "the second press reboots: {:?}", stub.reqs());
}

/// The same defect class on the page's OTHER confirm-armed writes in `Btn` form: "Update dashboard"
/// (`control-updates.js:248`) and "Clean old backups" (`control-backups.js:74`) also re-label on the
/// first press in 1.5.26. Their cards are lazily read (so the tap already reached the state), but the
/// prompt was missing, which is what made the first press feel like a no-op.
#[test]
fn update_dashboard_and_clean_backups_paint_their_armed_prompts() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = system_tab(&stub, &mut rp);
    let summary = format!("{UPDATE_CARD}>summary[0]");
    scroll_until(&mut s, &mut rp, &summary);
    tap(&mut s, &mut rp, &summary);
    // FX57: the card's `data-lazy` read answers on the lane, so its body paints on the settle.
    s.settle_ctl(2_000, &mut rp);
    let acts = "div#ctrlupdate[0]>div.ctrlrow.actiongrid[2]";
    scroll_until_confirm(&mut s, &mut rp, acts, &["danger", "actionbtn"], 1);
    tap_confirm(&mut s, &mut rp, acts, &["danger", "actionbtn"], 1);
    assert!(armed_painted(&s.items, acts, 1), "`Update dashboard` paints `Tap again to start the dedicated updater`");
    let backups = "div.ctrlrow.actiongrid.backuprestoreactions[2]";
    scroll_until_confirm(&mut s, &mut rp, backups, &["danger", "actionbtn", "backupprunebtn"], 1);
    tap_confirm(&mut s, &mut rp, backups, &["danger", "actionbtn", "backupprunebtn"], 1);
    assert!(armed_painted(&s.items, backups, 1), "`Clean old backups` paints its `Confirm cleanup` prompt");
    // …and the Diagnostics card's safe-repair (`control-calendars-logs.js:139`).
    let diag = format!("{DIAG_CARD}>summary[0]");
    scroll_until(&mut s, &mut rp, &diag);
    tap(&mut s, &mut rp, &diag);
    s.settle_ctl(2_000, &mut rp);
    let doc = "div.actiongroup.doctor-actiongroup.doctor-actiongroup-repair[0]>div.actiongroup-grid[1]";
    scroll_until_confirm(&mut s, &mut rp, doc, &["actionbtn", "doctor-safe-repair"], 2);
    tap_confirm(&mut s, &mut rp, doc, &["actionbtn", "doctor-safe-repair"], 2);
    assert!(armed_painted(&s.items, doc, 2), "`Run safe repairs` paints `Tap again to apply`");
    let writes = stub.reqs().into_iter().filter(|r| r.method == "POST" && !r.path.starts_with("/api/lock/")).count();
    assert_eq!(writes, 0, "arming never writes: {:?}", stub.reqs());
}

/// A single press must not fire, and the armed window must still expire into a re-arm (`tap.js:224`,
/// 5000 ms `duration`): the fix must not turn a stray touch into an apt run. Each press re-reads the
/// button's painted box, exactly like a finger landing on the same control after a repaint.
#[test]
fn an_expired_arm_re_arms_instead_of_firing() {
    let stub = Stub::start();
    let mut rp = replay();
    let mut s = power_card(&stub, &mut rp);
    let cls = ["danger", "actionbtn", "requiresconfirm"];
    scroll_until_confirm(&mut s, &mut rp, POWER_GRID, &cls, POWER_UPDATE);
    tap_confirm(&mut s, &mut rp, POWER_GRID, &cls, POWER_UPDATE);
    assert_eq!(stub.reqs().iter().filter(|r| r.path == "/api/system-update").count(), 0, "the first press only arms");
    tap_confirm_at(&mut s, &mut rp, POWER_GRID, &cls, POWER_UPDATE, NOW + 6_000);
    assert_eq!(stub.reqs().iter().filter(|r| r.path == "/api/system-update").count(), 0, "a press after the window only re-arms");
    assert!(armed_painted(&s.items, POWER_GRID, POWER_UPDATE), "the re-arm paints the prompt again");
    tap_confirm_at(&mut s, &mut rp, POWER_GRID, &cls, POWER_UPDATE, NOW + 6_100);
    assert_eq!(stub.accepted("POST", "/api/system-update"), 1, "the re-armed press starts the update");
}
