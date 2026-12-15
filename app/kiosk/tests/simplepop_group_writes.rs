#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F27 — the app-calendar GROUP popup's row writes (`app-calendar-actions.js:73-133`).
//!
//! The rows in these popups are the only household toggles a reader can reach without opening the
//! household app, and 1.5.26 commits them from the popup itself:
//!   * a chore row posts `{assignmentId,date,completed}` to `/api/chore-wheel/assignments/status`
//!     (`:91`),
//!   * a due maintenance row posts `{id,completedOn,dayDate}` to `/api/maintenance/tasks/complete`
//!     (`:115-118`),
//!   * a completed maintenance row posts `{id,completionId,dayDate}` to
//!     `/api/maintenance/tasks/undo-complete` (`:121-126`).
//! Each answer replaces the popup's day payload (`next => render(next.day || next)`), so the row the
//! reader just pressed repaints from the SERVER's state, not from a guess.
//!
//! These gates assert the exact request (method, path, body bytes, body key ORDER) and that the
//! repaint used the answer. The painted row box changes identity when the row's state changes
//! (`.is-complete`, `simplepop_blocks.rs:305`), so the box key is paint-level evidence rather than a
//! claim about internal state; taps go to the real hit target — the `.appgroup-action-check` box the
//! builder paints, looked up by its owner key.
//!
//! These seams (`msgopts` port, `simplepop::CTX`) are process-global, so the cases run one at a time.
use std::cell::RefCell;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;

use dashgo_kiosk::kiosk::{overlay, simplepop};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::simplepop_dates::Day;
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A pinned instant: every expected `completedOn` is derived from it, so no case reads the clock.
const NOW: i64 = 1_797_000_000_000;

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}
fn json_file(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}
fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else { panic!("DASHGO_KIOSK_FONTS is required") };
    RefCell::new(Replay::new(load_faces(&dir)))
}
fn table(vp: &str) -> StyleTable {
    StyleTable::load(&fix(&format!("styles_{vp}.json"))).expect("S2 style table")
}
fn base_scene(vp: &str, profile: &str, tbl: &StyleTable, rp: &mut Replay) -> Scene {
    let payload = json_file(&fix("payload/dash.json"));
    let fs = FeedScene::load(fix(&format!("scenes/dash_{vp}.json")).to_str().unwrap());
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let head_h = port[1] - wrap[1];
    let chrome = dashgo_kiosk::scene_build::keys::CalChrome { wrap, port, head_h, snapback: true, row0_top: port[1] };
    let (vw, vh) = (tbl.viewport[0] as f64, tbl.viewport[1] as f64);
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let z = Zone::load_named("America/Chicago");
    build_dashboard(&data, &seam, (vw, vh), profile, &clock, &z, &chrome, tbl, rp).scene
}

type Items = Vec<std::sync::Arc<dashgo_kiosk::render::scene::Item>>;

fn owner_of(i: &std::sync::Arc<dashgo_kiosk::render::scene::Item>) -> &str {
    i.owner.as_deref().unwrap_or("")
}

/// The painted box whose owner key ends with `suffix`.
fn box_at(items: &Items, suffix: &str) -> Option<(String, [f64; 4])> {
    items.iter().find(|i| owner_of(i).ends_with(suffix)).map(|i| (owner_of(i).to_string(), i.bbox.map(f64::from)))
}
fn has_box(items: &Items, suffix: &str) -> bool {
    box_at(items, suffix).is_some()
}

/// The painted row boxes of one class, in paint order — which is the payload's order.
///
/// Indexed nth-of-role, NOT by the number in the owner key: the flat block model numbers a block by
/// its position in the popup's block list (so a popup's first chore row is `…appgroup-action-row[1]`
/// because the note is block 0), while the DOM ordinal is the row's own. `tests/simple_popup_capture.rs`
/// joins captures by role + nth-of-role + geometry for exactly this reason, so this gate follows the
/// same rule rather than pinning a number that belongs to neither the DOM nor the layout.
/// `complete` selects `.is-complete` rows (`simplepop_blocks.rs`, the class swap on `row.done`).
fn rows_of(items: &Items, complete: bool) -> Vec<(String, [f64; 4])> {
    items
        .iter()
        .filter(|i| {
            let k = owner_of(i);
            // Only the article box itself: its children (`>label.appgroup-action-check`, `>strong`)
            // carry the row's key as a prefix and are not rows.
            let leaf = k.rsplit('>').next().unwrap_or("");
            leaf.starts_with("article.appgroup-action-row") && leaf.contains(".is-complete") == complete
        })
        .map(|i| (owner_of(i).to_string(), i.bbox.map(f64::from)))
        .collect()
}

