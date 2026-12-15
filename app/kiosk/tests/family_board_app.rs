//! F15 — the Family Message Board opened through the live loop against a LOOPBACK STUB of the Go
//! routes: every control writes the EXACT body 1.5.26 sends, on the exact PUBLIC path, with no
//! dashboard token (the family routes are in `handlePublicPost`, `http_routes_public_post.go:45`).
//!
//! Anchors: `renderActive`/`noteRow` (`family-board.js:126-149`), `renderForm`'s save endpoint pick
//! (`:124`), `mutate` (`:100-112`), `renderSettings` (`:151-154`), `renderConfirm` (`:166`) and
//! `bindShell`'s Escape order (`:173`).
//!
//! Mutations: dropping the `expiration` key from the add body, or sending `X-Dashboard-Token`, must
//! fail this gate.
//!
//! FX51: every write now leaves on the board's request lane, so each press is a PAIR — the press
//! (which paints 1.5.26's `Saving…` and sends nothing yet) and then `app_lanes::settle`, the
//! `wait`-then-fold shape: block for the answer, adopt it, repaint. The bodies asserted below are
//! still exactly 1.5.26's, read off the wire after the same press that used to block on it.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use dashgo_kiosk::kiosk::app_lanes;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::osk_host::TapOut;
use dashgo_kiosk::render::{load_faces, Replay};
use serde_json::{json, Value};

const VP: (f64, f64) = (1920.0, 1080.0);

fn replay() -> Replay {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir");
    };
    Replay::new(load_faces(&dir))
}

fn payload() -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/payload/family.json");
    serde_json::from_slice(&std::fs::read(p).expect("family payload")).expect("json")
}

/// The decoded body: the Go server decodes into a map, so the contract is the key SET and values
/// (1.5.26's insertion order is not observable to it).
fn body(s: &str) -> Value { serde_json::from_str(s).expect("json body") }

#[derive(Clone, Debug)]
struct Req { method: String, path: String, headers: String, body: String }

struct Stub {
    port: u16,
    reqs: Arc<Mutex<Vec<Req>>>,
    env: Arc<Mutex<Value>>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    fn start(env: Value) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let reqs = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (r2, s2, e2) = (reqs.clone(), stop.clone(), Arc::new(Mutex::new(env)));
        thread::spawn(move || {
            for conn in listener.incoming() {
                if s2.load(Ordering::Relaxed) { break }
                if let Ok(c) = conn { handle(c, &r2, &e2) }
            }
        });
        Stub { port, reqs, env: Arc::new(Mutex::new(Value::Null)), stop }
    }

    fn take(&self) -> Vec<Req> {
        let mut g = self.reqs.lock().unwrap();
        std::mem::take(&mut *g)
    }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); }
}

fn handle(mut c: TcpStream, reqs: &Arc<Mutex<Vec<Req>>>, env: &Arc<Mutex<Value>>) {
    let mut buf = vec![0u8; 262144];
    let mut n = 0;
    loop {
        let k = c.read(&mut buf[n..]).unwrap_or(0);
        if k == 0 { break }
        n += k;
        if let Some(h) = buf[..n].windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..h]).to_string();
            let len: usize = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0))).unwrap_or(0);
            if n >= h + 4 + len { break }
        }
    }
    let text = String::from_utf8_lossy(&buf[..n]).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((text.as_str(), ""));
    let mut first = head.lines().next().unwrap_or("").split(' ');
    let method = first.next().unwrap_or("").to_string();
    let path = first.next().unwrap_or("").to_string();
    reqs.lock().unwrap().push(Req { method: method.clone(), path: path.clone(), headers: head.to_string(), body: body.to_string() });

    let base = env.lock().unwrap().clone();
    let out = if method == "POST" && path == "/api/family-board/inboxes/unlock" {
        json!({"person": {"id": "p1", "name": "Ari Voss"}, "inboxToken": "tok-1", "ttl": 120})
    } else if method == "GET" && path.starts_with("/api/family-board/inboxes/") {
        json!({"person": {"id": "p1", "name": "Ari Voss"}, "mode": "inbox",
               "inbox": [{"id": "m1", "text": "Hello", "priority": "normal", "senderNameSnapshot": "Bea Lindqvist", "createdAt": 1763560000000i64}],
               "archive": [], "sent": []})
    } else if method == "GET" {
        base
    } else {
        // A write echoes the resting envelope (what `accept` normalizes).
        base
    };
    let b = serde_json::to_vec(&out).unwrap();
    let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len()).as_bytes());
    let _ = c.write_all(&b);
}

/// FX51: press, then fold the answer the press put on the lane. `true` = the picture moved.
fn settled_press(s: &mut Session, tag: &str, rp: &mut Replay) -> TapOut {
    let out = press(s, tag, rp);
    assert!(app_lanes::settle(s, rp, 2_000), "the {tag:?} press's answer landed on the lane");
    out
}

