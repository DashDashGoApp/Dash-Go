//! FX60-3 — the APP BODY census: every hit target a launcher app's body PAINTS is pressed, and each
//! press must do something observable (a request reached the loopback stub, the app rebuilt, or the
//! shell closed) — or be listed as inert with its 1.5.26 citation.
//!
//! The bank is enumerated from the PAINT (`Session`'s body hits), so a new button in a body builder
//! fails this census until it is listed in that app's `EXPECTED` set.
use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use dashgo_kiosk::kiosk::app_lanes;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::osk_host::TapOut;
use dashgo_kiosk::render::{load_faces, Replay};
use serde_json::{json, Value};

const VP: (f64, f64) = (1920.0, 1080.0);

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn jsonf(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }
fn replay() -> Option<Replay> { let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?; Some(Replay::new(load_faces(&dir))) }

// ---- the loopback stub -------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Req { method: String, path: String }

struct Stub {
    port: u16,
    reqs: Arc<Mutex<Vec<Req>>>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    fn start(answers: Vec<(&'static str, Value)>) -> Stub {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = l.local_addr().unwrap().port();
        let reqs = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (r, s, a) = (reqs.clone(), stop.clone(), Arc::new(answers));
        thread::spawn(move || {
            for conn in l.incoming() {
                if s.load(Ordering::Relaxed) { break }
                if let Ok(c) = conn { handle(c, &r, &a) }
            }
        });
        Stub { port, reqs, stop }
    }
    fn take(&self) -> Vec<Req> { std::mem::take(&mut *self.reqs.lock().unwrap()) }
    fn count(&self) -> usize { self.reqs.lock().unwrap().len() }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); }
}

fn handle(mut c: TcpStream, reqs: &Arc<Mutex<Vec<Req>>>, answers: &Arc<Vec<(&'static str, Value)>>) {
    let mut buf = vec![0u8; 131072];
    let mut n = 0;
    loop {
        let k = c.read(&mut buf[n..]).unwrap_or(0);
        if k == 0 { break }
        n += k;
        if buf[..n].windows(4).any(|w| w == b"\r\n\r\n") { break }
    }
    let text = String::from_utf8_lossy(&buf[..n]).to_string();
    let head = text.split("\r\n\r\n").next().unwrap_or("").to_string();
    let mut it = head.lines().next().unwrap_or("").split(' ');
    let method = it.next().unwrap_or("").to_string();
    let path = it.next().unwrap_or("").to_string();
    reqs.lock().unwrap().push(Req { method: method.clone(), path: path.clone() });
    let base = path.split('?').next().unwrap_or("");
    let body = answers.iter().find(|(p, _)| {
        if let Some(prefix) = p.strip_suffix('*') { base.starts_with(prefix) } else { *p == base }
    }).map(|(_, v)| v.clone()).unwrap_or_else(|| json!({}));
    let b = serde_json::to_vec(&body).unwrap();
    let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len()).as_bytes());
    let _ = c.write_all(&b);
}

// ---- the bank ------------------------------------------------------------------------------------

/// One painted hit target: its tag, its CONTENT-space box and the scroll offset that maps it to the
/// screen (the tab strips are painted outside the scroller, so they carry 0).
fn bank(s: &Session) -> Vec<(String, [f64; 4], f64)> {
    let dy = s.host.scroll.dy() as f64;
    let strip = |t: &str| t.starts_with("tab:");
    if let Some(b) = &s.maint_body {
        return b.hits.iter().map(|h| (h.tag.clone(), h.rect, if strip(&h.tag) { 0.0 } else { dy })).collect();
    }
    if let Some(b) = &s.routines_body {
        return b.hits.iter().map(|h| (h.tag.clone(), h.rect, if strip(&h.tag) { 0.0 } else { dy })).collect();
    }
    if let Some(b) = &s.family_body {
        return b.hits.iter().map(|h| (h.tag.clone(), h.rect, dy)).collect();
    }
    if let Some(b) = &s.wheel_body {
        // The wheel's own tags are (tag, rect); its tab strip is screen-space like the others.
        return b.hits.iter().map(|(t, r)| (t.clone(), *r, if strip(t) { 0.0 } else { dy })).collect();
    }
    s.host.hits.iter().map(|h| (h.tag.clone(), h.rect, dy)).collect()
}

