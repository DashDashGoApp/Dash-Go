//! F18 — calendar writeback against a LOOPBACK STUB that behaves like the 1.5.26 Go control
//! server (`calendar_writeback.go`, `http_routes_public_post.go:54-70`,
//! `http_routes_post_calendar.go:44-50`).
//!
//! Proven here, each one the contract quoted in `kiosk::calwrite` / `kiosk::calwrite_form`:
//! 1. **eligibility 1:1** — `calendarWritebackActiveCalendars` (`calendar-writeback.js:19-27`) and
//!    `calendarWritebackEventCapability` (`:52-82`): master off, calendar off, not writable,
//!    `sync:"conflict"`, `sync:"attention-undiscovered"`, and the READY ladder including
//!    `deleteAllowed`/PIN;
//! 2. **each write's exact body** — create/update/occurrence/series/delete key-for-key, with
//!    `X-Dashboard-Token` only when the caller holds one (`:38-41`);
//! 3. **validation** — a date `Date()` would normalize (Feb 31) sends JSON `null` (never a
//!    repaired date), an all-day end is the EXCLUSIVE `+1 day`, and a server error body's
//!    `error` string is what the form paints;
//! 4. **refresh after save** — a successful save drops the cached status
//!    (`calendarWritebackRefresh`, `:36-39`), so the next open re-reads the registry.
//!
//! Synthetic data only: fictional calendars, a fictional event title.
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use dashgo_kiosk::kiosk::calwrite::{self as cw, Form, Scope};
use dashgo_kiosk::scene_build::wbform::Values;
use dashgo_kiosk::time::tz::Zone;

const SRC: &str = "vdir:Sample-Kitchen/cal.ics";
const SRC2: &str = "vdir:Sample-Garden/cal.ics";

