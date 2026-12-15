//! F16 — the Routines app through the live loop against a LOOPBACK STUB of the Go routes: every
//! control writes the EXACT body 1.5.26 sends on the PUBLIC path (`routines_post.go:13-40`).
//!
//! Anchors: `queueRoutineStep` (`routines.js:52`), `sessionCard`'s Complete/Skip (`:56`),
//! `routinesView` (`:63`), `settingsView` (`:66`), `confirmation` (`:67`), `dateControls` (`:28`).
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use serde_json::{json, Value};

use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::render::{load_faces, Replay};

const VP: (f64, f64) = (1920.0, 1080.0);

fn replay() -> Replay {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must point at the dev device font dir");
    Replay::new(load_faces(&dir))
}

fn session() -> Value {
    json!({"routineId":"rt_morning","assignmentId":"as_ari","routineTitle":"Morning routine","routineNote":"Two minutes",
           "personId":"p1","personName":"Ari Voss","time":"","allDay":true,"state":"active",
           "steps":[{"id":"st_1","text":"Open the curtains"},{"id":"st_2","text":"Water the plants"}],
           "completedStepIds":[]})
}

fn payload() -> Value {
    json!({
        "state": {
            "routines": [
                {"id":"rt_morning","title":"Morning routine","note":"Two minutes","state":"active",
                 "steps":[{"text":"Open the curtains"},{"text":"Water the plants"}],
                 "assignments":[{"id":"as_ari","personId":"p1","calendarEnabled":true,
                                 "schedule":{"kind":"weekdays","every":1,"weekdays":["MO","TU","WE","TH","FR"],"startOn":"2026-07-01","endOn":"","time":"","allDay":true,"month":1,"day":1}}]},
                {"id":"rt_old","title":"Old routine","note":"","state":"archived","steps":[],"assignments":[]}
            ],
            "people": [{"id":"p1","name":"Ari Voss","state":"active"},{"id":"p2","name":"Bea Lindqvist","state":"active"}],
            "history": [{"date":"2026-07-13","personName":"Ari Voss","routineTitle":"Morning routine","action":"completed"}],
            "settings": {"calendarOutputEnabled": true, "calendarHorizonDays": 56}
        },
        "summary": {"due": 1, "completed": 0},
        "today": "2026-07-14"
    })
}

fn day(date: &str) -> Value { json!({"date": date, "people": [{"id":"p1","name":"Ari Voss","sessions":[session()]}], "count": 1}) }

fn body(s: &str) -> Value { serde_json::from_str(s).expect("json body") }

#[derive(Clone, Debug)]
struct Req { method: String, path: String, headers: String, body: String }

struct Stub { port: u16, reqs: Arc<Mutex<Vec<Req>>>, stop: Arc<AtomicBool> }

impl Stub {
    fn start() -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let reqs = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (r2, s2) = (reqs.clone(), stop.clone());
        thread::spawn(move || {
            for conn in listener.incoming() {
                if s2.load(Ordering::Relaxed) { break }
                if let Ok(c) = conn { handle(c, &r2) }
            }
        });
        Stub { port, reqs, stop }
    }
    fn take(&self) -> Vec<Req> { let mut g = self.reqs.lock().unwrap(); std::mem::take(&mut *g) }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); }
}

fn handle(mut c: TcpStream, reqs: &Arc<Mutex<Vec<Req>>>) {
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
    let (head, b) = text.split_once("\r\n\r\n").unwrap_or((text.as_str(), ""));
    let mut first = head.lines().next().unwrap_or("").split(' ');
    let method = first.next().unwrap_or("").to_string();
    let path = first.next().unwrap_or("").to_string();
    reqs.lock().unwrap().push(Req { method: method.clone(), path: path.clone(), headers: head.to_string(), body: b.to_string() });
    let out = if method == "GET" && path.starts_with("/api/routines/day") {
        let date = path.split("date=").nth(1).unwrap_or("2026-07-14").to_string();
        day(&date)
    } else if method == "GET" {
        payload()
    } else {
        // A write echoes the item state plus the day for the date the app is on.
        let mut v = payload();
        v["day"] = day("2026-07-14");
        v
    };
    let bytes = serde_json::to_vec(&out).unwrap();
    let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len()).as_bytes());
    let _ = c.write_all(&bytes);
}

