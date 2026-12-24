//! F22n — the Household Schedules rule EDITOR against a LOOPBACK stub: `hscEditRule`'s taps, the OSK
//! text fields, `:102-105`'s validation strings and `hscSave`'s WHOLE-document POST.
//!
//! The document is the capture payload's own `routes["/api/household-schedules"]`, so every expected
//! body is the synthetic document with exactly the one field the test changed.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{channel, Receiver};
use std::thread;

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::apps::control::{Act, Control};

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
    fn line(&self) -> String {
        format!("{} {}", self.method, self.path)
    }
}

fn stub(answers: Vec<&'static str>) -> (u16, Receiver<Req>) {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = channel();
    thread::spawn(move || {
        for a in answers {
            // The console's own background reads are answered beside the script.
            let (mut s, req) = loop {
                let Ok((mut s, _)) = l.accept() else { return };
                let req = read_req(&mut s);
                if !matches!(req.path.as_str(), "/config/settings.json" | "/api/doctor/status") {
                    break (s, req);
                }
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
            };
            let _ = tx.send(req);
            let body = a.as_bytes();
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(body);
            let _ = s.flush();
        }
    });
    (port, rx)
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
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

/// The payload's schedules document, verbatim (a synthetic household).
fn payload() -> serde_json::Value {
    let v: serde_json::Value = serde_json::from_slice(
        &std::fs::read(format!("{}/fixtures/visual/payload/controlcals.json", env!("CARGO_MANIFEST_DIR"))).expect("payload"),
    )
    .expect("json");
    v.pointer("/routes/~1api~1household-schedules").cloned().expect("schedules route")
}

/// The schedules document as a `'static` answer string for the stub.
fn schedules_json() -> String {
    serde_json::to_string(&payload()).expect("json")
}

const NOW: i64 = 1_797_000_000_000;

/// Open the console, the Calendars tab, its default-open card and the Household Schedules card.
fn open_console(port: u16) -> Control {
    let mut c = Control::open(Some(port), Fresh::default(), NOW).expect("console");
    c.settle(2_000); // FX50: the console's reads answer on its request lane
    assert_eq!(c.tap("tab:calendars", NOW), Act::Rebuild);
    assert_eq!(c.tap("nav:calendars/sched", NOW), Act::Rebuild);
    c.settle(2_000); // FX50: the card's own read answers on the lane
    assert!(c.cal_sched.is_some(), "the card's own read landed");
    c
}

fn drain(rx: &Receiver<Req>) -> Vec<Req> {
    let mut out = Vec::new();
    while let Ok(r) = rx.try_recv() {
        out.push(r);
    }
    out
}

/// Type `text` into the focused field ONE CAP AT A TIME (the same `osk:key:<token>` grammar a painted
/// cap maps onto), clearing the seeded value first with ⌫.
fn retype(c: &mut Control, clear: usize, text: &str) {
    for _ in 0..clear {
        c.tap("osk:key:\u{232b}", NOW);
    }
    for ch in text.chars() {
        c.tap(&format!("osk:key:{}", ch.to_lowercase()), NOW);
    }
}

/// A new payday typed through the keyboard posts the WHOLE document with the JS's new-rule literal.
#[test]
fn adding_a_payday_through_taps_and_the_osk_posts_the_whole_document() {
    let body = schedules_json();
    let answer: &'static str = Box::leak(body.into_boxed_str());
    let (port, rx) = stub(vec![r#"{"enabled":false}"#, r#"{}"#, r#"{"calendars":[],"privateCalendars":{},"writeback":{},"trash":[]}"#, answer, r#"{}"#, answer]);
    let mut c = open_console(port);
    // `hscAction("Add payday rule", …)` → `hscEditRule(data, hscNewPayday(data), "payday")`.
    assert_eq!(c.tap("hsc:add:payday", NOW), Act::Rebuild);
    assert!(c.hsc_edit.is_some(), "the editor replaced the card body");
    // Name: the seeded label cleared, then `Bonus` typed one cap at a time.
    assert_eq!(c.tap("osk:hsc:label", NOW), Act::Rebuild);
    let seeded = c.hsc_edit.as_ref().unwrap().draft.label().to_string();
    retype(&mut c, seeded.chars().count(), "bonus");
    assert_eq!(c.hsc_edit.as_ref().unwrap().draft.label(), "Bonus", "the shift latch capitalises the first cap");
    // Hide closes the keyboard without running Save (only Enter is bound to it).
    assert_eq!(c.tap("osk:hide", NOW), Act::Rebuild);
    assert!(c.hsc_edit.is_some());
    // Known payday: the date field's own mode, re-typed to a value its regex rejects.
    assert_eq!(c.tap("osk:hsc:start", NOW), Act::Rebuild);
    let seeded = c.hsc_edit.as_ref().unwrap().draft.start().to_string();
    retype(&mut c, seeded.chars().count(), "2026-1-3");
    assert_eq!(c.tap("hsc:esave", NOW), Act::Rebuild);
    assert_eq!(c.msg, "Choose a known payday date.", "the JS's own guard string");
    assert!(c.hsc_edit.is_some(), "the form stays open on a failed guard");
    assert_eq!(c.tap("osk:hsc:start", NOW), Act::Rebuild);
    retype(&mut c, 10, "2026-12-18");
    assert_eq!(c.hsc_edit.as_ref().unwrap().draft.start(), "2026-12-18");
    assert_eq!(c.tap("hsc:esave", NOW), Act::Rebuild);
    assert!(c.hsc_edit.is_some(), "the form keeps painting while the write is out (1.5.26 awaits it mounted)");
    c.settle(2_000); // FX57: the save and the card's re-read answer on the console's request lane
    assert!(c.hsc_edit.is_none(), "a saved form closes");
    assert_eq!(c.msg, "Household schedule saved.");
    let seen = drain(&rx);
    let w: Vec<&Req> = seen.iter().filter(|r| r.method == "POST").collect();
    assert_eq!(w.len(), 1, "exactly one save: {:?}", seen.iter().map(Req::line).collect::<Vec<_>>());
    assert_eq!(w[0].path, "/api/household-schedules");
    let sent: serde_json::Value = serde_json::from_str(&w[0].body).expect("json body");
    let mut want = payload();
    want["schedules"]["paydays"].as_array_mut().unwrap().push(serde_json::json!({
        "id": "payday-2", "label": "Bonus", "enabled": true, "kind": "every-weeks",
        "start": "2026-12-18", "everyWeeks": 2, "days": [], "nth": 0, "weekday": "",
        "adjustment": {"mode": "none", "weekends": true, "holidayLayers": []}
    }));
    assert_eq!(sent, serde_json::json!({ "schedules": want["schedules"] }));
    // `hscSave` re-reads the card (`loadCalendars()` + `renderCtrlHouseholdSchedules()`).
    assert!(seen.iter().any(|r| r.method == "GET" && r.path == "/api/household-schedules"));
    assert!(c.reload_calendars, "generated payday events invalidate the dashboard calendar");
}

/// Editing an existing pickup keeps every untouched field of the server's own object.
#[test]
fn editing_a_pickup_posts_the_same_object_with_the_new_interval() {
    let body = schedules_json();
    let answer: &'static str = Box::leak(body.into_boxed_str());
    let (port, rx) = stub(vec![r#"{"enabled":false}"#, r#"{}"#, r#"{"calendars":[],"privateCalendars":{},"writeback":{},"trash":[]}"#, answer, r#"{}"#, answer]);
    let mut c = open_console(port);
    assert_eq!(c.tap("hsc:rule:edit:trash:1", NOW), Act::Rebuild);
    assert_eq!(c.hsc_edit.as_ref().unwrap().title(), "Edit Trash pickup");
    assert_eq!(c.tap("osk:hsc:pweeks", NOW), Act::Rebuild);
    retype(&mut c, 1, "3");
    assert_eq!(c.hsc_edit.as_ref().unwrap().draft.every_weeks(), 3.0);
    assert_eq!(c.tap("hsc:esave", NOW), Act::Rebuild);
    c.settle(2_000); // FX57: the save answers on the lane
    let seen = drain(&rx);
    let w: Vec<&Req> = seen.iter().filter(|r| r.method == "POST").collect();
    assert_eq!(w.len(), 1, "{:?}", seen.iter().map(Req::line).collect::<Vec<_>>());
    let sent: serde_json::Value = serde_json::from_str(&w[0].body).expect("json body");
    let mut want = payload();
    let rows = want["schedules"]["pickups"].as_array_mut().unwrap();
    let row = rows.iter_mut().find(|r| r["id"] == serde_json::json!("trash")).expect("trash row");
    row["everyWeeks"] = serde_json::json!(3);
    assert_eq!(sent, serde_json::json!({ "schedules": want["schedules"] }));
    // Nothing else in the pickup moved (the port never rewrites a field the form does not own).
    assert_eq!(sent["schedules"]["pickups"][0]["label"], payload()["schedules"]["pickups"][0]["label"]);
}

/// A date the JS's regex rejects sends NOTHING and prints the JS's own message.
#[test]
fn an_invalid_date_sends_no_request_and_prints_the_js_message() {
    let body = schedules_json();
    let answer: &'static str = Box::leak(body.into_boxed_str());
    let (port, rx) = stub(vec![r#"{"enabled":false}"#, r#"{}"#, r#"{"calendars":[],"privateCalendars":{},"writeback":{},"trash":[]}"#, answer]);
    let mut c = open_console(port);
    assert_eq!(c.tap("hsc:add:payday", NOW), Act::Rebuild);
    assert_eq!(c.tap("osk:hsc:start", NOW), Act::Rebuild);
    let seeded = c.hsc_edit.as_ref().unwrap().draft.start().to_string();
    retype(&mut c, seeded.chars().count(), "2026-1-3");
    assert_eq!(c.tap("hsc:esave", NOW), Act::Rebuild);
    assert_eq!(c.msg, "Choose a known payday date.");
    assert!(c.hsc_edit.is_some(), "the form stays open on a failed guard");
    assert!(drain(&rx).iter().all(|r| r.method == "GET"), "a failed guard sends no write");
}

/// An unnamed schedule: the JS's first message, and the label field re-focuses (`showOSKFor(label)`).
#[test]
fn an_empty_name_prints_the_first_message_and_refocuses_the_field() {
    let body = schedules_json();
    let answer: &'static str = Box::leak(body.into_boxed_str());
    let (port, _rx) = stub(vec![r#"{"enabled":false}"#, r#"{}"#, r#"{"calendars":[],"privateCalendars":{},"writeback":{},"trash":[]}"#, answer]);
    let mut c = open_console(port);
    assert_eq!(c.tap("hsc:add:payday", NOW), Act::Rebuild);
    assert_eq!(c.tap("osk:hsc:label", NOW), Act::Rebuild);
    let n = c.hsc_edit.as_ref().unwrap().draft.label().chars().count();
    retype(&mut c, n, "");
    assert_eq!(c.tap("hsc:esave", NOW), Act::Rebuild);
    assert_eq!(c.msg, "Give this schedule a name.");
    assert!(c.hsc_edit.as_ref().unwrap().is_open(), "the label field is focused again");
}

/// The choice grids write the rule: kind, month days, nth + weekday, adjustment mode/weekends/layers.
#[test]
fn the_choice_grids_rewrite_the_draft_rule() {
    let body = schedules_json();
    let answer: &'static str = Box::leak(body.into_boxed_str());
    let (port, rx) = stub(vec![r#"{"enabled":false}"#, r#"{}"#, r#"{"calendars":[],"privateCalendars":{},"writeback":{},"trash":[]}"#, answer, answer]);
    let mut c = open_console(port);
    assert_eq!(c.tap("hsc:add:payday", NOW), Act::Rebuild);
    assert_eq!(c.tap("hsc:ekind:monthly-dates", NOW), Act::Rebuild);
    assert_eq!(c.tap("hsc:eday:15", NOW), Act::Rebuild);
    assert_eq!(c.tap("hsc:eday:1", NOW), Act::Rebuild);
    let d = &c.hsc_edit.as_ref().unwrap().draft;
    assert_eq!(d.days(), vec![1, 15], "sorted ascending like `[...selected].sort()`");
    assert_eq!(c.tap("hsc:eadj:previous-business-day", NOW), Act::Rebuild);
    assert!(c.hsc_edit.as_ref().unwrap().draft.adj_weekends(), "a payday business mode forces weekends");
    assert_eq!(c.tap("hsc:ewknd", NOW), Act::Rebuild);
    assert!(!c.hsc_edit.as_ref().unwrap().draft.adj_weekends());
    if let Some((id, _)) = c.cal_sched.as_ref().and_then(|s| s.holiday_layers.first().cloned()) {
        assert_eq!(c.tap(&format!("hsc:ehol:{id}"), NOW), Act::Rebuild);
        assert_eq!(c.hsc_edit.as_ref().unwrap().draft.adj_layers(), vec![id]);
    }
    assert_eq!(c.tap("hsc:esave", NOW), Act::Rebuild);
    c.settle(2_000); // FX57: the save answers on the console's request lane
    let seen = drain(&rx);
    let w: Vec<&Req> = seen.iter().filter(|r| r.method == "POST").collect();
    assert_eq!(w.len(), 1, "{:?}", seen.iter().map(Req::line).collect::<Vec<_>>());
    let sent: serde_json::Value = serde_json::from_str(&w[0].body).expect("json body");
    let new = &sent["schedules"]["paydays"].as_array().unwrap()[1];
    assert_eq!(new["kind"], serde_json::json!("monthly-dates"));
    assert_eq!(new["days"], serde_json::json!([1, 15]));
    assert_eq!(new["adjustment"]["mode"], serde_json::json!("previous-business-day"));
    assert_eq!(new["adjustment"]["weekends"], serde_json::json!(false));
}

/// `hscSave`'s POST is the token write `api()` always makes (`control-api.js:55-73`).
#[test]
fn the_schedules_write_is_a_token_post() {
    let (port, rx) = stub(vec![r#"{}"#]);
    dashgo_kiosk::data::calendars_api::post(port, Some("tok-hsc"), "/api/household-schedules", &format!("{}", r#"{"schedules":{"paydays":[],"pickups":[],"overrides":[]}}"#)).expect("write");
    let r = rx.recv().expect("one request");
    assert_eq!((r.method.as_str(), r.path.as_str()), ("POST", "/api/household-schedules"));
    assert_eq!(r.header("x-dashboard-token"), Some("tok-hsc"));
}

// ---- FX57: the Save is submitted, never awaited ------------------------------------------------

/// A stub that answers everything at once EXCEPT `POST /api/household-schedules`, which it holds for
/// [`HOLD_MS`] — the shape of a device whose save takes a moment.
fn stub_holding_the_save(answer: &'static str) -> (u16, Receiver<Req>) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let l = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = channel();
    thread::spawn(move || {
        for conn in l.incoming() {
            let Ok(mut s) = conn else { return };
            let req = read_req(&mut s);
            let _ = tx.send(req.clone());
            if req.method == "POST" && req.path == "/api/household-schedules" {
                thread::sleep(std::time::Duration::from_millis(400));
            }
            let body = if req.path.starts_with("/api/lock/status") {
                r#"{"enabled":false}"#.to_string()
            } else if req.path.starts_with("/api/household-schedules") {
                answer.to_string()
            } else {
                r#"{"calendars":[],"privateCalendars":{},"writeback":{},"trash":[]}"#.to_string()
            };
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(body.as_bytes());
            let _ = s.flush();
            let _ = Arc::new(AtomicBool::new(true)).swap(true, Ordering::Relaxed);
        }
    });
    (port, rx)
}

/// The editor keeps painting, with its draft and the old status line, while the save is out; the
/// ANSWER closes it and prints `Household schedule saved.` (`control-household-schedules.js:102-107`).
#[test]
fn a_held_save_keeps_the_editor_painted_and_its_answer_closes_it() {
    let body = schedules_json();
    let answer: &'static str = Box::leak(body.into_boxed_str());
    let (port, _rx) = stub_holding_the_save(answer);
    let mut c = open_console(port);
    assert_eq!(c.tap("hsc:rule:edit:trash:1", NOW), Act::Rebuild);
    let before = c.hsc_edit.as_ref().expect("the editor replaced the card").draft.clone();
    let msg_before = c.msg.clone();
    assert_eq!(c.tap("hsc:esave", NOW), Act::Rebuild);
    // BEFORE the answer: 1.5.26 awaits `hscSave` with the form still in the DOM, so the editor, its
    // draft and the status line are all still painted. A frame thread that waited on the POST would
    // reach this line with the form already gone.
    let ed = c.hsc_edit.as_ref().expect("the editor is still mounted while the save is out");
    assert_eq!(ed.draft.label(), before.label(), "the draft the user typed is untouched");
    assert_eq!(c.msg, msg_before, "no line is composed before the answer exists");
    c.settle(2_000);
    assert!(c.hsc_edit.is_none(), "the answer's `renderCtrlHouseholdSchedules()` drops the form");
    assert_eq!(c.msg, "Household schedule saved.");
    assert!(c.reload_calendars, "`loadCalendars()` (`:35`)");
}