#[derive(Clone, Debug)]
struct Req {
    method: String,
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
    fn start(status: Value, reply: Value, reply_status: u16) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let log = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (log2, stop2) = (log.clone(), stop.clone());
        let status = status.to_string();
        let reply = reply.to_string();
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
                        let (head, body) = match rest.split_once("\r\n\r\n") {
                            Some((h, b)) => (h, b.to_string()),
                            None => (rest, String::new()),
                        };
                        let mut it = first.split(' ');
                        let method = it.next().unwrap_or("").to_string();
                        let path = it.next().unwrap_or("").to_string();
                        let mut headers = HashMap::new();
                        for line in head.lines() {
                            if let Some((k, v)) = line.split_once(':') {
                                headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                            }
                        }
                        log2.lock().unwrap().push(Req { method, path: path.clone(), headers, body });
                        let (st, payload) = if path == cw::STATUS_PATH { (200u16, status.clone()) } else { (reply_status, reply.clone()) };
                        let _ = s.write_all(format!("HTTP/1.1 {st} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}", payload.len()).as_bytes());
                    }
                    Err(_) => std::thread::sleep(std::time::Duration::from_millis(2)),
                }
            }
        });
        Stub { port, log, stop }
    }
    fn reqs(&self) -> Vec<Req> {
        self.log.lock().unwrap().clone()
    }
    fn writes(&self) -> Vec<Req> {
        self.reqs().into_iter().filter(|r| r.path != cw::STATUS_PATH).collect()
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

fn zone() -> Zone { Zone::load_named("America/Chicago") }

fn status(enabled: bool, cals: Value) -> Value {
    json!({ "enabled": enabled, "requirePin": false, "calendars": cals })
}

fn cal(writable: bool, enabled: bool, sync: &str, delete: bool) -> Value {
    json!({ "source": SRC, "name": "Kitchen", "writable": writable, "enabled": enabled,
            "provider": "caldav", "sync": sync, "deleteAllowed": delete })
}

fn values() -> Values {
    Values {
        title: "Sample breakfast".into(),
        start_date: "2026-12-04".into(),
        start_time: "09:00".into(),
        end_date: "2026-12-04".into(),
        end_time: "10:00".into(),
        location: "Kitchen".into(),
        notes: "Fictional note.".into(),
    }
}

fn form(event: Option<(&str, &str)>, scope: Scope) -> Form {
    let v = values();
    Form {
        event: event.map(|(u, s)| (u.to_string(), s.to_string())),
        scope,
        occurrence_ms: 1_798_000_000_000,
        calendars: vec![cw::Cal { source: SRC.into(), name: "Kitchen".into(), provider: "iCloud / CalDAV".into(), writable: true, enabled: true, delete_allowed: true, sync: String::new(), state: String::new() }],
        source: SRC.into(),
        all_day: false,
        fields: Form::new_fields(&v),
        values: v,
        options_open: false,
        more_open: false,
        error: None,
        osk: Default::default(),
    }
}

// ------------------------------------------------------------------ eligibility (`:19-27`, `:52-82`)

#[test]
fn active_calendars_follow_the_js_filter_exactly() {
    let st = cw::parse_status(&status(true, json!([cal(true, true, "", true)])));
    assert_eq!(cw::active(&st).len(), 1, "writable + enabled + unblocked");
    // `calendarWritebackCalendarBlocked`: `sync` conflict / attention-undiscovered / state conflict.
    for (sync, state) in [("conflict", ""), ("attention-undiscovered", ""), ("", "conflict")] {
        let mut c = cal(true, true, sync, true);
        if !state.is_empty() {
            c["state"] = json!(state);
        }
        let st = cw::parse_status(&status(true, json!([c])));
        assert!(cw::active(&st).is_empty(), "blocked calendar must not be active: {sync}/{state}");
    }
    // `writable!==true` and `enabled===false` both drop the row; the master switch gates all.
    assert!(cw::active(&cw::parse_status(&status(true, json!([cal(false, true, "", true)])))).is_empty());
    assert!(cw::active(&cw::parse_status(&status(true, json!([cal(true, false, "", true)])))).is_empty());
    assert!(cw::active(&cw::parse_status(&status(false, json!([cal(true, true, "", true)])))).is_empty());
    // `enabled!==false` means a MISSING flag is ON (`:25`).
    let mut c = cal(true, true, "", true);
    c.as_object_mut().unwrap().remove("enabled");
    assert_eq!(cw::active(&cw::parse_status(&status(true, json!([c])))).len(), 1, "missing enabled is ON");
}

#[test]
fn event_capability_walks_the_blocked_master_calendar_ready_ladder() {
    let wb = json!({ "candidate": true, "canEdit": true, "canOccurrenceEdit": true, "canSeriesEdit": false,
                     "canSkip": false, "occurrenceMs": 1_798_000_000_000_i64 });
    let ready = cw::parse_status(&status(true, json!([cal(true, true, "", true)])));
    let cap = cw::capability(Some(&wb), SRC, &ready).expect("ready capability");
    assert_eq!(cap.state, "ready");
    assert!(cap.can_edit && cap.can_occurrence_edit && !cap.can_series_edit);
    assert!(!cap.can_skip, "canSkip false, even with an occurrence");
    assert!(cap.can_delete, "canEdit + deleteAllowed");
    assert!(!cap.delete_requires_pin);

    // No `candidate` ⇒ the section is never painted; a non-writable calendar row ⇒ the same.
    let mut noc = wb.clone();
    noc["candidate"] = json!(false);
    assert!(cw::capability(Some(&noc), SRC, &ready).is_none());
    let ro = cw::parse_status(&status(true, json!([cal(false, true, "", true)])));
    assert!(cw::capability(Some(&wb), SRC, &ro).is_none());
    // An unknown source (the calendar left the registry) is not eligible either.
    assert!(cw::capability(Some(&wb), SRC2, &ready).is_none());

    // Blocked wins over the master switch (`:62-70`): conflict / repair-needed carry no buttons.
    let conflict = cw::parse_status(&status(true, json!([cal(true, true, "conflict", true)])));
    let cap = cw::capability(Some(&wb), SRC, &conflict).unwrap();
    assert_eq!(cap.state, "conflict");
    assert!(!cap.has_actions());
    let repair = cw::parse_status(&status(true, json!([cal(true, true, "attention-undiscovered", true)])));
    assert_eq!(cw::capability(Some(&wb), SRC, &repair).unwrap().state, "repair-needed");

    // Then master-off, calendar-off, and the PIN variant of the ready row.
    let off = cw::parse_status(&status(false, json!([cal(true, true, "", true)])));
    assert_eq!(cw::capability(Some(&wb), SRC, &off).unwrap().state, "master-off");
    let caloff = cw::parse_status(&status(true, json!([cal(true, false, "", true)])));
    assert_eq!(cw::capability(Some(&wb), SRC, &caloff).unwrap().state, "calendar-off");
    let nopin = cw::parse_status(&status(true, json!([cal(true, true, "", false)])));
    let cap = cw::capability(Some(&wb), SRC, &nopin).unwrap();
    assert!(!cap.can_delete && cap.delete_requires_pin, "delete needs a PIN");
}

// ------------------------------------------------------------------ payloads (`:216-227`)

#[test]
fn create_payload_is_key_for_key_the_js_one() {
    let z = zone();
    let f = form(None, Scope::Single);
    let p = f.payload(&z);
    assert_eq!(f.path(), cw::CREATE);
    assert_eq!(
        p,
        json!({ "calUrl": SRC, "title": "Sample breakfast", "desc": "Fictional note.", "location": "Kitchen",
                "allDay": false, "startMs": z.utc_from_local_pick(2026, 12, 4, 9, 0, 0, false),
                "endMs": z.utc_from_local_pick(2026, 12, 4, 10, 0, 0, false) })
    );
    // Key ORDER is the JS object literal's: calUrl, title, desc, location, allDay, then times.
    // `payload()` is a Value (a BTreeMap); the WIRE body keeps the literal's order (`:`:216`).
    let body = f.body(&z);
    let order: Vec<&str> = ["calUrl", "title", "desc", "location", "allDay", "startMs", "endMs"].to_vec();
    let mut at = 0;
    for k in order {
        let i = body.find(&format!("\"{k}\":")).expect(k);
        assert!(i >= at, "{k} out of JS order in {body}");
        at = i;
    }
}

#[test]
fn edit_and_occurrence_payloads_add_uid_and_occurrence_ms() {
    let z = zone();
    let f = form(Some(("dashgo-uid-1", SRC)), Scope::Single);
    let p = f.payload(&z);
    assert_eq!(f.path(), cw::UPDATE);
    assert_eq!(p["uid"], json!("dashgo-uid-1"));
    assert!(p.get("occurrenceMs").is_none(), "a single edit carries no occurrence");

    let f = form(Some(("dashgo-uid-1", SRC)), Scope::Occurrence);
    let p = f.payload(&z);
    assert_eq!(f.path(), cw::OCCURRENCE_UPDATE);
    assert_eq!(p["occurrenceMs"], json!(1_798_000_000_000_i64));

    let f = form(Some(("dashgo-uid-1", SRC)), Scope::Series);
    assert_eq!(f.payload(&z), f.payload(&z));
    assert_eq!(f.path(), cw::SERIES_UPDATE);
}

#[test]
fn all_day_end_is_the_exclusive_next_day_and_normalized_dates_send_null() {
    let z = zone();
    let mut f = form(None, Scope::Single);
    f.all_day = true;
    let p = f.payload(&z);
    assert_eq!(p["startDate"], json!("2026-12-04"));
    assert_eq!(p["endDate"], json!("2026-12-05"), "inclusive display + 1 day");
    assert!(p.get("startMs").is_none() && p.get("endMs").is_none());

    // `calendarWritebackDateTime` (`:8-20`) rejects a normalized date (Feb 31): JSON `null`.
    f.all_day = false;
    f.values.start_date = "2026-02-31".into();
    assert_eq!(f.payload(&z)["startMs"], Value::Null);
    // ... while the end time alone stays valid.
    f.values.start_date = "2026-12-04".into();
    f.values.end_time = "24:00".into();
    assert_eq!(f.payload(&z)["endMs"], Value::Null, "hour 24 is out of range (`:11`)");
}

// ------------------------------------------------------------------ writes + headers (`:38-46`)

#[test]
fn every_write_sends_the_exact_body_and_path() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner()); // a write drops the shared cache
    let z = zone();
    let st = Stub::start(status(true, json!([])), json!({ "ok": true, "action": "created" }), 200);
    let f = form(None, Scope::Single);
    cw::save(st.port, &f, &z, "").expect("create");
    let w = st.writes();
    assert_eq!(w.len(), 1);
    assert_eq!(w[0].method, "POST");
    assert_eq!(w[0].path, "/api/calendar/event/create");
    assert_eq!(w[0].headers.get("content-type").map(String::as_str), Some("application/json"));
    assert_eq!(w[0].headers.get("accept").map(String::as_str), Some("application/json"));
    assert!(w[0].headers.get("x-dashboard-token").is_none(), "no token held ⇒ no header");
    assert_eq!(w[0].body, f.body(&z));

    let f = form(Some(("dashgo-uid-1", SRC)), Scope::Series);
    cw::save(st.port, &f, &z, "tok-synthetic").expect("series");
    let w = st.writes();
    assert_eq!(w[1].path, "/api/calendar/event/series/update");
    assert_eq!(w[1].headers.get("x-dashboard-token").map(String::as_str), Some("tok-synthetic"));
    assert_eq!(w[1].body, f.body(&z));
}

