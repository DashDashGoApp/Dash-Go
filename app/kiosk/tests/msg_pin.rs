//! F5 follow-up gate — the one-shot PIN pad on a `401 locked` message action
//! (`app/ui/js/messages-options.js:50-113`).
//!
//! The exact three requests, in order: the action's own POST (401 `locked`), then
//! `POST /api/lock/message-action` with `{"pin":…,"path":…}`, then the SAME action again with
//! `X-Dashboard-Token: <one-shot>`. Plus the pad's own status lines and the cancel path.
use std::io::{Read, Write};
use std::net::TcpListener;

use dashgo_kiosk::kiosk::msgpin::{self, Ran};
use serde_json::json;

/// A stub that answers `replies` in order, recording every request head+body.
fn stub(replies: Vec<(u16, &'static str)>) -> (u16, std::sync::mpsc::Receiver<String>) {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for (status, body) in replies {
            let Ok((mut s, _)) = l.accept() else { return };
            let mut buf = vec![0u8; 8192];
            let k = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..k]).to_string();
            let _ = tx.send(req);
            let _ = s.write_all(
                format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes(),
            );
        }
    });
    (port, rx)
}

fn body_of(req: &str) -> String {
    req.split("\r\n\r\n").nth(1).unwrap_or("").to_string()
}

#[test]
fn locked_action_retries_once_with_the_one_shot_token() {
    let (port, rx) = stub(vec![
        (401, r#"{"error":"locked"}"#),
        (200, r#"{"token":"one-shot-7"}"#),
        (200, r#"{"ok":true}"#),
    ]);
    let action = json!({"id": "msg-1"});
    let mut asked = 0;
    let out = msgpin::run(port, "/api/compliments/delete", &action, |prompt| {
        asked += 1;
        assert!(prompt.starts_with("Enter the Dashboard Control PIN"), "the pad's own note: {prompt}");
        Some("4821".into())
    });
    assert_eq!(out, Ran::DoneWithPin);
    assert_eq!(asked, 1, "the pad is asked exactly once");

    let first = rx.recv().unwrap();
    assert_eq!(first.split("\r\n").next().unwrap(), "POST /api/compliments/delete HTTP/1.1");
    assert_eq!(body_of(&first), "{\"id\":\"msg-1\"}", "the action's own body, unchanged");
    assert!(!first.to_lowercase().contains("x-dashboard-token"), "the first attempt is unauthenticated");

    let unlock = rx.recv().unwrap();
    assert_eq!(unlock.split("\r\n").next().unwrap(), "POST /api/lock/message-action HTTP/1.1");
    assert_eq!(body_of(&unlock), "{\"path\":\"/api/compliments/delete\",\"pin\":\"4821\"}", "`{{pin,path}}` (`:79`)");

    let retry = rx.recv().unwrap();
    assert_eq!(retry.split("\r\n").next().unwrap(), "POST /api/compliments/delete HTTP/1.1");
    assert!(retry.to_lowercase().contains("x-dashboard-token: one-shot-7"), "the token rides the ONE retry: {retry}");
    assert_eq!(body_of(&retry), "{\"id\":\"msg-1\"}");
}

#[test]
fn short_pin_and_cancel_never_reach_the_server() {
    let (port, rx) = stub(vec![(401, r#"{"error":"locked"}"#)]);
    let out = msgpin::run(port, "/api/temporary-messages/delete", &json!({"id": "t1"}), |_| Some("12".into()));
    assert_eq!(out, Ran::Failed(msgpin::WANT_DIGITS.into()), "`if(val.length<4)` refuses it locally");
    let _ = rx.recv().unwrap(); // only the action's own failed POST
    assert!(rx.try_recv().is_err(), "no unlock request for a short pin");
    let (port2, _rx2) = stub(vec![(401, r#"{"error":"locked"}"#)]);
    assert_eq!(msgpin::run(port2, "/api/compliments/delete", &json!({"id": "x"}), |_| None), Ran::Cancelled);
}

#[test]
fn a_non_locked_error_is_not_a_pin_prompt() {
    let (port, rx) = stub(vec![(500, r#"{"error":"disk full"}"#)]);
    let out = msgpin::run(port, "/api/compliments/delete", &json!({"id": "x"}), |_| panic!("must not prompt"));
    assert_eq!(out, Ran::Failed("disk full".into()));
    assert_eq!(rx.recv().unwrap().split("\r\n").next().unwrap(), "POST /api/compliments/delete HTTP/1.1");
}

#[test]
fn a_lockout_answer_starts_the_countdown() {
    let (port, _rx) = stub(vec![(401, r#"{"error":"locked"}"#), (429, r#"{"error":"too many attempts, try again in 30s"}"#)]);
    let out = msgpin::run(port, "/api/compliments/delete", &json!({"id": "x"}), |_| Some("1234".into()));
    assert_eq!(out, Ran::Failed(msgpin::lockout_status(30)));
}
