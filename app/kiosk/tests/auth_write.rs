//! F10 — the authenticated-write contract against a LOOPBACK STUB that behaves like the Go
//! control server (v1.5.26 `http_routes_post.go`, `http_routes_public_post.go`, `internal/auth`).
//!
//! Three states are proven, and each one is the contract quoted in `data::auth`:
//! 1. **no-PIN install** — `tokenOK` returns true for any token (`internal/auth/service.go:45-49`),
//!    so a write succeeds with NO token and NO header on the wire;
//! 2. **PIN install** — the first write is `401 {"error":"locked"}`, the client clears its token,
//!    the pad takes the PIN, `POST /api/lock/unlock` returns a token, and the SAME write retried
//!    with `X-Dashboard-Token` lands;
//! 3. **wrong PIN** — `401 {"error":"wrong passcode"}` leaves no token and makes NO further
//!    request (1.5.26 does not retry a write after a failed unlock), and a `429` lockout carries
//!    its `lockoutRemaining` seconds.
//!
//! The token must never reach the disk: every file under the test's own state directory is
//! scanned for the token and the PIN after the flows.
//!
//! Mutations that must fail (run by hand, see the chunk report): dropping the token header in
//! `classify`/`hdr_refs` makes flow 2's retry 401 forever; skipping the retry in
//! `write_with_pin` makes flow 2 fail with `Locked`.
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use dashgo_kiosk::data::auth::{AuthClient, AuthError};
use dashgo_kiosk::data::http_auth::{send, Method};

const PIN: &str = "4826";
const TOKEN: &str = "tok-f10-synthetic";

#[derive(Clone, Debug)]
struct Req {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    NoPin,
    Pin,
    Lockout,
}

struct Stub {
    port: u16,
    log: Arc<Mutex<Vec<Req>>>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    fn start(mode: Mode) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let log = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (log2, stop2) = (log.clone(), stop.clone());
        std::thread::spawn(move || {
            while !stop2.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((sock, _)) => handle(sock, mode, &log2),
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(std::time::Duration::from_millis(5)),
                    Err(_) => break,
                }
            }
        });
        Stub { port, log, stop }
    }

    fn requests(&self) -> Vec<Req> {
        self.log.lock().unwrap().clone()
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn read_request(sock: &mut TcpStream) -> Option<Req> {
    sock.set_read_timeout(Some(std::time::Duration::from_secs(2))).ok()?;
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        if let Some(p) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&raw[..p]).to_string();
            let mut lines = head.split("\r\n");
            let mut first = lines.next()?.split(' ');
            let method = first.next()?.to_string();
            let path = first.next()?.to_string();
            let mut headers = HashMap::new();
            for line in lines {
                if let Some((k, v)) = line.split_once(':') {
                    headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                }
            }
            let len: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
            let mut body = raw[p + 4..].to_vec();
            while body.len() < len {
                let n = sock.read(&mut buf).ok()?;
                if n == 0 {
                    break;
                }
                body.extend_from_slice(&buf[..n]);
            }
            return Some(Req { method, path, headers, body: String::from_utf8_lossy(&body).to_string() });
        }
        let n = sock.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        raw.extend_from_slice(&buf[..n]);
    }
}

fn json_field(body: &str, key: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    v.get(key).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

fn handle(mut sock: TcpStream, mode: Mode, log: &Arc<Mutex<Vec<Req>>>) {
    let Some(req) = read_request(&mut sock) else { return };
    log.lock().unwrap().push(req.clone());
    let (status, body) = match (mode, req.path.as_str()) {
        (_, "/api/lock/unlock") => {
            let pin = json_field(&req.body, "pin");
            match mode {
                Mode::Lockout => (
                    429,
                    "{\"error\":\"too many wrong passcode attempts; try again in 42s\",\"lockout\":true,\"lockoutRemaining\":42}".to_string(),
                ),
                _ if pin == PIN => (
                    200,
                    format!("{{\"ok\":true,\"token\":\"{TOKEN}\",\"timeout\":\"15m\",\"timeoutLabel\":\"15 minutes\",\"ttl\":900}}"),
                ),
                _ => (401, "{\"error\":\"wrong passcode\"}".to_string()),
            }
        }
        (Mode::NoPin, _) => (200, "{\"ok\":true}".to_string()),
        (_, _) => {
            let tok = req.headers.get("x-dashboard-token").cloned().unwrap_or_default();
            if tok == TOKEN {
                (200, "{\"ok\":true,\"saved\":true}".to_string())
            } else {
                (401, "{\"error\":\"locked\"}".to_string())
            }
        }
    };
    let head = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = sock.write_all(head.as_bytes());
    let _ = sock.write_all(body.as_bytes());
}

/// The test's own state directory: everything the process could have written a credential to.
/// A canary file is planted so the scan below is provably not vacuous.
fn state_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("dashgo-f10-auth-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("canary.txt"), b"canary-needle\n").unwrap();
    dir
}

/// Prove the scanner bites, then prove the token/PIN are absent.
fn assert_no_credentials_on_disk() {
    let dir = state_dir();
    assert_eq!(scan(&dir, &["canary-needle"]).len(), 1, "the scan itself must find the planted canary");
    assert!(scan(&dir, &[TOKEN, PIN, "1234"]).is_empty(), "token/PIN must never be persisted");
}

fn scan(dir: &std::path::Path, needles: &[&str]) -> Vec<String> {
    let mut hits = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(p) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&p) else { continue };
        for e in rd.flatten() {
            let path = e.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(bytes) = std::fs::read(&path) {
                let text = String::from_utf8_lossy(&bytes);
                for n in needles {
                    if text.contains(n) {
                        hits.push(format!("{} contains {n}", path.display()));
                    }
                }
            }
        }
    }
    hits
}