fn row_at(items: &Items, complete: bool, row: usize) -> (String, [f64; 4]) {
    let all = rows_of(items, complete);
    let cls = if complete { "complete" } else { "incomplete" };
    all.get(row).cloned().unwrap_or_else(|| panic!(
        "row {row} paints no {cls} article box (found {} of them); appgroup owners: {:?}",
        all.len(),
        items.iter().map(owner_of).filter(|o| o.contains("appgroup-action")).collect::<Vec<_>>()))
}

/// The row's actual hit target: the `.appgroup-action-check` box the builder paints inside it.
/// Tapping the row's TITLE is deliberately not the target — the JS binds the toggle to the checkbox.
fn check_of(items: &Items, complete: bool, row: usize) -> [f64; 4] {
    let (key, _rect) = row_at(items, complete, row);
    let needle = format!("{key}>label.appgroup-action-check[0]");
    items.iter().find(|i| owner_of(i) == needle).map(|i| i.bbox.map(f64::from)).unwrap_or_else(|| panic!("row {row} paints no check box under {needle}"))
}

#[derive(Debug)]
struct Req {
    line: String,
    body: String,
}

/// A loopback server answering each path with a canned status + JSON body, recording what it was
/// asked. Several answers for one path are served in order (a popup that re-reads gets the next).
struct Stub {
    port: u16,
    seen: std::sync::Arc<std::sync::Mutex<Vec<Req>>>,
}

impl Stub {
    fn start(answers: Vec<(&str, u16, Value)>) -> Stub {
        let l = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
        let port = l.local_addr().unwrap().port();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = std::sync::Arc::clone(&seen);
        let table = std::sync::Arc::new(std::sync::Mutex::new(
            answers
                .into_iter()
                .map(|(p, s, v)| (p.to_string(), std::collections::VecDeque::from(vec![(s, v.to_string())])))
                .collect::<std::collections::HashMap<_, _>>(),
        ));
        std::thread::spawn(move || {
            for stream in l.incoming() {
                let Ok(mut s) = stream else { continue };
                let mut buf = vec![0u8; 1 << 16];
                let Ok(n) = s.read(&mut buf) else { continue };
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let head = text.lines().next().unwrap_or("").to_string();
                let path = head.split(' ').nth(1).unwrap_or("").to_string();
                let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
                log.lock().unwrap().push(Req { line: head.clone(), body });
                let answer = table.lock().unwrap().get_mut(&path).and_then(|q| {
                    if q.len() > 1 {
                        q.pop_front()
                    } else {
                        q.front().cloned()
                    }
                });
                let (status, payload) = answer.unwrap_or((404, "{}".into()));
                let why = if status == 200 { "OK" } else { "Bad Request" };
                let _ = write!(s, "HTTP/1.1 {status} {why}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}", payload.len());
            }
        });
        Stub { port, seen }
    }

    /// The path part of every request seen, in order.
    fn seen(&self) -> Vec<String> {
        std::mem::take(&mut *self.seen.lock().unwrap()).into_iter().map(|r| r.line).collect()
    }

    /// The POSTs, in the order they arrived.
    fn posts(&self) -> Vec<(String, String)> {
        std::mem::take(&mut *self.seen.lock().unwrap()).into_iter().filter(|r| r.line.starts_with("POST ")).map(|r| (r.line, r.body)).collect()
    }
}

struct Pop {
    slot: overlay::OverlaySlot,
    tb: StyleTable,
    rp: RefCell<Replay>,
    base: Scene,
    z: Zone,
}

impl Pop {
    fn open(owner: &str, date: Day, today: Day) -> Pop {
        let tb = table("1920x1080");
        let rp = replay();
        let base = base_scene("1920x1080", "lite", &tb, &mut rp.borrow_mut());
        let z = Zone::load_named("America/Chicago");
        let mut slot = overlay::OverlaySlot::new();
        {
            let mut r = rp.borrow_mut();
            assert!(simplepop::open_group(&mut slot, owner, date, &[], today, &tb, &base, &mut r), "the group popup opens");
        }
        assert!(slot.is_open(), "the popup is open");
        Pop { slot, tb, rp, base, z }
    }

    fn painted(&self) -> Items {
        self.slot.active().expect("the popup is open").painted()
    }