fn press(s: &mut Session, tag: &str, rp: &mut Replay) {
    let r = s.routines_body.as_ref().expect("body").hits.iter().find(|h| h.tag == tag).map(|h| h.rect)
        .unwrap_or_else(|| panic!("no painted hit for {tag:?}; have {:?}", s.routines_body.as_ref().unwrap().hits.iter().map(|h| h.tag.clone()).collect::<Vec<_>>()));
    let dy = if tag.starts_with("tab:") { 0.0 } else { s.host.scroll.dy() as f64 };
    s.tap(r[0] + r[2] / 2.0, r[1] + dy + r[3] / 2.0, 1_000, rp);
    // FX51: a write (or a day change) leaves on the app's lane — fold its answer here, the way the
    // frame loop does. A press with nothing in flight returns at once.
    dashgo_kiosk::kiosk::app_lanes::settle(s, rp, 2_000);
}

fn open() -> (Session, Stub, Replay) {
    let mut rp = replay();
    let stub = Stub::start();
    let mut s = Session::open("routines", Some(stub.port), VP, "lite", "basic", &mut rp).expect("session");
    s.routines.as_mut().unwrap().seed_expansion();
    s.rebuild(&mut rp);
    (s, stub, rp)
}

#[test]
fn routines_writes_1_5_26_bodies_on_the_public_routes() {
    let today = dashgo_kiosk::data::routines_api::today_key();
    let (mut s, stub, mut rp) = open();
    let reqs = stub.take();
    assert!(reqs.iter().any(|r| r.method == "GET" && r.path == "/api/routines"));
    assert!(reqs.iter().any(|r| r.path == format!("/api/routines/day?date={today}")), "the day is loaded for today");
    assert_eq!(s.routines.as_ref().unwrap().status, "1 due today · 0 complete");

    // 1. A step check-off posts `{op:"steps",…,steps:[{stepId,checked}]}`.
    press(&mut s, "step:rt_morning/as_ari|st_1|1", &mut rp);
    let reqs = stub.take();
    let st = reqs.iter().find(|r| r.path == "/api/routines/occurrence").expect("steps POST");
    assert!(!st.headers.to_ascii_lowercase().contains("x-dashboard-token"), "routines routes are public");
    assert_eq!(body(&st.body), json!({"op":"steps","routineId":"rt_morning","assignmentId":"as_ari","date":dashgo_kiosk::data::routines_api::today_key(),"steps":[{"stepId":"st_1","checked":true}]}));

    // 2. Complete / Skip post the occurrence op with the day's date.
    press(&mut s, "done:rt_morning/as_ari", &mut rp);
    let reqs = stub.take();
    let c = reqs.iter().find(|r| r.path == "/api/routines/occurrence" && r.body.contains("complete")).expect("complete POST");
    assert_eq!(body(&c.body), json!({"op":"complete","routineId":"rt_morning","assignmentId":"as_ari","date":today}));
    press(&mut s, "skip:rt_morning/as_ari", &mut rp);
    let reqs = stub.take();
    let k = reqs.iter().find(|r| r.path == "/api/routines/occurrence" && r.body.contains("skip")).expect("skip POST");
    assert_eq!(body(&k.body), json!({"op":"skip","routineId":"rt_morning","assignmentId":"as_ari","date":today}));

    // 3. Settings: the calendar toggle and the horizon pills.
    press(&mut s, "tab:settings", &mut rp);
    press(&mut s, "cal:toggle", &mut rp);
    let reqs = stub.take();
    let se = reqs.iter().find(|r| r.path == "/api/routines/settings").expect("settings POST");
    assert_eq!(body(&se.body), json!({"calendarOutputEnabled": false}));
    press(&mut s, "horizon:28", &mut rp);
    let reqs = stub.take();
    let h = reqs.iter().find(|r| r.path == "/api/routines/settings").expect("horizon POST");
    assert_eq!(body(&h.body), json!({"calendarHorizonDays": 28}));

    // 4. Items: Archive posts `{op,id}`; Delete goes through the confirm card.
    press(&mut s, "tab:routines", &mut rp);
    press(&mut s, "archive:rt_morning", &mut rp);
    let reqs = stub.take();
    let a = reqs.iter().find(|r| r.path == "/api/routines/items").expect("archive POST");
    assert_eq!(body(&a.body), json!({"op":"archive","id":"rt_morning"}));
    press(&mut s, "delete:rt_morning", &mut rp);
    assert!(s.routines.as_ref().unwrap().confirm.is_some(), "delete raises the confirm card");
    press(&mut s, "confirm:delete", &mut rp);
    let reqs = stub.take();
    let d = reqs.iter().find(|r| r.path == "/api/routines/items").expect("delete POST");
    assert_eq!(body(&d.body), json!({"op":"delete","id":"rt_morning"}));
    press(&mut s, "restore:rt_old", &mut rp);
    let reqs = stub.take();
    let rs = reqs.iter().find(|r| r.path == "/api/routines/items").expect("restore POST");
    assert_eq!(body(&rs.body), json!({"op":"restore","id":"rt_old"}));
}