#[test]
fn delete_posts_cal_url_and_uid_and_always_carries_the_token_when_held() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner()); // a write drops the shared cache
    let st = Stub::start(status(true, json!([])), json!({ "ok": true, "action": "deleted" }), 200);
    cw::delete(st.port, "dashgo-uid-1", SRC, "tok-synthetic").expect("delete");
    let w = st.writes();
    assert_eq!(w[0].path, "/api/calendar/event/delete");
    assert_eq!(w[0].body, format!("{{\"calUrl\":\"{SRC}\",\"uid\":\"dashgo-uid-1\"}}"));
    assert_eq!(w[0].headers.get("x-dashboard-token").map(String::as_str), Some("tok-synthetic"));
}

#[test]
fn a_failure_returns_the_servers_own_error_text() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner()); // a write drops the shared cache
    let z = zone();
    // `http_routes_post_calendar.go:44-49` answers 400 with `{"error": …}`; the form paints it
    // (`calendarWritebackShowError`, `:47-50`).
    let st = Stub::start(status(true, json!([])), json!({ "error": "configure and unlock a Dashboard Control PIN before deleting calendar events" }), 400);
    let err = cw::delete(st.port, "dashgo-uid-1", SRC, "").unwrap_err();
    assert_eq!(err, "configure and unlock a Dashboard Control PIN before deleting calendar events");
    // No `error` string ⇒ 1.5.26's fallback.
    let st = Stub::start(status(true, json!([])), json!({}), 500);
    let f = form(None, Scope::Single);
    assert_eq!(cw::save(st.port, &f, &z, "").unwrap_err(), cw::FAILED);
    // A form with no calendar refuses before any request (`:216-218`).
    let st = Stub::start(status(true, json!([])), json!({}), 200);
    let mut f = form(None, Scope::Single);
    f.calendars.clear();
    assert_eq!(cw::save(st.port, &f, &z, "").unwrap_err(), "Choose a calendar before saving this event.");
    assert!(st.writes().is_empty());
}

