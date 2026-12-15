//! F18b — the recurrence writes and the PIN-gated delete against a LOOPBACK STUB that behaves
//! like the 1.5.26 Go control server.
//!
//! Contract (quoted, v1.5.26):
//! * `calendarWritebackConfirm` (`calendar-writeback.js:145-163`): `Skip this date` posts
//!   `{calUrl, uid, occurrenceMs}` to `/api/calendar/event/skip-occurrence`; `Delete permanently`
//!   posts `{calUrl, uid}` to `/api/calendar/event/delete`.
//! * `calendarWritebackRequest` (`:36-43`) sends `Content-Type`/`Accept: application/json` and
//!   `X-Dashboard-Token` ONLY when the session holds a token (`:38`).
//! * Go `http_routes_public_post.go:54`: create/update/occurrence/series/**skip** are refused on
//!   the public route when `calendarWritebackRequirePIN()`, i.e. they must then carry the token on
//!   the authed route (`http_routes_post_calendar.go:44`); `/api/calendar/event/delete` is never
//!   public, so it is always token-gated.
//! * `data::auth::AuthClient::unlock` is the PIN -> token step (`POST /api/lock/unlock`), which is
//!   what makes the delete press work: PIN, then DELETE with the minted `X-Dashboard-Token`.
//!
//! Synthetic data only: a fictional calendar and event.
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use dashgo_kiosk::kiosk::calwrite::{self as cw, Form, Scope};
use dashgo_kiosk::kiosk::calwrite_write::{self as cwv, Action};
use dashgo_kiosk::scene_build::wbform::Values;
use dashgo_kiosk::time::tz::Zone;

const SRC: &str = "vdir:Sample-Kitchen/cal.ics";
const UID: &str = "event-sample-0001";
const TOKEN: &str = "ctl-sample-token";

#[derive(Clone, Debug)]
struct Req {
    path: String,
    headers: HashMap<String, String>,
    body: String,
}

