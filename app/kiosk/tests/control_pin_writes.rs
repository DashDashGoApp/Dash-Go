#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F27 — the Dashboard Control Security card's PIN writes, against a REAL loopback stub.
//!
//! 1.5.26 anchors (`app/ui/js/control-location-lock.js`), quoted:
//! * fields — `mode==="set" ? [{k:"pin"},{k:"confirm"}] : (mode==="remove" ? [{k:"currentPin"}] :
//!   [{k:"currentPin"},{k:"pin"},{k:"confirm"}])` (`:119-122`), first field active (`:124`).
//! * gates, in order, each returning with NO request (`:148-154`): `New PIN must be 4–8 digits.`,
//!   `New PIN and confirmation do not match.`, `Enter the current PIN.`
//! * body (`:155-158`) — only the filled fields, `timeout` only when the status carried one.
//! * response (`:161-165`) — adopt `r.token`, `remove` clears it, merge, `PIN saved.`/`PIN removed.`,
//!   then `await renderCtrlSecurity()` (a fresh `GET /api/lock/status`).
//! * failure (`:166`) — the server's own message in the notice, digits kept, no re-render.
//! * `Lock now` (`:224-230`) — drop the token, `POST /api/lock/revoke {}` with the dropped token,
//!   re-read the lock status, `Dashboard Control locked.`, `closeCtrl()`.
use std::collections::HashMap;
use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::render::{load_faces, Replay};

const NOW: i64 = 1_797_000_000_000;

/// One request the stub saw: `METHOD path`, the token header and the raw body.
#[derive(Clone, Debug)]
struct Seen {
    line: String,
    token: Option<String>,
    body: String,
}

type Routes = Arc<Mutex<HashMap<String, (u16, String)>>>;

/// A stub control server: every route answers from a mutable table (so a test can flip an answer
/// mid-run), and every request is recorded.
struct Stub {
    port: u16,
    seen: Arc<Mutex<Vec<Seen>>>,
    routes: Routes,
}

/// `GET /api/lock/status` — the card's own document. `timeout` ABSENT when `None` (the body then
/// carries no `timeout` key, `:158`).
fn lock_status(enabled: bool, timeout: Option<&str>) -> String {
    let t = timeout.map(|t| format!(",\"timeout\":\"{t}\",\"timeoutLabel\":\"Until the console closes\"")).unwrap_or_default();
    format!(
        "{{\"enabled\":{enabled},\"available\":true{t},\"options\":[{{\"value\":\"every_open\",\"label\":\"Every open\",\"seconds\":0}},{{\"value\":\"session\",\"label\":\"Console session\",\"seconds\":null}}]}}"
    )
}

/// `enabled` = whether the card shows `Set PIN` (off) or `Change/Remove/Lock now` (on).
fn stub(timeout: Option<&str>) -> Stub {
    stub_with(true, timeout)
}

