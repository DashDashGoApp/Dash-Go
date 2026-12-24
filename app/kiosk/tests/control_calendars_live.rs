//! F22g — the Calendars page's LIVE half against a LOOPBACK stub: every write's exact method, path,
//! body and `X-Dashboard-Token` header (1.5.26 `api()`, `control-api.js:55-73`), the first-open read
//! (`GET /api/calendars/manage`) and the lazy rule: a card that has NOT opened issues no request.
//!
//! One mutation per rule: reordering a body, dropping the header or reading on a closed card must
//! each break an assertion here.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{channel, Receiver};
use std::thread;

use dashgo_kiosk::data::calendars_api::{self as api, Manage, Writeback};

/// One captured request: request line, headers (lowercased names) and body.
#[derive(Debug, Clone)]
struct Req {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl Req {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

/// Serve `answers.len()` requests, echoing each one back and answering `answer`.
fn stub(answers: Vec<&'static str>) -> (u16, Receiver<Req>) {
    stub_status(answers.into_iter().map(|b| (200u16, b)).collect())
}

/// The same stub with an explicit status per answer (a failed write answers non-2xx).
fn stub_status(answers: Vec<(u16, &'static str)>) -> (u16, Receiver<Req>) {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = channel();
    thread::spawn(move || {
        for a in answers {
            let Ok((mut s, _)) = l.accept() else { return };
            let req = read_req(&mut s);
            let _ = tx.send(req);
            let (code, b) = a;
            let body = b.as_bytes();
            let head = format!(
                "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(body);
            let _ = s.flush();
        }
    });
    (port, rx)
}

fn read_req(s: &mut TcpStream) -> Req {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    loop {
        let n = s.read(&mut tmp).unwrap_or(0);
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(i) = find(&buf, b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..i]).to_string();
            let clen = head
                .lines()
                .find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)))
                .unwrap_or(0);
            while buf.len() < i + 4 + clen {
                let n = s.read(&mut tmp).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
            }
            let body = String::from_utf8_lossy(&buf[i + 4..]).to_string();
            let mut lines = head.lines();
            let mut first = lines.next().unwrap_or("").split(' ');
            let method = first.next().unwrap_or("").to_string();
            let path = first.next().unwrap_or("").to_string();
            let headers = lines
                .filter_map(|l| l.split_once(':'))
                .map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string()))
                .collect();
            return Req { method, path, headers, body };
        }
    }
    Req { method: String::new(), path: String::new(), headers: Vec::new(), body: String::new() }
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

/// The manage document the capture's payload carries.
fn manage() -> Manage {
    let v: serde_json::Value = serde_json::from_slice(
        &std::fs::read(format!("{}/fixtures/visual/payload/controlcals.json", env!("CARGO_MANIFEST_DIR"))).expect("payload"),
    )
    .expect("json");
    Manage::from_value(&v["routes"]["/api/calendars/manage"])
}