struct Stub {
    port: u16,
    log: Arc<Mutex<Vec<Req>>>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    /// Answers `/api/lock/unlock` with a token and every other POST with `reply`.
    fn start(reply: Value) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let log = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (log2, stop2, reply) = (log.clone(), stop.clone(), reply.to_string());
        std::thread::spawn(move || {
            while !stop2.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut s, _)) => {
                        s.set_nonblocking(false).unwrap();
                        let mut raw = Vec::new();
                        let mut buf = [0u8; 4096];
                        loop {
                            let n = s.read(&mut buf).unwrap_or(0);
                            if n == 0 {
                                break;
                            }
                            raw.extend_from_slice(&buf[..n]);
                            if let Some(end) = find(&raw, b"\r\n\r\n") {
                                let head = String::from_utf8_lossy(&raw[..end]).to_string();
                                let len: usize = head
                                    .lines()
                                    .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().to_string()))
                                    .and_then(|v| v.parse().ok())
                                    .unwrap_or(0);
                                if raw.len() >= end + 4 + len {
                                    break;
                                }
                            }
                        }
                        let text = String::from_utf8_lossy(&raw).to_string();
                        let mut parts = text.splitn(2, "\r\n");
                        let first = parts.next().unwrap_or("").to_string();
                        let rest = parts.next().unwrap_or("");
                        let (head, body) = rest.split_once("\r\n\r\n").unwrap_or((rest, ""));
                        let mut it = first.split(' ');
                        let _ = it.next();
                        let path = it.next().unwrap_or("").to_string();
                        let mut headers = HashMap::new();
                        for line in head.lines() {
                            if let Some((k, v)) = line.split_once(':') {
                                headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                            }
                        }
                        log2.lock().unwrap().push(Req { path: path.clone(), headers, body: body.to_string() });
                        let payload = if path == "/api/lock/unlock" { json!({ "token": TOKEN, "ttl": 600 }).to_string() } else { reply.clone() };
                        let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}", payload.len()).as_bytes());
                    }
                    Err(_) => std::thread::sleep(std::time::Duration::from_millis(2)),
                }
            }
        });
        Stub { port, log, stop }
    }
    fn writes(&self) -> Vec<Req> {
        self.log.lock().unwrap().iter().filter(|r| r.path != "/api/lock/unlock").cloned().collect()
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

fn form(scope: Scope) -> Form {
    let values = Values {
        title: "Chip Repair".into(),
        start_date: "2026-11-19".into(),
        start_time: "09:00".into(),
        end_date: "2026-11-19".into(),
        end_time: "10:00".into(),
        location: String::new(),
        notes: String::new(),
    };
    Form {
        event: Some((UID.to_string(), SRC.to_string())),
        scope,
        occurrence_ms: 1_795_104_000_000,
        calendars: vec![cw::Cal { source: SRC.into(), name: "Cal A".into(), provider: "iCloud / CalDAV".into(), writable: true, enabled: true, delete_allowed: true, sync: String::new(), state: String::new() }],
        source: SRC.into(),
        all_day: false,
        fields: Vec::new(),
        values,
        options_open: false,
        more_open: false,
        error: None,
        osk: dashgo_kiosk::kiosk::osk_live::OskLive::new(),
    }
}

/// The KEY ORDER of a flat JSON object, read off the raw string: `serde_json::Value` is a
/// BTreeMap here, so a parsed body can never witness the order `JSON.stringify` produced.
fn body_order(body: &str) -> Vec<String> {
    let inner = body.trim().trim_start_matches('{').trim_end_matches('}');
    inner.split(",\"").map(|p| p.trim_start_matches('"').split('"').next().unwrap_or("").to_string()).collect()
}

#[test]
fn occurrence_edit_posts_its_exact_body_and_path() {
    let stub = Stub::start(json!({ "ok": true }));
    let f = form(Scope::Occurrence);
    cw::save(stub.port, &f, &Zone::load_named("America/Chicago"), "").expect("save");
    let w = stub.writes();
    assert_eq!(w.len(), 1, "one mutation");
    assert_eq!(w[0].path, cw::OCCURRENCE_UPDATE);
    // `calendar-event-form.js:239-241`: uid for every edit, occurrenceMs for an occurrence edit.
    assert_eq!(
        w[0].body,
        format!("{{\"calUrl\":\"{SRC}\",\"title\":\"Chip Repair\",\"desc\":\"\",\"location\":\"\",\"allDay\":false,\"uid\":\"{UID}\",\"occurrenceMs\":1795104000000,\"startMs\":1795100400000,\"endMs\":1795104000000}}")
    );
    assert_eq!(w[0].headers.get("content-type").map(String::as_str), Some("application/json"));
    assert!(!w[0].headers.contains_key("x-dashboard-token"), "no token held => no header (calendar-writeback.js:38)");

    // Mutation: the same form with the SERIES scope must take the other path and drop occurrenceMs
    // — the scope alone decides both, so a wrong ladder cannot slip through.
    let s = form(Scope::Series);
    cw::save(stub.port, &s, &Zone::load_named("America/Chicago"), "").expect("save");
    let w2 = stub.writes();
    assert_eq!(w2.len(), 2);
    assert_eq!(w2[1].path, cw::SERIES_UPDATE);
    assert_ne!(w2[1].path, w2[0].path);
    assert!(!w2[1].body.contains("occurrenceMs"), "a series edit carries no occurrenceMs: {}", w2[1].body);
    let keys = body_order(&w2[1].body);
    assert_eq!(keys, vec!["calUrl", "title", "desc", "location", "allDay", "uid", "startMs", "endMs"], "key order is the JS literal's");
}

#[test]
fn skip_occurrence_posts_calurl_uid_and_occurrence() {
    let stub = Stub::start(json!({ "ok": true }));
    cwv::confirm_action(stub.port, Action::Skip, UID, SRC, 1_795_104_600_000, None).expect("skip");
    let w = stub.writes();
    assert_eq!(w.len(), 1, "one mutation");
    assert_eq!(w[0].path, cw::SKIP_OCCURRENCE, "calendar-writeback.js:156");
    assert_eq!(w[0].body, format!("{{\"calUrl\":\"{SRC}\",\"uid\":\"{UID}\",\"occurrenceMs\":1795104600000}}"));
    assert!(!w[0].headers.contains_key("x-dashboard-token"));

    // Mutation: the DELETE action on the same event goes to the OTHER path with the SHORTER body —
    // the two confirm buttons must never share a payload.
    cwv::confirm_action(stub.port, Action::Delete, UID, SRC, 1_795_104_600_000, None).expect("delete");
    let w2 = stub.writes();
    assert_eq!(w2[1].path, cw::DELETE);
    assert_eq!(w2[1].body, format!("{{\"calUrl\":\"{SRC}\",\"uid\":\"{UID}\"}}"));
    assert!(w2[1].body.len() < w2[0].body.len());
}

#[test]
fn delete_with_a_pin_sends_the_minted_token() {
    let stub = Stub::start(json!({ "deleted": true }));
    // PIN -> `/api/lock/unlock` {pin} -> token -> DELETE with `X-Dashboard-Token`.
    cwv::confirm_action(stub.port, Action::Delete, UID, SRC, 0, Some("2468")).expect("delete");
    let all = stub.writes();
    assert_eq!(all.len(), 1, "one mutation (the unlock is not a write)");
    let req = &all[0];
    assert_eq!(req.path, cw::DELETE);
    assert_eq!(req.body, format!("{{\"calUrl\":\"{SRC}\",\"uid\":\"{UID}\"}}"));
    assert_eq!(req.headers.get("x-dashboard-token").map(String::as_str), Some(TOKEN), "the DELETE carries the token the PIN minted");
    let log = stub.log.lock().unwrap();
    let unlock = log.iter().find(|r| r.path == "/api/lock/unlock").expect("the PIN went to the unlock route");
    assert_eq!(unlock.body, "{\"pin\":\"2468\"}");
    assert!(!unlock.headers.contains_key("x-dashboard-token"), "the unlock route is public and sends no token");
}

#[test]
fn a_require_pin_write_carries_the_session_token() {
    let stub = Stub::start(json!({ "ok": true }));
    // `requirePin` makes the public route fall through (`http_routes_public_post.go:54`), so the
    // authed route needs the header: the session's own token, as `calendarWritebackRequest` sends.
    let f = form(Scope::Single);
    let client = cwv::unlock(stub.port, "1357").expect("unlock");
    let status = cw::Status { enabled: true, require_pin: true, calendars: Vec::new() };
    let token = cwv::write_token(Some(&status), Some(&client));
    assert_eq!(token, TOKEN, "the session token is what the write carries");
    cw::save(stub.port, &f, &Zone::load_named("America/Chicago"), &token).expect("save");
    let w = stub.writes();
    assert_eq!(w.len(), 1, "one mutation");
    assert_eq!(w[0].path, cw::UPDATE);
    assert_eq!(w[0].headers.get("x-dashboard-token").map(String::as_str), Some(TOKEN));
    assert!(cwv::requires_pin(&status));

    // Mutation: WITHOUT the token the very same request has no header — the gate is the header,
    // not the body, so dropping it must be observable.
    cw::save(stub.port, &f, &Zone::load_named("America/Chicago"), "").expect("save");
    let w2 = stub.writes();
    assert_eq!(w2[1].path, w2[0].path);
    assert!(!w2[1].headers.contains_key("x-dashboard-token"));
    assert_eq!(w2[0].body, w2[1].body, "the body is identical: only the token decides");
}