fn press(s: &mut Session, tag: &str, rp: &mut Replay) -> TapOut {
    let r = s.family_body.as_ref().expect("body").hits.iter().find(|h| h.tag == tag).map(|h| h.rect)
        .unwrap_or_else(|| panic!("no painted hit for {tag:?}; have {:?}", s.family_body.as_ref().unwrap().hits.iter().map(|h| h.tag.clone()).collect::<Vec<_>>()));
    s.tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, 1_000, rp)
}

#[test]
fn family_board_writes_1_5_26_bodies_on_the_public_routes() {
    let mut rp = replay();
    let stub = Stub::start(payload());
    let mut s = Session::open("family-board", Some(stub.port), VP, "lite", "basic", &mut rp).expect("session");
    assert!(stub.take().iter().any(|r| r.method == "GET" && r.path == "/api/family-board"));

    // 1. Add: the form opens, the keyboard's value becomes the body's `text`.
    press(&mut s, "add", &mut rp);
    assert!(s.family.as_ref().unwrap().form.is_some(), "Add opens the form");
    s.host.fields[0].insert("Buy milk");
    settled_press(&mut s, "save", &mut rp);
    let reqs = stub.take();
    let add = reqs.iter().find(|r| r.path == "/api/family-board/notes/add").expect("add POST");
    assert!(add.method == "POST");
    assert!(!add.headers.to_ascii_lowercase().contains("x-dashboard-token"), "family routes are public");
    assert_eq!(body(&add.body), json!({"text":"Buy milk","priority":"normal","pinned":false,"expiration":{"kind":"none"},"id":""}));

    // 2. Archive a row: `{id}` only.
    settled_press(&mut s, "note:archive:fb_1001", &mut rp);
    let reqs = stub.take();
    let a = reqs.iter().find(|r| r.path == "/api/family-board/notes/archive").expect("archive POST");
    assert_eq!(body(&a.body), json!({"id":"fb_1001"}));

    // 3. Settings toggle: the inverse of the loaded preference.
    press(&mut s, "tab:settings", &mut rp);
    settled_press(&mut s, "settings:toggle", &mut rp);
    let reqs = stub.take();
    let st = reqs.iter().find(|r| r.path == "/api/family-board/settings").expect("settings POST");
    assert_eq!(body(&st.body), json!({"showUrgentAlertsOnDashboard":false}));

    // 4. Delete goes through the confirm card, then posts the item id.
    press(&mut s, "tab:board", &mut rp);
    press(&mut s, "note:delete:fb_1002", &mut rp);
    assert!(s.family.as_ref().unwrap().confirm.is_some(), "delete raises the confirm card");
    settled_press(&mut s, "confirm:delete", &mut rp);
    let reqs = stub.take();
    let d = reqs.iter().find(|r| r.path == "/api/family-board/notes/delete").expect("delete POST");
    assert_eq!(body(&d.body), json!({"id":"fb_1002"}));

    // 5. Acknowledge only while the urgent note is unacknowledged.
    settled_press(&mut s, "note:ack:fb_1002", &mut rp);
    let reqs = stub.take();
    let ack = reqs.iter().find(|r| r.path == "/api/family-board/notes/acknowledge").expect("ack POST");
    assert_eq!(body(&ack.body), json!({"id":"fb_1002"}));
}

#[test]
fn family_board_escape_and_inbox_token_flow() {
    let mut rp = replay();
    let stub = Stub::start(payload());
    let mut s = Session::open("family-board", Some(stub.port), VP, "lite", "basic", &mut rp).expect("session");
    stub.take();

    // Escape: form first, then the app itself (so the slot may dismiss).
    press(&mut s, "add", &mut rp);
    assert!(s.escape(&mut rp));
    assert!(s.family.as_ref().unwrap().form.is_none(), "Escape closes the form");
    assert!(!s.escape(&mut rp), "a second Escape falls through to the slot");

    // Inbox: the protected directory entry asks for the PIN, unlock posts `{personId,pin}`, and the
    // follow-up read carries `X-DashGo-Inbox-Token`.
    press(&mut s, "tab:inboxes", &mut rp);
    press(&mut s, "unlock:p1", &mut rp);
    assert!(s.family.as_ref().unwrap().prompt.is_some(), "protected inbox asks for a PIN");
    s.family.as_mut().unwrap().prompt.as_mut().unwrap().1 = "1234".into();
    settled_press(&mut s, "unlocknow:", &mut rp);
    let reqs = stub.take();
    let u = reqs.iter().find(|r| r.path == "/api/family-board/inboxes/unlock").expect("unlock POST");
    assert_eq!(body(&u.body), json!({"personId":"p1","pin":"1234"}));
    let read = reqs.iter().find(|r| r.method == "GET" && r.path == "/api/family-board/inboxes/p1").expect("inbox GET");
    assert!(read.headers.contains("X-DashGo-Inbox-Token: tok-1"), "inbox read carries the session token");
    assert!(!read.headers.to_ascii_lowercase().contains("x-dashboard-token"));
    assert_eq!(s.family.as_ref().unwrap().inbox.as_ref().unwrap().inbox.len(), 1, "inbox view loaded");
}