/// Press one painted tag (fresh rect read off the CURRENT paint) and report what happened.
fn press(s: &mut Session, tag: &str, rp: &mut Replay) -> (TapOut, bool, usize) {
    let (r, dy) = bank(s).into_iter().find(|(t, _, _)| t == tag).map(|(_, r, dy)| (r, dy))
        .unwrap_or_else(|| panic!("no painted hit for {tag:?}; have {:?}", bank(s).into_iter().map(|(t, _, _)| t).collect::<Vec<_>>()));
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + dy + r[3] / 2.0);
    let builds = s.builds;
    let out = s.tap(x, y, 1_000, rp);
    // A write leaves on the app's lane; fold its answer the way the frame loop does.
    app_lanes::settle(s, rp, 2_000);
    (out, s.builds != builds, s.builds as usize)
}

/// Press every painted target of `app`, then (optionally) the targets of the state `prelude` leads
/// to. Each press starts from a FRESH session so one control's effect cannot hide another's.
/// Is `tag` covered by `set`? An entry ending in `:` is a FAMILY prefix (`tool:pen`, `color:#abc`).
fn covered(set: &[&str], tag: &str) -> bool {
    set.iter().any(|e| *e == tag || (e.ends_with(':') && tag.starts_with(e)))
}

fn census(app: &str, answers: Vec<(&'static str, Value)>, expected: &[&str], prelude: &[&str], prelude_expected: &[&str], inert: &[(&str, &str)]) {
    let Some(mut rp) = replay() else { return };
    let stub = Stub::start(answers);
    let port = Some(stub.port);
    // 1. The default bank: every tag it paints is declared and every one is pressed.
    let mut s = Session::open(app, port, VP, "lite", "basic", &mut rp).unwrap_or_else(|| panic!("{app} opens"));
    let tags: BTreeSet<String> = bank(&s).into_iter().map(|(t, _, _)| t).collect();
    eprintln!("BANK {app}: {:?}", tags);
    let unknown: Vec<&String> = tags.iter().filter(|t| !covered(expected, t)).collect();
    assert!(unknown.is_empty(), "{app}: painted targets with no census row: {unknown:?}");
    for tag in tags.clone() {
        let mut s = Session::open(app, port, VP, "lite", "basic", &mut rp).unwrap_or_else(|| panic!("{app} opens"));
        let before = stub.count();
        let (out, rebuilt, _) = press(&mut s, &tag, &mut rp);
        let wrote = stub.count() > before;
        let closed = matches!(out, TapOut::Outside);
        let why = inert.iter().find(|(k, _)| tag.starts_with(k));
        match why {
            Some((_, js)) => assert!(!wrote, "{app}: `{tag}` is listed inert but wrote ({js})"),
            None => assert!(rebuilt || wrote || closed, "{app}: `{tag}` is DEAD — no rebuild, no request, no close"),
        }
    }
    // 2. The state a prelude opens (a form/tab/confirm): its own targets must be declared too.
    if !prelude_expected.is_empty() {
        let mut s = Session::open(app, port, VP, "lite", "basic", &mut rp).unwrap_or_else(|| panic!("{app} opens"));
        for p in prelude { let _ = press(&mut s, p, &mut rp); }
        let st: BTreeSet<String> = bank(&s).into_iter().map(|(t, _, _)| t).collect();
        eprintln!("BANK {app} [{prelude:?}]: {st:?}");
        let unknown: Vec<&String> = st.iter().filter(|t| !covered(expected, t) && !covered(prelude_expected, t)).collect();
        assert!(unknown.is_empty(), "{app}: targets in the {:?} state have no census row: {unknown:?}", prelude);
        for tag in st {
            if prelude.contains(&tag.as_str()) { continue; }
            let mut s = Session::open(app, port, VP, "lite", "basic", &mut rp).unwrap_or_else(|| panic!("{app} opens"));
            for p in prelude { let _ = press(&mut s, p, &mut rp); }
            let before = stub.count();
            let (out, rebuilt, _) = press(&mut s, &tag, &mut rp);
            let wrote = stub.count() > before;
            let why = inert.iter().find(|(k, _)| tag.starts_with(k));
            match why {
                Some((_, js)) => assert!(!wrote, "{app}: `{tag}` is listed inert but wrote ({js})"),
                None => assert!(rebuilt || wrote || matches!(out, TapOut::Outside), "{app} [{:?}]: `{tag}` is DEAD", prelude),
            }
        }
    }
}

// ---- per app ------------------------------------------------------------------------------------

fn lists_answers() -> Vec<(&'static str, Value)> {
    vec![
        ("/api/todo/status", json!({ "map": { "todo": "local-todo", "grocery": "local-grocery" },
            "lists": [{ "id": "local-todo", "displayName": "To Do", "origin": "local" },
                      { "id": "local-grocery", "displayName": "Grocery", "origin": "local" }],
            "syncActive": false, "people": [{ "id": "p1", "name": "Ari Voss" }] })),
        ("/api/todo/lists/local-todo/tasks*", json!({ "listId": "local-todo", "displayName": "To Do", "lastError": "",
            "tasks": [{ "id": "t1", "title": "Water the ferns", "status": "notStarted" },
                      { "id": "t2", "title": "Sort the mail", "status": "completed" }] })),
        ("/api/todo/lists/local-grocery/tasks*", json!({ "listId": "local-grocery", "displayName": "Grocery", "lastError": "",
            "tasks": [{ "id": "g1", "title": "Oat milk", "status": "notStarted" }] })),
    ]
}

#[test]
fn the_lists_app_every_painted_target_acts() {
    // `lists-body.js:323` (+ Add), `:331` (Show completed / Hide completed), `:259` (Manage);
    // the rows' own controls are `lists_row.js:97,122-125,156` (check / person chip / edit / remove
    // / the row itself) and only paint while a row is expanded.
    census("todo", lists_answers(), &["add", "toggle", "manage"], &[], &[], &[]);
}

#[test]
fn the_grocery_app_every_painted_target_acts() {
    // `lists_grocery.js:73,118-119` (Manage / Add / Done) over the shared list body.
    census("grocery", lists_answers(), &["add", "gmanage", "manage", "toggle"], &[], &[], &[]);
}

#[test]
fn the_chore_wheel_every_painted_target_acts() {
    let payload = jsonf(&fix("payload/chore.json"))["state"].clone();
    let answers: Vec<(&'static str, Value)> = vec![
        ("/api/chore-wheel", payload),
        ("/api/chore-wheel/*", json!({})),
        ("/api/calendars/manage", json!({ "calendars": [] })),
        ("/api/lock/status", json!({ "enabled": false, "available": true, "timeout": "session", "options": [] })),
    ];
    // `chore-wheel.js`: the four views (`view:today/plan/history/manage`), Plan (`view-plan`),
    // the wheel SPIN (`spin-next`), the manual-override rows (`manual-select/manual-assign`) and
    // `assign-remaining`.
    census("chore-wheel", answers,
        &["view:today", "view:plan", "view:history", "view:manage", "view-plan", "spin-next",
          "manual-select:", "manual-assign:", "assign-remaining"],
        &[], &[], &[]);
}

#[test]
fn the_maintenance_app_every_painted_target_acts() {
    let answers = vec![
        ("/api/maintenance", json!({
            "state": { "tasks": [
                { "id": "mt_1", "title": "Replace HVAC filter", "note": "", "cadence": { "unit": "months", "every": 3 },
                  "nextDueOn": "2026-07-01", "calendarEnabled": true, "state": "active", "responsiblePersonId": "", "responsiblePersonNameSnapshot": "" },
                { "id": "mt_5", "title": "Old filter order", "note": "", "cadence": { "unit": "months", "every": 12 },
                  "nextDueOn": "2026-01-01", "archivedAt": "2026-05-02T10:00:00Z", "state": "archived" } ],
              "history": [], "settings": { "dueSoonDays": 30, "defaultCalendarEnabled": true, "calendarOutputEnabled": true } },
            "summary": { "counts": { "overdue": 1, "today": 0, "soon": 0, "later": 0 }, "today": "2026-11-19", "dueSoonDays": 30 },
            "people": [{ "id": "p1", "name": "Ari Voss", "state": "active" }] })),
        ("/api/maintenance/*", json!({ "state": { "tasks": [], "history": [], "settings": { "dueSoonDays": 30, "defaultCalendarEnabled": true, "calendarOutputEnabled": true } }, "summary": { "counts": {}, "today": "2026-11-19" }, "people": [] })),
        ("/api/calendars/manage", json!({ "calendars": [] })),
        ("/api/lock/status", json!({ "enabled": false, "available": true, "timeout": "session", "options": [] })),
    ];
    // `maintenance.js`: the tab strip (`:148-149`), `+ Add` (`:118`), the person filter
    // (`:265`), the row actions (`:137-139`) and the settings toggles.
    census("maintenance", answers,
        &["tab:all", "tab:due", "tab:history", "tab:settings", "add", "save", "cancel", "confirm:keep", "confirm:delete",
          "cal:toggle", "cal:enable", "cadence:unit", "responsible:next", "cal:check", "people", "days:", "filter:",
          "row:complete:", "row:edit:", "row:reschedule:", "row:archive:", "row:delete:"],
        &["add"], &["save", "cancel", "cadence:unit", "responsible:next", "cal:check"],
        &[("people", "maintenance.js:118-131 has no People route: `openDashboardPeopleControl` is not a kiosk surface")]);
}

#[test]
fn the_routines_app_every_painted_target_acts() {
    let answers = vec![
        ("/api/routines", json!({
            "state": { "routines": [
                { "id": "rt_morning", "title": "Morning routine", "note": "", "state": "active",
                  "steps": [{ "text": "Open the curtains" }],
                  "assignments": [{ "id": "as_ari", "personId": "p1", "calendarEnabled": true,
                      "schedule": { "kind": "weekdays", "every": 1, "weekdays": ["MO", "TU"], "startOn": "2026-07-01", "endOn": "", "time": "", "allDay": true, "month": 1, "day": 1 } }] },
                { "id": "rt_old", "title": "Old routine", "note": "", "state": "archived", "steps": [], "assignments": [] } ],
              "people": [{ "id": "p1", "name": "Ari Voss", "state": "active" }], "history": [],
              "settings": { "calendarOutputEnabled": true, "calendarHorizonDays": 56 } },
            "summary": { "due": 1, "completed": 0 }, "today": "2026-11-19" })),
        // A day with ONE person and ONE session: the step ticks (`:52`) and the person fold (`:167`)
        // only paint when the day has sessions.
        ("/api/routines/day*", json!({ "date": "2026-11-19", "count": 1, "people": [{ "id": "p1", "name": "Ari Voss", "sessions": [
            { "routineId": "rt_morning", "assignmentId": "as_ari", "routineTitle": "Morning routine", "routineNote": "",
              "personId": "p1", "personName": "Ari Voss", "time": "", "allDay": true, "state": "active",
              "steps": [{ "id": "st_1", "text": "Open the curtains" }], "completedStepIds": [] }] }] })),
        ("/api/routines/*", json!({ "state": { "routines": [], "people": [], "history": [], "settings": { "calendarOutputEnabled": true, "calendarHorizonDays": 56 } }, "summary": {}, "today": "2026-11-19" })),
        ("/api/calendars/manage", json!({ "calendars": [] })),
        ("/api/lock/status", json!({ "enabled": false, "available": true, "timeout": "session", "options": [] })),
    ];
    // `routines.js`: the tab strip, the day controls (`:28`), the person folds (`:167`), the step
    // ticks (`:52`), `+ Add` (`:267`), the form and the confirmation.
    census("routines", answers,
        &["tab:today", "tab:routines", "tab:history", "tab:settings", "day:prev", "day:today", "day:next",
          "add", "save", "cancel", "confirm:keep", "confirm:delete", "cal:toggle", "people", "horizon:",
          "person:", "step:", "done:", "skip:", "edit:", "delete:", "archive:", "restore:", "person-pick:"],
        &["tab:routines"], &["add", "save", "cancel", "person-pick:"],
        &[("people", "routines.js:63-70 has no People route: `openDashboardPeopleControl` is not a kiosk surface")]);
}

#[test]
fn the_family_board_every_painted_target_acts() {
    let payload = jsonf(&fix("payload/family.json"));
    let answers: Vec<(&'static str, Value)> = vec![
        ("/api/family-board", payload.clone()),
        ("/api/family-board/*", payload.clone()),
        ("/api/lock/status", json!({ "enabled": false, "available": true, "timeout": "session", "options": [] })),
    ];
    // `family-board.js:126-166`: the three tabs, each note's ack/archive/edit/delete rows, the
    // settings toggle, `+ Add` and the form.
    census("family-board", answers,
        &["tab:board", "tab:archive", "tab:inboxes", "tab:settings", "settings:alerts", "add", "save", "cancel",
          "confirm:keep", "confirm:delete", "note:ack:", "note:archive:", "note:delete:", "note:edit:",
          "pin", "inbox:mode:", "exp:", "prio:"],
        &["add"], &["save", "cancel", "expiry:", "priority:", "pin"],
        &[]);
}

#[test]
fn the_chalkboard_every_painted_target_acts() {
    let answers = vec![
        ("/api/chalkboard", json!({ "board": "dark", "strokes": [] })),
        ("/api/lock/unlock", json!({ "token": "test-token", "ttl": 900 })),
        ("/api/lock/status", json!({ "enabled": false, "available": true, "timeout": "session", "options": [] })),
    ];
    // `chalkboard.js`: the tool buttons (`:118`), the colour swatches (`:125`), undo/redo (`:141`),
    // the board picker (`:178`), Clear temp / Clear all (`:187`) with its confirmation, and `×`.
    census("chalkboard", answers,
        &["tool:", "color:", "undo:", "redo:", "board:", "clear:temp", "clear:all", "confirm:all", "confirm:keep", "close:"],
        &["clear:all"], &["confirm:all", "confirm:keep"], &[]);
}