    /// FX65: the popup commits 1.5.26's PRE-ANSWER body first and reads its day on the request lane
    /// (`group_read`), so a case that asserts ROWS folds the answer the way the frame loop does
    /// (`popup_lanes::poll`) before it looks at them. Nothing in flight = the popup keeps the body
    /// it painted (no control server).
    fn settle(&mut self) {
        let mut r = self.rp.borrow_mut();
        for _ in 0..4_000 {
            if dashgo_kiosk::kiosk::popup_lanes::poll(&mut self.slot, Some(&self.tb), &self.base, &mut r) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("the popup's group day read never landed");
    }

    fn has_row(&self, complete: bool, row: usize) -> bool {
        rows_of(&self.painted(), complete).len() > row
    }

    fn any_article_row(&self) -> bool {
        self.painted().iter().any(|i| owner_of(i).contains("article.appgroup-action-row"))
    }

    /// Tap an incomplete row's checkbox.
    fn tap_check(&mut self, i: usize) {
        self.tap_check_cls(false, i);
    }

    /// Tap a row's checkbox, choosing the class: a completed row's box is what undoes it.
    fn tap_check_cls(&mut self, complete: bool, i: usize) {
        let c = check_of(&self.painted(), complete, i);
        // `Item.bbox` is `[x0, y0, x1, y1]` (the capture gate joins it edge by edge), while the hit
        // rects the act layer matches against are `[x, y, w, h]` — the two forms look identical
        // until a midpoint is computed from the wrong one, so: corners here.
        let (x, y) = ((c[0] + c[2]) / 2.0, (c[1] + c[3]) / 2.0);
        let mut r = self.rp.borrow_mut();
        assert!(simplepop::tap(&mut self.slot, x, y, &self.z, NOW, Some(&self.tb), &self.base, &mut r), "the tap is consumed");
        // FX51: the row's write leaves on the popup's request lane — fold its answer here, the way
        // the frame loop does (`popup_lanes::poll`). Nothing in flight = it returns at once.
        dashgo_kiosk::kiosk::simplepop_lane::wait(2_000, &mut self.slot, Some(&self.tb), &self.base, &mut r);
    }

    /// Tap a point that is inside the panel but on no row at all.
    fn tap_outside_rows(&mut self) {
        let items = self.painted();
        let panel = box_at(&items, "#pop[0]").or_else(|| box_at(&items, "div.popup[0]")).expect("the panel paints").1;
        let mut r = self.rp.borrow_mut();
        let _ = simplepop::tap(&mut self.slot, panel[0] + 4.0, panel[1] + 4.0, &self.z, NOW, Some(&self.tb), &self.base, &mut r);
    }
}

/// A chore row's checkbox sends the status write with the assignment id, the popup's day, and the
/// DESIRED state — then the row repaints from the answer's own day (`:91`).
#[test]
fn a_chore_row_toggle_posts_the_status_write_and_repaints_from_the_answer() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let z = Zone::load_named("America/Chicago");
    let today = Day::today_in(&z, NOW);
    let date = today.add(-3);
    let stub = Stub::start(vec![
        (
            &format!("/api/chore-wheel/day?date={}", date.iso()),
            200,
            json!({"items": [{"assignmentId": "a7", "choreName": "Dishes", "personName": "Alex", "status": "assigned"}], "completed": 0}),
        ),
        (
            "/api/chore-wheel/assignments/status",
            200,
            json!({"day": {"items": [{"assignmentId": "a7", "choreName": "Dishes", "personName": "Alex", "status": "completed"}], "completed": 1}}),
        ),
    ]);
    dashgo_kiosk::kiosk::msgopts::use_port(Some(stub.port));
    let mut p = Pop::open("chore-wheel", date, today);
    p.settle(); // FX65: fold the day read the popup owes before asserting rows
    assert!(p.has_row(false, 0), "the row starts incomplete");
    assert!(!p.has_row(true, 0), "the row starts incomplete");
    p.tap_check(0);
    let posts = stub.posts();
    assert_eq!(posts.len(), 1, "one write for one toggle: {posts:?}");
    assert_eq!(posts[0].0, "POST /api/chore-wheel/assignments/status HTTP/1.1");
    assert_eq!(posts[0].1, format!(r#"{{"assignmentId":"a7","date":"{}","completed":true}}"#, date.iso()));
    assert!(p.slot.is_open(), "the popup stays open on an answer");
    assert!(p.has_row(true, 0), "the row repaints as completed from the answer");
    dashgo_kiosk::kiosk::msgopts::use_port(None);
}

/// A DUE maintenance row ticks to `/complete` with `{id,completedOn,dayDate}` — `completedOn` is
/// TODAY while `dayDate` is the day the popup is showing (`:115-118`), so the body must carry two
/// different dates.
#[test]
fn a_due_maintenance_row_posts_complete_with_todays_completion_date() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let z = Zone::load_named("America/Chicago");
    let today = Day::today_in(&z, NOW);
    let date = today.add(-3);
    assert_ne!(today.iso(), date.iso(), "the gate is only non-vacuous if the two dates differ");
    let stub = Stub::start(vec![
        (
            &format!("/api/maintenance/day?date={}", date.iso()),
            200,
            json!({"date": date.iso(), "items": [{"id": "t5", "title": "Replace the filter", "dueOn": date.iso(), "cadence": "quarterly"}], "completedItems": []}),
        ),
        (
            "/api/maintenance/tasks/complete",
            200,
            json!({"day": {"date": date.iso(), "items": [], "completedItems": [{"id": "t5", "title": "Replace the filter", "completedOn": today.iso(), "nextDueOn": "2027-01-01", "completionId": "c9"}]}}),
        ),
    ]);
    dashgo_kiosk::kiosk::msgopts::use_port(Some(stub.port));
    let mut p = Pop::open("maintenance", date, today);
    p.settle(); // FX65: fold the day read the popup owes before asserting rows
    p.tap_check(0);
    let posts = stub.posts();
    assert_eq!(posts.len(), 1, "one write for one tick: {posts:?}");
    assert_eq!(posts[0].0, "POST /api/maintenance/tasks/complete HTTP/1.1");
    assert_eq!(posts[0].1, format!(r#"{{"id":"t5","completedOn":"{}","dayDate":"{}"}}"#, today.iso(), date.iso()));
    assert!(p.has_row(true, 0), "the ticked row repaints completed from the answer");
    dashgo_kiosk::kiosk::msgopts::use_port(None);
}

/// Un-ticking a COMPLETED row is a different endpoint with a different body: `{id,completionId,
/// dayDate}` to `/undo-complete` (`:121-126`). The completion id exists only on the completed row,
/// so this is the row that proves the id is carried through from the day payload.
#[test]
fn an_unticked_completed_row_posts_undo_complete_with_the_completion_id() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let z = Zone::load_named("America/Chicago");
    let today = Day::today_in(&z, NOW);
    let date = today.add(-3);
    let stub = Stub::start(vec![
        (
            &format!("/api/maintenance/day?date={}", date.iso()),
            200,
            json!({"date": date.iso(), "items": [], "completedItems": [{"id": "t5", "title": "Replace the filter", "completedOn": today.iso(), "nextDueOn": "2027-01-01", "completionId": "c9"}]}),
        ),
        (
            "/api/maintenance/tasks/undo-complete",
            200,
            json!({"day": {"date": date.iso(), "items": [{"id": "t5", "title": "Replace the filter", "dueOn": date.iso(), "cadence": "quarterly"}], "completedItems": []}}),
        ),
    ]);
    dashgo_kiosk::kiosk::msgopts::use_port(Some(stub.port));
    let mut p = Pop::open("maintenance", date, today);
    p.settle(); // FX65: fold the day read the popup owes before asserting rows
    assert!(p.has_row(true, 0), "the completed row paints as complete");
    p.tap_check_cls(true, 0);
    let posts = stub.posts();
    assert_eq!(posts.len(), 1, "one write for one un-tick: {posts:?}");
    assert_eq!(posts[0].0, "POST /api/maintenance/tasks/undo-complete HTTP/1.1");
    assert_eq!(posts[0].1, format!(r#"{{"id":"t5","completionId":"c9","dayDate":"{}"}}"#, date.iso()));
    assert!(p.has_row(false, 0), "the row repaints back to due from the answer");
    assert!(!p.has_row(true, 0), "and is no longer complete");
    dashgo_kiosk::kiosk::msgopts::use_port(None);
}

/// A rejected write does NOT change the row: 1.5.26 restores the checkbox and writes the server's
/// own `error` into the row's state line (`:7`, `:67-69`) instead of pretending it landed.
#[test]
fn a_rejected_toggle_keeps_the_row_untouched() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let z = Zone::load_named("America/Chicago");
    let today = Day::today_in(&z, NOW);
    let date = today.add(-3);
    let stub = Stub::start(vec![
        (
            &format!("/api/chore-wheel/day?date={}", date.iso()),
            200,
            json!({"items": [{"assignmentId": "a7", "choreName": "Dishes", "personName": "Alex", "status": "assigned"}], "completed": 0}),
        ),
        ("/api/chore-wheel/assignments/status", 400, json!({"error": "This assignment is closed."})),
    ]);
    dashgo_kiosk::kiosk::msgopts::use_port(Some(stub.port));
    let mut p = Pop::open("chore-wheel", date, today);
    p.settle(); // FX65: fold the day read the popup owes before asserting rows
    p.tap_check(0);
    let posts = stub.posts();
    assert_eq!(posts.len(), 1, "the write was still attempted once: {posts:?}");
    assert!(p.slot.is_open(), "a rejected write does not close the popup");
    assert!(p.has_row(false, 0), "the row keeps the state the server refused to change");
    assert!(!p.has_row(true, 0), "a failed write never paints the row as complete");
    dashgo_kiosk::kiosk::msgopts::use_port(None);
}

/// A row the server marked `actionable:false` is disabled in the DOM and its handler restores the
/// box without a request (`:57`, `:65`); and with no day answer at all the popup paints no rows, so
/// there is nothing that could write. Both halves mean: never POST without the server's own id.
#[test]
fn a_row_the_server_marked_unusable_writes_nothing() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let z = Zone::load_named("America/Chicago");
    let today = Day::today_in(&z, NOW);
    let date = today.add(-3);
    let stub = Stub::start(vec![(
        &format!("/api/chore-wheel/day?date={}", date.iso()),
        200,
        json!({"items": [{"choreName": "Dishes", "personName": "Alex", "status": "assigned", "actionable": false}], "completed": 0}),
    )]);
    dashgo_kiosk::kiosk::msgopts::use_port(Some(stub.port));
    let mut p = Pop::open("chore-wheel", date, today);
    p.settle(); // FX65: fold the day read the popup owes before asserting rows
    assert!(p.has_row(false, 0), "the row still paints (it is shown, just not usable)");
    p.tap_check(0);
    assert!(stub.posts().is_empty(), "a non-actionable row cannot write: {:?}", stub.seen());
    assert!(p.slot.is_open(), "the popup is unaffected");
    dashgo_kiosk::kiosk::msgopts::use_port(None);
}

/// FIDELITY, pinned deliberately: a row the server left WITHOUT an identifier is still actionable
/// (`:57` gates on `actionable`/status only, never on the id), so the press is not silently dropped.
/// The body then carries NO `assignmentId` key at all — that is what `JSON.stringify` produces from
/// the `undefined` the browser puts there. A port that refused such a press, or sent `"assignmentId":
/// ""`, would be posting a different request than 1.5.26 and both fail here.
#[test]
fn a_row_the_server_left_unidentified_still_posts_the_browsers_own_body() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let z = Zone::load_named("America/Chicago");
    let today = Day::today_in(&z, NOW);
    let date = today.add(-3);
    let stub = Stub::start(vec![
        (
            &format!("/api/chore-wheel/day?date={}", date.iso()),
            200,
            json!({"items": [{"choreName": "Dishes", "personName": "Alex", "status": "assigned"}], "completed": 0}),
        ),
        (
            "/api/chore-wheel/assignments/status",
            400,
            json!({"error": "assignmentId is required"}),
        ),
    ]);
    dashgo_kiosk::kiosk::msgopts::use_port(Some(stub.port));
    let mut p = Pop::open("chore-wheel", date, today);
    p.settle(); // FX65: fold the day read the popup owes before asserting rows
    p.tap_check(0);
    let posts = stub.posts();
    assert_eq!(posts.len(), 1, "the client does not decide this one — the server does: {posts:?}");
    assert_eq!(posts[0].0, "POST /api/chore-wheel/assignments/status HTTP/1.1");
    assert_eq!(posts[0].1, format!(r#"{{"date":"{}","completed":true}}"#, date.iso()));
    dashgo_kiosk::kiosk::msgopts::use_port(None);
}

/// With no day answer, the popup paints the calendar cell's titles as PENDING rows
/// (`appCalendarActionPendingRows`, `:13-22`) — never as `article.appgroup-action-row`, which is the
/// only thing the writes are wired to.
#[test]
fn a_pending_popup_has_no_row_that_could_write() {
    let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let z = Zone::load_named("America/Chicago");
    let today = Day::today_in(&z, NOW);
    let date = today.add(-3);
    let stub = Stub::start(vec![(&format!("/api/chore-wheel/day?date={}", date.iso()), 500, json!({"error": "down"}))]);
    dashgo_kiosk::kiosk::msgopts::use_port(Some(stub.port));
    let mut p = Pop::open("chore-wheel", date, today);
    assert!(!p.any_article_row(), "a pending popup paints placeholder rows, not action rows");
    p.tap_outside_rows();
    assert!(stub.posts().is_empty(), "nothing was written without a server id: {:?}", stub.seen());
    dashgo_kiosk::kiosk::msgopts::use_port(None);
}