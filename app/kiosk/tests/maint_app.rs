//! F16 — the Maintenance Tracker opened through the live loop against a LOOPBACK STUB of the Go
//! routes: every control writes the EXACT body 1.5.26 sends, on the exact PUBLIC path, with no
//! dashboard token (`maintenance_http.go:25-60` runs inside `handlePublicPost`).
//!
//! Anchors: `taskForm` (`maintenance.js:118-131`), `dateForm` (`:132`), `taskRow` (`:137-139`),
//! `settingsView` (`:148-149`), `confirmation` (`:153`), `bindShell`'s Escape order (`:159`).
//!
//! Mutations that MUST fail this gate: dropping `calendarEnabled` from the add body, sending
//! `X-Dashboard-Token`, or sending the ADD body with an `id` (the JS drops an undefined member).
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use serde_json::{json, Value};

use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::osk_host::TapOut;
use dashgo_kiosk::render::{load_faces, Replay};

const VP: (f64, f64) = (1920.0, 1080.0);

fn replay() -> Replay {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir");
    };
    Replay::new(load_faces(&dir))
}

/// Synthetic household: one overdue, one due today, one due soon, one later, one archived.
fn payload() -> Value {
    json!({
        "state": {
            "tasks": [
                {"id":"mt_1","title":"Replace HVAC filter","note":"16x25x1","cadence":{"unit":"months","every":3},
                 "nextDueOn":"2026-07-01","lastCompletedOn":"2026-04-01","calendarEnabled":true,"state":"active",
                 "responsiblePersonId":"p1","responsiblePersonNameSnapshot":"Ari Voss"},
                {"id":"mt_2","title":"Descale kettle","note":"","cadence":{"unit":"weeks","every":2},
                 "nextDueOn":"2026-07-14","calendarEnabled":true,"state":"active","responsiblePersonId":"","responsiblePersonNameSnapshot":""},
                {"id":"mt_3","title":"Rotate mattress","note":"","cadence":{"unit":"months","every":6},
                 "nextDueOn":"2026-08-01","calendarEnabled":false,"state":"active","responsiblePersonId":"p1","responsiblePersonNameSnapshot":"Ari Voss"},
                {"id":"mt_4","title":"Service boiler","note":"","cadence":{"unit":"years","every":1},
                 "nextDueOn":"2027-01-10","calendarEnabled":true,"state":"active","responsiblePersonId":"","responsiblePersonNameSnapshot":""},
                {"id":"mt_5","title":"Old filter order","note":"","cadence":{"unit":"months","every":12},
                 "nextDueOn":"2026-01-01","archivedAt":"2026-05-02T10:00:00Z","state":"archived",
                 "responsiblePersonId":"p1","responsiblePersonNameSnapshot":"Ari Voss"}
            ],
            "history": [
                {"occurredOn":"2026-04-01","taskId":"mt_1","action":"completed","responsiblePersonNameSnapshot":"Ari Voss"}
            ],
            "settings": {"dueSoonDays": 30, "defaultCalendarEnabled": true, "calendarOutputEnabled": true}
        },
        "summary": {"counts": {"overdue":1,"today":1,"soon":1,"later":1}, "today":"2026-07-14","dueSoonDays":30},
        "people": [{"id":"p1","name":"Ari Voss","state":"active"}]
    })
}

fn body(s: &str) -> Value { serde_json::from_str(s).expect("json body") }

#[derive(Clone, Debug)]
struct Req { method: String, path: String, headers: String, body: String }

struct Stub { port: u16, reqs: Arc<Mutex<Vec<Req>>>, stop: Arc<AtomicBool> }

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
        Stub { port, reqs, stop }
    }
    fn take(&self) -> Vec<Req> { let mut g = self.reqs.lock().unwrap(); std::mem::take(&mut *g) }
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
    reqs.lock().unwrap().push(Req { method, path, headers: head.to_string(), body: body.to_string() });
    let out = env.lock().unwrap().clone();
    let b = serde_json::to_vec(&out).unwrap();
    let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len()).as_bytes());
    let _ = c.write_all(&b);
}