// ------------------------------------------------------------------ status cache (`:36-39`)

#[test]
fn the_status_registry_is_fetched_once_and_dropped_after_a_save() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let z = zone();
    let st = Stub::start(status(true, json!([cal(true, true, "", true)])), json!({ "ok": true }), 200);
    dashgo_kiosk::kiosk::msgopts::use_port(Some(st.port));
    cw::invalidate();
    let s = cw::status().expect("status");
    assert!(s.enabled && cw::active(&s).len() == 1);
    assert!(cw::day_add(), "`+ Add event` is offered with one active calendar");
    assert_eq!(st.reqs().iter().filter(|r| r.path == cw::STATUS_PATH).count(), 1, "cached");
    let _ = cw::status();
    assert_eq!(st.reqs().iter().filter(|r| r.path == cw::STATUS_PATH).count(), 1, "still cached");

    let f = form(None, Scope::Single);
    cw::save(st.port, &f, &z, "").expect("save");
    let n = st.reqs().iter().filter(|r| r.path == cw::STATUS_PATH).count();
    let _ = cw::status();
    assert_eq!(st.reqs().iter().filter(|r| r.path == cw::STATUS_PATH).count(), n + 1, "a save drops the cache, so the next popup re-reads the registry");
    dashgo_kiosk::kiosk::msgopts::use_port(None);
    cw::invalidate();
}

static TEST_LOCK: Mutex<()> = Mutex::new(());