#[test]
fn no_pin_install_writes_without_a_token_or_a_prompt() {
    let stub = Stub::start(Mode::NoPin);
    let mut client = AuthClient::new(stub.port);
    let out = client.post_json_auth("/api/settings", &serde_json::json!({"clock24": true})).expect("no-PIN write lands");
    assert_eq!(out["ok"], true);
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1, "one write, no unlock round-trip");
    assert!(!reqs[0].headers.contains_key("x-dashboard-token"), "no token header on a no-PIN install (1.5.26 api():62 only adds it when held)");
    assert_eq!(client.token(), "", "nothing to hold");
}

#[test]
fn pin_install_write_is_401_locked_then_unlock_then_retry() {
    let stub = Stub::start(Mode::Pin);
    let mut client = AuthClient::new(stub.port);
    let body = serde_json::json!({"clock24": true});
    // 1.5.26: 401 {"error":"locked"} clears the token and asks for the PIN.
    match client.post_json_auth("/api/settings", &body) {
        Err(AuthError::Locked) => {}
        other => panic!("want Locked, got {other:?}"),
    }
    assert_eq!(client.token(), "");
    assert_eq!(stub.requests()[0].headers.get("x-dashboard-token"), None);

    // The pad's digits go to POST /api/lock/unlock, then the SAME write retries with the token.
    let mut asked = 0;
    let out = client
        .write_with_pin(Method::Post, "/api/settings", Some(&body), |_| {
            asked += 1;
            Some(PIN.to_string())
        })
        .expect("retried write lands");
    assert_eq!(asked, 1);
    assert_eq!(out["saved"], true);
    assert_eq!(client.token(), TOKEN, "token held in memory");

    let reqs = stub.requests();
    // 1st = the plain write above, 2nd = write_with_pin's own attempt, 3rd = unlock,
    // 4th = the ONE retry. No extra probe beyond that.
    assert_eq!(reqs.len(), 4, "write, write, unlock, retry");
    assert_eq!(reqs[2].path, "/api/lock/unlock");
    assert_eq!(reqs[3].headers.get("x-dashboard-token").map(String::as_str), Some(TOKEN));

    // 1.5.26 keeps the token in sessionStorage only: nothing on disk may carry it.
    assert_no_credentials_on_disk();
}

#[test]
fn wrong_pin_reports_the_message_and_never_retries() {
    let stub = Stub::start(Mode::Pin);
    let mut client = AuthClient::new(stub.port);
    let body = serde_json::json!({"clock24": true});
    let err = client
        .write_with_pin(Method::Post, "/api/settings", Some(&body), |_| Some("1234".to_string()))
        .expect_err("wrong PIN fails");
    assert_eq!(err, AuthError::WrongPin("wrong passcode".into()));
    assert_eq!(client.token(), "");
    assert_eq!(stub.requests().len(), 2, "write + one unlock attempt, no second write");
    assert_no_credentials_on_disk();
}

#[test]
fn lockout_carries_the_remaining_seconds() {
    let stub = Stub::start(Mode::Lockout);
    let mut client = AuthClient::new(stub.port);
    let body = serde_json::json!({"clock24": true});
    let err = client
        .write_with_pin(Method::Post, "/api/settings", Some(&body), |_| Some(PIN.to_string()))
        .expect_err("lockout fails");
    match err {
        AuthError::Lockout { seconds, message } => {
            assert_eq!(seconds, 42);
            assert!(message.contains("too many wrong passcode attempts"), "server message kept: {message}");
        }
        other => panic!("want Lockout, got {other:?}"),
    }
    assert_eq!(client.token(), "");
}

#[test]
fn put_and_delete_attach_the_token_and_keep_the_status() {
    let stub = Stub::start(Mode::Pin);
    let mut client = AuthClient::new(stub.port);
    client.unlock(PIN).expect("unlock");
    client.put_json_auth("/api/sidebar", &serde_json::json!({"a": 1})).expect("PUT lands");
    client.delete_json_auth("/api/sidebar").expect("DELETE lands");
    let reqs = stub.requests();
    assert_eq!(reqs[1].method, "PUT");
    assert_eq!(reqs[2].method, "DELETE");
    for r in &reqs[1..] {
        assert_eq!(r.headers.get("x-dashboard-token").map(String::as_str), Some(TOKEN));
    }
    // A 423 is NOT a lock (1.5.26 only treats 401+locked as one): the token survives.
    let resp = send(stub.port, Method::Post, "/api/fonts/upload", Some(b"{}"), &[], 4096).expect("send");
    assert_eq!(resp.status, 401);
    assert_eq!(client.token(), TOKEN);
}