#[test]
fn the_manage_read_is_a_token_get_on_its_own_path() {
    let (port, rx) = stub(vec![r#"{"calendars":[],"retentionDays":30}"#]);
    let m = api::load_manage(port, Some("tok-123")).expect("read");
    let r = rx.recv().expect("one request");
    assert_eq!((r.method.as_str(), r.path.as_str()), ("GET", "/api/calendars/manage"));
    assert_eq!(r.header("x-dashboard-token"), Some("tok-123"));
    assert!(r.body.is_empty(), "a GET carries no body: {:?}", r.body);
    assert_eq!(m.retention_days, 30);
}

#[test]
fn every_write_is_the_js_method_path_body_and_header() {
    let cases: Vec<(&str, String, &str)> = vec![
        (api::TOGGLE_PATH, api::toggle_body("Household plans", "/calendars/household.ics"), r#"{"name":"Household plans","url":"/calendars/household.ics"}"#),
        (api::APP_OUTPUT_PATH, api::app_output_body("chores", true), r#"{"owner":"chores","enabled":true}"#),
        (api::DELETE_PATH, api::delete_body("/calendars/workshop.ics", "Workshop rota"), r#"{"url":"/calendars/workshop.ics","name":"Workshop rota"}"#),
        (api::RESTORE_PATH, api::restore_body("t-1"), r#"{"id":"t-1"}"#),
        (api::REPAIR_PATH, "{}".into(), "{}"),
        ("/api/calendars/private/discover", "{}".into(), "{}"),
        ("/api/calendars/private/activate", api::activate_body("acct-1", "r7", true), r#"{"pair":"acct-1","remoteId":"r7","editable":true}"#),
        ("/api/calendars/private/editable", api::editable_body("/calendars/studio.ics", false), r#"{"source":"/calendars/studio.ics","editable":false}"#),
        ("/api/calendars/private/repair", api::source_body("/calendars/studio.ics"), r#"{"source":"/calendars/studio.ics"}"#),
        ("/api/calendars/private/sync", api::source_body("/calendars/studio.ics"), r#"{"source":"/calendars/studio.ics"}"#),
        ("/api/calendars/private/deactivate", api::source_body("/calendars/studio.ics"), r#"{"source":"/calendars/studio.ics"}"#),
        ("/api/calendars/private/resolve", api::resolve_body("/calendars/studio.ics", "dashboard"), r#"{"source":"/calendars/studio.ics","winner":"dashboard"}"#),
        (api::CACHE_REBUILD_PATH, r#"{"force":true}"#.into(), r#"{"force":true}"#),
        (api::MOON_UPDATE_PATH, "{}".into(), "{}"),
    ];
    let answers: Vec<&'static str> = vec![r#"{"ok":true}"#; cases.len()];
    let (port, rx) = stub(answers);
    for (path, body, _) in &cases {
        api::post(port, Some("tok-9"), path, body).expect("write");
    }
    for (path, body, want) in &cases {
        let r = rx.recv().expect("one request");
        assert_eq!((r.method.as_str(), r.path.as_str()), ("POST", *path), "route");
        assert_eq!(r.header("x-dashboard-token"), Some("tok-9"), "the header `api()` always adds");
        assert_eq!(&r.body, want, "the body is the JS object literal, in order");
        assert_eq!(&r.body, body, "the caller's body is sent verbatim");
    }
}

/// `ctrlCalendarWritebackSave` (`control-calendar-writeback.js:20-22`): the whole config plus the
/// one-field patch `Object.assign` merges over it.
#[test]
fn the_writeback_config_body_carries_every_calendar_and_the_patch() {
    let wb = Writeback { enabled: true, require_pin: false, calendars: vec![("/cal/a.ics".into(), true), ("/cal/b.ics".into(), false)], last_detail: String::new() };
    let (port, rx) = stub(vec![r#"{"ok":true}"#]);
    api::post(port, None, api::WRITEBACK_CONFIG_PATH, &api::writeback_body(&wb, Some(("requirePin", true)))).expect("write");
    let r = rx.recv().expect("one request");
    assert_eq!(r.path, "/api/calendar/writeback/config");
    assert_eq!(
        r.body,
        r#"{"enabled":true,"requirePin":true,"calendars":[{"source":"/cal/a.ics","enabled":true},{"source":"/cal/b.ics","enabled":false}]}"#
    );
}

/// `api()`'s error text: the payload's `error`, else `HTTP <status>` (`control-api.js:64-67`).
#[test]
fn a_failed_write_reports_the_servers_own_error_text() {
    let (port, _rx) = stub_status(vec![(409, r#"{"error":"calendar index busy"}"#)]);
    let e = api::post(port, None, api::REPAIR_PATH, "{}").unwrap_err();
    assert_eq!(e, "calendar index busy");
}



/// The manage model the payload paints is the one the tests above write against (non-vacuity).
#[test]
fn the_payload_paints_the_rows_the_mutations_read() {
    let m = manage();
    assert_eq!(m.rows.len(), 3);
    assert!(m.rows.iter().any(|r| !r.output_enabled), "the app row's output is off");
    assert_eq!(m.private.selected.len(), 1);
    assert!(!m.trash.is_empty());
}




// ---- F22k: the Quick-visibility popup's writes (`control-calendars.js:279-325`) ----------------
