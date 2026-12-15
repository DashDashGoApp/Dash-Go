//! FX57-5 — `ctrlCalendarSetAllVisibility` (`control-calendars.js:300-306`) on the request lane.
//!
//! 1.5.26's `Show all` / `Hide all` is a CHAINED burst: `await api("/api/calendars")`, then one
//! `POST /api/calendars/toggle` per row whose `enabled` differs, then the announcement, then
//! `ctrlCalendarRefresh()`. The kiosk used to run that whole chain inside the press. Now:
//! * the press sets `Control::cal_setall` (the intent: which way) and submits the READ;
//! * the read's answer hands the N bodies to ONE worker job, so the burst stays ordered;
//! * that job's answer announces `All calendars shown/hidden…` and re-reads.
//!
//! The gate below only passes if the press returns BEFORE any toggle is on the wire — which is the
//! blocking call the item removes.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::apps::control::Control;

const NOW: i64 = 1_797_000_000_000;

#[derive(Clone, Debug)]
struct Req {
    method: String,
    path: String,
    body: String,
}

/// Two of the three calendars are OFF, so `Show all` owes exactly two toggles.
const LIST: &str = r#"{"calendars":[
    {"name":"Household plans","url":"/calendars/household.ics","enabled":false},
    {"name":"Workshop rota","url":"/calendars/workshop.ics","enabled":false},
    {"name":"Studio","url":"/calendars/studio.ics","enabled":true}],
    "retentionDays":30}"#;

fn stub() -> (u16, Arc<Mutex<Vec<Req>>>) {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = l.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    thread::spawn(move || {
        for conn in l.incoming() {
            let Ok(mut s) = conn else { return };
            let Some(r) = read(&mut s) else { continue };
            let body = match r.path.as_str() {
                "/api/lock/status" => r#"{"enabled":false}"#.to_string(),
                "/api/status" => r#"{"wifi":{},"profile":"balanced","profileLabel":"Balanced"}"#.to_string(),
                "/api/calendars" => LIST.to_string(),
                "/api/calendars/manage" => r#"{"calendars":[],"retentionDays":30}"#.to_string(),
                _ => r#"{"ok":true}"#.to_string(),
            };
            log.lock().unwrap().push(r);
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(body.as_bytes());
            let _ = s.flush();
        }
    });
    (port, seen)
}

fn read(s: &mut TcpStream) -> Option<Req> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    loop {
        let n = s.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..i]).to_string();
            let clen = head
                .lines()
                .find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)))
                .unwrap_or(0);
            while buf.len() < i + 4 + clen {
                let n = s.read(&mut tmp).ok()?;
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
            }
            let mut it = head.lines().next()?.split(' ');
            return Some(Req { method: it.next()?.to_string(), path: it.next()?.to_string(), body: String::from_utf8_lossy(&buf[i + 4..]).to_string() });
        }
    }
}

fn toggles(seen: &Arc<Mutex<Vec<Req>>>) -> Vec<Req> {
    seen.lock().unwrap().iter().filter(|r| r.method == "POST" && r.path == "/api/calendars/toggle").cloned().collect()
}

fn control(port: u16) -> Control {
    let mut c = Control::open(Some(port), Fresh::default(), NOW).expect("a console over the stub");
    c.settle(2_000);
    c
}

/// `Show all`: the intent rides the READ's answer, the N toggles are one ordered burst, and the
/// announcement + re-read follow that burst — never the press.
#[test]
fn show_all_toggles_every_row_that_differs_and_announces_it() {
    let (port, seen) = stub();
    let mut c = control(port);
    // The popup's own list read (`ctrlOpenCalendarVisibilityShortcut`, `:307`).
    c.tap("cal:quick", NOW);
    c.settle(2_000);
    assert!(c.calvis.is_some(), "the popup is up");

    assert_eq!(c.tap("cv:all", NOW), dashgo_kiosk::kiosk::apps::control::Act::Rebuild);
    // BEFORE any answer: the press has only set the intent and submitted the read.
    assert_eq!(c.cal_setall, Some(true), "the intent rides the read");
    assert!(toggles(&seen).is_empty(), "the toggles wait for the list: {:?}", toggles(&seen));

    c.settle(2_000);
    let t = toggles(&seen);
    assert_eq!(t.len(), 2, "exactly the two rows that were OFF: {t:?}");
    assert_eq!(t[0].body, r#"{"name":"Household plans","url":"/calendars/household.ics"}"#);
    assert_eq!(t[1].body, r#"{"name":"Workshop rota","url":"/calendars/workshop.ics"}"#);
    assert_eq!(c.msg, "All calendars shown on the dashboard.");
    assert_eq!(c.cal_setall, None, "the intent is consumed by the burst's answer");
    // `ctrlCalendarRefresh()` ends in the popup's own list re-read + the card's re-read.
    let reads = seen.lock().unwrap().iter().filter(|r| r.method == "GET" && r.path == "/api/calendars").count();
    assert!(reads >= 2, "the announcement re-reads the list ({reads} reads)");
}

/// `Hide all` is the mirror: one row differs, and the line names it as hidden.
#[test]
fn hide_all_toggles_the_one_row_that_is_on() {
    let (port, seen) = stub();
    let mut c = control(port);
    c.tap("cal:quick", NOW);
    c.settle(2_000);
    c.tap("cv:none", NOW);
    c.settle(2_000);
    let t = toggles(&seen);
    assert_eq!(t.len(), 1, "{t:?}");
    assert_eq!(t[0].body, r#"{"name":"Studio","url":"/calendars/studio.ics"}"#);
    assert_eq!(c.msg, "All calendars hidden from the dashboard.");
}