fn stub_with(enabled: bool, timeout: Option<&str>) -> Stub {
    let listener = TcpListener::bind("127.0.0.1:0").expect("loopback stub");
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let routes: Routes = Arc::new(Mutex::new(HashMap::new()));
    let boot: HashMap<&str, (u16, String)> = HashMap::from([
        ("/api/lock/status", (200, lock_status(enabled, timeout))),
        ("/api/status", (200, r#"{"wifi":{},"profile":"balanced","profileLabel":"Balanced"}"#.to_string())),
        ("/api/lock/unlock", (200, r#"{"ok":true,"token":"test-token","timeout":"session","timeoutLabel":"Until the console closes"}"#.to_string())),
        ("/api/lock/set", (200, r#"{"ok":true,"enabled":true}"#.to_string())),
        ("/api/lock/change", (200, r#"{"ok":true,"enabled":true}"#.to_string())),
        ("/api/lock/remove", (200, r#"{"ok":true,"enabled":false}"#.to_string())),
        ("/api/lock/config", (200, r#"{"ok":true}"#.to_string())),
    ]);
    routes.lock().unwrap().extend(boot.into_iter().map(|(k, v)| (k.to_string(), v)));
    let log = seen.clone();
    let table = routes.clone();
    thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut c) = conn else { continue };
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            let mut head_end = None;
            while head_end.is_none() {
                let Ok(n) = c.read(&mut buf) else { break };
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                head_end = raw.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
            }
            let Some(hp) = head_end else { continue };
            let head = String::from_utf8_lossy(&raw[..hp - 4]).to_string();
            let want: usize = head
                .lines()
                .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0)))
                .unwrap_or(0);
            while raw.len() < hp + want {
                let Ok(n) = c.read(&mut buf) else { break };
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
            }
            let raw_line = head.lines().next().unwrap_or("").to_string();
            let mut it = raw_line.split(' ');
            let line = format!("{} {}", it.next().unwrap_or(""), it.next().unwrap_or(""));
            let token = head.lines().find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.eq_ignore_ascii_case("x-dashboard-token").then(|| v.trim().to_string())
            });
            let body = String::from_utf8_lossy(&raw[hp..]).to_string();
            log.lock().unwrap().push(Seen { line: line.clone(), token, body });
            let path = line.split(' ').nth(1).unwrap_or("").split('?').next().unwrap_or("").to_string();
            let (status, resp_body) = table.lock().unwrap().get(&path).cloned().unwrap_or((200, "{}".to_string()));
            let resp = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                resp_body.len()
            );
            let _ = c.write_all(resp.as_bytes());
        }
    });
    Stub { port, seen, routes }
}

impl Stub {
    /// Swap one route's answer (an error, a token-bearing answer, a status with a new timeout).
    fn route(&self, path: &str, status: u16, body: &str) {
        self.routes.lock().unwrap().insert(path.to_string(), (status, body.to_string()));
    }

    fn log(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    /// Every POST except the gate's own `/api/lock/unlock`.
    fn posts(&self) -> Vec<Seen> {
        self.log().into_iter().filter(|s| s.line.starts_with("POST ") && s.line != "POST /api/lock/unlock").collect()
    }

    /// The card's `GET /api/lock/status` reads (`renderCtrlSecurity`, `:249`).
    fn status_reads(&self) -> Vec<Seen> {
        self.log().into_iter().filter(|s| s.line == "GET /api/lock/status").collect()
    }

    /// FX57 — wait (bounded) until the WORKER has put `n` of `line` on the wire.
    ///
    /// A submit that is followed by `closeCtrl()` (`Lock now`, `:224-230`) cannot be observed with
    /// `Session::settle_ctl`: the close bumps the lane, so the console owes nothing and settle
    /// returns at once — while the request is still on the worker. That is the contract being
    /// gated, so the wait is on the stub's own log, never on the frame thread.
    fn wait_posts(&self, line: &str, n: usize) -> Vec<Seen> {
        let t0 = std::time::Instant::now();
        loop {
            let all = self.posts();
            if all.iter().filter(|s| s.line == line).count() >= n || t0.elapsed() > std::time::Duration::from_secs(3) {
                return all;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
}

struct Fixture {
    dir: String,
}

impl Fixture {
    fn get() -> Option<Fixture> {
        Some(Fixture { dir: std::env::var("DASHGO_KIOSK_FONTS").ok()? })
    }
    fn replay(&self) -> Replay {
        Replay::new(load_faces(&self.dir))
    }
}

/// A console session unlocked through the real gate (a SYNTHETIC 4-digit code) and parked on the
/// Settings tab with the Security card OPEN.
fn session(port: u16, rp: &mut Replay) -> Session {
    let mut s = Session::open_control_at("dashboard-control", Some(port), (1920.0, 1080.0), "full", Fresh::default(), NOW, rp)
        .expect("the console mounts");
    if s.control.as_ref().is_some_and(|c| c.locked) {
        // The stub enables the lock, so the console opens on the pad and the gate runs for real.
        for d in ["pin:2", "pin:4", "pin:6", "pin:8", "pin:ok"] {
            let r = s.control_build.as_ref().expect("pad painted").hits.iter().find(|h| h.tag == d)
                .unwrap_or_else(|| panic!("the pad paints no `{d}`")).rect;
            s.tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, NOW, rp);
        }
        s.settle_ctl(2_000, rp); // FX50: the unlock answers on the console's request lane
        assert!(!s.control.as_ref().expect("state").locked, "the synthetic PIN unlocked the console");
    }
    let tab = s.control_build.as_ref().expect("painted").hits.iter().find(|h| h.tag == "tab:control").expect("Settings tab hit").rect;
    s.tap(tab[0] + tab[2] / 2.0, tab[1] + tab[3] / 2.0, NOW, rp);
    press(&mut s, "sec:0", rp);
    // FX57: the Security card's lock read answers on the console's request lane.
    s.settle_ctl(2_000, rp);
    s
}

/// Press the painted hit tagged `tag` (the painter's own box, never a hard-coded pixel).
fn press(s: &mut Session, tag: &str, rp: &mut Replay) {
    let r = s.control_build.as_ref().unwrap_or_else(|| panic!("no build for `{tag}`")).hits.iter()
        .find(|h| h.tag == tag).unwrap_or_else(|| panic!("the page paints no `{tag}` hit")).rect;
    s.tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, NOW, rp);
}

/// The form's own pad/field seams (`set:sec:pin:*`) — a device reaches them through the same router.
fn key(s: &mut Session, rest: &str) {
    let tag = format!("set:sec:pin:{rest}");
    assert!(s.control.as_mut().expect("console").tap_tag_for_test(&tag, NOW), "the page did not claim `{tag}`");
}

/// Type a field's digits, one cap at a time.
fn type_digits(s: &mut Session, digits: &str) {
    for d in digits.chars() {
        key(s, &d.to_string());
    }
}

/// The open form's notice (`.pinstatus`).
fn notice(s: &Session) -> String {
    s.control.as_ref().expect("console").settingspage.as_ref().expect("settings page").pin_form().expect("the PIN form is open").notice.clone()
}

/// The open form's three typed values, as `(currentPin, pin, confirm)`.
fn digits_of(s: &Session) -> (String, String, String) {
    let f = s.control.as_ref().expect("console").settingspage.as_ref().expect("settings page").pin_form().expect("the PIN form is open");
    (f.current_pin.clone(), f.pin.clone(), f.confirm.clone())
}

fn form_is_open(s: &Session) -> bool {
    s.control.as_ref().expect("console").settingspage.as_ref().expect("settings page").pin_form().is_some()
}

fn msg(s: &Session) -> String {
    s.control.as_ref().expect("console").msg.clone()
}

// ---------------------------------------------------------------- the three writes

/// `change` at a NON-default state (a filled `currentPin`, a 4-8 digit `pin`, and a status with a
/// `timeout`) → `POST /api/lock/change` with `{"currentPin","pin","timeout"}` and the token.
#[test]
fn change_posts_the_exact_body_with_the_timeout_key() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let st = stub(Some("session"));
    let mut s = session(st.port, &mut rp);
    press(&mut s, "set:sec:change-pin", &mut rp);
    type_digits(&mut s, "1234");
    key(&mut s, "next");
    type_digits(&mut s, "5678");
    key(&mut s, "next");
    type_digits(&mut s, "5678");
    // The LAST field's `Next` is the submit (`:173`).
    key(&mut s, "next");
    s.settle_ctl(2_000, &mut rp); // FX57: the PIN write and its re-read answer on the lane
    let w = st.posts();
    assert_eq!(w.len(), 1, "exactly one write: {w:?}");
    assert_eq!(w[0].line, "POST /api/lock/change");
    assert_eq!(w[0].body, r#"{"currentPin":"1234","pin":"5678","timeout":"session"}"#);
    assert_eq!(w[0].token.as_deref(), Some("test-token"));
    assert_eq!(msg(&s), "PIN saved.");
    assert!(!form_is_open(&s), "the card replaced the form");
    assert!(st.status_reads().len() >= 2, "the success path re-reads the lock status (`:165`)");
}

/// `remove`: the current PIN only (and it CLEARS the session, so a later write has no token).
#[test]
fn remove_posts_the_current_pin_only_and_clears_the_session() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let st = stub(Some("session"));
    let mut s = session(st.port, &mut rp);
    press(&mut s, "set:sec:remove-pin", &mut rp);
    type_digits(&mut s, "1234");
    key(&mut s, "submit");
    s.settle_ctl(2_000, &mut rp); // FX57: the PIN write and its re-read answer on the lane
    let w = st.posts();
    assert_eq!(w.len(), 1, "{w:?}");
    assert_eq!(w[0].line, "POST /api/lock/remove");
    assert_eq!(w[0].body, r#"{"currentPin":"1234","timeout":"session"}"#);
    assert_eq!(msg(&s), "PIN removed.");
    assert!(s.control.as_ref().unwrap().token().is_none(), "`remove` clears CTRL_TOKEN (`:162`)");
}

/// `set` (the card's no-PIN state paints `Set PIN`): New PIN + Confirm PIN, no `currentPin`.
#[test]
fn set_posts_the_new_pin_only() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let st = stub_with(false, Some("session"));
    let mut s = session(st.port, &mut rp);
    press(&mut s, "set:sec:set-pin", &mut rp);
    type_digits(&mut s, "8765");
    key(&mut s, "next");
    type_digits(&mut s, "8765");
    key(&mut s, "submit");
    s.settle_ctl(2_000, &mut rp); // FX57: the PIN write and its re-read answer on the lane
    let w = st.posts();
    assert_eq!(w.len(), 1, "{w:?}");
    assert_eq!(w[0].line, "POST /api/lock/set");
    assert_eq!(w[0].body, r#"{"pin":"8765","timeout":"session"}"#);
    assert_eq!(msg(&s), "PIN saved.");
}

/// A status WITHOUT `timeout` sends no `timeout` key at all (`:158`).
#[test]
fn a_status_without_a_timeout_sends_no_timeout_key() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let st = stub(None);
    let mut s = session(st.port, &mut rp);
    press(&mut s, "set:sec:change-pin", &mut rp);
    type_digits(&mut s, "1234");
    key(&mut s, "next");
    type_digits(&mut s, "5678");
    key(&mut s, "next");
    type_digits(&mut s, "5678");
    key(&mut s, "submit");
    s.settle_ctl(2_000, &mut rp); // FX57: the PIN write and its re-read answer on the lane
    let w = st.posts();
    assert_eq!(w.len(), 1, "{w:?}");
    assert_eq!(w[0].body, r#"{"currentPin":"1234","pin":"5678"}"#, "no timeout key");
}

// ---------------------------------------------------------------- the three gates

#[test]
fn a_short_new_pin_draws_the_notice_and_sends_nothing() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let st = stub_with(false, Some("session"));
    let mut s = session(st.port, &mut rp);
    press(&mut s, "set:sec:set-pin", &mut rp);
    type_digits(&mut s, "123");
    key(&mut s, "next");
    type_digits(&mut s, "123");
    key(&mut s, "submit");
    s.settle_ctl(2_000, &mut rp); // FX57: the PIN write and its re-read answer on the lane
    assert!(st.posts().is_empty(), "no request may leave: {:?}", st.posts());
    assert_eq!(notice(&s), "New PIN must be 4\u{2013}8 digits.");
    assert_eq!(msg(&s), "", "a refusal sets no status message");
    let (_, pin, confirm) = digits_of(&s);
    assert!(pin == "123" && confirm == "123", "the digits stay");
}

#[test]
fn a_confirmation_mismatch_draws_the_notice_and_sends_nothing() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let st = stub_with(false, Some("session"));
    let mut s = session(st.port, &mut rp);
    press(&mut s, "set:sec:set-pin", &mut rp);
    type_digits(&mut s, "1234");
    key(&mut s, "next");
    type_digits(&mut s, "1235");
    key(&mut s, "submit");
    s.settle_ctl(2_000, &mut rp); // FX57: the PIN write and its re-read answer on the lane
    assert!(st.posts().is_empty(), "{:?}", st.posts());
    assert_eq!(notice(&s), "New PIN and confirmation do not match.");
    // The gate order: the LENGTH check runs first, so a short mismatched pair reports the length.
    key(&mut s, "field:pin");
    key(&mut s, "clear");
    type_digits(&mut s, "12");
    key(&mut s, "submit");
    s.settle_ctl(2_000, &mut rp); // FX57: the PIN write and its re-read answer on the lane
    assert_eq!(notice(&s), "New PIN must be 4\u{2013}8 digits.", "length is checked before the match");
    assert!(st.posts().is_empty(), "{:?}", st.posts());
}

#[test]
fn a_missing_current_pin_is_refused_before_any_request() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let st = stub(Some("session"));
    let mut s = session(st.port, &mut rp);
    press(&mut s, "set:sec:change-pin", &mut rp);
    // Only the NEW pin is typed: the current-PIN gate fires (`mode!=="set" && status.enabled`).
    key(&mut s, "field:pin");
    type_digits(&mut s, "5678");
    key(&mut s, "field:confirm");
    type_digits(&mut s, "5678");
    key(&mut s, "submit");
    s.settle_ctl(2_000, &mut rp); // FX57: the PIN write and its re-read answer on the lane
    assert!(st.posts().is_empty(), "{:?}", st.posts());
    assert_eq!(notice(&s), "Enter the current PIN.");
    assert_eq!(msg(&s), "");
}

// ---------------------------------------------------------------- token semantics

/// `if(r.token){ CTRL_TOKEN=r.token; … }` (`:161`) — the NEXT request carries the new token; and a
/// `remove` answer CLEARS it (`:162`), so the request after that goes without a header.
#[test]
fn a_returned_token_is_adopted_and_a_remove_clears_it() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let st = stub(Some("session"));
    let mut s = session(st.port, &mut rp);
    st.route("/api/lock/change", 200, r#"{"ok":true,"enabled":true,"token":"tok-2","timeout":"session"}"#);
    press(&mut s, "set:sec:change-pin", &mut rp);
    type_digits(&mut s, "1111");
    key(&mut s, "next");
    type_digits(&mut s, "8765");
    key(&mut s, "next");
    type_digits(&mut s, "8765");
    key(&mut s, "submit");
    s.settle_ctl(2_000, &mut rp); // FX57: the PIN write and its re-read answer on the lane
    assert_eq!(st.posts().len(), 1, "{:?}", st.posts());
    // The adopted token is what the next write sends.
    press(&mut s, "set:sec:change-pin", &mut rp);
    type_digits(&mut s, "1111");
    key(&mut s, "next");
    type_digits(&mut s, "2222");
    key(&mut s, "next");
    type_digits(&mut s, "2222");
    key(&mut s, "submit");
    s.settle_ctl(2_000, &mut rp); // FX57: the PIN write and its re-read answer on the lane
    let w = st.posts();
    assert_eq!(w.len(), 2, "{w:?}");
    assert_eq!(w[1].line, "POST /api/lock/change");
    assert_eq!(w[1].token.as_deref(), Some("tok-2"), "the adopted token rides the next request");
    // `remove` clears the session (`:162`).
    press(&mut s, "set:sec:remove-pin", &mut rp);
    type_digits(&mut s, "1111");
    key(&mut s, "submit");
    s.settle_ctl(2_000, &mut rp); // FX57: the PIN write and its re-read answer on the lane
    assert!(s.control.as_ref().unwrap().token().is_none(), "remove drops the console token");
    press(&mut s, "set:sec:change-pin", &mut rp);
    type_digits(&mut s, "4321");
    key(&mut s, "next");
    type_digits(&mut s, "9999");
    key(&mut s, "next");
    type_digits(&mut s, "9999");
    key(&mut s, "submit");
    s.settle_ctl(2_000, &mut rp); // FX57: the PIN write and its re-read answer on the lane
    let w = st.posts();
    assert_eq!(w.len(), 4, "{w:?}");
    assert_eq!(w[3].line, "POST /api/lock/change");
    assert_eq!(w[3].token, None, "the cleared token is not sent");
}

// ---------------------------------------------------------------- a failing write

/// `catch(e){ drawNotice(e.message||String(e),"warn") }` (`:166`): the server's message, the typed
/// digits kept, no re-render and no status message.
#[test]
fn a_4xx_draws_the_server_message_and_keeps_the_digits() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let st = stub(Some("session"));
    let mut s = session(st.port, &mut rp);
    st.route("/api/lock/change", 400, r#"{"error":"Current PIN is wrong."}"#);
    press(&mut s, "set:sec:change-pin", &mut rp);
    type_digits(&mut s, "1234");
    key(&mut s, "next");
    type_digits(&mut s, "5678");
    key(&mut s, "next");
    type_digits(&mut s, "5678");
    let before = st.status_reads().len();
    key(&mut s, "submit");
    s.settle_ctl(2_000, &mut rp); // FX57: the PIN write and its re-read answer on the lane
    let w = st.posts();
    assert_eq!(w.len(), 1, "{w:?}");
    assert_eq!(notice(&s), "Current PIN is wrong.");
    let (current, pin, confirm) = digits_of(&s);
    assert_eq!(current, "1234", "the digits stay");
    assert_eq!(pin, "5678");
    assert_eq!(confirm, "5678");
    assert_eq!(msg(&s), "", "no status message on a failure");
    assert_eq!(st.status_reads().len(), before, "a failure must NOT re-read the lock status");
}

// ---------------------------------------------------------------- Lock now

/// `Lock now` (`:224-230`): the token is dropped FIRST and the revoke carries the DROPPED token,
/// then the lock status is re-read without it, the message is set and the console closes.
#[test]
fn lock_now_revokes_with_the_dropped_token_and_closes() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let st = stub(Some("session"));
    let mut s = session(st.port, &mut rp);
    let writes_before = st.posts().len();
    press(&mut s, "set:sec:lock-now", &mut rp);
    // FX57: the revoke and the re-read are SUBMITTED before `closeCtrl()`; the close bumps the lane,
    // so the only honest wait is on the worker's own requests.
    let w = st.wait_posts("POST /api/lock/revoke", 1);
    assert_eq!(w.len(), writes_before + 1, "one revoke: {w:?}");
    let revoke = w.last().expect("revoke");
    assert_eq!(revoke.line, "POST /api/lock/revoke");
    assert_eq!(revoke.body, "{}");
    assert_eq!(revoke.token.as_deref(), Some("test-token"), "the token that was just dropped");
    let t0 = std::time::Instant::now();
    let reads = loop {
        let r = st.status_reads();
        if r.len() >= 2 || t0.elapsed() > std::time::Duration::from_secs(3) {
            break r;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    };
    let last = reads.last().expect("a fresh lock-status read");
    assert_eq!(last.token, None, "the re-read happens with no token");
    assert_eq!(msg(&s), "Dashboard Control locked.");
    assert!(s.control.as_ref().unwrap().closed, "`closeCtrl()`");
}

// ---------------------------------------------------------------- end to end

/// The console's own captured owner keys (`fixtures/visual/scenes/controlsetsec_1920x1080.json`),
/// never hand-made: `(panel key, the Security card's first `.ctrlrow.compact` button key)`.
fn captured_keys() -> (String, String) {
    let raw = std::fs::read_to_string("fixtures/visual/scenes/controlsetsec_1920x1080.json").expect("capture fixture");
    let v: serde_json::Value = serde_json::from_str(&raw).expect("fixture json");
    let owners: Vec<String> = v["items"]
        .as_array()
        .expect("items")
        .iter()
        .filter_map(|i| i["owner"].as_str().map(str::to_string))
        .collect();
    let panel = owners.iter().find(|k| k.ends_with("div#ctrlpanel[0]")).expect("the console panel's owner key").clone();
    let row = owners
        .iter()
        .find(|k| k.contains("#ctrlsecurity[0]>div.ctrlrow.compact[2]>button.cbtn[0]"))
        .expect("the Security row's owner key")
        .clone();
    (panel, row)
}

/// The `div.osk-host` suffix of a captured key — the part that does not carry the theme's
/// `html.profile-*`/`body.ctrl-*` prefix, so it matches the live build whatever theme it uses.
fn tail(key: &str) -> &str {
    let i = key.find("div.osk-host").expect("the console's own host is in every captured key");
    &key[i..]
}

fn owner_y(items: &[std::sync::Arc<dashgo_kiosk::render::Item>], needle: &str) -> Option<f64> {
    items.iter().find(|i| i.owner.as_deref().is_some_and(|o| o.contains(needle))).map(|i| i.bbox[1] as f64)
}

/// A press prints the result: the PIN write paints `#ctrlmsg` (a fresh text run under the panel's
/// own captured key) and pushes the card's row down by the message box's height, and the picture
/// settles over several ticks without another write or an extra lock-status read.
#[test]
fn a_pin_save_paints_the_message_and_survives_several_ticks() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let st = stub(Some("session"));
    let mut s = session(st.port, &mut rp);
    let (panel, row) = captured_keys();
    let row_tail = tail(&row).to_string();
    let msg_key = format!("{}>div#ctrlmsg[1]", tail(&panel));
    // The card is painted at the captured key BEFORE the write, and there is no message box.
    let before = s.control_build.as_ref().expect("painted").items.clone();
    let y0 = owner_y(&before, &row_tail).expect("the Security row is painted at its captured owner key");
    assert!(!before.iter().any(|i| i.owner.as_deref().is_some_and(|o| o.contains(&msg_key))), "no message box yet");
    press(&mut s, "set:sec:change-pin", &mut rp);
    type_digits(&mut s, "1234");
    key(&mut s, "next");
    type_digits(&mut s, "5678");
    key(&mut s, "next");
    type_digits(&mut s, "5678");
    key(&mut s, "submit");
    s.settle_ctl(2_000, &mut rp); // FX57: the PIN write and its re-read answer on the lane
    // The form's own pad has no painted box yet (`wiring_lines`), so the seam presses above skip the
    // route's rebuild: repaint the frame the way the device's next frame would.
    s.rebuild(&mut rp);
    let build = s.control_build.as_ref().expect("repainted after the write");
    assert!(
        build.items.iter().any(|i| i.owner.as_deref().is_some_and(|o| o.contains(&format!("{msg_key}~t0")))),
        "`PIN saved.` is painted under the captured #ctrlmsg key"
    );
    let y1 = owner_y(&build.items, &row_tail).expect("the row is still painted");
    assert!(y1 > y0 + 1.0, "the message box pushes the page down ({y0} -> {y1})");
    // Several ticks later the picture is unchanged and nothing else was written or re-read.
    let posts = st.posts().len();
    let reads = st.status_reads().len();
    for i in 1..=4 {
        s.tick(NOW + i * 1_000, &mut rp);
        let b = s.control_build.as_ref().expect("build");
        assert!(b.items.iter().any(|i| i.owner.as_deref().is_some_and(|o| o.contains(&format!("{msg_key}~t0")))), "tick {i} keeps the message");
    }
    assert_eq!(st.posts().len(), posts, "no write on a tick");
    assert_eq!(st.status_reads().len(), reads, "no lock-status read on a tick");
    assert_eq!(msg(&s), "PIN saved.");
}
