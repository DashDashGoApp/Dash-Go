//! F6b gate — a `401 locked` message action hands over to the F10 PIN pad and retries ONCE
//! (`messages-options.js:38-113`).
//!
//! Driven through the REAL write path: `msgopts::remove`, which is exactly what
//! `surfaces::dispatch(Action::MessagePopupRemove)` — the action the `#pop.messagepop` Remove button's
//! tap resolves to — calls with the shown item's own `(kind, id, defaultKey)`. The synthetic item is a
//! `custom` message (`messageActionFor` -> `POST /api/compliments/delete {id}`), against a loopback
//! server that answers exactly as Dashboard Control does:
//!
//! 1. `POST /api/compliments/delete {"id":"msg-1"}` -> `401 {"error":"locked"}`;
//! 2. `POST /api/lock/message-action {"pin":"4821","path":<1's path>}` -> `200 {"token":"one-shot"}`;
//! 3. `POST /api/compliments/delete` WITH `X-Dashboard-Token: one-shot` -> `200 {}`.
//!
//! The pad itself is `msgopts::set_pin_asker` (the F10 pad's asking seam): the test installs a pad that
//! types `4821`. A cancelled pad (no asker) must NOT post the unlock and must NOT retry — asserted
//! separately, which is what keeps the flow's step count honest.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;

use dashgo_kiosk::kiosk::msgopts;

static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// One request line + headers + body, as the fixture server saw it.
fn serve(listener: TcpListener, reply: Vec<&'static str>, n: usize) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for i in 0..n {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let k = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..k]).to_string();
            let _ = tx.send(req);
            let _ = s.write_all(reply[i].as_bytes());
        }
    });
    rx
}

#[test]
fn locked_remove_routes_the_pin_pad_and_retries_once() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let rx = serve(
        l,
        vec![
            "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: 18\r\nConnection: close\r\n\r\n{\"error\":\"locked\"}",
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 20\r\nConnection: close\r\n\r\n{\"token\":\"one-shot\"}",
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
        ],
        3,
    );
    msgopts::use_port(Some(port));
    // The fields `surfaces::dispatch(Action::MessagePopupRemove)` passes: a `custom` rotating item.
    let (kind, id, dk) = ("custom", "msg-1", "message");
    // A pad that types 4821; it must be asked exactly once.
    static ASKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    msgopts::set_pin_asker(Some(|prompt: &str| {
        assert!(prompt.contains("PIN"), "the pad's own prompt: {prompt}");
        ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Some("4821".to_string())
    }));

    let out = msgopts::remove(kind, id, dk);
    assert_eq!(out, Ok(()), "the retry with the one-shot token landed");

    let one = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("the action POST never arrived");
    let two = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("the unlock POST never arrived");
    let three = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("the retried action POST never arrived");

    // 1: the action itself, with no token.
    assert!(one.starts_with("POST /api/compliments/delete"), "step 1: {}", one.split("\r\n").next().unwrap());
    assert!(!one.to_lowercase().contains("x-dashboard-token"), "step 1 carries no token");
    let path = one.split(' ').nth(1).unwrap().to_string();
    // 2: the one-shot unlock for THAT path.
    assert_eq!(two.split("\r\n").next().unwrap(), "POST /api/lock/message-action HTTP/1.1");
    let body_two = two.split("\r\n\r\n").nth(1).unwrap_or("");
    assert_eq!(body_two, format!("{{\"path\":\"{path}\",\"pin\":\"4821\"}}"));
    // 3: the SAME action, exactly once, carrying the token.
    assert_eq!(three.split("\r\n").next().unwrap(), format!("POST {path} HTTP/1.1"));
    assert!(three.contains("X-Dashboard-Token: one-shot"), "step 3 carries the token: {three}");
    assert_eq!(ASKED.load(std::sync::atomic::Ordering::Relaxed), 1, "the pad is asked once");

    msgopts::set_pin_asker(None);
    msgopts::use_port(None);
}

#[test]
fn unlock_parses_the_token() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let _rx = serve(l, vec!["HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 20\r\nConnection: close\r\n\r\n{\"token\":\"one-shot\"}"], 1);
    let t = dashgo_kiosk::kiosk::msgpin::unlock(port, "/api/compliments/delete", "4821");
    println!("UNLOCK {t:?}");
    assert_eq!(t.as_deref(), Ok("one-shot"));
}

#[test]
fn a_cancelled_pad_posts_no_unlock_and_no_retry() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let rx = serve(
        l,
        vec!["HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: 18\r\nConnection: close\r\n\r\n{\"error\":\"locked\"}"],
        1,
    );
    msgopts::use_port(Some(port));
    msgopts::set_pin_asker(None); // nothing mounted: the pad was cancelled
    assert_eq!(msgopts::remove("custom", "msg-1", "message"), Ok(()), "a cancel writes nothing and paints no error");
    let one = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("the action POST never arrived");
    assert!(one.starts_with("POST /api/compliments/delete"));
    // Nothing else: the listener saw exactly one connection and the next recv times out.
    assert!(rx.recv_timeout(std::time::Duration::from_millis(300)).is_err(), "a cancelled pad must not post the unlock");
    msgopts::use_port(None);
}