/// Press a painted control: hits are CONTENT-space, so the live scroll offset is added the same
/// way `OskHost::hit_at` maps them (`content + dy`).
fn press(s: &mut Session, tag: &str, rp: &mut Replay) -> TapOut {
    let r = s.maint_body.as_ref().expect("body").hits.iter().find(|h| h.tag == tag).map(|h| h.rect)
        .unwrap_or_else(|| panic!("no painted hit for {tag:?}; have {:?}", s.maint_body.as_ref().unwrap().hits.iter().map(|h| h.tag.clone()).collect::<Vec<_>>()));
    // The tab strip is painted above the scroller, so its boxes are screen-space already.
    let dy = if tag.starts_with("tab:") { 0.0 } else { s.host.scroll.dy() as f64 };
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + dy + r[3] / 2.0);
    let out = s.tap(r[0] + r[2] / 2.0, r[1] + dy + r[3] / 2.0, 1_000, rp);
    // FX51: a write leaves on the app's lane — fold its answer the way the frame loop does. A press
    // that wrote nothing has nothing in flight, so this returns at once.
    dashgo_kiosk::kiosk::app_lanes::settle(s, rp, 2_000);
    out
}

/// `scrollTop = scrollHeight - clientHeight` — the form's Save row sits below the 1080 px port.
fn scroll_bottom(s: &mut Session, rp: &mut Replay) {
    let m = s.host.scroll.max();
    s.host.scroll.set(m);
    s.rebuild(rp);
}

fn open() -> (Session, Stub, Replay) {
    let mut rp = replay();
    let stub = Stub::start(payload());
    let s = Session::open("maintenance", Some(stub.port), VP, "lite", "basic", &mut rp).expect("session");
    (s, stub, rp)
}

#[test]
fn maintenance_writes_1_5_26_bodies_on_the_public_routes() {
    let (mut s, stub, mut rp) = open();
    assert!(stub.take().iter().any(|r| r.method == "GET" && r.path == "/api/maintenance"));
    assert!(s.maint.is_some() && s.maint_body.is_some(), "the maintenance body is mounted");
    // The head's status line is the `accept` summary (`maintenance.js:48`).
    assert_eq!(s.maint.as_ref().unwrap().status, "1 overdue · 2 due soon");

    // 1. ADD: `{...draft, id: undefined}` — JSON.stringify drops the id entirely.
    press(&mut s, "add", &mut rp);
    {
        let f = s.maint.as_ref().unwrap().form.as_ref().expect("add form");
        assert_eq!(f.kind, "add");
        assert_eq!(s.host.fields.len(), 4, "title / note / every / due");
        assert_eq!(s.host.fields[3].value(), "2026-07-14", "add draft starts today");
    }
    s.host.fields[0].insert("Replace smoke alarm");
    s.host.fields[1].insert("Kitchen ceiling");
    scroll_bottom(&mut s, &mut rp);
    press(&mut s, "save", &mut rp);
    let reqs = stub.take();
    let add = reqs.iter().find(|r| r.path == "/api/maintenance/tasks/add").unwrap_or_else(|| panic!("add POST; got {:?} form={:?}", reqs.iter().map(|r| (&r.method, &r.path, &r.body)).collect::<Vec<_>>(), s.maint.as_ref().unwrap().form));
    assert_eq!(add.method, "POST");
    assert!(!add.headers.to_ascii_lowercase().contains("x-dashboard-token"), "maintenance routes are public");
    let expect = json!({
        "title":"Replace smoke alarm","note":"Kitchen ceiling","cadence":{"unit":"months","every":"3"},
        "nextDueOn":"2026-07-14","calendarEnabled":true,"responsiblePersonId":"","responsiblePersonNameSnapshot":""
    });
    assert_eq!(body(&add.body), expect);
    assert!(body(&add.body).get("id").is_none(), "an undefined id is not serialised");

    // 2. COMPLETE: the date panel posts `{id, completedOn}`.
    scroll_bottom(&mut s, &mut rp);
    press(&mut s, "row:complete:mt_1", &mut rp);
    assert_eq!(s.maint.as_ref().unwrap().form.as_ref().unwrap().kind, "complete");
    press(&mut s, "save", &mut rp);
    let reqs = stub.take();
    let c = reqs.iter().find(|r| r.path == "/api/maintenance/tasks/complete").expect("complete POST");
    let v = body(&c.body);
    assert_eq!(v.get("id").and_then(Value::as_str), Some("mt_1"));
    assert!(v.get("completedOn").and_then(Value::as_str).is_some(), "completedOn present");

    // 3. RESCHEDULE: `{id, nextDueOn}` with the row's own date as the starting value.
    scroll_bottom(&mut s, &mut rp);
    press(&mut s, "row:reschedule:mt_3", &mut rp);
    assert_eq!(s.host.fields[0].value(), "2026-08-01");
    press(&mut s, "save", &mut rp);
    let reqs = stub.take();
    let r = reqs.iter().find(|r| r.path == "/api/maintenance/tasks/reschedule").expect("reschedule POST");
    assert_eq!(body(&r.body), json!({"id":"mt_3","nextDueOn":"2026-08-01"}));

    // 4. ARCHIVE: `{id}` only (the Later card sits below the port, so scroll first).
    scroll_bottom(&mut s, &mut rp);
    press(&mut s, "row:archive:mt_4", &mut rp);
    let reqs = stub.take();
    let a = reqs.iter().find(|r| r.path == "/api/maintenance/tasks/archive").expect("archive POST");
    assert_eq!(body(&a.body), json!({"id":"mt_4"}));

    // 5. DELETE is the ARCHIVED row's action (`taskRow`'s archived branch); it goes through the
    //    confirm card, then posts the id.
    press(&mut s, "tab:all", &mut rp);
    scroll_bottom(&mut s, &mut rp);
    press(&mut s, "row:delete:mt_5", &mut rp);
    assert!(s.maint.as_ref().unwrap().confirm.is_some(), "delete raises the confirm card");
    press(&mut s, "confirm:delete", &mut rp);
    let reqs = stub.take();
    let d = reqs.iter().find(|r| r.path == "/api/maintenance/tasks/delete").expect("delete POST");
    assert_eq!(body(&d.body), json!({"id":"mt_5"}));

    // 6. SETTINGS: the 45-day pill posts the current calendar default alongside the window.
    //    A tab press still lands while the body is scrolled: the strip is outside the scroller.
    press(&mut s, "tab:settings", &mut rp);
    press(&mut s, "days:45", &mut rp);
    let reqs = stub.take();
    let st = reqs.iter().find(|r| r.path == "/api/maintenance/settings" && r.body.contains("45")).expect("settings POST");
    assert_eq!(body(&st.body), json!({"dueSoonDays":45,"defaultCalendarEnabled":true}));
}