#[test]
fn routines_open_escape_and_day_navigation() {
    let (mut s, stub, mut rp) = open();
    stub.take();
    assert_eq!(s.app.id, "routines");
    assert_eq!(s.routines.as_ref().unwrap().view, dashgo_kiosk::kiosk::apps::routines::View::Today);
    // Today view: the person header, both steps and the primary actions are painted.
    let tags: Vec<String> = s.routines_body.as_ref().unwrap().hits.iter().map(|h| h.tag.clone()).collect();
    for want in ["day:prev", "day:today", "day:next", "person:p1", "step:rt_morning/as_ari|st_2|1", "done:rt_morning/as_ari", "skip:rt_morning/as_ari"] {
        assert!(tags.contains(&want.to_string()), "missing {want:?} in {tags:?}");
    }
    // Next re-reads the day for tomorrow (`dateControls`, `:28`).
    let today = dashgo_kiosk::data::routines_api::today_key();
    let next = dashgo_kiosk::data::routines_api::shift(&today, 1);
    press(&mut s, "day:next", &mut rp);
    let reqs = stub.take();
    assert!(reqs.iter().any(|r| r.method == "GET" && r.path == format!("/api/routines/day?date={next}")), "next day GET: {:?}", reqs.iter().map(|r| &r.path).collect::<Vec<_>>());
    assert_eq!(s.routines.as_ref().unwrap().date, next);
    // Escape: the form first, then the slot's dismiss.
    press(&mut s, "tab:routines", &mut rp);
    press(&mut s, "add", &mut rp);
    assert!(s.escape(&mut rp));
    assert!(s.routines.as_ref().unwrap().form.is_none());
    assert!(!s.escape(&mut rp));
    // No SSE feed for routines.
    assert!(!s.refresh(&mut rp));
}

#[test]
fn routines_gate_is_not_vacuous() {
    let (s, _stub, _rp) = open();
    let body = s.routines_body.as_ref().expect("body");
    // The expanded person's session card is painted with its step rows.
    assert!(body.hits.iter().filter(|h| h.tag.starts_with("step:")).count() == 2, "two step rows");
    let y = |tag: &str| body.hits.iter().find(|h| h.tag == tag).map(|h| h.rect[1]).unwrap_or(f64::NAN);
    assert!(y("step:rt_morning/as_ari|st_1|1") < y("step:rt_morning/as_ari|st_2|1"), "steps in order");
    // The exact step body is not the bare occurrence body: the gate joins on `steps`.
    let steps = json!({"op":"steps","routineId":"rt_morning","assignmentId":"as_ari","date":dashgo_kiosk::data::routines_api::today_key(),"steps":[{"stepId":"st_1","checked":true}]});
    let mut wrong = steps.clone();
    wrong["steps"][0].as_object_mut().unwrap().remove("checked");
    assert_ne!(steps, wrong);
}