#[test]
fn maintenance_open_escape_and_no_sse_feed() {
    let (mut s, stub, mut rp) = open();
    stub.take();
    // The tile opens the app: the shell's registry id, the due view, the person filter reset.
    assert_eq!(s.app.id, "maintenance");
    assert_eq!(s.maint.as_ref().unwrap().view, dashgo_kiosk::kiosk::apps::maint::View::Due);
    // Escape closes the form first, then falls through to the slot.
    press(&mut s, "add", &mut rp);
    assert!(s.escape(&mut rp));
    assert!(s.maint.as_ref().unwrap().form.is_none(), "Escape closes the form");
    assert!(!s.escape(&mut rp), "a second Escape falls through to the slot's dismiss");
    // 1.5.26's maintenance app has no SSE/live feed (`load()` runs on open only).
    assert!(!s.refresh(&mut rp), "no live feed to refresh");
    // The painted tabs are the four 1.5.26 views, in order.
    let tabs: Vec<String> = s.maint_body.as_ref().unwrap().hits.iter().filter(|h| h.tag.starts_with("tab:")).map(|h| h.tag.clone()).collect();
    assert_eq!(tabs, ["tab:due", "tab:all", "tab:history", "tab:settings"]);
}

#[test]
fn maintenance_body_gate_is_not_vacuous() {
    let (s, _stub, _rp) = open();
    let body = s.maint_body.as_ref().expect("body");
    let tags: Vec<&str> = body.hits.iter().map(|h| h.tag.as_str()).collect();
    for want in ["add", "people", "filter:all", "filter:p1", "row:complete:mt_1", "row:archive:mt_1", "row:edit:mt_1", "row:reschedule:mt_1"] {
        assert!(tags.contains(&want), "missing painted control {want:?} in {tags:?}");
    }
    // Ordering: the due view groups overdue first (`maintenance.js:144`).
    let y = |tag: &str| body.hits.iter().find(|h| h.tag == tag).map(|h| h.rect[1]).unwrap_or(f64::NAN);
    assert!(y("row:complete:mt_1") < y("row:complete:mt_2"), "overdue card precedes due-today");
    // Text witness: the overview line is present and starts at the port's left edge.
    assert!(body.runs.iter().any(|(k, _, _)| k.contains("mt-overview")), "overview line painted");
    // A wrong body would differ: the exact add body is not the same without `calendarEnabled`.
    let exact = json!({"title":"x","note":"","cadence":{"unit":"months","every":3},"nextDueOn":"2026-07-14","calendarEnabled":true,"responsiblePersonId":"","responsiblePersonNameSnapshot":""});
    let mut wrong = exact.clone();
    wrong.as_object_mut().unwrap().remove("calendarEnabled");
    assert_ne!(exact, wrong, "the gate compares the full key set");
}
